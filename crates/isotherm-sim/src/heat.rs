//! The advection of the heat of the air by the wind of the lower layer, in
//! advective form, `−u·∇T = −∇·(uT) + T ∇·u`, with sub-steps. The value at
//! an edge is the limited linear reconstruction of the upwind cell, as in
//! [`crate::ops::Ops::advection`]. The zonal mean of the change of the
//! energy is removed, so the advection only moves heat along the bands of
//! latitude, and the diffusion of moist static energy keeps all of the
//! transport between them.

use crate::air::Air;
use crate::grid::{Grid, Vector, add, dot, scale};
use crate::ops::{barth_jespersen, gradient};

/// The most sub-steps of the advection of a step.
pub const MAX_SUBSTEPS: usize = 64;
/// The largest Courant number of a sub-step.
const COURANT: f64 = 0.5;

/// The f64 buffers of the advection for each cell.
pub const F64_PER_CELL: usize = 10;

/// The rates and the scratch space of the advection of the heat.
pub struct Heat {
    /// The outward rate of each edge of each cell, in 1/s: the speed
    /// through the edge times its length over the area of the cell, times
    /// the share of the air in the heat capacity of the cell.
    rates: Vec<[f64; 4]>,
    /// The temperature at the start of the step and before a sub-step.
    start: Vec<f64>,
    old: Vec<f64>,
    gradient: Vec<Vector>,
    limiter: Vec<f64>,
    substeps: usize,
}

impl Heat {
    pub fn new(grid: &Grid) -> Heat {
        let n = grid.len();
        Heat {
            rates: vec![[0.0; 4]; n],
            start: vec![0.0; n],
            old: vec![0.0; n],
            gradient: vec![[0.0; 3]; n],
            limiter: vec![0.0; n],
            substeps: 1,
        }
    }

    /// Sets the rates from the wind `wind(i)` of each cell, in m/s, and the
    /// sub-steps of a step of `dt` seconds. `share(i)` is the share of the
    /// air in the heat capacity of each cell.
    pub fn prepare(
        &mut self,
        grid: &Grid,
        radius_m: f64,
        dt: f64,
        wind: impl Fn(usize) -> Vector,
        share: impl Fn(usize) -> f64,
    ) {
        let mut worst: f64 = 0.0;
        for i in 0..grid.len() {
            let (s, w) = (share(i), wind(i));
            let mut inflow = 0.0;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let speed = dot(scale(add(w, wind(e.neighbor as usize)), 0.5), e.normal);
                let rate = s * speed * e.length / (grid.area(i) * radius_m);
                self.rates[i][k] = rate;
                inflow += (-rate).max(0.0);
            }
            worst = worst.max(inflow * dt / COURANT);
        }
        self.substeps = (worst.ceil() as usize).clamp(1, MAX_SUBSTEPS);
    }

    /// Carries the temperature `t` for a step of `dt` seconds. The change
    /// of the energy of each cell, `capacity(i)` times the change of its
    /// temperature, then loses its fit by the bands of latitude.
    pub fn advect(
        &mut self,
        grid: &Grid,
        air: &Air,
        dt: f64,
        capacity: impl Fn(usize) -> f64,
        t: &mut [f64],
    ) {
        let h = dt / self.substeps as f64;
        self.start.copy_from_slice(t);
        for _ in 0..self.substeps {
            self.old.copy_from_slice(t);
            gradient(grid, &self.old, &mut self.gradient);
            for i in 0..grid.len() {
                self.limiter[i] = barth_jespersen(grid, &self.old, &self.gradient, i);
            }
            let (old, g, phi) = (&self.old, &self.gradient, &self.limiter);
            for (i, t) in t.iter_mut().enumerate() {
                let mut sum = 0.0;
                for (e, &rate) in grid.edges(i).iter().zip(&self.rates[i]) {
                    let value = if rate >= 0.0 {
                        old[i] + phi[i] * dot(g[i], e.mid_offset)
                    } else {
                        let j = e.neighbor as usize;
                        let back = &grid.edges(j)[e.back as usize];
                        old[j] + phi[j] * dot(g[j], back.mid_offset)
                    };
                    sum -= rate * (value - old[i]);
                }
                *t = old[i] + h * sum;
            }
        }
        // The change of the energy, in J/m², less its zonal mean.
        for (i, (e, t0)) in self.old.iter_mut().zip(&self.start).enumerate() {
            *e = capacity(i) * (t[i] - t0);
        }
        air.remove_zonal_mean(grid, &mut self.old);
        for (i, t) in t.iter_mut().enumerate() {
            *t = self.start[i] + self.old[i] / capacity(i);
        }
    }

    /// The sub-steps of the advection of each step.
    pub fn substeps(&self) -> usize {
        self.substeps
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.rates.capacity() * 4
            + self.start.capacity()
            + self.old.capacity()
            + self.gradient.capacity() * 3
            + self.limiter.capacity())
            * 8) as u64
    }
}
