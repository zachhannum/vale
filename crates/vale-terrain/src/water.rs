//! The water of the particles on a window, for the flow style of the rivers.
//! The ground does not change.

use std::sync::Arc;

use crate::flow::{
    FlowMap, RIVER_MIN_AREA, Window, WindowHeights, cell_at, cell_dir, outlet_level,
};
use crate::par;
use crate::particles::{ParticleSettings, Particles, RunWater};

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

/// The factors of the width of a river in `WaterWindow::cells`.
pub const WATER_WIDTHS: [f32; 3] = [1.0, 1.5, 4.0];

/// The largest fall of the logarithm of the discharge from the middle of a
/// river to its side that counts.
const SIDE: f32 = 9.0;

/// The discharge of the rivers in a window.
pub struct WaterWindow {
    window: Window,
    /// The natural logarithm of the discharge at each cell, in cells of
    /// drained ground, for each width of `WATER_WIDTHS`.
    cells: Vec<[f32; 3]>,
}

impl WaterWindow {
    pub fn window(&self) -> Window {
        self.window
    }

    /// The natural logarithm of the discharge at each cell, row by row, for
    /// each width of `WATER_WIDTHS`. The unit of the discharge is the water of
    /// one cell of ground.
    pub fn cells(&self) -> &[[f32; 3]] {
        &self.cells
    }
}

/// The size of a cell of a window in kilometers. It is equal at all places of
/// a face, so windows that overlap have equal water.
fn cell_km(window: &Window) -> f64 {
    let side = RADIUS_KM * (4.0 * std::f64::consts::PI / 6.0).sqrt();
    side * window.cell as f64 / window.face_size as f64
}

/// The rivers `log` with beds that are `factor` times as wide. `sigma` gives
/// the deviation of the bell of a river, in cells.
///
/// The logarithm of a bell is a parabola. The largest of the parabolas around
/// all the cells of a river is thus a wider bell of the same height.
fn widen(log: &[f32], side: usize, factor: f32, sigma: impl Fn(f32) -> f32 + Sync) -> Vec<f32> {
    let more = factor * factor - 1.0;
    // The value of each cell, and the fall of its parabola at 1 cell.
    let mut cells = par::cells(log.len(), |i| {
        let sigma = sigma(log[i]);
        (log[i], 0.5 / (sigma * sigma * more))
    });
    for _ in 0..2 {
        // The rows of the result are the columns of `cells`, so the second
        // pass turns them back.
        let mut out = vec![(0.0f32, 1.0f32); cells.len()];
        par::rows(&mut out, side, |x, row| {
            for y in 0..side {
                let (value, fall) = cells[y * side + x];
                row[y] = (value, fall);
            }
            let line = row.to_vec();
            for (at, &(value, fall)) in line.iter().enumerate() {
                if value <= 0.0 {
                    continue;
                }
                let reach = (value.min(SIDE) / fall).sqrt() as usize;
                let from = at.saturating_sub(reach);
                let to = (at + reach).min(side - 1);
                for (k, cell) in row[from..=to].iter_mut().enumerate() {
                    let far = (from + k) as f32 - at as f32;
                    let new = value - fall * far * far;
                    if new > cell.0 {
                        *cell = (new, fall);
                    }
                }
            }
        });
        cells = out;
    }
    cells.into_iter().map(|(value, _)| value).collect()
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
    water.set_inflow(enter.map(|(i, a)| (i, (a * km2) as f32)).collect());
    water.set_device(device.clone());
    water.settle(RUNS);
    if let Some(device) = device {
        device.release();
    }
    let ground = (cell * cell) as f32;
    let log = par::cells(side * side, |i| (water.area()[i] / ground).max(1.0).ln());
    let sigma = |log: f32| water.bed_sigma(log.exp() * ground);
    let [_, wide, widest] = WATER_WIDTHS;
    let (wide, widest) = (
        widen(&log, side, wide, sigma),
        widen(&log, side, widest, sigma),
    );
    let cells = par::cells(side * side, |i| [log[i], wide[i], widest[i]]);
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
    /// a river of about that size in `b`.
    fn agreement(a: &WaterWindow, b: &WaterWindow) -> f64 {
        let n = CELLS;
        let (mut count, mut same) = (0, 0);
        for i in 0..n * n {
            let (x, y) = (i % n, i / n);
            let Some((u, v)) = b.window.cell_at(a.window.cell_dir(x, y)) else {
                continue;
            };
            let inside = |p: usize| (32..n - 32).contains(&p);
            if ![x, y, u, v].into_iter().all(inside) || a.cells[i][0] < 6.0 {
                continue;
            }
            count += 1;
            let near = |k: usize| (b.cells[k][0] - a.cells[i][0]).abs() < 1.0;
            let mut around = (v - 1..=v + 1).flat_map(|v| (u - 1..=u + 1).map(move |u| v * n + u));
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
    fn a_wider_river_keeps_its_discharge_and_has_the_shape_of_a_bell() {
        const N: usize = 64;
        let sigma = 1.5f32;
        // A river along the middle row.
        let bell = |y: usize, sigma: f32| {
            let far = (y as f32 - 32.0) / sigma;
            (8.0 - 0.5 * far * far).max(0.0)
        };
        let log: Vec<f32> = (0..N * N).map(|i| bell(i / N, sigma)).collect();
        let wide = widen(&log, N, 2.0, |_| sigma);
        for y in 26..38 {
            let (now, goal) = (wide[y * N + 32], bell(y, 2.0 * sigma));
            assert!((now - goal).abs() < 0.2, "{y}: {now} and {goal}");
        }
    }
}
