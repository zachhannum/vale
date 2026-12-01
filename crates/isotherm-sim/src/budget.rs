//! The energy budget of each column, term by term, summed over the steps
//! of a run. A diagnostic: a model keeps a budget only after
//! [`crate::Model::track_budget`].

/// The terms of the budget, in W/m², positive into the column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term {
    /// The light that the column absorbs.
    Absorbed,
    /// The infrared to space, with the sign of a loss.
    Outgoing,
    /// The convergence of the moist static energy of the air.
    Air,
    /// The diffusion of the heat of the mixed layer.
    OceanDiffusion,
    /// The advection of the heat of the mixed layer by the gyres.
    OceanAdvection,
    /// The heat that the overturning circulation releases.
    Overturning,
    /// The change of the energy of the column: the air, the mixed layer,
    /// the ground, and the latent heat of the sea ice.
    Storage,
}

pub const TERMS: usize = 7;

/// The sums of the terms of each cell.
#[derive(Clone, Debug)]
pub struct Budget {
    pub sums: Vec<[f64; TERMS]>,
    pub steps: u64,
    pub(crate) energy: Vec<f64>,
    pub(crate) scratch: Vec<f64>,
    pub(crate) scratch2: Vec<f64>,
}

impl Budget {
    pub fn new(cells: usize) -> Budget {
        Budget {
            sums: vec![[0.0; TERMS]; cells],
            steps: 0,
            energy: vec![0.0; cells],
            scratch: vec![0.0; cells],
            scratch2: vec![0.0; cells],
        }
    }

    pub(crate) fn add(&mut self, i: usize, term: Term, w_m2: f64) {
        self.sums[i][term as usize] += w_m2;
    }

    /// The mean of a term over the steps, in W/m².
    pub fn mean(&self, i: usize, term: Term) -> f64 {
        self.sums[i][term as usize] / self.steps.max(1) as f64
    }

    /// Clears the sums.
    pub fn clear(&mut self) {
        for s in &mut self.sums {
            *s = [0.0; TERMS];
        }
        self.steps = 0;
    }
}
