//! The heat transport of the mixed layer of the ocean: a diffusion between
//! the sea cells, with no flux across a coast.

use crate::Grid;

/// The part that a cell plays in the diffusion of the ocean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Water {
    /// Land, with no flux to its neighbors.
    Land,
    /// Open water, whose temperature changes.
    Open,
    /// Water under ice, held at the freezing point.
    Frozen,
}

/// The buffers of the implicit diffusion of the mixed layer.
pub struct Ocean {
    /// `L / d` of each edge, on the unit sphere.
    weight: Vec<[f64; 4]>,
    diag: Vec<f64>,
    rhs: Vec<f64>,
    r: Vec<f64>,
    z: Vec<f64>,
    p: Vec<f64>,
    ap: Vec<f64>,
}

/// The f64 buffers of the ocean for each cell.
pub const F64_PER_CELL: usize = 10;

impl Ocean {
    pub fn new(grid: &Grid) -> Ocean {
        let n = grid.len();
        let weight = (0..n)
            .map(|i| grid.edges(i).map(|e| e.length / e.distance))
            .collect();
        let zeros = || vec![0.0; n];
        Ocean {
            weight,
            diag: zeros(),
            rhs: zeros(),
            r: zeros(),
            z: zeros(),
            p: zeros(),
            ap: zeros(),
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.weight.capacity() * 32 + 6 * self.diag.capacity() * 8) as u64
    }

    /// Diffuses the temperature `t` of the open water for one step of `dt`
    /// seconds, with the conductance `k` (the heat capacity of the mixed
    /// layer times the diffusivity, divided by the square of the radius) and
    /// the heat capacity `capacity` of each open cell, in J/(m² K). A frozen
    /// cell stays at `frozen_k`. `heat` gets the flux into each frozen cell
    /// over the step, in W/m². Returns the iterations of the solver.
    #[allow(clippy::too_many_arguments)]
    pub fn diffuse(
        &mut self,
        grid: &Grid,
        water: &[Water],
        k: f64,
        capacity: &[f64],
        dt: f64,
        frozen_k: f64,
        t: &mut [f64],
        heat: &mut [f64],
    ) -> usize {
        self.diffuse_through(grid, water, k, capacity, None, dt, frozen_k, t, heat)
    }

    /// The same diffusion, with the conductance of each edge times the
    /// smaller of the values of `edge` of its two cells, if given.
    #[allow(clippy::too_many_arguments)]
    pub fn diffuse_through(
        &mut self,
        grid: &Grid,
        water: &[Water],
        k: f64,
        capacity: &[f64],
        edge: Option<&[f64]>,
        dt: f64,
        frozen_k: f64,
        t: &mut [f64],
        heat: &mut [f64],
    ) -> usize {
        let n = grid.len();
        let scale = |i: usize, j: usize| edge.map_or(1.0, |m| m[i].min(m[j]));
        // The system is symmetric after a multiplication by the area of
        // each cell: A C / dt x + k Σ w (x − x_j) = A C / dt x*.
        for i in 0..n {
            self.diag[i] = 0.0;
            self.rhs[i] = 0.0;
            if water[i] != Water::Open {
                continue;
            }
            let own = grid.area(i) * capacity[i] / dt;
            let mut diag = own;
            let mut rhs = own * t[i];
            for (e, w) in grid.edges(i).iter().zip(self.weight[i]) {
                let w = w * scale(i, e.neighbor as usize);
                match water[e.neighbor as usize] {
                    Water::Land => {}
                    Water::Open => diag += k * w,
                    Water::Frozen => {
                        diag += k * w;
                        rhs += k * w * frozen_k;
                    }
                }
            }
            self.diag[i] = diag;
            self.rhs[i] = rhs;
        }
        let iterations = self.solve(grid, water, k, edge, t);
        for i in 0..n {
            heat[i] = 0.0;
            if water[i] != Water::Frozen {
                continue;
            }
            let mut sum = 0.0;
            for (e, w) in grid.edges(i).iter().zip(self.weight[i]) {
                let j = e.neighbor as usize;
                if water[j] == Water::Open {
                    sum += k * w * scale(i, j) * (t[j] - frozen_k);
                }
            }
            heat[i] = sum / grid.area(i);
        }
        iterations
    }

    /// `out = M x` on the open cells.
    fn apply(
        &self,
        grid: &Grid,
        water: &[Water],
        k: f64,
        edge: Option<&[f64]>,
        x: &[f64],
        out: &mut [f64],
    ) {
        for i in 0..grid.len() {
            if water[i] != Water::Open {
                out[i] = 0.0;
                continue;
            }
            let mut v = self.diag[i] * x[i];
            for (e, w) in grid.edges(i).iter().zip(self.weight[i]) {
                let j = e.neighbor as usize;
                if water[j] == Water::Open {
                    v -= k * w * edge.map_or(1.0, |m| m[i].min(m[j])) * x[j];
                }
            }
            out[i] = v;
        }
    }

    /// Conjugate gradients with a Jacobi preconditioner, to a relative
    /// residual of 10⁻¹⁰. `x` holds the first guess and gets the result.
    fn solve(
        &mut self,
        grid: &Grid,
        water: &[Water],
        k: f64,
        edge: Option<&[f64]>,
        x: &mut [f64],
    ) -> usize {
        let n = grid.len();
        let mut ap = std::mem::take(&mut self.ap);
        self.apply(grid, water, k, edge, x, &mut ap);
        let (mut rz, mut norm0) = (0.0, 0.0);
        for i in 0..n {
            let open = water[i] == Water::Open;
            self.r[i] = if open { self.rhs[i] - ap[i] } else { 0.0 };
            self.z[i] = if open { self.r[i] / self.diag[i] } else { 0.0 };
            self.p[i] = self.z[i];
            rz += self.r[i] * self.z[i];
            norm0 += self.rhs[i] * self.rhs[i];
        }
        let tolerance = 1e-20 * norm0.max(f64::MIN_POSITIVE);
        let mut iterations = 0;
        while iterations < 500 {
            let rr: f64 = self.r.iter().map(|r| r * r).sum();
            if rr <= tolerance {
                break;
            }
            self.apply(grid, water, k, edge, &self.p, &mut ap);
            let pap: f64 = self.p.iter().zip(&ap).map(|(p, a)| p * a).sum();
            if pap <= 0.0 {
                break;
            }
            let alpha = rz / pap;
            let mut next = 0.0;
            for i in 0..n {
                if water[i] != Water::Open {
                    continue;
                }
                x[i] += alpha * self.p[i];
                self.r[i] -= alpha * ap[i];
                self.z[i] = self.r[i] / self.diag[i];
                next += self.r[i] * self.z[i];
            }
            let beta = next / rz;
            rz = next;
            for i in 0..n {
                self.p[i] = self.z[i] + beta * self.p[i];
            }
            iterations += 1;
        }
        self.ap = ap;
        iterations
    }
}
