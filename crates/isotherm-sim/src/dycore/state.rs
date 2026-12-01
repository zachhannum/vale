//! The prognostic state of the core and the history of its time scheme. The
//! arrays of the levels are level major: `x[k * n + i]`.

/// The prognostic variables: the surface pressure at the cells, the
/// covariant wind at the edges of each level, and the temperature and the
/// mixing ratio at the cells of each level.
#[derive(Clone, Debug)]
pub struct State {
    pub ps: Vec<f64>,
    pub u: Vec<f64>,
    pub t: Vec<f64>,
    pub q: Vec<f64>,
}

impl State {
    pub fn new(cells: usize, edges: usize, levels: usize) -> State {
        State {
            ps: vec![0.0; cells],
            u: vec![0.0; edges * levels],
            t: vec![0.0; cells * levels],
            q: vec![0.0; cells * levels],
        }
    }
}

/// What the scheme keeps from the steps before: the three slow tendencies
/// (the newest first), the linear terms and the normal wind of the last
/// step, and the solutions of the modes.
#[derive(Clone, Debug)]
pub struct History {
    /// The number of steps since the history started, at most 3 is used.
    pub steps: usize,
    /// The step length of the history.
    pub dt: f64,
    pub slow_u: [Vec<f64>; 3],
    pub slow_t: [Vec<f64>; 3],
    /// The slow part of the mass flux of each edge.
    pub slow_f: [Vec<f64>; 3],
    pub lin_u: Vec<f64>,
    pub lin_t: Vec<f64>,
    pub un: Vec<f64>,
    /// The solution of each mode at the last step.
    pub modes: Vec<f64>,
    /// The temperature of the reference state.
    pub t_ref: f64,
    /// The steps of the core that the tracers have not moved with yet: the
    /// number, the sum of their mass fluxes, and the mass at the start.
    pub tr_count: usize,
    pub tr_flux: Vec<f64>,
    pub tr_mass: Vec<f64>,
}

impl History {
    pub fn new(cells: usize, edges: usize, levels: usize, t_ref: f64) -> History {
        let e = || vec![0.0; edges * levels];
        let c = || vec![0.0; cells * levels];
        History {
            steps: 0,
            dt: 0.0,
            slow_u: [e(), e(), e()],
            slow_t: [c(), c(), c()],
            slow_f: [e(), e(), e()],
            lin_u: e(),
            lin_t: c(),
            un: e(),
            modes: c(),
            t_ref,
            tr_count: 0,
            tr_flux: e(),
            tr_mass: c(),
        }
    }

    fn arrays(&self) -> Vec<&Vec<f64>> {
        let mut v: Vec<&Vec<f64>> = Vec::new();
        v.extend(self.slow_u.iter());
        v.extend(self.slow_t.iter());
        v.extend(self.slow_f.iter());
        v.extend([
            &self.lin_u,
            &self.lin_t,
            &self.un,
            &self.modes,
            &self.tr_flux,
            &self.tr_mass,
        ]);
        v
    }

    fn arrays_mut(&mut self) -> Vec<&mut Vec<f64>> {
        let mut v: Vec<&mut Vec<f64>> = Vec::new();
        v.extend(self.slow_u.iter_mut());
        v.extend(self.slow_t.iter_mut());
        v.extend(self.slow_f.iter_mut());
        v.extend([
            &mut self.lin_u,
            &mut self.lin_t,
            &mut self.un,
            &mut self.modes,
            &mut self.tr_flux,
            &mut self.tr_mass,
        ]);
        v
    }
}

/// The number of values of a saved core.
pub fn saved_len(cells: usize, edges: usize, levels: usize) -> usize {
    let c = cells * levels;
    let e = edges * levels;
    // The state, the history, and the four scalars. The history has 9
    // arrays of edges (slow_u, slow_f, lin_u, un, tr_flux) and 6 of cells
    // (slow_t, lin_t, modes, tr_mass).
    (cells + e + 2 * c) + 9 * e + 6 * c + 4
}

/// Appends the state and the history to `out`.
pub fn save(s: &State, h: &History, out: &mut Vec<f64>) {
    out.extend_from_slice(&s.ps);
    out.extend_from_slice(&s.u);
    out.extend_from_slice(&s.t);
    out.extend_from_slice(&s.q);
    for a in h.arrays() {
        out.extend_from_slice(a);
    }
    out.extend_from_slice(&[h.steps as f64, h.dt, h.t_ref, h.tr_count as f64]);
}

/// Reads what [`save`] wrote.
pub fn restore(s: &mut State, h: &mut History, data: &[f64]) -> Result<(), String> {
    let (cells, levels) = (s.ps.len(), s.t.len() / s.ps.len());
    let edges = s.u.len() / levels;
    if data.len() != saved_len(cells, edges, levels) {
        return Err(format!(
            "a saved core has {} values, not {}",
            data.len(),
            saved_len(cells, edges, levels)
        ));
    }
    let mut at = 0;
    let mut take = |dst: &mut [f64]| {
        dst.copy_from_slice(&data[at..at + dst.len()]);
        at += dst.len();
    };
    take(&mut s.ps);
    take(&mut s.u);
    take(&mut s.t);
    take(&mut s.q);
    for a in h.arrays_mut() {
        take(a);
    }
    h.steps = data[at] as usize;
    h.dt = data[at + 1];
    h.t_ref = data[at + 2];
    h.tr_count = data[at + 3] as usize;
    Ok(())
}
