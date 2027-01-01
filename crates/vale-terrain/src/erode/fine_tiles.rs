//! The fine pass of a stroke with particles. A large brush has large cells,
//! and the ridges of its valleys are smaller than a cell. The fine pass cuts
//! these valleys on small cells, in tiles over the ground of the stroke.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use super::particle_step::ParticleBrush;
use super::{ErodeBrush, ErodeStep, Erosion, FineErosion, MAX_BRUSH_RADIUS, Touch, Weights};
use crate::cube::FACES;
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{TexelRect, brush_rect};
use crate::line::smoothstep;
use crate::math::{V3, dot};
use crate::par;
use crate::particles::blur;

/// The cells at the side of a tile that do not change. Water that comes in
/// there has no valley yet.
const SIDE: f64 = 16.0;

/// The cells over which the weight of a tile grows from 0 to 1.
const RAMP: f64 = 80.0;

/// The time of the fine pass, in million years, and the number of its steps.
/// The valleys of a stroke that raises the land are deep already, and a long
/// pass wears down its peaks.
const FINE_MYR: f64 = 2.0;
const FINE_RISING_MYR: f64 = 0.5;
const FINE_RUNS: usize = 10;

/// The ground between two valleys that is given back, as the height of a slope
/// that is as long as a cell of the stroke is wide. The slope is this number of
/// times the lowest slope of a valley. On land that the stroke raised, that
/// slope comes from the rise.
const GIVEN: f64 = 3.5;

/// The deviation of the bell, in cells, that gives the part of the ground
/// around a cell that the stroke lowered. Where the part is less than the first
/// number, the pass gives nothing back, and where it is more than the second
/// one, it gives back all. Without this, an edge shows at the foot of a slope
/// that the stroke wore down.
const AROUND: f32 = 7.0;
const LOWERED: (f64, f64) = (0.45, 0.95);

/// One tile of the fine pass of a stroke with particles.
pub struct FineTile {
    window: Window,
    /// The windows of all the tiles that reach this one, with its own.
    near: Vec<Window>,
    /// The width of a cell of the stroke, in texels.
    coarse: usize,
    touches: Arc<Vec<Touch>>,
}

/// The weight of the tile on `window` at a place, before the weights of the
/// tiles are made to add up to 1.
fn bump(window: &Window, dir: V3) -> f64 {
    let Some((u, v)) = window.place(dir) else {
        return 0.0;
    };
    let last = window.cells as f64;
    let ramp = |u: f64| {
        let t = ((u.min(last - u) - SIDE) / RAMP).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    ramp(u) * ramp(v)
}

/// The middle of each tile along one side of a rectangle from `from` to `to`,
/// in texels, and the number of cells of a tile.
fn split(from: f64, to: f64, cell: f64) -> (Vec<f64>, usize) {
    let most = Window::MOST_PARTICLE_CELLS;
    let length = (to - from) / cell;
    // The weight of a tile is not 0 on the ground of the stroke.
    let room = 2.0 * (SIDE + 8.0);
    if length + room <= most as f64 {
        let cells = ((length + room).ceil() as usize).next_multiple_of(8);
        return (
            vec![0.5 * (from + to)],
            cells.max(Window::LEAST_PARTICLE_CELLS),
        );
    }
    let step = most as f64 - 2.0 * (SIDE + RAMP);
    let count = ((length + room - most as f64) / step).ceil() + 1.0;
    let first = from + (0.5 * (most as f64 - room)) * cell;
    let last = to - (0.5 * (most as f64 - room)) * cell;
    let at = |k: usize| first + (last - first) * k as f64 / (count - 1.0);
    ((0..count as usize).map(at).collect(), most)
}

impl FineTile {
    pub fn window(&self) -> Window {
        self.window
    }

    /// The part of the fine pass that this tile does at a place.
    fn share(&self, dir: V3) -> f64 {
        let own = bump(&self.window, dir);
        if own <= 0.0 {
            return 0.0;
        }
        own / self.near.iter().map(|near| bump(near, dir)).sum::<f64>()
    }
}

impl FineErosion {
    /// The tiles of the fine pass of a stroke with particles. The rates of
    /// `push` are times in million years. `cell` is the width of a cell of
    /// the stroke, in texels. There are none if the cells of the stroke are
    /// already small.
    pub fn tiles(&self, cell: usize, face_size: usize, world_km: f64) -> Vec<FineTile> {
        let fine = Window::particle_cell(face_size, world_km);
        if fine >= cell {
            return Vec::new();
        }
        let n = face_size as f64;
        let mut windows: Vec<Window> = Vec::new();
        for face in 0..FACES {
            let rects = self.touches.iter().filter_map(|touch| {
                let radius = touch.brush.radius.clamp(1e-6, MAX_BRUSH_RADIUS);
                brush_rect(face_size, face, touch.brush.center, radius)
            });
            let Some(rect) = rects.reduce(TexelRect::union) else {
                continue;
            };
            // The tiles of two faces overlap at the edge between them.
            let over = 0.5 * RAMP * fine as f64;
            let span = |from: usize, to: usize| {
                let from = if from == 0 { -over } else { from as f64 };
                let to = if to == face_size { n + over } else { to as f64 };
                split(from, to, fine as f64)
            };
            let (across, wide) = span(rect.x0, rect.x1);
            let (down, high) = span(rect.y0, rect.y1);
            let cells = wide.max(high).min(face_size / fine);
            let first = |middle: f64| {
                let corner = middle / fine as f64 - 0.5 * cells as f64;
                corner.round() as i64 * fine as i64
            };
            for &y in &down {
                for &x in &across {
                    let window = Window {
                        face,
                        x0: first(x),
                        y0: first(y),
                        cell: fine,
                        cells,
                        face_size,
                    };
                    windows.push(window.within_reach());
                }
            }
        }
        let middle = |w: &Window| w.dir(0.5 * w.cells as f64, 0.5 * w.cells as f64);
        let reach = |w: &Window| {
            let end = w.cells as f64;
            let corners = [(0.0, 0.0), (end, 0.0), (0.0, end), (end, end)];
            let far = corners.map(|(u, v)| angle(middle(w), w.dir(u, v)));
            far.into_iter().fold(0.0, f64::max)
        };
        let places: Vec<(V3, f64)> = windows.iter().map(|w| (middle(w), reach(w))).collect();
        let touches = Arc::new(self.touches.clone());
        let tiles = windows
            .iter()
            .zip(&places)
            .filter_map(|(&window, &(at, far))| {
                let meets = |center: V3, radius: f64| angle(at, center) < far + radius;
                let brushes = touches.iter().map(|touch| touch.brush);
                brushes.clone().any(|b| meets(b.center, b.radius)).then(|| {
                    let near = windows.iter().zip(&places);
                    let near = near.filter(|(_, (center, reach))| meets(*center, *reach));
                    FineTile {
                        window,
                        near: near.map(|(&near, _)| near).collect(),
                        coarse: cell,
                        touches: touches.clone(),
                    }
                })
            });
        tiles.collect()
    }
}

fn angle(a: V3, b: V3) -> f64 {
    dot(a, b).clamp(-1.0, 1.0).acos()
}

impl Erosion {
    /// Cuts the small valleys of one tile of the fine pass. The cells are
    /// those of the window of the tile, and `brush` has the settings of the
    /// stroke. The rivers stay in the beds that the stroke gave them.
    ///
    /// The large cells of the stroke hold no sharp ridge, so the ground between
    /// the valleys is too low. `before` has the ground without the erosion of
    /// the stroke, and the pass first gives back a part of what the stroke took.
    pub fn fine_tile(
        &mut self,
        tile: &FineTile,
        before: &WindowHeights,
        brush: &ParticleBrush,
    ) -> ErodeStep {
        let side = self.side;
        let rising = !self.risen.is_empty();
        let myr = if rising { FINE_RISING_MYR } else { FINE_MYR };
        let times = self.sum_touches(&tile.touches);
        let cells = par::cells(times.len(), |i| {
            if times[i] <= 0.0 {
                return 0.0;
            }
            let time = (f64::from(times[i]) / myr).min(1.0);
            (time * tile.share(self.cell_dir(i))) as f32
        });
        let texel_km = brush.world_km * FRAC_PI_2 / self.face_size as f64;
        let long = GIVEN * tile.coarse as f64 * texel_km;
        let per_level = self.elevation.meters_per_level() as f32;
        let (grade, rise_km) = (brush.settings.grade, brush.settings.rise_km);
        let parts = par::cells(cells.len(), |i| {
            let slope = if rising {
                self.risen[i] / rise_km
            } else {
                grade
            };
            let most = long as f32 * slope;
            let taken = (f32::from(before.levels[i]) - self.heights[i]).max(0.0) * per_level;
            (
                most,
                if most > 0.0 {
                    (taken / most).min(1.0)
                } else {
                    0.0
                },
            )
        });
        let part: Vec<f32> = parts.iter().map(|&(_, part)| part).collect();
        let around = blur(&part, side, AROUND);
        let given = par::cells(cells.len(), |i| {
            let (most, part) = parts[i];
            let lowered = smoothstep(LOWERED.0, LOWERED.1, f64::from(around[i])) as f32;
            cells[i] * most * part * lowered
        });
        let spans = (cells.chunks(side))
            .map(|row| {
                let first = row.iter().position(|&w| w > 0.0)?;
                Some((first, row.iter().rposition(|&w| w > 0.0)?))
            })
            .collect();
        let brushes: Vec<ErodeBrush> = tile.touches.iter().map(|touch| touch.brush).collect();
        let weights = Weights {
            cells,
            spans,
            hits: vec![true; brushes.len()],
        };
        let mut brush = *brush;
        brush.runs = FINE_RUNS;
        brush.settings.time = (myr / FINE_RUNS as f64) as f32;
        let mut step = self.particles_under(weights, &brushes, &brush, Some(&given));
        self.end_water();
        step.rects = tile.cut(step.rects);
        step
    }
}

impl FineTile {
    /// The parts of `rects` that the tile can change.
    fn cut(&self, rects: [Option<TexelRect>; FACES]) -> [Option<TexelRect>; FACES] {
        let window = &self.window;
        let n = window.face_size as i64;
        let wide = (window.cells * window.cell) as i64;
        let past = |first: i64| first < 0 || first + wide > n;
        let past = past(window.x0) || past(window.y0);
        let end =
            |first: i64, at: usize| (at as i64).clamp(first, first + wide).clamp(0, n) as usize;
        std::array::from_fn(|face| {
            let rect = rects[face]?;
            if face != window.face {
                return past.then_some(rect);
            }
            let rect = TexelRect {
                x0: end(window.x0, rect.x0),
                y0: end(window.y0, rect.y0),
                x1: end(window.x0, rect.x1),
                y1: end(window.y0, rect.y1),
            };
            (rect.x0 < rect.x1 && rect.y0 < rect.y1).then_some(rect)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::{Elevation, face_dir};
    use crate::heightmap::{Heightmap, Limits};
    use crate::math::lonlat_to_dir;
    use crate::particles::ParticleSettings;

    /// A texel of this world is 1.2 km wide.
    const N: usize = 1024;
    const WORLD_KM: f64 = 782.0;
    const MYR: f64 = 4.0;

    fn brush(lon: f64, texels: f64) -> ErodeBrush {
        ErodeBrush {
            center: lonlat_to_dir(lon, 0.0),
            radius: texels * FRAC_PI_2 / N as f64,
            hardness: 0.5,
            flow: 1.0,
        }
    }

    fn tiles(brush: ErodeBrush, n: usize, world_km: f64) -> Vec<FineTile> {
        let mut steps = FineErosion::default();
        steps.push(&[brush], MYR);
        steps.tiles(2, n, world_km)
    }

    #[test]
    fn the_tiles_share_all_the_ground_of_the_stroke() {
        // Around the middle of a face, and across an edge of two faces.
        for lon in [0.0, 44.0] {
            let brush = brush(lon, 190.0);
            // With four times the texels, one tile does not cover the brush.
            let tiles = tiles(brush, 4 * N, 4.0 * WORLD_KM);
            assert!(tiles.len() > 1);
            let mut count = 0;
            for face in 0..FACES {
                for k in 0..64 * 64 {
                    let flat = |k: usize| (k as f64 + 0.5) / 32.0 - 1.0;
                    let dir = face_dir(face, flat(k % 64), flat(k / 64));
                    if angle(dir, brush.center) < brush.radius {
                        let sum: f64 = tiles.iter().map(|tile| tile.share(dir)).sum();
                        assert!((sum - 1.0).abs() < 1e-9, "{sum} at {dir:?}");
                        count += 1;
                    }
                }
            }
            assert!(count > 100);
        }
    }

    #[test]
    fn a_stroke_with_small_cells_has_no_tiles() {
        let mut steps = FineErosion::default();
        steps.push(&[brush(0.0, 50.0)], MYR);
        assert!(steps.tiles(1, N, WORLD_KM).is_empty());
        assert!(!steps.tiles(2, N, WORLD_KM).is_empty());
    }

    #[test]
    fn a_tile_changes_only_the_ground_under_the_brush_and_keeps_the_limits() {
        let elevation = Elevation::default();
        let mut map = Heightmap::new(N, elevation.level(0.0));
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, 256);
        for y in 0..256 {
            for x in 0..256 {
                let meters = 3000.0 - 10.0 * x as f64 + 40.0 * (y as f64 / 9.0).sin();
                let (u, v) = (window.x0 as usize + x, window.y0 as usize + y);
                map.set(0, u, v, elevation.level(meters));
            }
        }
        let brush = brush(0.0, 50.0);
        let tiles = tiles(brush, N, WORLD_KM);
        assert_eq!(tiles.len(), 1);
        let floor = elevation.level(1700.0);
        let run = || {
            let heights = WindowHeights::new(&map, tiles[0].window());
            let mut erosion = Erosion::window_alone(&heights);
            erosion.set_branching(3, 0.5);
            erosion.set_limits(Limits {
                floor,
                ..Limits::default()
            });
            let particles = ParticleBrush {
                settings: ParticleSettings::default(),
                world_km: WORLD_KM,
                runs: 1,
            };
            let mut after = map.snapshot();
            after.erode(&erosion.fine_tile(&tiles[0], &heights, &particles));
            after
        };
        let [a, b] = [run(), run()];
        let mut changed = 0;
        for y in 0..256 {
            for x in 0..256 {
                let (u, v) = (window.x0 + x as i64, window.y0 + y as i64);
                let (old, new) = (map.get(0, u, v), a.get(0, u, v));
                assert_eq!(new, b.get(0, u, v));
                assert!(new >= floor.min(old));
                if new != old {
                    let at = window.dir(x as f64 + 0.5, y as f64 + 0.5);
                    assert!(angle(at, brush.center) <= brush.radius + FRAC_PI_2 / N as f64);
                    changed += 1;
                }
            }
        }
        assert!(changed > 0);
    }
}
