//! The steps of the erode brush with particles.

use std::sync::Arc;

use super::{Cells, ErodeBrush, ErodeStep, Erosion, Weights, add_changes};
use crate::basin::fractal;
use crate::cube::face_dir;
use crate::flow::{WindowHeights, mix};
use crate::islands::gradient;
use crate::math::V3;
use crate::par;
use crate::particles::{ParticleSettings, Particles, RunWater};
use crate::rock::rate;

/// The size of the features of the noise that turns the water, in kilometers.
const NOISE_KM: f64 = 60.0;

/// The height of the noise for a branching of 1, in meters.
const NOISE_M: f64 = 40.0;

/// The number of runs of the water before the first step, and after the cells
/// of the stroke move.
const SETTLE: usize = 5;
const SETTLE_MOVED: usize = 3;

/// The settings of a step with particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleBrush {
    pub settings: ParticleSettings,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The number of steps of the particles in one step of the brush.
    pub runs: usize,
}

/// The rise of the land is not even. Some blocks fall behind, and the rivers
/// find their way through them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Uneven {
    /// The largest part of the rise that a place loses, from 0 to 1.
    pub most: f64,
    /// The size of the blocks, in radians.
    pub size: f64,
    pub seed: u32,
}

/// The hardness of the hardest hidden rock.
const HARDEST: f64 = 0.65;

/// How fast the lost part changes with the noise.
const STEEP: f64 = 0.8;

/// `p`, turned by a fixed angle around a slanted axis.
fn turned([x, y, z]: V3) -> V3 {
    [
        0.36 * x + 0.48 * y - 0.8 * z,
        -0.8 * x + 0.6 * y,
        0.48 * x + 0.64 * y + 0.6 * z,
    ]
}

impl Uneven {
    /// The part of the rise that the place `dir` loses.
    fn lost(&self, dir: V3) -> f64 {
        // The turn of each octave keeps the axes of the noise away from the
        // axes of the cells.
        let mut p = dir.map(|x| x / self.size);
        let mut sum = 0.0;
        for k in 0..3u32 {
            p = turned(p);
            let scale = f64::from(1u32 << k);
            sum += gradient(p.map(|x| x * scale), self.seed.wrapping_add(k)) / scale;
        }
        let t = (0.5 + STEEP * sum).clamp(0.0, 1.0);
        self.most * t * t * (3.0 - 2.0 * t)
    }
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
    /// Raises the land with `lift`, for the steps with particles after it.
    /// The valleys stay steeper where the stroke raised the land more. The
    /// first result has the rises. `uneven` then takes back a part of the
    /// rise, and the second result has these drops.
    pub(crate) fn rise(
        &mut self,
        uneven: &Uneven,
        lift: impl FnOnce(&mut Erosion),
    ) -> [ErodeStep; 2] {
        let (before, old) = (self.heights.clone(), self.levels.clone());
        lift(self);
        let per_level = self.elevation.meters_per_level() as f32;
        let up: Vec<f32> = (self.heights.iter().zip(before))
            .map(|(new, old)| (new - old).max(0.0))
            .collect();
        self.risen.resize(up.len(), 0.0);
        for (risen, up) in self.risen.iter_mut().zip(&up) {
            *risen += up * per_level;
        }
        let rises = (self.levels.iter().zip(old))
            .map(|(new, old)| new.saturating_sub(old))
            .collect();
        let rises = self.empty_step().with_rises(rises);
        let kept = par::cells(up.len(), |i| {
            if up[i] > 0.0 {
                up[i] * uneven.lost(self.cell_dir(i)) as f32
            } else {
                0.0
            }
        });
        for (height, lost) in self.heights.iter_mut().zip(kept) {
            *height -= lost;
        }
        let mut drops = self.empty_step();
        let spans = vec![Some((0, self.side - 1)); self.levels.len() / self.side];
        self.stale |= add_changes(
            &self.heights,
            &mut self.levels,
            &spans,
            self.side,
            &mut drops,
        );
        [rises, drops]
    }

    /// Gives the ground hard and soft places, for a layer without rock. A
    /// place that loses more of `soft` has softer rock.
    pub(crate) fn hide_rock(&mut self, soft: &Uneven) {
        if self.hidden_rock.is_empty() {
            self.hidden_rock = par::cells(self.side * self.side, |i| {
                rate(HARDEST - soft.lost(self.cell_dir(i))) as f32
            });
        }
    }

    #[cfg(test)]
    pub(crate) fn risen(&self) -> &[f32] {
        &self.risen
    }

    /// Sets the rise of the land in the stroke, from the ground before the
    /// stroke and the same ground with only the uplift of the stroke.
    pub(crate) fn set_risen(&mut self, before: &WindowHeights, raised: &WindowHeights) {
        let per_level = self.elevation.meters_per_level() as f32;
        let pairs = raised.levels.iter().zip(&before.levels);
        self.risen = pairs
            .map(|(&raised, &before)| f32::from(raised.saturating_sub(before)) * per_level)
            .collect();
    }

    /// Sets the device that runs the water of the steps with particles.
    /// `None`: the CPU. The ground is equal with both.
    pub fn set_water_device(&mut self, device: Option<Arc<dyn RunWater>>) {
        self.water_device = device;
    }

    /// Frees the water of the steps with particles, after the last step of a
    /// stroke.
    pub fn end_water(&mut self) {
        self.water = None;
        if let Some(device) = self.water_device.take() {
            device.release();
        }
    }

    /// One step with particles, on the cells of a window. The other settings
    /// of the erosion have no effect, except the branching, which gives the
    /// noise that turns the water, the limits, and the rock.
    pub fn particle_step(&mut self, brushes: &[ErodeBrush], brush: &ParticleBrush) -> ErodeStep {
        self.particles_under(self.weights(brushes), brushes, brush, None)
    }

    /// The step of `particle_step` with the `weights` of the brushes. With
    /// `given`, the water does not move after the first runs, and the ground
    /// between the valleys first rises by these heights, in meters.
    pub(super) fn particles_under(
        &mut self,
        weights: Weights,
        brushes: &[ErodeBrush],
        brush: &ParticleBrush,
        given: Option<&[f32]>,
    ) -> ErodeStep {
        let mut step = self.empty_step();
        let Weights { cells, spans, hits } = weights;
        if brush.settings.time <= 0.0 || spans.iter().all(Option::is_none) {
            return step;
        }
        // Only the cells with a weight change.
        self.fill_rock(&cells);
        let Cells::Window {
            window,
            inflow,
            solid,
        } = &self.cells
        else {
            return step;
        };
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
        particles.set_settings(brush.settings);
        particles.set_device(self.water_device.clone());
        particles.set_weight(cells);
        particles.set_risen(&self.risen);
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
        if let Some(given) = given {
            water.particles.give_back(given);
        }
        let rock = self.rock.as_ref().filter(|rock| !rock.map().is_empty());
        for _ in 0..brush.runs {
            let level = water.particles.level();
            let factors = rock.map(|rock| {
                par::cells(side * side, |i| rock.factor(i, f64::from(level[i])) as f32)
            });
            let hidden = || self.hidden_rock.clone();
            water.particles.set_rock(factors.unwrap_or_else(hidden));
            if given.is_some() {
                water.particles.step_still();
            } else {
                water.particles.step();
            }
        }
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
            if self.window_grid().is_some_and(|window| window.cell > 1) {
                step.levels.clone_from(&self.levels);
            }
        }
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::Elevation;
    use crate::flow::Window;
    use crate::heightmap::{Heightmap, Limits, TexelRect};

    const N: usize = 8192;

    /// Rough land that goes down to the right.
    fn erosion() -> (Erosion, ErodeBrush) {
        let elevation = Elevation::default();
        let mut map = Heightmap::new(N, elevation.level(0.0));
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, 128);
        for y in 0..128 {
            for x in 0..128 {
                let bump = f64::from(mix((y * 128 + x) as u32) % 100);
                let level = elevation.level(2000.0 - 10.0 * x as f64 + bump);
                map.set(0, window.x0 as usize + x, window.y0 as usize + y, level);
            }
        }
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        erosion.set_branching(3, 0.5);
        let brush = ErodeBrush {
            center: [1.0, 0.0, 0.0],
            radius: 40.0 * std::f64::consts::FRAC_PI_2 / N as f64,
            hardness: 0.5,
            flow: 1.0,
        };
        (erosion, brush)
    }

    fn particles() -> ParticleBrush {
        ParticleBrush {
            runs: 1,
            settings: ParticleSettings::default(),
            world_km: 6371.0,
        }
    }

    #[test]
    fn equal_input_gives_equal_steps_with_particles() {
        let run = || {
            let (mut erosion, brush) = erosion();
            for _ in 0..4 {
                erosion.particle_step(&[brush], &particles());
            }
            erosion.levels
        };
        assert!(run() == run());
    }

    #[test]
    fn a_river_can_be_one_kilometer_wide_on_the_texels_of_the_earth() {
        let run = |width_km: f32| {
            let (mut erosion, brush) = erosion();
            let mut particles = particles();
            particles.settings.width_km = width_km;
            for _ in 0..4 {
                erosion.particle_step(&[brush], &particles);
            }
            erosion.levels
        };
        assert!(run(1.0) != run(1.2));
        assert!(run(1.2) != run(2.0));
    }

    #[test]
    fn a_step_with_particles_changes_only_the_cells_under_the_brush() {
        let (mut erosion, brush) = erosion();
        let weights = erosion.weights(&[brush]).cells;
        let before = erosion.levels.clone();
        let mut sum = erosion.particle_step(&[brush], &particles());
        sum.merge(&erosion.particle_step(&[brush], &particles()));
        let mut changed = 0;
        for (i, &old) in before.iter().enumerate() {
            let rise = sum.rises().get(i).copied().unwrap_or(0);
            assert_eq!(erosion.levels[i], old + rise - sum.drops()[i]);
            assert!(weights[i] > 0.0 || erosion.levels[i] == old);
            changed += usize::from(erosion.levels[i] != old);
        }
        assert!(changed > 1000, "{changed}");
        assert!(!sum.is_empty());
    }

    /// A step on a window of 8 by 8 cells of 4 texels. Each cell goes from the
    /// level 5000 down to 4000.
    fn even_step(map: &Heightmap) -> ErodeStep {
        let window = Window::centered([1.0, 0.0, 0.0], map.face_size(), 4, 8);
        let erosion = Erosion::window_alone(&WindowHeights::new(map, window));
        let mut step = erosion.empty_step();
        step.drops = vec![1000; 64];
        step.levels = vec![4000; 64];
        let (x0, y0) = (window.x0 as usize, window.y0 as usize);
        let rect = TexelRect {
            x0: x0 + 8,
            y0: y0 + 8,
            x1: x0 + 24,
            y1: y0 + 24,
        };
        step.set_rects([Some(rect), None, None, None, None, None]);
        step
    }

    /// Low ground waits for the cells, so it gets no pit, and high ground
    /// goes down with them, so it leaves no wall.
    #[test]
    fn the_fine_relief_wears_down_with_the_cells() {
        for (old, new) in [
            (3500, 3500),
            (4500, 4000),
            (5000, 4000),
            (5500, 4000),
            (7000, 5000),
        ] {
            let mut map = Heightmap::new(1024, old);
            let step = even_step(&map);
            let mut parts = map.snapshot();
            map.erode(&step);
            assert_eq!(map.get(0, 512, 512), new, "{old}");
            for k in 0..5 {
                parts.erode(&step.part(k..k + 1, 5));
            }
            assert_eq!(parts.get(0, 512, 512), new, "{old} in parts");
        }
    }

    #[test]
    fn only_cells_wider_than_a_texel_wear_down_the_fine_relief() {
        let map = Heightmap::new(N, Elevation::default().level(500.0));
        for cell in [1, 2] {
            let window = Window::centered([1.0, 0.0, 0.0], N, cell, 128);
            let mut heights = WindowHeights::new(&map, window);
            for (i, level) in heights.levels.iter_mut().enumerate() {
                *level -= (i % 128) as u16;
            }
            let mut erosion = Erosion::window_alone(&heights);
            let brush = ErodeBrush {
                center: [1.0, 0.0, 0.0],
                radius: 40.0 * cell as f64 * std::f64::consts::FRAC_PI_2 / N as f64,
                hardness: 0.5,
                flow: 1.0,
            };
            let step = erosion.particle_step(&[brush], &particles());
            assert!(!step.is_empty());
            assert_eq!(!step.levels.is_empty(), cell > 1);
        }
    }

    #[test]
    fn a_step_with_particles_keeps_the_limits() {
        let (mut erosion, brush) = erosion();
        let floor = Elevation::default().level(1500.0);
        erosion.set_limits(Limits {
            floor,
            ..Limits::default()
        });
        let before = erosion.levels.clone();
        for _ in 0..10 {
            erosion.particle_step(&[brush], &particles());
        }
        for (&new, &old) in erosion.levels.iter().zip(&before) {
            assert!(new >= old.min(floor));
        }
    }
}
