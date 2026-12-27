//! The steps of the erode brush with particles.

use super::{Cells, ErodeBrush, ErodeStep, Erosion, Weights, add_changes};
use crate::basin::fractal;
use crate::cube::face_dir;
use crate::flow::mix;
use crate::par;
use crate::particles::{ParticleSettings, Particles};

/// The size of the features of the noise that turns the water, in kilometers.
const NOISE_KM: f64 = 60.0;

/// The height of the noise for a branching of 1, in meters.
const NOISE_M: f64 = 40.0;

/// The smallest width of a river, in cells.
const LEAST_CELLS: f32 = 1.6;

/// The number of runs of the water before the first step, and after the cells
/// of the stroke move.
const SETTLE: usize = 10;
const SETTLE_MOVED: usize = 3;

/// The settings of a step with particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleBrush {
    pub settings: ParticleSettings,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
}

/// The particles of a stroke.
pub(super) struct Water {
    particles: Particles,
    settled: bool,
}

impl Water {
    /// The water of this stroke on `side` cells. Cell 0 of the new cells is
    /// the cell `from` of the old ones.
    pub(super) fn moved(&self, side: usize, from: [i64; 2]) -> Water {
        Water {
            particles: self.particles.moved(side, from),
            settled: false,
        }
    }
}

impl Erosion {
    /// One step with particles, on the cells of a window. The other settings
    /// of the erosion have no effect, except the branching, which gives the
    /// noise that turns the water, and the limits.
    pub fn particle_step(&mut self, brushes: &[ErodeBrush], brush: &ParticleBrush) -> ErodeStep {
        let mut step = self.empty_step();
        let Cells::Window {
            window,
            inflow,
            solid,
        } = &self.cells
        else {
            return step;
        };
        let Weights { cells, spans, hits } = self.weights(brushes);
        if brush.settings.time <= 0.0 || spans.iter().all(Option::is_none) {
            return step;
        }
        let km2 = brush.world_km * brush.world_km;
        let (side, elevation) = (self.side, self.elevation);
        let per_level = elevation.meters_per_level();
        let low = elevation.meters(0);
        let mut water = self.water.take().unwrap_or_else(|| {
            let cell = (solid[solid.len() / 2 + side / 2] * km2).sqrt();
            let start = mix(window.x0 as u32) ^ window.y0 as u32;
            let seed = mix(self.route_seed) ^ mix(start);
            Box::new(Water {
                particles: Particles::new(vec![0.0; side * side], side, cell as f32, seed),
                settled: false,
            })
        });
        let particles = &mut water.particles;
        let level = par::cells(side * side, |i| {
            (low + f64::from(self.heights[i]) * per_level) as f32
        });
        particles.set_level(level);
        // A river needs more than one cell across.
        let width_km = brush
            .settings
            .width_km
            .max(LEAST_CELLS * particles.cell_km());
        particles.set_settings(ParticleSettings {
            width_km,
            ..brush.settings
        });
        particles.set_weight(cells);
        if !water.settled {
            let area = |&(cell, solid): &(usize, f64)| (cell as u32, (solid * km2) as f32);
            particles.set_inflow(inflow.iter().map(area).collect());
            let relief = self.branching * NOISE_M;
            particles.set_noise(if relief > 0.0 {
                par::cells(side * side, |i| {
                    let dir = face_dir(window.face, self.flat_u[i % side], self.flat_v[i / side]);
                    let size = NOISE_KM / brush.world_km;
                    (relief * fractal(dir, size, self.route_seed)) as f32
                })
            } else {
                Vec::new()
            });
            let runs = if particles.has_water() {
                SETTLE_MOVED
            } else {
                SETTLE
            };
            particles.settle(runs);
            water.settled = true;
        }
        water.particles.step();
        let level = water.particles.level();
        let limits = self.limits;
        let old = std::mem::take(&mut self.heights);
        self.heights = par::cells(side * side, |i| {
            let new = ((f64::from(level[i]) - low) / per_level).clamp(0.0, 65535.0);
            limits.apply(f64::from(old[i]), new) as f32
        });
        self.water = Some(water);
        if add_changes(&self.heights, &mut self.levels, &spans, side, &mut step) {
            self.stale = true;
            step.rects = self.rects(brushes, &hits);
        }
        step
    }
}
