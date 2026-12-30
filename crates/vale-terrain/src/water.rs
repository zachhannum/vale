//! The water of the particles on a window, for the flow style of the rivers.
//! The ground does not change.

use std::sync::Arc;

use crate::flow::{
    FlowMap, RIVER_MIN_AREA, Window, WindowHeights, cell_at, cell_dir, outlet_level,
};
use crate::par;
use crate::particles::{EDGE, ParticleSettings, Particles, RunWater};

/// The radius that all worlds have for the water, in kilometers. The rivers
/// of a small world then look like those of a large one, as with the lines.
const RADIUS_KM: f64 = 6371.0;

/// The number of runs. The discharge is the mean of the runs.
const RUNS: usize = 6;

/// The distance in which the water of the reference river turns, in
/// kilometers. It is shorter than that of the erosion, so the rivers stay in
/// their valleys.
const TURN_KM: f32 = 20.0;

/// The seed of all windows. Two windows that overlap have equal particles.
const SEED: u32 = 0x5a1e;

/// The depth that the water adds to the ground for the search of the rivers,
/// in meters for each step of 1 in the logarithm of the discharge. A river
/// then follows the crest of the water on a wide flat floor, and it stays in
/// its valley.
const DEPTH_M: f32 = 40.0;

/// The logarithm of the discharge of the smallest river, in cells of drained
/// ground.
pub const SMALLEST_RIVER: f32 = 3.8;

/// The number of times that the way of a river gets smoother.
const SMOOTH: usize = 6;

/// The length of the shortest river, in cells. A shorter one looks like a
/// fault at the side of the river that it flows into.
const SHORTEST: u32 = 8;

/// The distance from a river that `WaterWindow::cells` shows, in cells.
const REACH: f32 = 7.0;

/// The rivers in a window. Each river is one thread.
pub struct WaterWindow {
    window: Window,
    cells: Vec<[f32; 4]>,
}

impl WaterWindow {
    pub fn window(&self) -> Window {
        self.window
    }

    /// Two rivers near each cell, row by row. The first two numbers are the
    /// main one, and the last two are the nearest one. A small river that runs
    /// beside a large one thus does not take its place.
    ///
    /// Each river has the natural logarithm of its discharge, and the square
    /// of the distance to it, in cells. The unit of the discharge is the water
    /// of one cell of ground. The logarithm is 0 if no river is near.
    pub fn cells(&self) -> &[[f32; 4]] {
        &self.cells
    }
}

/// The size of a cell of a window in kilometers. It is equal at all places of
/// a face, so windows that overlap have equal water.
fn cell_km(window: &Window) -> f64 {
    let side = RADIUS_KM * (4.0 * std::f64::consts::PI / 6.0).sqrt();
    side * window.cell as f64 / window.face_size as f64
}

/// The rivers near each cell, as in `WaterWindow::cells`.
///
/// `water` has the discharge of the particles. They spread over the width of
/// a valley floor, so the way of a river comes from a drainage tree on ground
/// that is deeper where more water flows. The tree also gives the discharge.
fn threads(water: &Particles, enter: &[(u32, f32)], seed: u32, window: Window) -> Vec<[f32; 4]> {
    let (n, cell_km) = (water.side(), water.cell_km());
    let ground = cell_km * cell_km;
    let log = par::cells(n * n, |i| (water.area()[i] / ground).max(1.0).ln());
    let most = log.iter().fold(0.0f32, |a, &b| a.max(b));
    let level = par::cells(n * n, |i| match water.level()[i] {
        level if level > 0.0 => level + DEPTH_M * (most - log[i]),
        sea => sea,
    });
    let mut tree = Particles::new(level, n, cell_km, seed);
    tree.set_ground(window);
    tree.set_settings(ParticleSettings {
        tree_km2: 0.0,
        ..ParticleSettings::default()
    });
    tree.flood();
    let (level, to) = (tree.level(), tree.to());
    let mut area = vec![1.0f32; n * n];
    for &(cell, km2) in enter {
        area[cell as usize] += km2 / ground;
    }
    // The largest river that comes into each cell.
    let mut from = vec![EDGE; n * n];
    for &i in tree.order().iter().rev() {
        let (i, next) = (i as usize, to[i as usize]);
        if next == EDGE || level[i] <= 0.0 {
            continue;
        }
        let next = next as usize;
        area[next] += area[i];
        if from[next] == EDGE || area[i] > area[from[next] as usize] {
            from[next] = i as u32;
        }
    }
    let least = SMALLEST_RIVER.exp();
    let river = |i: usize| level[i] > 0.0 && area[i] >= least && to[i] != EDGE;
    let rivers: Vec<usize> = (0..n * n).filter(|&i| river(i)).collect();
    let center = |i: usize| [(i % n) as f32 + 0.5, (i / n) as f32 + 0.5];
    let mut at = par::cells(n * n, center);
    for _ in 0..SMOOTH {
        let new: Vec<[f32; 2]> = rivers
            .iter()
            .map(|&i| {
                let (up, down) = (from[i], to[i] as usize);
                if up == EDGE || !river(up as usize) {
                    return at[i];
                }
                let up = up as usize;
                [0, 1].map(|k| 0.5 * at[i][k] + 0.25 * (at[up][k] + at[down][k]))
            })
            .collect();
        for (&i, new) in rivers.iter().zip(new) {
            at[i] = new;
        }
    }
    // The longest way up from each cell, and the discharge at the end of the
    // river that the cell is a part of.
    let mut length = vec![1u32; n * n];
    let mut mouth = vec![0.0f32; n * n];
    for &i in tree.order().iter().rev() {
        let i = i as usize;
        if river(i) {
            let next = to[i] as usize;
            length[next] = length[next].max(length[i] + 1);
        }
    }
    for &i in tree.order() {
        let i = i as usize;
        if river(i) {
            let next = to[i] as usize;
            let same = river(next) && from[next] as usize == i;
            mouth[i] = match same {
                true => mouth[next],
                false if length[i] < SHORTEST => 0.0,
                false => area[i],
            };
        }
    }
    let none = [0.0f32, REACH * REACH];
    // The discharge at the end of the main river of each cell.
    let mut main = vec![0.0f32; n * n];
    let mut cells = vec![[none[0], none[1], none[0], none[1]]; n * n];
    for &i in rivers.iter().filter(|&&i| mouth[i] > 0.0) {
        let (a, b) = (at[i], at[to[i] as usize]);
        let way = [b[0] - a[0], b[1] - a[1]];
        let square = (way[0] * way[0] + way[1] * way[1]).max(1e-6);
        let size = area[i].ln();
        let low = |k: usize| (a[k].min(b[k]) - REACH).max(0.0) as usize;
        let high = |k: usize| ((a[k].max(b[k]) + REACH) as usize).min(n - 1);
        for y in low(1)..=high(1) {
            for x in low(0)..=high(0) {
                let off = [x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]];
                let t = ((off[0] * way[0] + off[1] * way[1]) / square).clamp(0.0, 1.0);
                let far = [off[0] - t * way[0], off[1] - t * way[1]];
                let far = far[0] * far[0] + far[1] * far[1];
                if far >= REACH * REACH {
                    continue;
                }
                let (cell, main) = (&mut cells[y * n + x], &mut main[y * n + x]);
                if mouth[i] > *main || mouth[i] == *main && far < cell[1] {
                    *main = mouth[i];
                    (cell[0], cell[1]) = (size, far);
                }
                if far < cell[3] {
                    (cell[2], cell[3]) = (size, far);
                }
            }
        }
    }
    cells
}

/// The rivers that cross the sides of a window: a cell of the window, and the
/// solid angle that the river drains.
struct Crossings {
    enter: Vec<(u32, f64)>,
    leave: Vec<(u32, f64)>,
    /// The size of a cell of the global map in cells of the window.
    coarse: f64,
}

impl Crossings {
    /// The rivers of `global`, with the small ones, so a river near a side
    /// keeps its size when the window moves.
    fn new(window: &Window, global: &FlowMap) -> Crossings {
        let m = global.size();
        let coarse = (window.face_size as f64 / (m * window.cell) as f64).max(1.0);
        let half = 0.5 * coarse;
        // The cells of the global map around the sides of the window.
        let steps = (window.cells as f64 / half).ceil() as i32;
        let mut around = Vec::new();
        for ring in -3..4 {
            for k in -ring..=steps + ring {
                let (near, along) = (-half * f64::from(ring), f64::from(k) * half);
                let far = window.cells as f64 - near;
                for (u, v) in [(near, along), (far, along), (along, near), (along, far)] {
                    around.push(cell_at(m, window.dir(u, v)));
                }
            }
        }
        around.sort_unstable();
        around.dedup();
        let (mut enter, mut leave) = (Vec::new(), Vec::new());
        for (face, x, y) in around {
            let Some((to_face, to_x, to_y)) = global.receiver(face, x, y) else {
                continue;
            };
            let from = cell_dir(m, face, x, y);
            let to = cell_dir(m, to_face, to_x, to_y);
            let area = global.area(face, x, y);
            if let Some(cell) = window.entry(from, to) {
                enter.push((cell as u32, area));
            } else if let Some(cell) = window.entry(to, from) {
                leave.push((cell as u32, area));
            }
        }
        Crossings {
            enter,
            leave,
            coarse,
        }
    }

    /// Closes the sides of the window where a large river comes in. A side is
    /// a way out for the water, so the river can else go back.
    fn close_sides(&self, level: &mut [f32], side: usize) {
        let place = |cell: u32| [cell as usize % side, cell as usize / side];
        let far = |a: [usize; 2], b: [usize; 2]| a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1]));
        let reach = (2.0 * self.coarse).ceil() as usize;
        let wall = level.iter().fold(0.0f32, |a, &b| a.max(b)) + 1.0;
        for &(cell, area) in &self.enter {
            let at = place(cell);
            let leaves = |&(out, water): &(u32, f64)| water >= area && far(place(out), at) <= reach;
            if area < RIVER_MIN_AREA || self.leave.iter().any(leaves) {
                continue;
            }
            for k in 0..side {
                for border in [[k, 0], [k, side - 1], [0, k], [side - 1, k]] {
                    let level = &mut level[border[1] * side + border[0]];
                    if far(border, at) <= reach && *level > 0.0 {
                        *level = wall;
                    }
                }
            }
        }
    }
}

/// The water of the rivers in a window, from particles. A river of `global`
/// that comes into the window keeps its size. Equal ground gives equal water.
/// `None`: the elevation range has no land.
#[tracing::instrument(name = "rivers.water", skip_all, fields(cell = heights.window().cell))]
pub fn window_water(
    heights: &WindowHeights,
    global: &FlowMap,
    device: Option<Arc<dyn RunWater>>,
) -> Option<WaterWindow> {
    let (window, elevation) = (heights.window(), heights.elevation());
    let outlet = outlet_level(elevation);
    if outlet > u32::from(u16::MAX) {
        return None;
    }
    let side = window.cells;
    let cell = cell_km(&window);
    let per_level = elevation.meters_per_level();
    let mut level = par::cells(side * side, |i| {
        let above = f64::from(heights.levels[i]) - f64::from(outlet);
        ((above + 0.5) * per_level) as f32
    });
    let crossings = Crossings::new(&window, global);
    crossings.close_sides(&mut level, side);
    let mut water = Particles::new(level, side, cell as f32, SEED);
    water.set_ground(window);
    water.set_settings(ParticleSettings {
        turn_km: TURN_KM,
        ..ParticleSettings::default()
    });
    let km2 = RADIUS_KM * RADIUS_KM;
    let enter = crossings.enter.into_iter();
    let enter: Vec<(u32, f32)> = enter.map(|(i, a)| (i, (a * km2) as f32)).collect();
    water.set_inflow(enter.clone());
    water.set_device(device.clone());
    water.settle(RUNS);
    if let Some(device) = device {
        device.release();
    }
    let cells = threads(&water, &enter, SEED, window);
    Some(WaterWindow { window, cells })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::{Elevation, face_dir};
    use crate::flow::CoarseHeights;
    use crate::math::V3;

    const N: usize = 8192;
    const CELLS: usize = 256;

    /// Hills with valleys on a continent that goes down to the east.
    fn ground(d: V3) -> u16 {
        let wave = |k: f64, a: f64| (k * d[1] + a).sin() * (0.8 * k * d[2] - a).cos();
        let hills = 300.0 * wave(90.0, 1.0) + 150.0 * wave(260.0, 2.0);
        Elevation::default().level(1500.0 + hills - 2500.0 * d[1])
    }

    fn water(window: Window) -> WaterWindow {
        let global = FlowMap::new(&CoarseHeights::from_fn(512, ground));
        window_water(&WindowHeights::from_fn(window, ground), &global, None).unwrap()
    }

    /// The part of the river cells of `a`, away from its sides, that also have
    /// a river of about that size in `b`, at most 3 cells from there.
    fn agreement(a: &WaterWindow, b: &WaterWindow) -> f64 {
        let n = CELLS;
        let (mut count, mut same) = (0, 0);
        for i in 0..n * n {
            let (x, y) = (i % n, i / n);
            let Some((u, v)) = b.window.cell_at(a.window.cell_dir(x, y)) else {
                continue;
            };
            let inside = |p: usize| (32..n - 32).contains(&p);
            if ![x, y, u, v].into_iter().all(inside) || a.cells[i][2] < 6.0 || a.cells[i][3] > 1.0 {
                continue;
            }
            count += 1;
            let near =
                |k: usize| b.cells[k][3] < 1.0 && (b.cells[k][2] - a.cells[i][2]).abs() < 2.0;
            let mut around = (v - 3..=v + 3).flat_map(|v| (u - 3..=u + 3).map(move |u| v * n + u));
            same += usize::from(around.any(near));
        }
        assert!(count > 300, "{count}");
        same as f64 / count as f64
    }

    #[test]
    fn equal_ground_gives_equal_water() {
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, CELLS);
        assert!(water(window).cells == water(window).cells);
    }

    #[test]
    fn the_rivers_stay_in_place_when_the_window_moves() {
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, CELLS);
        let moved = Window {
            x0: window.x0 + 64,
            y0: window.y0 - 64,
            ..window
        };
        let part = agreement(&water(window), &water(moved));
        assert!(part > 0.95, "{part}");
    }

    #[test]
    fn the_rivers_stay_in_place_when_the_window_goes_to_the_next_face() {
        // A window on each side of the edge between two faces.
        let at = |a: f64| Window::centered(face_dir(0, a, 0.1), N, 1, CELLS);
        let (one, other) = (at(-0.995), at(-1.005));
        assert_ne!(one.face, other.face);
        let part = agreement(&water(one), &water(other));
        assert!(part > 0.9, "{part}");
    }

    #[test]
    fn a_range_with_no_land_has_no_water() {
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, CELLS);
        let sea = Elevation::new(-5000.0, -100.0).unwrap();
        let heights = WindowHeights::from_fn(window, ground).with_elevation(sea);
        let coarse = CoarseHeights::from_fn(128, ground).with_elevation(sea);
        assert!(window_water(&heights, &FlowMap::new(&coarse), None).is_none());
    }

    #[test]
    fn a_range_with_no_sea_has_rivers() {
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, CELLS);
        let land = Elevation::new(1000.0, 9000.0).unwrap();
        let heights = WindowHeights::from_fn(window, ground).with_elevation(land);
        let coarse = CoarseHeights::from_fn(128, ground).with_elevation(land);
        let water = window_water(&heights, &FlowMap::new(&coarse), None).unwrap();
        assert!(water.cells.iter().any(|c| c[0] > 6.0));
    }

    #[test]
    fn a_wide_flat_floor_has_one_river() {
        // A floor of 40 cells between two walls, which goes down to the east.
        let floor = |d: V3| {
            let far = (d[2] * 6371.0).abs();
            Elevation::default().level(1000.0 - 1000.0 * d[1] + 40.0 * (far - 25.0).max(0.0))
        };
        let window = Window::centered([1.0, 0.0, 0.0], N, 1, CELLS);
        let global = FlowMap::new(&CoarseHeights::from_fn(512, floor));
        let water = window_water(&WindowHeights::from_fn(window, floor), &global, None).unwrap();
        let vertical = window.cell_dir(128, 40)[2] != window.cell_dir(128, 80)[2];
        for along in [100, 140, 180] {
            // The sizes of the rivers on a line across the floor.
            let size = |across: usize| {
                let (x, y) = if vertical {
                    (along, across)
                } else {
                    (across, along)
                };
                let [.., log, far] = water.cells[y * CELLS + x];
                if far < 1.0 { log } else { 0.0 }
            };
            let most = (0..CELLS).map(size).fold(0.0, f32::max);
            let large = |across: usize| size(across) > most - 1.5;
            let starts = (1..CELLS).filter(|&k| large(k) && !large(k - 1));
            assert_eq!(starts.count(), 1, "{along}");
        }
    }
}
