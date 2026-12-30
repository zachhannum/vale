//! The particles of water of the Mountains mode.
//!
//! The network of rivers gives the plan of the range: its height, its main
//! rivers, and the outlets of its basins. The land rises to a broad shape
//! without valleys, and the particles cut the valleys while it rises.

use std::sync::Arc;

use super::*;
use crate::islands::gradient;
use crate::particles::{ParticleSettings, Particles, RunWater, Stream, blur};
use crate::rock::rate;

/// The particles of the Mountains mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountainWater {
    /// The size and the bends of the rivers. The mode sets the rest.
    pub settings: ParticleSettings,
    /// Whether the cells are larger, for a quick result while the user paints.
    pub draft: bool,
}

/// The most cells along one side of the ground of the particles, and of a
/// draft.
const CELLS: usize = 768;
const DRAFT_CELLS: usize = 256;

/// The number of steps, and the number of the first ones in which the land
/// rises.
const STEPS: usize = 60;
const RISING: usize = 36;

/// The settings of the particles. The small valleys are steep, and the large
/// ones are almost flat, so the main valleys are deep.
const CUT: f32 = 3200.0;
const RISE_KM: f32 = 26.0;
const DEEP: f32 = 0.6;
const HOLD: f32 = 0.7;
/// The power of the rate of the rock.
const ROCK: f64 = 0.35;

/// The part of the rise that the land has at the start, and the part of the
/// valleys of the plan. They lead the first water.
const START: f32 = 0.15;
const HINT: f32 = 0.4;
/// The distance over which the plan has no valleys, in kilometers.
const BROAD_KM: f64 = 12.0;

/// The part of the height at the foot, and the rise of it to the core. The
/// core starts at this part of the half-width.
const EDGE: f64 = 0.58;
const CORE: f64 = 0.665;
const CORE_AT: f64 = 0.7;
/// How far the core wanders from the middle, as a part of the half-width.
const WANDER: f64 = 0.35;
const WANDER_KM: f64 = 160.0;
/// How much the massifs differ in height, and their size.
const MASSIFS: f64 = 0.525;
const MASSIFS_KM: f64 = 110.0;
/// The largest part of the rise that a block loses at a variance of 1, and the
/// size of the blocks. The rivers find their way through the low blocks.
const UNEVEN: f64 = 0.5;
const UNEVEN_KM: f64 = 45.0;
/// The width of the front, in `SIZE_KM`.
const FRONT: f64 = 0.25;

/// The drained area of a main river, in square kilometers. A river with
/// `FULL_MAIN` times this area has the full effect.
const MAIN_KM2: f64 = 400.0;
const FULL_MAIN: f64 = 8.0;
/// The part of the rise that the main valleys lose, and their width at a
/// valleys setting of 0 and of 1.
const MAIN: f64 = 0.9;
const MAIN_KM: (f64, f64) = (2.0, 7.0);

/// The ground with less than this part of the height of the peaks is the floor
/// of a basin.
const BASIN: f64 = 0.06;
/// The distance over which the peaks count together, in kilometers.
const PEAK_KM: f64 = 24.0;
/// The limits of the factor that gives the peaks the height of the plan.
const GAIN: (f64, f64) = (0.6, 2.5);
/// The height of the highest summit, as a part of the height setting. Most of
/// the high peaks are near the setting.
const SUMMIT: f64 = 1.35;
/// The largest bend of the heights that come down to the highest summit. A
/// larger bend makes the tops flat.
const BEND: f32 = 0.25;

const SALT_RISE: u32 = 0x72_6973;
const SALT_WANDER: u32 = 0x77_6e64;
const SALT_MASSIFS: u32 = 0x6d_6173;
const SALT_MAIN: u32 = 0x6d_6169;

/// The square cells of the particles on the plane.
#[derive(Clone, Copy, Debug)]
struct Cells {
    origin: (f64, f64),
    /// The size of a cell, in radians.
    cell: f64,
    side: usize,
}

impl Cells {
    /// The middle of a cell.
    fn place(&self, k: usize) -> (f64, f64) {
        (
            self.origin.0 + (k % self.side) as f64 * self.cell,
            self.origin.1 + (k / self.side) as f64 * self.cell,
        )
    }

    /// The place of a point, in cells from the first middle.
    fn index(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            (x - self.origin.0) / self.cell,
            (y - self.origin.1) / self.cell,
        )
    }

    /// The cell at a point.
    fn at(&self, p: (f64, f64)) -> usize {
        let last = (self.side - 1) as f64;
        let (u, v) = self.index(p);
        let near = |v: f64| v.round().clamp(0.0, last) as usize;
        near(v) * self.side + near(u)
    }
}

/// The ground that the particles leave.
#[derive(Clone, Debug)]
pub(super) struct Carved {
    cells: Cells,
    /// The height of each cell, in meters.
    meters: Vec<f32>,
}

impl Carved {
    /// The height at a place of the plane, in meters. A smooth curve goes
    /// through the cells (Catmull and Rom 1974).
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let n = self.cells.side;
        let (u, v) = self.cells.index((x, y));
        let last = (n - 1) as f64;
        let (u, v) = (u.clamp(0.0, last), v.clamp(0.0, last));
        let (i, j) = (u.floor(), v.floor());
        let weights = |t: f64| {
            let (t2, t3) = (t * t, t * t * t);
            [
                0.5 * (-t3 + 2.0 * t2 - t),
                0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
                0.5 * (-3.0 * t3 + 4.0 * t2 + t),
                0.5 * (t3 - t2),
            ]
        };
        let (across, down) = (weights(u - i), weights(v - j));
        let near = |at: f64, k: usize| (at + k as f64 - 1.0).clamp(0.0, last) as usize;
        let mut sum = 0.0;
        for (b, down) in down.iter().enumerate() {
            let row = near(j, b) * n;
            for (a, across) in across.iter().enumerate() {
                sum += down * across * f64::from(self.meters[row + near(i, a)]);
            }
        }
        sum
    }
}

impl Mountains {
    /// Raises the range and cuts its valleys with particles. `pos` has the
    /// place of each node of the network. `device` runs the water, and the
    /// result does not depend on it. `None`: `stop` ended the work.
    pub(super) fn carve(
        &self,
        map: &Heightmap,
        pos: &[(f64, f64)],
        water: &MountainWater,
        device: Option<Arc<dyn RunWater>>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Carved> {
        let cells = self.cells(map, if water.draft { DRAFT_CELLS } else { CELLS });
        let (side, count) = (cells.side, cells.side * cells.side);
        let km = self.area.world_km;
        let s = SIZE_KM / km;
        let cell_km = cells.cell * km;
        let elevation = map.elevation();
        let foot: Vec<f64> = par::cells(count, |k| {
            let (x, y) = cells.place(k);
            self.foot_at(x, y)
        });
        let under: Vec<f32> = par::cells(count, |k| {
            let (x, y) = cells.place(k);
            self.ground.rough_at(x, y) as f32
        });
        // The relief of the plan, its peaks, and its shape without valleys.
        let plan: Vec<f32> = par::cells(count, |k| {
            if foot[k] <= 0.0 {
                return 0.0;
            }
            let (x, y) = cells.place(k);
            let p = self.plane.dir_at(x, y);
            let (face, i, j) = map.texel_of(p);
            let old = elevation.meters(map.level_before(face, i, j));
            (self.height_at(p, old) as f32 - under[k]).max(0.0)
        });
        if stop() {
            return None;
        }
        let reach = (PEAK_KM / cell_km).round().max(1.0) as usize;
        let smooth = |v: &[f64]| box_blur(&box_blur(v, side, side, reach), side, side, reach);
        let peaks = |relief: &[f32]| {
            let relief: Vec<f64> = relief.iter().map(|&m| f64::from(m)).collect();
            smooth(&max_filter(&relief, side, side, reach))
        };
        let high = peaks(&plan);
        let broad = blur(&plan, side, (BROAD_KM / cell_km) as f32);
        let sinks = self.sinks(pos, &cells, |k| {
            foot[k] > 0.05 * s && f64::from(plan[k]) < BASIN * high[k]
        });
        let streams = self.streams(pos, &cells);
        let main = self.main_valleys(&streams, &cells);

        // The height of the peaks at each place, with a high core and massifs.
        let noise = |k: usize, size_km: f64, salt: u32| {
            let (x, y) = cells.place(k);
            turned_noise(self.plane.dir_at(x, y), size_km / km, self.seed ^ salt)
        };
        let goal: Vec<f64> = par::cells(count, |k| {
            let (x, y) = cells.place(k);
            let half = self.lattice_at(&self.half, x, y).max(1e-9);
            let inside = foot[k] / half + WANDER * noise(k, WANDER_KM, SALT_WANDER);
            let core = EDGE + CORE * smoothstep(0.0, CORE_AT, inside);
            let massif = 1.0 + MASSIFS * noise(k, MASSIFS_KM, SALT_MASSIFS);
            high[k] * core * massif.clamp(0.4, 1.5)
        });
        let basins = self.area.basins.clamp(0.0, 1.0);
        let plateau = self.area.plateau.clamp(0.0, 1.0);
        let uneven = UNEVEN * self.area.variance.clamp(0.0, 1.0);
        let rise: Vec<f32> = par::cells(count, |k| {
            // The outlets rise to their level in the plan.
            if sinks[k] || foot[k] <= 0.0 {
                return plan[k];
            }
            let block = noise(k, UNEVEN_KM, SALT_RISE);
            let lost = uneven * smoothstep(0.0, 1.0, 0.5 + 0.8 * block);
            // The width of the front changes, so its valleys differ.
            let (x, y) = cells.place(k);
            let front = FRONT * s * (1.0 + 0.8 * block).clamp(0.4, 1.8);
            let front = front * self.width_part(x, y).max(0.2);
            let front =
                smoothstep(-0.2 * front, front, foot[k]) * smoothstep(0.0, 0.05 * s, foot[k]);
            let part = f64::from(broad[k]) / high[k].max(1.0);
            let low = 1.0 - basins * (1.0 - smoothstep(0.02, 0.35, part));
            let deep = MAIN * (1.0 + 0.6 * noise(k, 30.0, SALT_MAIN)).clamp(0.5, 1.05);
            let main = (1.0 - deep * main[k]).max(0.05);
            let rise = goal[k] * low * (1.0 - lost) * front * main;
            // The rivers of a plateau stay at their level in the plan.
            rise.max(plateau * f64::from(plan[k])) as f32
        });
        let weight: Vec<f32> = par::cells(count, |k| {
            if sinks[k] {
                0.0
            } else {
                smoothstep(0.0, 0.03 * s, foot[k]) as f32
            }
        });
        let level = par::cells(count, |k| {
            let bed = if sinks[k] { 0.0 } else { plan[k] - broad[k] };
            under[k] + START * rise[k] + HINT * bed
        });

        let mut particles = Particles::new(level, side, cell_km as f32, self.seed);
        particles.set_settings(ParticleSettings {
            cut: CUT,
            rise_km: RISE_KM,
            deep: DEEP,
            hold: HOLD,
            ..water.settings
        });
        particles.set_device(device.clone());
        particles.set_weight(weight);
        particles.set_sinks(sinks);
        particles.set_risen(&rise);
        if let Some(strata) = &self.strata {
            particles.set_rock(par::cells(count, |k| {
                let (x, y) = cells.place(k);
                rate(strata.at(&strata.hard, x, y)).powf(ROCK) as f32
            }));
        }
        particles.start_on(&streams);
        let mut stopped = false;
        for step in 0..STEPS {
            stopped = stop();
            if stopped {
                break;
            }
            if step < RISING {
                particles.raise(|k| (1.0 - START) / RISING as f32 * rise[k]);
            }
            particles.step();
        }
        if let Some(device) = device {
            device.release();
        }
        if stopped {
            return None;
        }

        // The peaks get the height of the goal.
        let after = particles.level();
        let relief = par::cells(count, |k| (after[k] - under[k]).max(0.0));
        let (goal, new) = (smooth(&goal), peaks(&relief));
        let relief = par::cells(count, |k| {
            let gain = (goal[k].max(1.0) / new[k].max(1.0)).clamp(GAIN.0, GAIN.1);
            after[k] - under[k] + relief[k] * (gain - 1.0) as f32
        });

        // The highest summit comes down to its limit, and all the ground comes
        // down with it, so the peaks stay sharp.
        let most = SUMMIT * self.area.height_m;
        let limit = par::cells(count, |k| {
            relief_of(most, elevation.max, f64::from(under[k])).max(1.0) as f32
        });
        let over = (0..count)
            .filter(|&k| foot[k] > 0.0)
            .map(|k| relief[k] / limit[k])
            .fold(1.0, f32::max);
        let bend = (1.0 - 1.0 / over).min(BEND);
        let part = 1.0 / (over * (1.0 - bend));
        let meters = par::cells(count, |k| {
            let relief = relief[k];
            if relief <= 0.0 {
                return under[k] + relief;
            }
            under[k] + part * relief * (1.0 - bend * relief / (over * limit[k]))
        });
        Some(Carved { cells, meters })
    }

    /// The cells of the particles: a square with the area in its middle, and
    /// at most `most` cells along a side. A cell is as large as a texel of the
    /// map, or larger for a large area.
    fn cells(&self, map: &Heightmap, most: usize) -> Cells {
        let (nx, ny) = self.size;
        let long = nx.max(ny) as f64 * self.cell;
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let cell = texel.max(long / most as f64);
        let side = ((long / cell).ceil() as usize).min(most);
        let shift = |n: usize| (side as f64 * cell - n as f64 * self.cell) / 2.0;
        Cells {
            origin: (self.origin.0 - shift(nx), self.origin.1 - shift(ny)),
            cell,
            side,
        }
    }

    /// The cells where the water ends: the ground outside the foot, the
    /// outlets of the inner basins, and the floors of the low basins. Thus the
    /// rivers of the plain do not cut the range.
    fn sinks(
        &self,
        pos: &[(f64, f64)],
        cells: &Cells,
        low: impl Fn(usize) -> bool + Sync,
    ) -> Vec<bool> {
        let basins = self.area.basins > 0.0;
        let mut sinks = par::cells(cells.side * cells.side, |k| {
            let (x, y) = cells.place(k);
            self.foot_at(x, y) <= 0.0 || (basins && low(k))
        });
        for (k, &p) in pos.iter().enumerate() {
            if self.foot[k] > 0.0 && self.downs[k].is_none() {
                sinks[cells.at(p)] = true;
            }
        }
        sinks
    }

    /// The rivers of the network.
    fn streams(&self, pos: &[(f64, f64)], cells: &Cells) -> Vec<Stream> {
        let node_km2 = (self.cell * self.area.world_km).powi(2);
        let at = |k: usize| {
            let (u, v) = cells.index(pos[k]);
            [(u + 0.5) as f32, (v + 0.5) as f32]
        };
        (self.downs.iter().enumerate())
            .filter_map(|(k, down)| {
                let (i, j) = (*down)?;
                let to = index_of(self.first, self.size.0, self.size.1, i, j)?;
                let (at, to) = (at(k), at(to));
                Some(Stream {
                    at,
                    way: [to[0] - at[0], to[1] - at[1]],
                    area: (self.areas[k] * node_km2) as f32,
                })
            })
            .collect()
    }

    /// How much each cell is in a main valley, from 0 to 1.
    fn main_valleys(&self, streams: &[Stream], cells: &Cells) -> Vec<f64> {
        const PARTS: usize = 4;
        let side = cells.side;
        let mut main = vec![0.0f32; side * side];
        for stream in streams {
            let large = smoothstep(
                MAIN_KM2.ln(),
                (FULL_MAIN * MAIN_KM2).ln(),
                f64::from(stream.area).max(1.0).ln(),
            );
            for part in 0..PARTS {
                let t = part as f32 / PARTS as f32;
                let [x, y] = [0, 1].map(|a| stream.at[a] + t * stream.way[a]);
                if x >= 0.0 && y >= 0.0 && x < side as f32 && y < side as f32 {
                    let k = y as usize * side + x as usize;
                    main[k] = main[k].max(large as f32);
                }
            }
        }
        let valleys = self.area.valleys.clamp(0.0, 1.0);
        let wide = MAIN_KM.0 + (MAIN_KM.1 - MAIN_KM.0) * valleys;
        let sigma = wide / (cells.cell * self.area.world_km);
        let main = blur(&main, side, sigma as f32);
        // The middle of a blurred line one cell wide.
        let line = (1.0 / (sigma * std::f64::consts::TAU.sqrt())).min(1.0);
        par::cells(main.len(), |k| (f64::from(main[k]) / line).min(1.0))
    }
}

/// Noise from about -1 to 1, with features of `size` radians. The turn of each
/// octave keeps it away from the axes of the cells.
fn turned_noise(dir: V3, size: f64, seed: u32) -> f64 {
    let mut p = dir.map(|v| v / size);
    let mut sum = 0.0;
    for octave in 0..3u32 {
        p = [
            0.36 * p[0] + 0.48 * p[1] - 0.8 * p[2],
            -0.8 * p[0] + 0.6 * p[1],
            0.48 * p[0] + 0.64 * p[1] + 0.6 * p[2],
        ];
        let scale = f64::from(1u32 << octave);
        sum += gradient(p.map(|v| v * scale), seed.wrapping_add(octave)) / scale;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const N: usize = 512;
    /// A small world, so a texel is about 2 km.
    const KM: f64 = 650.0;

    fn area(water: bool, change: impl Fn(&mut MountainWater)) -> MountainArea {
        let ring = [(-7.0, -4.0), (12.0, -4.0), (12.0, 5.0), (-7.0, 5.0)];
        MountainArea {
            rings: vec![
                ring.map(|(lon, lat)| lonlat_to_dir(4.0 * lon, 4.0 * lat))
                    .to_vec(),
            ],
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: 3000.0,
            world_km: KM,
            seed: 5,
            limits: Limits::default(),
            plateau: 0.0,
            basins: 0.0,
            valleys: 0.3,
            variance: 0.5,
            rock: None,
            water: water.then(|| {
                let mut water = MountainWater {
                    settings: ParticleSettings::default(),
                    draft: false,
                };
                change(&mut water);
                water
            }),
        }
    }

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(200.0))
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let side = N as i64;
        (0..side * side)
            .map(|k| map.get(0, k % side, k / side))
            .collect()
    }

    fn laid(area: MountainArea) -> Vec<u16> {
        let mut map = ground();
        let mountains = Mountains::new(area, &map);
        map.mountains(&mountains);
        levels(&map)
    }

    #[test]
    fn equal_areas_with_particles_give_equal_ground_and_the_settings_change_it() {
        let first = laid(area(true, |_| {}));
        assert!(first == laid(area(true, |_| {})));
        assert!(first != laid(area(false, |_| {})));
        assert!(first != laid(area(true, |w| w.settings.width_km *= 4.0)));
        assert!(first != laid(area(true, |w| w.settings.turn_km = 0.0)));
        assert!(first != laid(area(true, |w| w.draft = true)));
    }

    #[test]
    fn the_particles_change_only_the_ground_inside_the_foot() {
        let map = ground();
        let before = levels(&map);
        let mountains = Mountains::new(area(true, |_| {}), &map);
        let after = laid(area(true, |_| {}));
        let s = SIZE_KM / KM;
        let mut inside = 0;
        for (k, (old, new)) in before.iter().zip(&after).enumerate() {
            let (x, y) = mountains.plane.to_plane(map.texel_dir(0, k % N, k / N));
            let [x0, y0, x1, y1] = mountains.whole();
            let on = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            if !on || mountains.foot_at(x, y) < -0.03 * s {
                assert_eq!(old, new, "{k}");
            } else {
                inside += usize::from(old != new);
            }
        }
        assert!(inside > 0);
    }

    #[test]
    fn more_paint_with_particles_lays_all_the_ground_that_changes() {
        let wide = |water| MountainArea {
            rings: vec![
                [(-28.0, -16.0), (60.0, -16.0), (60.0, 20.0), (-28.0, 20.0)]
                    .map(|(lon, lat)| lonlat_to_dir(lon, lat))
                    .to_vec(),
            ],
            ..area(water, |_| {})
        };
        // The second area has particles, or it has none.
        for water in [true, false] {
            let start = ground();
            let first = Mountains::new(area(true, |_| {}), &start);
            let next = Mountains::grow(wide(water), &start, Some(&first));
            let mut steps = ground();
            steps.mountain_changes_over(&first, &first.changes(None), &start);
            steps.mountain_changes_over(&next, &next.changes(Some(&first)), &start);
            let mut whole = ground();
            whole.mountains(&next);
            assert!(levels(&steps) == levels(&whole), "{water}");
        }
    }

    #[test]
    fn the_particles_stop() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let calls = AtomicUsize::new(0);
        let run = |most: usize| {
            calls.store(0, Relaxed);
            let stop = || calls.fetch_add(1, Relaxed) >= most;
            Mountains::grow_until(area(true, |_| {}), &ground(), None, None, &stop).is_some()
        };
        assert!(run(usize::MAX - 1));
        let all = calls.load(Relaxed);
        assert!(all > STEPS);
        assert!(!run(all - 1));
        assert_eq!(calls.load(Relaxed), all);
    }
}
