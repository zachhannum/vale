//! The particles of water of the Mountains mode.
//!
//! The particles start on the ground of the network, raised to a larger height,
//! and they wear it down to the slopes that it had. Then the peaks of each part
//! of the range get the height that the network gave them.

use std::sync::Arc;

use super::*;
use crate::particles::{ParticleSettings, Particles, RunWater, Stream};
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

/// The number of steps.
const STEPS: usize = 40;

/// How many times as high as the network ground the ground is at the start. The
/// valleys stop cutting at the slopes of the network ground, so the particles
/// wear down only the extra height.
const RAISE: f32 = 2.0;
/// The height at which the outlets inside the range stay, as a factor. It is
/// about the height that the ground around them has at the end.
const RAISE_SINK: f32 = 1.45;
/// The settings of the particles.
const CUT: f32 = 2400.0;
const HOLD: f32 = 0.3;
/// The power of the rate of the rock.
const ROCK: f64 = 0.35;

/// The ground with less than this part of the height of the peaks is the floor
/// of a basin.
const BASIN: f64 = 0.06;
/// The distance over which the peaks count together, in kilometers.
const PEAK_KM: f64 = 24.0;
/// The limits of the factor that gives the peaks their height.
const GAIN: (f64, f64) = (0.3, 1.2);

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

/// The change of the ground by the particles.
#[derive(Clone, Debug)]
pub(super) struct Carved {
    cells: Cells,
    /// The change of each cell, in meters.
    meters: Vec<f32>,
}

impl Carved {
    /// The change at a place of the plane, in meters. A smooth curve goes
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
        // The ground of the network.
        let normal: Vec<f32> = par::cells(count, |k| {
            let (x, y) = cells.place(k);
            let p = self.plane.dir_at(x, y);
            let (face, i, j) = map.texel_of(p);
            self.height_at(p, elevation.meters(map.level_before(face, i, j))) as f32
        });
        if stop() {
            return None;
        }
        let relief: Vec<f64> = par::cells(count, |k| f64::from(normal[k] - under[k]).max(0.0));
        let reach = (PEAK_KM / cell_km).round().max(1.0) as usize;
        let peaks = |relief: &[f64]| {
            let top = max_filter(relief, side, side, reach);
            box_blur(&box_blur(&top, side, side, reach), side, side, reach)
        };
        let high = peaks(&relief);
        let sinks = self.sinks(pos, &cells, |k| {
            foot[k] > 0.05 * s && relief[k] < BASIN * high[k]
        });
        let streams = self.streams(pos, &cells);
        // The network ground before its erosion: the same shape, but higher.
        let start: Vec<f32> = par::cells(count, |k| {
            let raise = if sinks[k] { RAISE_SINK } else { RAISE };
            normal[k] + (raise - 1.0) * relief[k] as f32
        });
        let weight: Vec<f32> = par::cells(count, |k| {
            if sinks[k] {
                0.0
            } else {
                smoothstep(0.0, 0.03 * s, foot[k]) as f32
            }
        });
        let mut particles = Particles::new(start, side, cell_km as f32, self.seed);
        particles.set_settings(ParticleSettings {
            hold: HOLD,
            ease: 1.0 / RAISE,
            grade: f32::MAX,
            cut: CUT,
            ..water.settings
        });
        particles.set_device(device.clone());
        particles.set_weight(weight);
        particles.set_sinks(sinks);
        if let Some(strata) = &self.strata {
            particles.set_rock(par::cells(count, |k| {
                let (x, y) = cells.place(k);
                rate(strata.at(&strata.hard, x, y)).powf(ROCK) as f32
            }));
        }
        particles.start_on(&streams);
        let mut stopped = false;
        for _ in 0..STEPS {
            stopped = stop();
            if stopped {
                break;
            }
            particles.step();
        }
        if let Some(device) = device {
            device.release();
        }
        if stopped {
            return None;
        }

        // The peaks around each place get the height that the network gave them.
        let level = particles.level();
        let after = par::cells(count, |k| f64::from(level[k] - under[k]).max(0.0));
        let new = peaks(&after);
        let meters = par::cells(count, |k| {
            if foot[k] <= 0.0 {
                return 0.0;
            }
            let gain = (high[k].max(1.0) / new[k].max(1.0)).clamp(GAIN.0, GAIN.1);
            (after[k] * gain - relief[k]) as f32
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
            divide: 0.5,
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
