//! The rivers of a heightmap.
//!
//! A coarse copy of the heightmap gives the flow of water from each land cell
//! to the sea. The cells that drain a large area are rivers. The channel map
//! holds the distance from each of its texels to the nearest river, and the
//! size of that river.
//!
//! A window is a square of small cells on a part of the sphere. It gives the
//! same things at the scale of a near view.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, SQRT_2};
use std::sync::LazyLock;

use crate::basin::fractal;
use crate::channel::{ChannelCurve, ChannelLines, FJORD_STRAIGHT, plain_factor};
use crate::cube::{Elevation, FACES, face_dir, face_of, unwarp, warp};
use crate::heightmap::{Heightmap, TexelRect, noise3x};
use crate::lake::{LAKE_MIN_AREA, bordered, lake_at, lake_levels};
use crate::math::{V3, add, angle, length, normalize, scale};
use crate::queue::FloodQueue;

/// The largest number of flow cells along one side of a face.
pub const FLOW_SIZE: usize = 512;

/// The smallest area that a river cell drains, in steradians.
pub const RIVER_MIN_AREA: f64 = 5.0e-4;

/// The flow byte of the channel map goes from 1 to 255 over this number of
/// doublings of the drained area.
pub const RIVER_OCTAVES: f64 = 12.0;

/// The distance byte of the channel map for a distance of one channel texel.
pub const CHANNEL_SCALE: f64 = 32.0;

/// The largest distance that the channel map holds, in channel texels.
const CHANNEL_REACH: f64 = 255.0 / CHANNEL_SCALE;

/// The largest distance, in flow cells, over which a sample of a line moves
/// to the nearest river cell.
pub const FLOW_REACH: f64 = 2.0;

/// The distance, in flow cells, from the downstream end of a line inside
/// which a confluence with a larger river ends the growth of the line.
const JOIN_TAIL: f64 = FLOW_REACH + 1.0;

/// The largest number of steps from one sample of a line to the next along
/// the path of the water.
const JOIN_STEPS: usize = 8;

/// The drained area at one place along a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowSample {
    pub dir: V3,
    /// The fraction of the length of the line, from its first vertex.
    pub along: f64,
    /// The solid angle that drains through the place, in steradians.
    pub area: f64,
}

/// The number of smoothing passes over the river nodes.
const SMOOTH_PASSES: usize = 4;

/// The number of cells that a river cell of a window drains at least. A
/// river cell of the full map drains about this number of cells when the map
/// has `FLOW_SIZE` cells along one side of a face.
pub const RIVER_MIN_CELLS: f64 = 62.0;

/// The number of cells along one side of the window that `GpuHeightmap`
/// holds.
pub const WINDOW_CELLS: usize = 512;

/// The channel texels at each side of a window where the distance to a river
/// is not sure. A river outside the window can be nearer.
pub const WINDOW_MARGIN: f64 = 8.0;

pub(crate) const NONE: u32 = u32::MAX;

/// The receiver of a cell whose water leaves the window.
pub(crate) const OUT: u32 = u32::MAX - 1;

/// The steps to the 8 neighbors of a cell. The first 4 share a side with it.
pub(crate) const STEPS: [(i64, i64); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, 1),
    (1, -1),
    (-1, -1),
];

/// The distance to each neighbor of `STEPS`, in cells.
pub(crate) const RUNS: [f64; 8] = [1.0, 1.0, 1.0, 1.0, SQRT_2, SQRT_2, SQRT_2, SQRT_2];

/// The lowest level of land at the default elevation range.
#[cfg(test)]
pub(crate) fn sea() -> u16 {
    Elevation::default().sea_level() as u16
}

/// The lowest level that is not a way out for water. It is the lowest level
/// of land in a range with sea, and 1 in a range with no sea, so that the
/// cells at level 0 are the ways out. In a range with no land, no cell is
/// land.
pub(crate) fn outlet_level(elevation: Elevation) -> u32 {
    elevation.sea_level().max(1)
}

/// The equal-angle coordinate at the center of cell `i` of `m`. The cell can
/// be past the face edge.
fn center(m: usize, i: i64) -> f64 {
    (i as f64 + 0.5) / m as f64 * 2.0 - 1.0
}

pub(crate) fn cell_dir(m: usize, face: usize, x: usize, y: usize) -> V3 {
    let flat = |i: usize| unwarp(center(m, i as i64));
    face_dir(face, flat(x), flat(y))
}

/// The cell that holds a direction.
pub(crate) fn cell_at(m: usize, d: V3) -> (usize, usize, usize) {
    let (face, a, b) = face_of(d);
    let index = |a: f64| (((warp(a) + 1.0) * 0.5 * m as f64).floor().max(0.0) as usize).min(m - 1);
    (face, index(a), index(b))
}

/// The cell at a place that can be past the face edge. The cell grid
/// continues past the edge, as the texel grid does in `Heightmap::get`.
pub(crate) fn cell_past_edge(m: usize, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
    let flat = |i: i64| unwarp(center(m, i).clamp(-1.99, 1.99));
    cell_at(m, face_dir(face, flat(x), flat(y)))
}

fn split(m: usize, i: usize) -> (usize, usize, usize) {
    (i / (m * m), i % m, i / m % m)
}

/// The direction of the center of cell `i` of all faces.
pub(crate) fn index_dir(m: usize, i: usize) -> V3 {
    let (face, x, y) = split(m, i);
    cell_dir(m, face, x, y)
}

/// The directions of the 4 corners of cell `i` of all faces.
pub(crate) fn index_corners(m: usize, i: usize) -> [V3; 4] {
    let (face, x, y) = split(m, i);
    let flat = |i: usize| unwarp(i as f64 / m as f64 * 2.0 - 1.0);
    [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| face_dir(face, flat(x), flat(y)))
}

/// The 8 neighbors of a cell, in the order of `STEPS`. Next to a cube corner,
/// one cell can be in the list two times.
fn neighbors(m: usize, i: usize) -> [u32; 8] {
    let (face, x, y) = split(m, i);
    let inside = x > 0 && y > 0 && x + 1 < m && y + 1 < m;
    STEPS.map(|(dx, dy)| {
        if inside {
            return (i as i64 + dx + dy * m as i64) as u32;
        }
        let (x, y) = (x as i64 + dx, y as i64 + dy);
        let (face, x, y) = if x >= 0 && y >= 0 && x < m as i64 && y < m as i64 {
            (face, x as usize, y as usize)
        } else {
            cell_past_edge(m, face, x, y)
        };
        ((face * m + y) * m + x) as u32
    })
}

pub(crate) fn mix(mut h: u32) -> u32 {
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

/// A fixed number from 0 to 1 for neighbor `k` of cell `i`.
fn scatter(i: usize, k: usize) -> f64 {
    let h = mix((i as u32).wrapping_mul(8).wrapping_add(k as u32));
    f64::from(h) / f64::from(u32::MAX)
}

/// The solid angle of each cell of one face, in steradians, row by row.
pub(crate) fn solid_angles(m: usize) -> Vec<f64> {
    let flat: Vec<f64> = (0..m).map(|i| unwarp(center(m, i as i64))).collect();
    let step = |f: f64| (1.0 + f * f) * FRAC_PI_4 * 2.0 / m as f64;
    let mut out = Vec::with_capacity(m * m);
    for &fv in &flat {
        for &fu in &flat {
            let r = 1.0 + fu * fu + fv * fv;
            out.push(step(fu) * step(fv) / (r * r.sqrt()));
        }
    }
    out
}

/// A copy of the heightmap with large cells. Each cell holds the mean level
/// of some of its texels.
#[derive(Clone)]
pub struct CoarseHeights {
    pub(crate) m: usize,
    /// The cells of all faces, face by face, in row order.
    pub(crate) levels: Vec<u16>,
    /// The elevation range of the levels.
    pub(crate) elevation: Elevation,
}

impl CoarseHeights {
    /// The cells of a heightmap. Each row of cells is on one of the
    /// threads of the device.
    pub fn new(map: &Heightmap) -> CoarseHeights {
        let m = CoarseHeights::size_for(map.face_size());
        let rows = crate::margin::par_map(FACES * m, |row| {
            let (face, cy) = (row / m, row % m);
            (0..m)
                .map(|cx| cell_level(map, m, face, cx, cy))
                .collect::<Vec<u16>>()
        });
        CoarseHeights {
            m,
            levels: rows.concat(),
            elevation: map.elevation(),
        }
    }

    /// Makes `m` by `m` cells on each face. `level` gives the level at the
    /// center of each cell. The levels have the default elevation range.
    pub fn from_fn(m: usize, level: impl Fn(V3) -> u16) -> CoarseHeights {
        assert!(m > 0, "the size must not be zero");
        let cells = (0..FACES * m * m).map(|i| {
            let (face, x, y) = split(m, i);
            level(cell_dir(m, face, x, y))
        });
        CoarseHeights {
            m,
            levels: cells.collect(),
            elevation: Elevation::default(),
        }
    }

    /// The same cells with the elevation range `elevation`.
    pub fn with_elevation(self, elevation: Elevation) -> CoarseHeights {
        CoarseHeights { elevation, ..self }
    }

    pub fn elevation(&self) -> Elevation {
        self.elevation
    }

    /// The number of cells along one side of a face.
    pub fn size(&self) -> usize {
        self.m
    }

    /// The size for a heightmap with `face_size` texels along one side of a
    /// face.
    pub fn size_for(face_size: usize) -> usize {
        face_size / face_size.div_ceil(FLOW_SIZE)
    }

    pub fn level(&self, face: usize, x: usize, y: usize) -> u16 {
        self.levels[(face * self.m + y) * self.m + x]
    }

    /// Reads again each cell that has a texel in `rect`. A cell reads 16 of
    /// its texels at most.
    pub fn update(&mut self, map: &Heightmap, face: usize, rect: TexelRect) {
        if rect.x1 <= rect.x0 || rect.y1 <= rect.y0 {
            return;
        }
        let (m, n) = (self.m, map.face_size());
        let cells = |t0: usize, t1: usize| t0 * m / n..=((t1 - 1) * m / n).min(m - 1);
        for cy in cells(rect.y0, rect.y1) {
            for cx in cells(rect.x0, rect.x1) {
                self.levels[(face * m + cy) * m + cx] = cell_level(map, m, face, cx, cy);
            }
        }
    }
}

/// The mean level of 16 texels at most of a cell of `m` by `m` cells on a
/// face.
fn cell_level(map: &Heightmap, m: usize, face: usize, cx: usize, cy: usize) -> u16 {
    let n = map.face_size();
    // The texels of cell `c` along one axis that the mean reads.
    let lattice = |c: usize| {
        let (from, to) = (c * n / m, (c + 1) * n / m);
        let count = (to - from).min(4);
        (0..count).map(move |i| (from + (2 * i + 1) * (to - from) / (2 * count)) as i64)
    };
    let (mut sum, mut count) = (0u32, 0u32);
    for y in lattice(cy) {
        for x in lattice(cx) {
            sum += u32::from(map.get(face, x, y));
            count += 1;
        }
    }
    ((sum + count / 2) / count) as u16
}

/// The cells that the water flows on.
pub(crate) trait Grid: Sync {
    /// The 8 neighbors of a cell, in the order of `STEPS`. A neighbor past
    /// the end of the grid is `NONE`.
    fn neighbors(&self, i: usize) -> [u32; 8];
    /// A fixed number for a cell. A cell has one key in each grid that
    /// holds it.
    fn key(&self, i: usize) -> u32;
    /// A fixed number from 0 to 1 for neighbor `k` of cell `i`.
    fn scatter(&self, i: usize, k: usize) -> f64 {
        scatter(self.key(i) as usize, k)
    }
    /// The solid angle of a cell, in steradians.
    fn solid_angle(&self, i: usize) -> f64;
}

/// The cells of the six faces.
pub(crate) struct CubeGrid {
    pub(crate) m: usize,
    pub(crate) solid: Vec<f64>,
}

impl Grid for CubeGrid {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        neighbors(self.m, i)
    }

    fn key(&self, i: usize) -> u32 {
        i as u32
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.solid[i % (self.m * self.m)]
    }
}

/// The flow of the water on a grid.
pub(crate) struct Drain {
    /// The cell that takes the water of each land cell.
    pub(crate) receiver: Vec<u32>,
    /// The solid angle that drains through each land cell, in steradians.
    pub(crate) area: Vec<f32>,
    /// The land cells. Each receiver is before the cells that it takes water
    /// from.
    pub(crate) order: Vec<u32>,
    /// The level of each cell after the flood fills the pits.
    pub(crate) filled: Vec<u16>,
}

/// The receiver of each land cell, and the solid angle that drains through
/// it.
///
/// The flood fills each pit to the level of its rim, from the ways out to
/// the land inside. Then each cell drains to a steep neighbor that is lower
/// in the filled land. A way out is an ocean cell or the end of the grid.
/// `inflow` gives water from outside the grid: a cell and a solid angle. A
/// cell below the level `sea` is ocean.
pub(crate) fn drain(grid: &impl Grid, levels: &[u16], inflow: &[(usize, f64)], sea: u32) -> Drain {
    let count = levels.len();
    let is_land = |i: usize| u32::from(levels[i]) >= sea;
    let mut receiver = vec![NONE; count];
    let lands = levels
        .iter()
        .filter(|&&level| u32::from(level) >= sea)
        .count();

    // The heap gives the lowest cell first. Of two cells at one level, it
    // gives first the cell that came in first. Thus a flat drains to the
    // nearest way out.
    let mut heap = BinaryHeap::new();
    let mut pushes = 0u32;
    let mut filled = levels.to_vec();
    for i in (0..count).filter(|&i| is_land(i)) {
        let near = grid.neighbors(i);
        let out = near.iter().find(|&&j| j == NONE || !is_land(j as usize));
        if let Some(&out) = out {
            receiver[i] = if out == NONE { OUT } else { out };
            heap.push(Reverse((levels[i], pushes, i as u32)));
            pushes += 1;
        }
    }
    // The land cells in the order that they leave the heap.
    let mut order: Vec<u32> = Vec::with_capacity(lands);
    let mut done = vec![false; count];
    while let Some(Reverse((level, _, i))) = heap.pop() {
        let i = i as usize;
        let mut best = 0.0;
        for (k, &j) in grid.neighbors(i).iter().enumerate() {
            let past_end = j == NONE;
            let j = j as usize;
            if !past_end && is_land(j) && !done[j] {
                // A cell that is not in the heap goes in. This cell takes
                // its water if the cell finds no lower neighbor.
                if receiver[j] == NONE {
                    receiver[j] = i as u32;
                    filled[j] = levels[j].max(level);
                    heap.push(Reverse((filled[j], pushes, j as u32)));
                    pushes += 1;
                }
                continue;
            }
            // The scatter lets a cell on an even slope or on a flat turn
            // to one side, so that the streams join. Without it they run
            // side by side. The ground past the end of the grid counts as
            // a flat.
            let below = if past_end { level } else { filled[j] };
            let drop = f64::from(level) - f64::from(below);
            // On a flat, each lower neighbor counts the same.
            let slope = 1.0 + if k < 4 { drop } else { drop * FRAC_1_SQRT_2 };
            let score = slope * (0.75 + 0.5 * grid.scatter(i, k));
            if score > best {
                best = score;
                receiver[i] = if past_end { OUT } else { j as u32 };
            }
        }
        done[i] = true;
        order.push(i as u32);
    }

    // Each receiver left the heap before its cells, so the reverse order
    // goes downstream.
    let mut area = vec![0.0f64; count];
    for &i in &order {
        area[i as usize] = grid.solid_angle(i as usize);
    }
    for &(i, solid) in inflow {
        if done[i] {
            area[i] += solid;
        }
    }
    for &i in order.iter().rev() {
        let to = receiver[i as usize];
        if to != OUT && is_land(to as usize) {
            area[to as usize] += area[i as usize];
        }
    }
    Drain {
        receiver,
        area: area.iter().map(|&area| area as f32).collect(),
        order,
        filled,
    }
}

/// The two neighbors at the sides of the step to neighbor `k`, in the order
/// of `STEPS`.
pub(crate) const SIDES: [[usize; 2]; 8] = [
    [2, 3],
    [2, 3],
    [0, 1],
    [0, 1],
    [5, 6],
    [4, 7],
    [4, 7],
    [5, 6],
];

/// The number of cells at each side of a river that drains `ratio` times
/// the smallest area of a river, as far as the valley that the Carve mode
/// cuts for it.
pub(crate) fn valley_reach(ratio: f64) -> usize {
    let size = f64::from(size_byte(ratio)) / 255.0;
    // A cell is 2 channel texels wide.
    ((1.5 + 4.5 * size) / 2.0).ceil() as usize
}

/// The level that the Deposit mode fills each cell to. A cell with a lower
/// level than its ground gets no fill.
///
/// A cell of a pit fills to the rim of the pit. A river cell fills to the
/// level halfway from its bed to the lower of its two banks. A bank is the
/// highest ground at one side of the river. The search for a bank goes as far
/// as the width of the valley that the Carve mode cuts for a river of that
/// size. Each cell also takes the level of the cell that takes its water, so
/// the levels do not go down against the flow. A cell is a river if it drains
/// `min_area` or more.
pub(crate) fn fill_levels(
    grid: &impl Grid,
    levels: &[u16],
    flow: &Drain,
    min_area: f64,
) -> Vec<u16> {
    let mut fill = vec![0u16; levels.len()];
    for &i in &flow.order {
        let i = i as usize;
        let to = flow.receiver[i];
        let bed = flow.filled[i];
        let mut level = if bed > levels[i] { bed } else { 0 };
        let area = f64::from(flow.area[i]);
        let near = grid.neighbors(i);
        let step = near.iter().position(|&j| j == to).filter(|_| to < OUT);
        if let Some(step) = step.filter(|_| area >= min_area) {
            let reach = valley_reach(area / min_area);
            let bank = |side: usize| {
                let mut top = 0;
                let mut at = i;
                for _ in 0..reach {
                    let next = grid.neighbors(at)[side];
                    if next == NONE {
                        break;
                    }
                    at = next as usize;
                    top = top.max(flow.filled[at]);
                }
                top
            };
            let [a, b] = SIDES[step].map(bank);
            let rim = a.min(b);
            if rim > bed {
                level = level.max(bed + (rim - bed) / 2);
            }
        }
        let below = if to < OUT { fill[to as usize] } else { 0 };
        fill[i] = level.max(below);
    }
    fill
}

/// The blend of the fill levels of the 4 cells around a place, as a whole
/// number. `fill` has `m` by `m` cells in row order. `x` and `y` are in
/// cells, and a cell center is at a whole number. `stamp/rivers.wgsl` has the same
/// steps.
fn fill_at(fill: &[u16], m: usize, x: f64, y: f64) -> f64 {
    let last = (m - 1) as f64;
    let (x0, y0) = (x.floor(), y.floor());
    let at = |x: f64, y: f64| {
        let (x, y) = (x.clamp(0.0, last) as usize, y.clamp(0.0, last) as usize);
        f64::from(fill[y * m + x])
    };
    let cells = [
        at(x0, y0),
        at(x0 + 1.0, y0),
        at(x0, y0 + 1.0),
        at(x0 + 1.0, y0 + 1.0),
    ];
    blend(cells, x - x0, y - y0).round()
}

/// The path of the water from each land cell to the sea. A cell below sea
/// level is ocean, and it has no flow.
pub struct FlowMap {
    m: usize,
    /// The cell that takes the water of each land cell.
    receiver: Vec<u32>,
    /// The solid angle that drains through each land cell, in steradians.
    area: Vec<f32>,
    /// The level that the Deposit mode fills each cell to.
    fill: Vec<u16>,
    /// The level of each cell after the flood fills the pits.
    filled: Vec<u16>,
    /// The lake level of each cell, or 0 for no lake.
    lakes: Vec<u16>,
    elevation: Elevation,
}

impl FlowMap {
    /// A world with no way out or no land has no flow. In a range with no
    /// sea, the cells at level 0 are the ways out.
    pub fn new(heights: &CoarseHeights) -> FlowMap {
        FlowMap::with_lake_area(heights, LAKE_MIN_AREA)
    }

    /// The same as `new`, with lakes that cover `lake_area` steradians or
    /// more.
    pub fn with_lake_area(heights: &CoarseHeights, lake_area: f64) -> FlowMap {
        let grid = CubeGrid {
            m: heights.m,
            solid: solid_angles(heights.m),
        };
        let sea = outlet_level(heights.elevation);
        let flow = drain(&grid, &heights.levels, &[], sea);
        let fill = fill_levels(&grid, &heights.levels, &flow, RIVER_MIN_AREA);
        let lakes = lake_levels(&grid, &heights.levels, &flow.filled, sea, lake_area);
        FlowMap {
            m: heights.m,
            receiver: flow.receiver,
            area: flow.area,
            fill,
            filled: flow.filled,
            lakes,
            elevation: heights.elevation,
        }
    }

    /// The index of a cell in the lists of all cells. The faces follow each
    /// other, and each face has its cells in row order.
    pub fn index(&self, face: usize, x: usize, y: usize) -> usize {
        (face * self.m + y) * self.m + x
    }

    /// The cell that takes the water of a land cell. The receiver of a cell
    /// at the coast is an ocean cell.
    pub fn receiver(&self, face: usize, x: usize, y: usize) -> Option<(usize, usize, usize)> {
        let to = self.receiver[self.index(face, x, y)];
        (to != NONE).then(|| split(self.m, to as usize))
    }

    /// The solid angle that drains through a cell, in steradians. The area
    /// of an ocean cell is 0.
    pub fn area(&self, face: usize, x: usize, y: usize) -> f64 {
        f64::from(self.area[self.index(face, x, y)])
    }

    pub fn is_river(&self, face: usize, x: usize, y: usize) -> bool {
        self.area(face, x, y) >= RIVER_MIN_AREA
    }

    /// The index of the nearest river cell within `FLOW_REACH` cells of a
    /// direction, or else the index of its own cell.
    fn snap(&self, d: V3) -> usize {
        let m = self.m;
        let reach = FLOW_REACH * FRAC_PI_2 / m as f64;
        let steps = FLOW_REACH.ceil() as i64 + 1;
        let (face, x, y) = cell_at(m, d);
        let mut best: Option<(f64, usize)> = None;
        for dy in -steps..=steps {
            for dx in -steps..=steps {
                let (f, a, b) = cell_past_edge(m, face, x as i64 + dx, y as i64 + dy);
                let i = self.index(f, a, b);
                let far = angle(d, cell_dir(m, f, a, b));
                let nearer = best.is_none_or(|(near, _)| far < near);
                if f64::from(self.area[i]) >= RIVER_MIN_AREA && far <= reach && nearer {
                    best = Some((far, i));
                }
            }
        }
        best.map_or_else(|| self.index(face, x, y), |(_, i)| i)
    }

    /// The samples of a line of unit vectors, about every half cell, with
    /// each vertex: the direction, the fraction of the length of the line,
    /// and the snapped cell.
    fn line_samples(&self, line: &[V3]) -> Vec<(V3, f64, usize)> {
        let cell = FRAC_PI_2 / self.m as f64;
        let Some(&first) = line.first() else {
            return Vec::new();
        };
        let mut out = vec![(first, 0.0, self.snap(first))];
        let mut length = 0.0;
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let arc = angle(a, b);
            let n = (arc / (0.5 * cell)).ceil().max(1.0) as usize;
            for k in 1..=n {
                let t = k as f64 / n as f64;
                let d = if arc < 1e-9 {
                    b
                } else {
                    let s = arc.sin();
                    let d = add(
                        scale(a, ((1.0 - t) * arc).sin() / s),
                        scale(b, (t * arc).sin() / s),
                    );
                    normalize(d)
                };
                out.push((d, length + t * arc, self.snap(d)));
            }
            length += arc;
        }
        if length > 0.0 {
            out.iter_mut().for_each(|s| s.1 /= length);
        }
        out
    }

    /// The largest solid angle, in steradians, that drains through a line of
    /// unit vectors. The line has samples about every half cell. Each sample
    /// takes the area of the nearest river cell within `FLOW_REACH` cells,
    /// or else the area of its own cell.
    pub fn line_area(&self, line: &[V3]) -> f64 {
        (self.line_samples(line).iter())
            .map(|s| f64::from(self.area[s.2]))
            .fold(0.0, f64::max)
    }

    /// The cell before `to` on the path of the water from `from`, if the
    /// path reaches `to` in at most `steps` steps.
    fn reaches(&self, from: usize, to: usize, steps: usize) -> Option<usize> {
        let mut at = from;
        for _ in 0..steps {
            let next = self.receiver[at];
            if next == NONE {
                return None;
            }
            if next as usize == to {
                return Some(at);
            }
            at = next as usize;
        }
        None
    }

    /// True if the water from `from` comes into `to` as the smaller branch
    /// of a confluence, or if `to` is off the path of `from` and drains more.
    fn joins(&self, from: usize, to: usize) -> bool {
        let area = |i: usize| f64::from(self.area[i]);
        match self.reaches(from, to, JOIN_STEPS) {
            Some(before) => (neighbors(self.m, to).into_iter())
                .map(|n| n as usize)
                .filter(|&n| n != before && self.receiver[n] as usize == to)
                .any(|n| area(n) > area(before)),
            None => area(to) > area(from),
        }
    }

    /// The solid angle, in steradians, that drains through each sample of a
    /// line of unit vectors, about every half cell. The end nearer the
    /// largest area is downstream, and the area never gets smaller downstream. Where
    /// the line comes into a larger river near its downstream end, the area
    /// stays the area above that confluence.
    pub fn line_profile(&self, line: &[V3]) -> Vec<FlowSample> {
        let samples = self.line_samples(line);
        let n = samples.len();
        if n == 0 {
            return Vec::new();
        }
        let area = |i: usize| f64::from(self.area[samples[i].2]);
        // The downstream end is the end nearer the largest area. An end that
        // goes on into the sea drains nothing, so the areas at the ends alone
        // can point the wrong way.
        let most = (0..n).map(area).fold(0.0, f64::max);
        let at_most: Vec<f64> = (0..n)
            .filter(|&i| area(i) == most)
            .map(|i| samples[i].1)
            .collect();
        let middle = at_most.iter().sum::<f64>() / at_most.len().max(1) as f64;
        let down_last = if (middle - 0.5).abs() > 1e-9 {
            middle > 0.5
        } else {
            area(n - 1) >= area(0)
        };
        let order: Vec<usize> = if down_last {
            (0..n).collect()
        } else {
            (0..n).rev().collect()
        };
        let length: f64 = line.windows(2).map(|w| angle(w[0], w[1])).sum();
        let tail = JOIN_TAIL * FRAC_PI_2 / self.m as f64;
        let end = samples[order[n - 1]].1;
        let mut areas = vec![0.0; n];
        let mut most = 0.0f64;
        let mut cap: Option<f64> = None;
        let mut prev = samples[order[0]].2;
        for &i in &order {
            let cell = samples[i].2;
            let near_end = (end - samples[i].1).abs() * length <= tail;
            if cap.is_none() && cell != prev && near_end && self.joins(prev, cell) {
                cap = Some(most);
            }
            prev = cell;
            let a = cap.map_or(area(i), |c| area(i).min(c));
            most = most.max(a);
            areas[i] = most;
        }
        (samples.iter().zip(areas))
            .map(|(&(dir, along, _), area)| FlowSample { dir, along, area })
            .collect()
    }

    /// The lake level of a cell, or 0 for no lake. A cell beside a lake also
    /// has the level of the lake.
    pub fn lake(&self, face: usize, x: usize, y: usize) -> u16 {
        self.lakes[self.index(face, x, y)]
    }

    /// The number of cells along one side of a face.
    pub fn size(&self) -> usize {
        self.m
    }

    /// Each river cell: its index, the index of its receiver, and the solid
    /// angle that it drains.
    pub(crate) fn river_cells(&self) -> impl Iterator<Item = (usize, usize, f64)> + '_ {
        let cells = self.area.iter().zip(&self.receiver).enumerate();
        cells.filter_map(|(i, (&area, &to))| {
            let river = f64::from(area) >= RIVER_MIN_AREA && to != NONE;
            river.then_some((i, to as usize, f64::from(area)))
        })
    }

    /// The river cells as nodes, and the first ocean cell after each river.
    fn rivers(&self) -> Rivers {
        let dir = |i: usize| index_dir(self.m, i);
        Rivers::new(&self.receiver, &self.area, RIVER_MIN_AREA, dir, dir)
    }

    /// Draws each river into a channel map with 2 texels for each cell along
    /// one axis. The map also gets the lines of the channels. `world_km` is
    /// the radius of the world.
    pub fn channels(&self, world_km: f64) -> ChannelMap {
        let mut map = ChannelMap::empty(2 * self.m);
        map.fill.clone_from(&self.fill);
        map.lakes = bordered(self.m, &self.lakes);
        let mut rivers = self.rivers();
        rivers.smooth();
        for (k, &cell) in rivers.cells.iter().enumerate() {
            let flow = flow_byte(f64::from(self.area[cell as usize]));
            map.draw(rivers.curve(k), flow);
        }
        let curves = rivers.curves(
            &self.receiver,
            &self.area,
            &self.filled,
            normalize,
            world_km,
            self.elevation,
        );
        let straight = rivers.straightened(FJORD_STRAIGHT, |sum, _| normalize(sum));
        let straight = straight.with_points(&curves, normalize);
        map.straight_lines = ChannelLines::faces_narrow(straight, self.m);
        map.lines = ChannelLines::faces(curves, self.m, world_km);
        map
    }
}

/// The nodes of all rivers. The first nodes are the river cells. The nodes
/// after them are the ocean cells where the rivers end.
#[derive(Default)]
struct Rivers {
    /// The cell of each river node.
    cells: Vec<u32>,
    /// The place of each node, a unit vector.
    pos: Vec<V3>,
    /// The node that takes the water of each river node.
    down: Vec<u32>,
    /// The upstream node with the largest area, for each river node.
    donor: Vec<u32>,
}

impl Rivers {
    /// Makes a node for each cell that drains `min_area` or more. `place`
    /// gives the place of a cell. `outside` gives the place where the water
    /// of a cell goes past the end of the grid.
    fn new(
        receiver: &[u32],
        area: &[f32],
        min_area: f64,
        place: impl Fn(usize) -> V3,
        outside: impl Fn(usize) -> V3,
    ) -> Rivers {
        let mut rivers = Rivers::default();
        // The node of each river cell.
        let mut node = vec![NONE; area.len()];
        for i in (0..area.len()).filter(|&i| f64::from(area[i]) >= min_area) {
            node[i] = rivers.cells.len() as u32;
            rivers.cells.push(i as u32);
            rivers.pos.push(place(i));
        }
        let count = rivers.cells.len();
        rivers.down = vec![NONE; count];
        rivers.donor = vec![NONE; count];
        for k in 0..count {
            let cell = rivers.cells[k] as usize;
            let to = receiver[cell];
            if to == OUT || node[to as usize] == NONE {
                // The river ends here, in the ocean or at the end of the
                // grid. The end gets a node that has no cell.
                rivers.down[k] = rivers.pos.len() as u32;
                rivers.pos.push(if to == OUT {
                    outside(cell)
                } else {
                    place(to as usize)
                });
                continue;
            }
            let down = node[to as usize] as usize;
            rivers.down[k] = down as u32;
            let area = |k: usize| area[rivers.cells[k] as usize];
            let donor = rivers.donor[down];
            if donor == NONE || area(k) > area(donor as usize) {
                rivers.donor[down] = k as u32;
            }
        }
        rivers
    }

    /// Moves each node toward the nodes before and after it, on the sphere.
    /// The first node and the last node of a river stay in place.
    fn smooth(&mut self) {
        self.smooth_with(normalize);
    }

    /// The same as `smooth`, for nodes on a plane.
    fn smooth_flat(&mut self) {
        self.smooth_with(|sum| scale(sum, 0.25));
    }

    /// `fit` makes a node from the sum of 4 nodes.
    fn smooth_with(&mut self, fit: impl Fn(V3) -> V3) {
        for _ in 0..SMOOTH_PASSES {
            let old = self.pos.clone();
            for k in 0..self.cells.len() {
                if self.donor[k] == NONE {
                    continue;
                }
                let ends = add(old[self.down[k] as usize], old[self.donor[k] as usize]);
                self.pos[k] = fit(add(scale(old[k], 2.0), ends));
            }
        }
    }

    /// The rivers with each river node at a mean of the nodes of its river
    /// within `reach` downstream and up the main stem. The weight of a node
    /// falls from 1 to 0 at the reach, along the river. The reach is the
    /// same on both sides of a node, so the first and the last node of a
    /// river stay. `fit` makes a place from the sum of the weighted places
    /// and the sum of the weights. A tributary ends at the new place of the
    /// node that it joins.
    fn straightened(&self, reach: f64, fit: impl Fn(V3, f64) -> V3) -> Rivers {
        let count = self.cells.len();
        // The places along the river from node `k`, with their distances
        // along the river, out to `reach`, and the length of the river past
        // `k` if it is shorter than the reach.
        let walk = |k: usize, next: &dyn Fn(usize) -> Option<usize>| {
            let (mut at, mut along, mut nodes) = (k, 0.0, Vec::new());
            while let Some(to) = next(at) {
                along += length(add(self.pos[to], scale(self.pos[at], -1.0)));
                nodes.push((along, self.pos[to]));
                if along >= reach {
                    return (nodes, reach);
                }
                at = to;
            }
            (nodes, along)
        };
        let down = |k: usize| (k < count).then(|| self.down[k] as usize);
        let up = |k: usize| match self.donor[k] {
            NONE => None,
            donor => Some(donor as usize),
        };
        let mut pos = self.pos.clone();
        for (k, place) in pos.iter_mut().enumerate().take(count) {
            let (below, low) = walk(k, &down);
            let (above, high) = walk(k, &up);
            let r = low.min(high);
            if r <= 0.0 {
                continue;
            }
            let (mut sum, mut total) = (self.pos[k], 1.0);
            for &(along, p) in below.iter().chain(&above) {
                if along < r {
                    let w = 1.0 - along / r;
                    sum = add(sum, scale(p, w));
                    total += w;
                }
            }
            *place = fit(sum, total);
        }
        Rivers {
            cells: self.cells.clone(),
            pos,
            down: self.down.clone(),
            donor: self.donor.clone(),
        }
    }

    /// The curves with the points of the curves of these rivers. `dir` gives
    /// the direction of a place of a node. The other values stay.
    fn with_points(&self, curves: &[ChannelCurve], dir: impl Fn(V3) -> V3) -> Vec<ChannelCurve> {
        let each = curves.iter().enumerate().map(|(k, curve)| ChannelCurve {
            points: self.curve(k).map(&dir),
            ..*curve
        });
        each.collect()
    }

    /// The start, the middle, and the end of the curve of a river node. The
    /// curve goes from halfway to the node before it, to halfway to the node
    /// after it, and it bends at the node. Thus a river has no sharp corner
    /// at a node. A river starts at its first node. A river that ends, or
    /// that goes into a larger river, ends at the node after it.
    fn curve(&self, k: usize) -> [V3; 3] {
        let half = |a: V3, b: V3| scale(add(a, b), 0.5);
        let (at, down) = (self.pos[k], self.down[k] as usize);
        let start = match self.donor[k] {
            NONE => at,
            donor => half(self.pos[donor as usize], at),
        };
        let joins = down < self.cells.len() && self.donor[down] as usize == k;
        let end = if joins {
            half(at, self.pos[down])
        } else {
            self.pos[down]
        };
        [start, half(half(start, end), at), end]
    }

    /// The curve of each river node for the channels. `dir` gives the
    /// direction of a place of a node. A curve has the values of its node at
    /// its middle, and the mean of the values of the node and the next node
    /// at a joint, so the values do not jump along a river.
    fn curves(
        &self,
        receiver: &[u32],
        area: &[f32],
        filled: &[u16],
        dir: impl Fn(V3) -> V3,
        world_km: f64,
        elevation: Elevation,
    ) -> Vec<ChannelCurve> {
        let count = self.cells.len();
        let dirs: Vec<V3> = self.pos.iter().map(|&p| dir(p)).collect();
        let cell = |k: usize| self.cells[k] as usize;
        let level = |k: usize| f64::from(filled[cell(k)]);
        let area_of = |k: usize| f64::from(area[cell(k)]);
        // The level of the place after node `k`. Water that leaves the grid
        // keeps the level of its node. An ocean is at the highest level of
        // sea, and a way out in a range with no sea is at level 0.
        let ocean = f64::from(elevation.sea_level().saturating_sub(1));
        let after = |k: usize| match self.down[k] as usize {
            down if down < count => level(down),
            _ if receiver[cell(k)] == OUT => level(k),
            _ => ocean,
        };
        // The slope at each node, over 2 nodes up and 2 nodes down.
        let plains: Vec<f64> = (0..count)
            .map(|k| {
                let (mut up, mut length) = (k, 0.0);
                for _ in 0..2 {
                    let donor = self.donor[up];
                    if donor == NONE {
                        break;
                    }
                    length += angle(dirs[up], dirs[donor as usize]);
                    up = donor as usize;
                }
                let (mut down, mut low) = (k, level(k));
                for _ in 0..2 {
                    let next = self.down[down] as usize;
                    length += angle(dirs[down], dirs[next]);
                    low = after(down);
                    if next >= count {
                        break;
                    }
                    down = next;
                }
                let drop = (level(up) - low) * elevation.meters_per_level();
                let slope = if length > 0.0 {
                    drop / (length * world_km * 1000.0)
                } else {
                    0.0
                };
                plain_factor(area_of(k), slope, world_km)
            })
            .collect();
        let values = |k: usize| [level(k), area_of(k), plains[k]];
        self.curves_of(dir, values, after)
    }

    /// `ChannelCurve::chance` of each river node.
    fn chances(&self, dir: impl Fn(V3) -> V3) -> Vec<f64> {
        let count = self.cells.len();
        let noise = |place: V3| noise3x(dir(place).map(|c| c / CHANCE_SCALE), CHANCE_SEED);
        let mut chances = vec![f64::NAN; count];
        let mut way = Vec::new();
        for k in 0..count {
            // Down to a node with a chance or to the end of the river.
            let mut at = k;
            while chances[at].is_nan() {
                way.push(at);
                match self.down[at] as usize {
                    down if down < count => at = down,
                    _ => break,
                }
            }
            while let Some(at) = way.pop() {
                let down = self.down[at] as usize;
                chances[at] = if down >= count {
                    noise(self.pos[down])
                } else if self.donor[down] as usize == at {
                    chances[down]
                } else {
                    chances[down] - CHANCE_DROP * noise(self.pos[down]).abs()
                };
            }
        }
        chances
    }

    /// The curve of each river node. `values` gives the level, the area,
    /// and the plain part of a node. `after` gives the level at the end of a
    /// node that is not the donor of the node after it.
    fn curves_of(
        &self,
        dir: impl Fn(V3) -> V3,
        values: impl Fn(usize) -> [f64; 3],
        after: impl Fn(usize) -> f64,
    ) -> Vec<ChannelCurve> {
        let count = self.cells.len();
        let mean = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|i| 0.5 * (a[i] + b[i]));
        let chances = self.chances(&dir);
        (0..count)
            .map(|k| {
                let [a, b, c] = self.curve(k);
                let here = values(k);
                let start = match self.donor[k] {
                    NONE => here,
                    donor => mean(values(donor as usize), here),
                };
                let down = self.down[k] as usize;
                let end = if down < count && self.donor[down] as usize == k {
                    mean(here, values(down))
                } else {
                    [after(k), here[1], here[2]]
                };
                ChannelCurve {
                    points: [dir(a), dir(b), dir(c)],
                    levels: [start[0], here[0], end[0]],
                    areas: [start[1], here[1], end[1]],
                    plains: [start[2], here[2], end[2]],
                    chance: chances[k],
                }
            })
            .collect()
    }
}

fn flow_byte(area: f64) -> u8 {
    size_byte(area / RIVER_MIN_AREA)
}

/// The flow byte of a river that drains `ratio` times the smallest area of a
/// river.
fn size_byte(ratio: f64) -> u8 {
    (255.0 * ratio.log2() / RIVER_OCTAVES)
        .round()
        .clamp(1.0, 255.0) as u8
}

/// The size of the features of the noise that gives a river its chance of an
/// inlet, in radians. Two rivers side by side have different chances.
const CHANCE_SCALE: f64 = 0.007;
const CHANCE_SEED: u32 = 0x21c6_90b5;
/// The most that the chance of a tributary is below that of its river.
const CHANCE_DROP: f64 = 0.6;

/// The number of bytes in a channel texel.
const TEXEL: usize = 4;

/// A channel texel with no river near.
const EMPTY: [u8; TEXEL] = [255, 0, 255, 0];

/// The depth of the valley of a river at a place, from 0 to 1. `distance` is
/// the distance to the river in channel texels. `flow` is the size of the
/// river from 0 to 255. A large river has a wide and deep valley.
/// `stamp/rivers.wgsl` has the same steps.
pub fn valley_depth(distance: f64, flow: f64) -> f64 {
    if flow <= 0.0 {
        return 0.0;
    }
    let size = flow / 255.0;
    let k = (distance / (1.5 + 4.5 * size)).clamp(0.0, 1.0);
    (1.0 - k * k * (3.0 - 2.0 * k)) * (0.25 + 0.75 * size)
}

/// The depth of the valley for each size byte and each distance byte. The
/// place of a pair is 256 times the size byte plus the distance byte.
static DEPTHS: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let depth = |i: usize| valley_depth((i & 255) as f64 / CHANNEL_SCALE, (i >> 8) as f64);
    (0..1 << 16).map(|i| depth(i) as f32).collect()
});

/// The depth of the valley at a place with the 4 bytes of a channel texel,
/// after a blend.
fn deepest(texel: [f64; TEXEL]) -> f64 {
    valley_depth(texel[2] / CHANNEL_SCALE, texel[3])
}

/// The largest distance from a river that changes the height of a ridge, in
/// channel texels. A place with no river near is at this distance.
pub const RIDGE_REACH: f64 = CHANNEL_REACH;

/// The height of the ridge at a place with the 4 bytes of a channel texel,
/// after a blend, from 0 to 1. The height grows with the distance to the
/// nearest river. `stamp/rivers.wgsl` has the same steps.
fn ridge_height(texel: [f64; TEXEL]) -> f64 {
    texel[0] / 255.0
}

/// The blend of the 4 bytes of 4 texels.
fn blend_texels(texels: [[u8; TEXEL]; 4], tx: f64, ty: f64) -> [f64; TEXEL] {
    std::array::from_fn(|i| blend(texels.map(|texel| f64::from(texel[i])), tx, ty))
}

/// Draws two straight parts of a river, through 3 points, into a square of
/// channel texels with `size` texels along one side. The first two bytes of
/// a texel keep the nearest river, for its line. The last two bytes keep the
/// river with the deepest valley at the texel.
fn draw_curve(data: &mut [u8], size: usize, points: [(f64, f64); 3], flow: u8) {
    let last = (size - 1) as f64;
    let [xs, ys] = [0, 1].map(|axis| points.map(|p| if axis == 0 { p.0 } else { p.1 }));
    let from = |c: [f64; 3]| (c[0].min(c[1]).min(c[2]) - CHANNEL_REACH).ceil().max(0.0);
    let to = |c: [f64; 3]| (c[0].max(c[1]).max(c[2]) + CHANNEL_REACH).floor().min(last);
    let (x0, x1, y0, y1) = (from(xs), to(xs), from(ys), to(ys));
    if x0 > x1 || y0 > y1 {
        return;
    }
    // The start of each straight part, its direction, and 1 divided by the
    // square of its length.
    let parts = [0, 1].map(|i| {
        let ((ax, ay), (bx, by)) = (points[i], points[i + 1]);
        let (dx, dy) = (bx - ax, by - ay);
        let length_sq = dx * dx + dy * dy;
        let inverse = if length_sq > 0.0 {
            1.0 / length_sq
        } else {
            0.0
        };
        (ax, ay, dx, dy, inverse)
    });
    let depths = &*DEPTHS;
    for y in y0 as usize..=y1 as usize {
        for x in x0 as usize..=x1 as usize {
            let to_part = |(ax, ay, dx, dy, inverse): (f64, f64, f64, f64, f64)| {
                let (px, py) = (x as f64 - ax, y as f64 - ay);
                let t = ((px * dx + py * dy) * inverse).clamp(0.0, 1.0);
                let (qx, qy) = (px - t * dx, py - t * dy);
                qx * qx + qy * qy
            };
            let distance_sq = to_part(parts[0]).min(to_part(parts[1]));
            if distance_sq >= CHANNEL_REACH * CHANNEL_REACH {
                continue;
            }
            let byte = (distance_sq.sqrt() * CHANNEL_SCALE).round();
            if byte >= 255.0 {
                continue;
            }
            let byte = byte as u8;
            let at = (y * size + x) * TEXEL;
            let (old, deep) = data[at..at + TEXEL].split_at_mut(2);
            if byte < old[0] || (byte == old[0] && flow > old[1]) {
                old.copy_from_slice(&[byte, flow]);
            }
            // Where two valleys have one depth, the nearest river comes
            // first.
            let depth = |byte: u8, flow: u8| depths[usize::from(flow) << 8 | usize::from(byte)];
            let (new, was) = (depth(byte, flow), depth(deep[0], deep[1]));
            if new > was || (new == was && byte < deep[0]) {
                deep.copy_from_slice(&[byte, flow]);
            }
        }
    }
}

/// The same as `draw_curve`, for one straight part from `a` to `b`.
#[cfg(test)]
fn draw_line(data: &mut [u8], size: usize, a: (f64, f64), b: (f64, f64), flow: u8) {
    draw_curve(data, size, [a, b, b], flow);
}

/// The blend of 4 values around a place. `tx` and `ty` are the place from
/// the first value to the others, from 0 to 1. `stamp/rivers.wgsl` has the same
/// steps.
fn blend(values: [f64; 4], tx: f64, ty: f64) -> f64 {
    let [a, b, c, d] = values;
    let (top, bottom) = (a * (1.0 - tx) + b * tx, c * (1.0 - tx) + d * tx);
    top * (1.0 - ty) + bottom * ty
}

/// The rivers as a texture. Each texel has two pairs of bytes. The first
/// byte of a pair is the distance to a river in channel texels, times
/// `CHANNEL_SCALE`. The second byte is the size of that river from 1 to 255,
/// or 0 if no river is near. A pair with no river near holds 255 and 0. The
/// first pair is the nearest river, for the lines of the rivers. The second
/// pair is the river with the deepest valley at the texel.
///
/// The map also holds the fill level of each cell of the flow, for the
/// Deposit mode, and the lake level of each cell. A cell is 2 texels wide.
pub struct ChannelMap {
    size: usize,
    data: Vec<u8>,
    fill: Vec<u16>,
    /// The lake levels, with a border of one cell from the faces next to
    /// each face.
    lakes: Vec<u16>,
    lines: ChannelLines,
    /// The lines along straightened rivers, for the fjords.
    straight_lines: ChannelLines,
}

impl ChannelMap {
    /// A map with no rivers, with `size` by `size` texels on each face.
    pub fn empty(size: usize) -> ChannelMap {
        assert!(size > 0, "the size must not be zero");
        let cells = size.div_ceil(2);
        ChannelMap {
            size,
            data: EMPTY.repeat(FACES * size * size),
            fill: vec![0; FACES * cells * cells],
            lakes: vec![0; FACES * (cells + 2) * (cells + 2)],
            lines: ChannelLines::empty(),
            straight_lines: ChannelLines::empty(),
        }
    }

    /// The lines of the channels that the Carve mode cuts.
    pub fn lines(&self) -> &ChannelLines {
        &self.lines
    }

    /// The lines along the rivers straightened over `FJORD_STRAIGHT_KM`,
    /// which the fjords follow. They have the bins of `lines`, as in
    /// `ChannelLines::faces_narrow`.
    pub fn straight_lines(&self) -> &ChannelLines {
        &self.straight_lines
    }

    /// The map with no straightened lines.
    #[cfg(test)]
    pub(crate) fn without_straight_lines(mut self) -> ChannelMap {
        self.straight_lines = ChannelLines::empty();
        self
    }

    /// The size for a heightmap with `face_size` texels along one side of a
    /// face.
    pub fn size_for(face_size: usize) -> usize {
        2 * CoarseHeights::size_for(face_size)
    }

    /// The number of texels along one side of a face.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The 4 bytes of each texel, face by face, in row order.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The fill level of each cell, face by face, in row order. A face has
    /// `size().div_ceil(2)` cells along one side.
    pub fn fills(&self) -> &[u16] {
        &self.fill
    }

    /// The level that the Deposit mode fills the ground to at a place, as a
    /// whole number. `u` and `v` are as in `valley`. The level is a blend of
    /// the 4 cells around the place. A level below the ground is no fill.
    pub fn fill_level(&self, face: usize, u: f64, v: f64) -> f64 {
        let m = self.size.div_ceil(2);
        let cells = &self.fill[face * m * m..(face + 1) * m * m];
        fill_at(cells, m, u / 2.0 - 0.25, v / 2.0 - 0.25)
    }

    /// The lake level of each cell, or 0 for no lake, face by face, in row
    /// order. A face has `size().div_ceil(2) + 2` cells along one side: its
    /// own cells, and a border of one cell from the faces next to it.
    pub fn lakes(&self) -> &[u16] {
        &self.lakes
    }

    /// The number of texture layers after the faces that hold the lakes.
    /// The layers hold the lake levels of `lakes` in order, two levels in
    /// each texel of 4 bytes, each level with its low byte first.
    pub fn lake_layers(&self) -> usize {
        let texels = self.lakes.len().div_ceil(2);
        texels.div_ceil(self.size * self.size)
    }

    /// The bytes of the layers of `lake_layers`.
    pub fn lake_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![0; self.lake_layers() * self.size * self.size * TEXEL];
        for (i, level) in self.lakes.iter().enumerate() {
            bytes[2 * i..2 * i + 2].copy_from_slice(&level.to_le_bytes());
        }
        bytes
    }

    pub fn has_lakes(&self) -> bool {
        self.lakes.iter().any(|&level| level > 0)
    }

    /// The lake level at a direction, or 0 for no lake. The level is a blend
    /// of the 4 cells around the place, so the shore is where the ground
    /// rises above it.
    pub fn lake_level(&self, d: V3) -> f64 {
        let m = self.size.div_ceil(2);
        let (face, a, b) = face_of(d);
        let cell = |a: f64| (warp(a) + 1.0) * 0.5 * m as f64 - 0.5;
        lake_at(&self.lakes, m, face, cell(a), cell(b))
    }

    /// The pair of a texel for the lines of the rivers.
    pub fn texel(&self, face: usize, x: usize, y: usize) -> [u8; 2] {
        let [distance, flow, ..] = self.pairs(face, x, y);
        [distance, flow]
    }

    fn pairs(&self, face: usize, x: usize, y: usize) -> [u8; TEXEL] {
        let at = ((face * self.size + y) * self.size + x) * TEXEL;
        std::array::from_fn(|i| self.data[at + i])
    }

    /// The 4 texels around a place, and the place from the first texel to
    /// the others.
    fn around(&self, face: usize, u: f64, v: f64) -> ([[u8; TEXEL]; 4], f64, f64) {
        let last = (self.size - 1) as f64;
        let (x0, y0) = (u.floor(), v.floor());
        let at = |x: f64, y: f64| {
            self.pairs(
                face,
                x.clamp(0.0, last) as usize,
                y.clamp(0.0, last) as usize,
            )
        };
        let texels = [
            at(x0, y0),
            at(x0 + 1.0, y0),
            at(x0, y0 + 1.0),
            at(x0 + 1.0, y0 + 1.0),
        ];
        (texels, u - x0, v - y0)
    }

    /// The depth of the deepest valley at a place, from 0 to 1. `u` and `v`
    /// are in channel texels, and a texel center is at a whole number. The
    /// bytes are a blend of the 4 texels around the place, so a small change
    /// of the place gives a small change of the depth. `stamp/rivers.wgsl` has the
    /// same steps.
    pub fn valley(&self, face: usize, u: f64, v: f64) -> f64 {
        let (texels, tx, ty) = self.around(face, u, v);
        deepest(blend_texels(texels, tx, ty))
    }

    /// The height of the ridge at a place, from 0 on a river to 1 at
    /// `RIDGE_REACH` from each river. `u` and `v` are as in `valley`.
    pub fn ridge(&self, face: usize, u: f64, v: f64) -> f64 {
        let (texels, tx, ty) = self.around(face, u, v);
        ridge_height(blend_texels(texels, tx, ty))
    }

    /// The distance to the nearest river in channel texels, and the size of
    /// the river. `u` and `v` are in channel texels, and a texel center is at
    /// a whole number. The distance is a blend of the 4 texels around the
    /// place. The size is the largest of the 4.
    pub fn sample(&self, face: usize, u: f64, v: f64) -> (f64, u8) {
        let ([a, b, c, d], tx, ty) = self.around(face, u, v);
        let distances = [a, b, c, d].map(|texel| f64::from(texel[0]));
        let distance = blend(distances, tx, ty) / CHANNEL_SCALE;
        (distance, a[1].max(b[1]).max(c[1]).max(d[1]))
    }

    /// The same as `sample`, at a direction.
    pub fn at(&self, d: V3) -> (f64, u8) {
        let (face, a, b) = face_of(d);
        let texel = |a: f64| (warp(a) + 1.0) * 0.5 * self.size as f64 - 0.5;
        self.sample(face, texel(a), texel(b))
    }

    pub fn has_rivers(&self) -> bool {
        let texels = self.data.as_chunks::<TEXEL>().0;
        texels.iter().any(|texel| texel[1] > 0)
    }

    /// Draws the curve of a river node on each face that it is near. On a
    /// face, the curve is two straight lines in the texel grid, and the grid
    /// continues past the face edges.
    fn draw(&mut self, curve: [V3; 3], flow: u8) {
        let k = self.size as f64;
        for face in 0..FACES {
            let axis = face / 2;
            let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
            let project = |d: V3| {
                let depth = d[axis] * sign;
                let texel = |a: f64| (warp(a / depth) + 1.0) * 0.5 * k - 0.5;
                // A place within reach of the face has more depth than this.
                (depth > 0.2).then(|| (texel(d[(axis + 1) % 3]), texel(d[(axis + 2) % 3])))
            };
            let [Some(a), Some(b), Some(c)] = curve.map(project) else {
                continue;
            };
            let texels = self.size * self.size * TEXEL;
            let data = &mut self.data[face * texels..(face + 1) * texels];
            draw_curve(data, self.size, [a, b, c], flow);
        }
    }
}

/// The channel map of the rivers on `heights`. `world_km` is the radius of
/// the world.
pub fn channel_map(heights: &CoarseHeights, world_km: f64) -> ChannelMap {
    FlowMap::new(heights).channels(world_km)
}

/// The curves of the rivers of a flow on the cells of all faces, with `m`
/// cells along one side of a face, for the erode brush. The level of a curve
/// is the drop of its cells, and a curve has no floodplain. A river cell
/// drains `min_area` or more. Only the curves with a drop are kept.
pub(crate) fn drop_curves(
    m: usize,
    receiver: &[u32],
    area: &[f32],
    min_area: f64,
    drops: &[u16],
) -> Vec<ChannelCurve> {
    let dir = |i: usize| index_dir(m, i);
    let mut rivers = Rivers::new(receiver, area, min_area, dir, dir);
    rivers.smooth();
    let count = rivers.cells.len();
    let drop = |k: usize| f64::from(drops[rivers.cells[k] as usize]);
    let values = |k: usize| [drop(k), f64::from(area[rivers.cells[k] as usize]), 0.0];
    let after = |k: usize| match rivers.down[k] as usize {
        down if down < count => drop(down),
        _ => drop(k),
    };
    let mut curves = rivers.curves_of(normalize, values, after);
    curves.retain(|curve| curve.levels.iter().any(|&level| level > 0.0));
    curves
}

/// The curves of the rivers of a flow on the cells of a window. The level of
/// a curve is the level of its cells in `levels`, and a curve has no
/// floodplain. A river cell drains `min_area` or more in `area`.
pub(crate) fn level_curves(
    window: &Window,
    receiver: &[u32],
    area: &[f32],
    min_area: f64,
    levels: &[f64],
) -> Vec<ChannelCurve> {
    let dir = |i: usize| window.cell_dir(i % window.cells, i / window.cells);
    let mut rivers = Rivers::new(receiver, area, min_area, dir, dir);
    rivers.smooth();
    let count = rivers.cells.len();
    let level = |k: usize| levels[rivers.cells[k] as usize];
    let values = |k: usize| [level(k), f64::from(area[rivers.cells[k] as usize]), 0.0];
    let after = |k: usize| match rivers.down[k] as usize {
        down if down < count => level(down),
        _ => level(k),
    };
    rivers.curves_of(normalize, values, after)
}

/// A square of cells on the texel grid of one face. The grid continues past
/// the face edges, as it does in `Heightmap::get`, so the window can cover a
/// part of the next face. A cell is at a fixed place on the sphere: two
/// windows on one face with one cell size share the cells where they overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// The face that gives the texel grid.
    pub face: usize,
    /// The first texel of the window on that face. Each number is a multiple
    /// of `cell`. It can be less than 0, and the window can end past the face
    /// edge, by less than half a face.
    pub x0: i64,
    pub y0: i64,
    /// The number of texels along one side of a cell, a power of two.
    pub cell: usize,
    /// The number of cells along one side of the window.
    pub cells: usize,
    /// The number of texels along one side of a face of the heightmap.
    pub face_size: usize,
}

impl Window {
    /// The window around a direction, on the face of that direction.
    pub fn centered(d: V3, face_size: usize, cell: usize, cells: usize) -> Window {
        assert!(cell.is_power_of_two() && cells > 0, "the window sizes");
        let (face, a, b) = face_of(d);
        let half = (cells / 2) as i64;
        let first = |a: f64| {
            let texel = (warp(a) + 1.0) * 0.5 * face_size as f64;
            ((texel / cell as f64).floor() as i64 - half) * cell as i64
        };
        Window {
            face,
            x0: first(a),
            y0: first(b),
            cell,
            cells,
            face_size,
        }
    }

    /// The equal-angle coordinate of a place along one axis. `p` is in cells
    /// from the first cell, and `first` is `x0` or `y0`.
    pub(crate) fn angle_at(&self, first: i64, p: f64) -> f64 {
        (first as f64 + p * self.cell as f64) / self.face_size as f64 * 2.0 - 1.0
    }

    /// The direction of a place in the window. `u` and `v` are in cells, and
    /// the center of the first cell is at 0.5.
    pub fn dir(&self, u: f64, v: f64) -> V3 {
        let flat = |first: i64, p: f64| unwarp(self.angle_at(first, p).clamp(-1.99, 1.99));
        face_dir(self.face, flat(self.x0, u), flat(self.y0, v))
    }

    /// The direction of the center of a cell.
    pub fn cell_dir(&self, x: usize, y: usize) -> V3 {
        self.dir(x as f64 + 0.5, y as f64 + 0.5)
    }

    /// The place of a direction in cells. The inverse of `dir`. The place can
    /// be outside the window. A direction too far from the face has no place.
    pub fn place(&self, d: V3) -> Option<(f64, f64)> {
        let axis = self.face / 2;
        let sign = if self.face.is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let depth = d[axis] * sign;
        if depth <= 0.2 {
            return None;
        }
        let cells = |a: f64, first: i64| {
            let texel = (warp(a / depth) + 1.0) * 0.5 * self.face_size as f64;
            (texel - first as f64) / self.cell as f64
        };
        Some((
            cells(d[(axis + 1) % 3], self.x0),
            cells(d[(axis + 2) % 3], self.y0),
        ))
    }

    /// The cell that holds a direction.
    pub fn cell_at(&self, d: V3) -> Option<(usize, usize)> {
        let (u, v) = self.place(d)?;
        let inside = |p: f64| p >= 0.0 && p < self.cells as f64;
        (inside(u) && inside(v)).then_some((u as usize, v as usize))
    }

    /// The solid angle of a cell, in steradians.
    pub fn cell_solid_angle(&self, x: usize, y: usize) -> f64 {
        let flat = |first: i64, i: usize| unwarp(self.angle_at(first, i as f64 + 0.5));
        let (fu, fv) = (flat(self.x0, x), flat(self.y0, y));
        let step =
            |f: f64| (1.0 + f * f) * FRAC_PI_4 * 2.0 * self.cell as f64 / self.face_size as f64;
        let r = 1.0 + fu * fu + fv * fv;
        step(fu) * step(fv) / (r * r.sqrt())
    }

    /// The number of channel texels along one side of the window.
    pub fn channels(&self) -> usize {
        2 * self.cells
    }

    /// The place of a heightmap texel of the window face in channel texels.
    /// A texel center of the channels is at a whole number. The result is
    /// exact.
    pub fn channel_of_texel(&self, x: i64, y: i64) -> (f64, f64) {
        let at = |x: i64, first: i64| ((x - first) as f64 + 0.5) * 2.0 / self.cell as f64 - 0.5;
        (at(x, self.x0), at(y, self.y0))
    }

    /// The place of a direction in channel texels.
    pub fn channel_of_dir(&self, d: V3) -> Option<(f64, f64)> {
        let (u, v) = self.place(d)?;
        Some((2.0 * u - 0.5, 2.0 * v - 0.5))
    }

    /// Whether a place in channel texels is far enough from the sides of the
    /// window for a sure distance to the nearest river.
    pub fn covers(&self, u: f64, v: f64) -> bool {
        let last = (self.channels() - 1) as f64 - WINDOW_MARGIN;
        u >= WINDOW_MARGIN && v >= WINDOW_MARGIN && u <= last && v <= last
    }
}

impl Window {
    /// The smallest area that a river cell of the window drains, in
    /// steradians.
    pub(crate) fn river_min_area(&self) -> f64 {
        let count = self.cells * self.cells;
        let solid: f64 = (0..count).map(|i| self.solid_angle(i)).sum();
        RIVER_MIN_CELLS * solid / count as f64
    }

    /// The cell of the window that takes water from outside. The water
    /// goes from the direction `from` to the direction `to`. Water that
    /// starts in the window or ends outside it has no cell.
    pub(crate) fn entry(&self, from: V3, to: V3) -> Option<usize> {
        if self.cell_at(from).is_some() {
            return None;
        }
        let (x, y) = self.cell_at(to)?;
        Some(y * self.cells + x)
    }

    /// The water of the rivers of `global` that come into the window: a cell
    /// of the window and a solid angle.
    pub(crate) fn inflow(&self, global: &FlowMap) -> Vec<(usize, f64)> {
        let dir = |i: usize| index_dir(global.m, i);
        // A river that comes in keeps the area that it drains outside.
        let rivers = global.river_cells();
        let enters = rivers.filter_map(|(from, to, area)| {
            let cell = self.entry(dir(from), dir(to))?;
            Some((cell, area))
        });
        enters.collect()
    }
}

/// The neighbors of a cell on a rectangle of cells.
pub(crate) fn box_neighbors(width: usize, height: usize, i: usize) -> [u32; 8] {
    // A division of 32 bits takes less time than one of 64 bits.
    let (cell, w, h) = (i as u32, width as u32, height as u32);
    let (x, y) = (cell % w, cell / w);
    if x > 0 && y > 0 && x + 1 < w && y + 1 < h {
        return STEPS.map(|(dx, dy)| cell.wrapping_add((dx + dy * i64::from(w)) as u32));
    }
    STEPS.map(|(dx, dy)| {
        let (x, y) = (i64::from(x) + dx, i64::from(y) + dy);
        if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
            return NONE;
        }
        (y * i64::from(w) + x) as u32
    })
}

impl Grid for Window {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        box_neighbors(self.cells, self.cells, i)
    }

    /// The key comes from the place of the cell on the face.
    fn key(&self, i: usize) -> u32 {
        let cell = self.cell as i64;
        let x = self.x0.div_euclid(cell) + (i % self.cells) as i64;
        let y = self.y0.div_euclid(cell) + (i / self.cells) as i64;
        let grid = (self.face as u32) << 8 | self.cell.trailing_zeros();
        mix(mix(mix(grid) ^ x as u32) ^ y as u32)
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.cell_solid_angle(i % self.cells, i / self.cells)
    }
}

/// The tiles of one row of texels of a face.
struct FaceRow<'a> {
    tiles: Vec<Option<&'a [u16]>>,
    tile: usize,
    /// The first texel of the row in a tile.
    start: usize,
    base: u16,
}

impl FaceRow<'_> {
    fn new(map: &Heightmap, face: usize, y: usize) -> FaceRow<'_> {
        let tile = map.tile_size();
        let per_side = map.face_size().div_ceil(tile);
        let first = (face * per_side + y / tile) * per_side;
        FaceRow {
            tiles: (first..first + per_side).map(|i| map.tile(i)).collect(),
            tile,
            start: (y % tile) * tile,
            base: map.base(),
        }
    }

    fn get(&self, x: usize) -> u16 {
        match self.tiles[x / self.tile] {
            Some(tile) => tile[self.start + x % self.tile],
            None => self.base,
        }
    }
}

/// The levels of the cells of a window.
#[derive(Clone)]
pub struct WindowHeights {
    pub(crate) window: Window,
    /// The cells in row order.
    pub(crate) levels: Vec<u16>,
    /// The elevation range of the levels.
    pub(crate) elevation: Elevation,
}

impl WindowHeights {
    /// Reads the heightmap. A cell of more than one texel holds the mean of
    /// 4 of its texels.
    pub fn new(map: &Heightmap, window: Window) -> WindowHeights {
        assert_eq!(map.face_size(), window.face_size, "the face size");
        let cell = window.cell as i64;
        let face = window.face;
        let n = map.face_size() as i64;
        let cells = window.cells as i64;
        let row = |y: i64| {
            (0..n)
                .contains(&y)
                .then(|| FaceRow::new(map, face, y as usize))
        };
        let at = |row: &Option<FaceRow>, x: i64, y: i64| match row {
            Some(row) if (0..n).contains(&x) => row.get(x as usize),
            _ => map.get(face, x, y),
        };
        let read = |cy: i64, levels: &mut Vec<u16>| {
            let y = window.y0 + cy * cell;
            if cell == 1 {
                // The part of the row on the face is one read.
                let (x0, x1) = (window.x0.clamp(0, n), (window.x0 + cells).clamp(0, n));
                if !(0..n).contains(&y) || x0 == x1 {
                    levels.extend((0..cells).map(|cx| map.get(face, window.x0 + cx, y)));
                    return;
                }
                levels.extend((window.x0..x0).map(|x| map.get(face, x, y)));
                let rect = TexelRect {
                    x0: x0 as usize,
                    y0: y as usize,
                    x1: x1 as usize,
                    y1: y as usize + 1,
                };
                map.read_rect(face, rect, levels);
                levels.extend((x1..window.x0 + cells).map(|x| map.get(face, x, y)));
                return;
            }
            let (near, far) = (cell / 4, cell * 3 / 4);
            let (top, bottom) = (row(y + near), row(y + far));
            for cx in 0..cells {
                let x = window.x0 + cx * cell;
                let level =
                    |row: &Option<FaceRow>, dx: i64, dy: i64| u32::from(at(row, x + dx, y + dy));
                let sum = level(&top, near, near)
                    + level(&top, far, near)
                    + level(&bottom, near, far)
                    + level(&bottom, far, far);
                levels.push(((sum + 2) / 4) as u16);
            }
        };
        const ROWS: usize = 32;
        let levels = crate::par::tasks(window.cells.div_ceil(ROWS), |part| {
            let rows = part * ROWS..((part + 1) * ROWS).min(window.cells);
            let mut levels = Vec::with_capacity(rows.len() * window.cells);
            for cy in rows {
                read(cy as i64, &mut levels);
            }
            levels
        })
        .concat();
        WindowHeights {
            window,
            levels,
            elevation: map.elevation(),
        }
    }

    /// `level` gives the level at the center of each cell. The levels have
    /// the default elevation range.
    pub fn from_fn(window: Window, level: impl Fn(V3) -> u16) -> WindowHeights {
        let cells = 0..window.cells * window.cells;
        let levels = cells.map(|i| level(window.cell_dir(i % window.cells, i / window.cells)));
        WindowHeights {
            window,
            levels: levels.collect(),
            elevation: Elevation::default(),
        }
    }

    /// The same cells with the elevation range `elevation`.
    pub fn with_elevation(self, elevation: Elevation) -> WindowHeights {
        WindowHeights { elevation, ..self }
    }

    pub fn elevation(&self) -> Elevation {
        self.elevation
    }

    pub fn window(&self) -> Window {
        self.window
    }

    pub fn level(&self, x: usize, y: usize) -> u16 {
        self.levels[y * self.window.cells + x]
    }
}

/// The path of the water in a window. The water of a land cell at a side of
/// the window can leave the window.
struct WindowFlow {
    window: Window,
    receiver: Vec<u32>,
    area: Vec<f32>,
    /// The smallest area that a river cell drains, in steradians.
    min_area: f64,
    /// The level that the Deposit mode fills each cell to.
    fill: Vec<u16>,
    /// The level of each cell after the flood fills the pits.
    filled: Vec<u16>,
    elevation: Elevation,
}

impl WindowFlow {
    /// `global` gives the rivers that come into the window from outside.
    fn new(heights: &WindowHeights, global: Option<&FlowMap>) -> WindowFlow {
        let window = heights.window;
        let inflow = global.map_or_else(Vec::new, |global| window.inflow(global));
        let flow = drain(
            &window,
            &heights.levels,
            &inflow,
            outlet_level(heights.elevation),
        );
        let min_area = window.river_min_area();
        let fill = fill_levels(&window, &heights.levels, &flow, min_area);
        WindowFlow {
            window,
            receiver: flow.receiver,
            area: flow.area,
            min_area,
            fill,
            filled: flow.filled,
            elevation: heights.elevation,
        }
    }

    /// The river cells as nodes on the plane of the window, in cells.
    fn rivers(&self) -> Rivers {
        let cells = self.window.cells;
        let place = |i: usize| [(i % cells) as f64 + 0.5, (i / cells) as f64 + 0.5, 0.0];
        // The place one cell past each side that the cell is at.
        let outside = |i: usize| {
            let past = |c: usize| match c {
                0 => -1.0,
                c if c == cells - 1 => 1.0,
                _ => 0.0,
            };
            let [x, y, _] = place(i);
            [x + past(i % cells), y + past(i / cells), 0.0]
        };
        Rivers::new(&self.receiver, &self.area, self.min_area, place, outside)
    }

    fn channels(&self, world_km: f64) -> ChannelWindow {
        let size = self.window.channels();
        let mut data = EMPTY.repeat(size * size);
        let mut rivers = self.rivers();
        rivers.smooth_flat();
        // A cell is 2 channel texels wide.
        let texel = |p: V3| (2.0 * p[0] - 0.5, 2.0 * p[1] - 0.5);
        for (k, &cell) in rivers.cells.iter().enumerate() {
            let flow = size_byte(f64::from(self.area[cell as usize]) / self.min_area);
            draw_curve(&mut data, size, rivers.curve(k).map(texel), flow);
        }
        let window = self.window;
        let dir = |p: V3| window.dir(p[0], p[1]);
        // The reach in cells. A cell has about this angle on its face.
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        let straight =
            rivers.straightened(FJORD_STRAIGHT / cell, |sum, total| scale(sum, 1.0 / total));
        let curves = rivers.curves(
            &self.receiver,
            &self.area,
            &self.filled,
            dir,
            world_km,
            self.elevation,
        );
        let straight = straight.with_points(&curves, dir);
        ChannelWindow {
            window,
            data,
            fill: self.fill.clone(),
            straight_lines: ChannelLines::window_narrow(straight, window),
            lines: ChannelLines::window(curves, window, world_km),
        }
    }
}

/// The rivers of a window as a texture, with 2 texels for each cell along
/// one axis. A texel has the 4 bytes of a `ChannelMap` texel. The distances
/// are in channel texels of the window. The window also holds the fill
/// level of each cell, for the Deposit mode.
pub struct ChannelWindow {
    window: Window,
    data: Vec<u8>,
    fill: Vec<u16>,
    lines: ChannelLines,
    /// The lines along straightened rivers, for the fjords.
    straight_lines: ChannelLines,
}

impl ChannelWindow {
    pub fn window(&self) -> Window {
        self.window
    }

    /// The lines of the channels that the Carve mode cuts.
    pub fn lines(&self) -> &ChannelLines {
        &self.lines
    }

    /// The lines along the rivers straightened over `FJORD_STRAIGHT_KM`,
    /// which the fjords follow. They have the bins of `lines`, as in
    /// `ChannelLines::faces_narrow`.
    pub fn straight_lines(&self) -> &ChannelLines {
        &self.straight_lines
    }

    /// The number of texels along one side.
    pub fn size(&self) -> usize {
        self.window.channels()
    }

    /// The 4 bytes of each texel, in row order.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The fill level of each cell, in row order.
    pub fn fills(&self) -> &[u16] {
        &self.fill
    }

    /// The level that the Deposit mode fills the ground to at a place that
    /// `Window::covers`, as a whole number. `u` and `v` are as in `valley`.
    /// A level below the ground is no fill.
    pub fn fill_level(&self, u: f64, v: f64) -> Option<f64> {
        let cells = self.window.cells;
        self.window
            .covers(u, v)
            .then(|| fill_at(&self.fill, cells, u / 2.0 - 0.25, v / 2.0 - 0.25))
    }

    /// The pair of a texel for the lines of the rivers.
    pub fn texel(&self, x: usize, y: usize) -> [u8; 2] {
        let [distance, flow, ..] = self.pairs(x, y);
        [distance, flow]
    }

    fn pairs(&self, x: usize, y: usize) -> [u8; TEXEL] {
        let at = (y * self.size() + x) * TEXEL;
        std::array::from_fn(|i| self.data[at + i])
    }

    /// The blend of the 4 texels around a place.
    fn around(&self, u: f64, v: f64) -> [f64; TEXEL] {
        let last = (self.size() - 1) as f64;
        let (x0, y0) = (u.floor(), v.floor());
        let at =
            |x: f64, y: f64| self.pairs(x.clamp(0.0, last) as usize, y.clamp(0.0, last) as usize);
        let texels = [
            at(x0, y0),
            at(x0 + 1.0, y0),
            at(x0, y0 + 1.0),
            at(x0 + 1.0, y0 + 1.0),
        ];
        blend_texels(texels, u - x0, v - y0)
    }

    /// The depth of the deepest valley at a place that `Window::covers`,
    /// from 0 to 1. `u` and `v` are in channel texels, and a texel center is
    /// at a whole number. `stamp/rivers.wgsl` has the same steps.
    pub fn valley(&self, u: f64, v: f64) -> Option<f64> {
        self.window.covers(u, v).then(|| deepest(self.around(u, v)))
    }

    /// The height of the ridge at a place that `Window::covers`, from 0 on a
    /// river to 1 at `RIDGE_REACH` from each river. `u` and `v` are as in
    /// `valley`.
    pub fn ridge(&self, u: f64, v: f64) -> Option<f64> {
        self.window
            .covers(u, v)
            .then(|| ridge_height(self.around(u, v)))
    }

    /// The distance to the nearest river in channel texels, and the size of
    /// the river from 0 to 255. `u` and `v` are in channel texels, and a
    /// texel center is at a whole number. Each result is a blend of the 4
    /// texels around the place, so a small change of the place gives a small
    /// change of the result.
    pub fn sample(&self, u: f64, v: f64) -> (f64, f64) {
        let [distance, flow, ..] = self.around(u, v);
        (distance / CHANNEL_SCALE, flow)
    }

    /// The same as `sample`, at a place that `Window::covers`.
    pub fn lookup(&self, u: f64, v: f64) -> Option<(f64, f64)> {
        self.window.covers(u, v).then(|| self.sample(u, v))
    }

    /// The same as `lookup`, at a direction.
    pub fn at(&self, d: V3) -> Option<(f64, f64)> {
        let (u, v) = self.window.channel_of_dir(d)?;
        self.lookup(u, v)
    }

    pub fn has_rivers(&self) -> bool {
        let texels = self.data.as_chunks::<TEXEL>().0;
        texels.iter().any(|texel| texel[1] > 0)
    }
}

/// The channels of the rivers in a window. A river of `global` that comes
/// into the window keeps its size. `world_km` is the radius of the world.
pub fn window_channels(heights: &WindowHeights, global: &FlowMap, world_km: f64) -> ChannelWindow {
    WindowFlow::new(heights, Some(global)).channels(world_km)
}

/// A cell in the heap of a flood: a level, the number of cells that went
/// in before it, and the cell. The heap gives the lowest level first, and of
/// two cells at one level, the cell that went in first.
#[derive(PartialEq)]
pub(crate) struct Low(pub(crate) f64, pub(crate) u32, pub(crate) usize);

impl Eq for Low {}

impl Ord for Low {
    fn cmp(&self, other: &Low) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Low {
    fn partial_cmp(&self, other: &Low) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The exponent of the slope in the spread of hillslope water (Freeman
/// 1991).
const SPREAD: f64 = 1.1;

/// The contour length to a side neighbor and to a diagonal neighbor, in
/// cells (Quinn et al. 1991).
const CONTOUR: [f64; 2] = [0.5, 0.354];

/// The 8 facets of D-infinity: a side neighbor and a diagonal neighbor next
/// to it, as places in `STEPS`.
const FACETS: [(usize, usize); 8] = [
    (0, 4),
    (0, 6),
    (1, 5),
    (1, 7),
    (2, 4),
    (2, 5),
    (3, 6),
    (3, 7),
];

/// A part of the water of a cell that goes to one receiver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Link {
    /// The receiver, or `OUT`.
    pub(crate) to: u32,
    /// The part of the water. The parts of a cell sum to 1.
    pub(crate) weight: f64,
    /// The distance to the receiver, in cells.
    pub(crate) run: f64,
}

/// The place of the links of a cell in the pools of a `Routing`.
#[derive(Clone, Copy, Default)]
struct Span {
    first: u32,
    pool: u16,
    count: u16,
}

/// The flow of the water over the inside cells of a grid.
///
/// The route fills the pits with a Priority-Flood from the seeds, with a
/// small step up in each pit (Barnes, Lehman, and Mulla 2014). Water on a
/// hillslope spreads to all lower neighbors (Freeman 1991), with the
/// contour lengths of Quinn et al. (1991). Water in a channel goes to one
/// neighbor, in the D-infinity direction of Tarboton (1997).
pub(crate) struct Routing {
    /// The routed cells, each after its receivers: the seeds from the
    /// ends up, then the other cells from the lowest filled level up.
    pub(crate) order: Vec<u32>,
    /// The level of each routed cell with its pits filled. It goes up
    /// strictly from the seeds along the flood. The other cells have no
    /// level.
    pub(crate) filled: Vec<f64>,
    /// The water that each cell drains, its own water included.
    pub(crate) water: Vec<f64>,
    /// The cells with one receiver: the seeds and the cells with channel
    /// water or more.
    pub(crate) channel: Vec<bool>,
    /// The place of each cell in `order`, or `NONE` for a cell that the
    /// flood does not reach.
    pub(crate) rank: Vec<u32>,
    /// The cell from which the flood reached each cell. For a seed, its
    /// fixed receiver.
    parent: Vec<u32>,
    /// The number of seeds. They are first in `order`.
    pub(crate) rivers: usize,
    /// The pool and the first link of each cell of `order`, and the number
    /// of its links.
    span: Vec<Span>,
    /// The links of the cells that one thread computed, and in the last pool
    /// the links that depend on the water.
    pools: Vec<Vec<Link>>,
    queue: FloodQueue,
    /// A factor of the channel water of each cell, or empty for 1.
    pub(crate) channel_scale: Vec<f64>,
    /// Whether each cell sends all its water to one neighbor, as `drain`
    /// does, and not only the channel cells.
    single: bool,
}

impl Routing {
    pub(crate) fn new(count: usize) -> Routing {
        Routing {
            order: Vec::with_capacity(count),
            filled: vec![0.0; count],
            water: vec![0.0; count],
            channel: vec![false; count],
            rank: vec![NONE; count],
            parent: vec![NONE; count],
            rivers: 0,
            span: Vec::with_capacity(count),
            pools: Vec::new(),
            queue: FloodQueue::new(),
            channel_scale: Vec::new(),
            single: false,
        }
    }

    /// Makes each later route send all the water of each cell to one
    /// neighbor: a steep lower neighbor, with the fixed scatter of `drain`.
    /// The scatter makes the small gullies of a smooth slope, and it lets
    /// the streams of an even slope join.
    pub(crate) fn set_single(&mut self, single: bool) {
        self.single = single;
    }

    /// The receivers of a cell. A cell that the flood does not reach has
    /// none.
    pub(crate) fn links(&self, i: usize) -> &[Link] {
        let Some(&Span { pool, first, count }) = self.span.get(self.rank[i] as usize) else {
            return &[];
        };
        &self.pools[pool as usize][first as usize..first as usize + count as usize]
    }

    /// The receiver with the largest part of the water of a cell.
    pub(crate) fn primary(&self, i: usize) -> Option<u32> {
        let links = self.links(i);
        let best = links.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
        best.map(|link| link.to)
    }

    /// The one receiver of a channel cell, or else the primary receiver.
    pub(crate) fn receiver(&self, i: usize) -> Option<u32> {
        if self.channel[i] {
            self.links(i).first().map(|link| link.to)
        } else {
            self.primary(i)
        }
    }

    /// The receiver of `receiver` and the water of each cell, with `NONE`
    /// and 0 for a cell that the flood does not reach.
    pub(crate) fn tree(&self) -> (Vec<u32>, Vec<f32>) {
        let count = self.water.len();
        let (mut receiver, mut water) = (vec![NONE; count], vec![0.0; count]);
        for &i in &self.order {
            let i = i as usize;
            receiver[i] = self.receiver(i).unwrap_or(NONE);
            water[i] = self.water[i] as f32;
        }
        (receiver, water)
    }

    pub(crate) fn is_routed(&self, i: usize) -> bool {
        self.rank[i] != NONE
    }

    /// A seed: a cell with a fixed level.
    pub(crate) fn is_river(&self, i: usize) -> bool {
        (self.rank[i] as usize) < self.rivers
    }

    /// Routes the water of the cells of `inside` over `levels`. Each seed is
    /// a cell and its fixed receiver: `OUT`, a cell outside `inside`, or
    /// another seed. Of two seeds of one cell, the first counts. `water` is
    /// the water of each cell, and a cell with `channel_water` or more
    /// drained water is a channel. `seed` turns the channels to one side or
    /// the other.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route(
        &mut self,
        grid: &impl Grid,
        inside: &[bool],
        seeds: &[(usize, u32)],
        levels: &[f64],
        water: &[f64],
        channel_water: f64,
        seed: u32,
    ) {
        self.flood(grid, inside, seeds, levels);
        self.accumulate(grid, water, channel_water, seed);
    }

    /// Sets `filled` to the levels of `levels` with their pits filled, by a
    /// flood from the seeds of the last route. The receivers stay. Thus the
    /// pits of a route over other levels are not pits of `levels`.
    pub(crate) fn refill(&mut self, grid: &impl Grid, inside: &[bool], levels: &[f64]) {
        for &i in &self.order {
            self.filled[i as usize] = levels[i as usize];
        }
        let mut reached = vec![false; levels.len()];
        let queue = &mut self.queue;
        queue.clear();
        for &c in &self.order[..self.rivers] {
            reached[c as usize] = true;
            queue.push(levels[c as usize], c);
        }
        while let Some((level, i)) = queue.pop() {
            for j in grid.neighbors(i as usize) {
                if j == NONE || !inside[j as usize] || reached[j as usize] {
                    continue;
                }
                let j = j as usize;
                reached[j] = true;
                self.filled[j] = if levels[j] > level {
                    levels[j]
                } else {
                    level.next_up()
                };
                queue.push(self.filled[j], j as u32);
            }
        }
    }

    fn flood(&mut self, grid: &impl Grid, inside: &[bool], seeds: &[(usize, u32)], levels: &[f64]) {
        for &i in &self.order {
            let i = i as usize;
            self.rank[i] = NONE;
            self.parent[i] = NONE;
            self.water[i] = 0.0;
            self.channel[i] = false;
        }
        self.order.clear();
        for &(c, to) in seeds {
            if self.parent[c] == NONE {
                self.parent[c] = to;
                self.filled[c] = levels[c];
                self.order.push(c as u32);
            }
        }
        self.rivers = self.order.len();
        // The seeds go in order of their count of steps to `OUT`, so each
        // one is after its receiver. `rank` holds the counts for now.
        let mut path = Vec::new();
        for k in 0..self.rivers {
            let mut c = self.order[k] as usize;
            let mut steps = loop {
                if self.rank[c] != NONE {
                    break self.rank[c] + 1;
                }
                path.push(c);
                match self.parent[c] {
                    OUT | NONE => break 0,
                    _ if path.len() > self.rivers => break 0,
                    next if self.parent[next as usize] == NONE => break 0,
                    next => c = next as usize,
                }
            };
            for &c in path.iter().rev() {
                if self.rank[c] == NONE {
                    self.rank[c] = steps;
                    steps += 1;
                }
            }
            path.clear();
        }
        let rank = &self.rank;
        self.order.sort_by_key(|&c| rank[c as usize]);
        for &(c, _) in seeds {
            self.rank[c] = NONE;
        }
        self.queue.clear();
        for (k, &c) in self.order.iter().enumerate() {
            self.rank[c as usize] = k as u32;
            self.queue.push(levels[c as usize], c);
        }
        while let Some((level, cell)) = self.queue.pop() {
            let i = cell as usize;
            if self.rank[i] == NONE {
                self.rank[i] = self.order.len() as u32;
                self.order.push(cell);
            }
            for j in grid.neighbors(i) {
                if j == NONE || !inside[j as usize] || self.parent[j as usize] != NONE {
                    continue;
                }
                let j = j as usize;
                self.parent[j] = cell;
                self.filled[j] = if levels[j] > level {
                    levels[j]
                } else {
                    level.next_up()
                };
                self.queue.push(self.filled[j], j as u32);
            }
        }
    }

    /// Computes the links of each cell that does not depend on the water, on
    /// all threads: the one receiver in the single mode, and else the spread
    /// of a hillslope cell. Each cell gets them as if it had no channel.
    fn link(&mut self, grid: &impl Grid) {
        let ranges = crate::par::ranges(self.order.len());
        let mut pools = std::mem::take(&mut self.pools);
        pools.resize_with(ranges.len() + 1, Vec::new);
        let mut spans = std::mem::take(&mut self.span);
        spans.resize(self.order.len(), Span::default());
        let this = &*self;
        let size = ranges.first().map_or(1, |r| r.len());
        let work = |pool: usize, links: &mut Vec<Link>, spans: &mut [Span]| {
            links.clear();
            for (k, span) in spans.iter_mut().enumerate() {
                let k = pool * size + k;
                let i = this.order[k] as usize;
                let first = links.len();
                if k < this.rivers {
                    let to = this.parent[i];
                    let run = run_to(grid, i, to);
                    let weight = 1.0;
                    links.push(Link { to, weight, run });
                } else if this.single {
                    let (to, run) = this.scattered_receiver(grid, i);
                    let weight = 1.0;
                    links.push(Link { to, weight, run });
                } else {
                    this.spread(grid, i, links);
                }
                *span = Span {
                    pool: pool as u16,
                    first: first as u32,
                    count: (links.len() - first) as u16,
                };
            }
        };
        std::thread::scope(|scope| {
            let mut parts = spans.chunks_mut(size).zip(&mut pools).enumerate();
            let own = parts.next();
            for (pool, (spans, links)) in parts {
                let work = &work;
                scope.spawn(move || work(pool, links, spans));
            }
            if let Some((pool, (spans, links))) = own {
                work(pool, links, spans);
            }
        });
        if let Some(last) = pools.last_mut() {
            last.clear();
        }
        self.span = spans;
        self.pools = pools;
    }

    fn accumulate(&mut self, grid: &impl Grid, water: &[f64], channel_water: f64, seed: u32) {
        self.link(grid);
        for &i in &self.order {
            self.water[i as usize] = water[i as usize];
        }
        let last = self.pools.len() - 1;
        for k in (0..self.order.len()).rev() {
            let i = self.order[k] as usize;
            let a = self.water[i];
            let scale = self.channel_scale.get(i);
            if k < self.rivers {
                self.channel[i] = true;
            } else if a >= scale.map_or(channel_water, |s| channel_water * s) {
                self.channel[i] = true;
                if !self.single {
                    let (to, run) = self.channel_receiver(grid, i, seed);
                    let first = self.pools[last].len() as u32;
                    let weight = 1.0;
                    self.pools[last].push(Link { to, weight, run });
                    self.span[k] = Span {
                        pool: last as u16,
                        first,
                        count: 1,
                    };
                }
            }
            let Span { pool, first, count } = self.span[k];
            let links = &self.pools[pool as usize];
            for link in &links[first as usize..first as usize + count as usize] {
                if link.to != OUT {
                    self.water[link.to as usize] += a * link.weight;
                }
            }
        }
    }

    /// A neighbor that the flood took before cell `i` and that is lower on
    /// the filled levels.
    fn is_below(&self, i: usize, j: u32) -> bool {
        j != NONE
            && self.rank[j as usize] < self.rank[i]
            && self.filled[j as usize] < self.filled[i]
    }

    /// The one receiver of a channel cell and the run to it: the side or
    /// the diagonal neighbor of the steepest D-infinity facet, by the angle
    /// of the flow in the facet and a fixed number of the cell.
    fn channel_receiver(&self, grid: &impl Grid, i: usize, seed: u32) -> (u32, f64) {
        let near = grid.neighbors(i);
        let e0 = self.filled[i];
        let mut best: Option<(f64, usize)> = None;
        for (s, d) in FACETS {
            let (js, jd) = (near[s], near[d]);
            // Next to a cube corner, the two cells of a facet can be one.
            if js == NONE || jd == NONE || js == jd {
                continue;
            }
            if !self.is_routed(js as usize) || !self.is_routed(jd as usize) {
                continue;
            }
            let (e1, e2) = (self.filled[js as usize], self.filled[jd as usize]);
            let (s1, s2) = (e0 - e1, e1 - e2);
            let angle = s2.atan2(s1);
            let (angle, slope) = if angle < 0.0 {
                (0.0, s1)
            } else if angle > FRAC_PI_4 {
                (FRAC_PI_4, (e0 - e2) / SQRT_2)
            } else {
                (angle, s1.hypot(s2))
            };
            if slope > 0.0 && best.is_none_or(|(b, _)| slope > b) {
                let pick = if angle / FRAC_PI_4 > unit(grid.key(i), seed) {
                    d
                } else {
                    s
                };
                best = Some((slope, pick));
            }
        }
        if let Some((_, k)) = best
            && self.is_below(i, near[k])
        {
            return (near[k], RUNS[k]);
        }
        let mut steepest: Option<(f64, usize)> = None;
        for (k, &j) in near.iter().enumerate() {
            if !self.is_below(i, j) {
                continue;
            }
            let slope = (e0 - self.filled[j as usize]) / RUNS[k];
            if steepest.is_none_or(|(b, _)| slope > b) {
                steepest = Some((slope, k));
            }
        }
        match steepest {
            Some((_, k)) => (near[k], RUNS[k]),
            None => (self.parent[i], run_to(grid, i, self.parent[i])),
        }
    }

    /// The one receiver of a cell in the single mode and the run to it: the
    /// lower neighbor with the best score, as in `drain`. The score is 1
    /// plus the drop, times the scatter of the neighbor.
    fn scattered_receiver(&self, grid: &impl Grid, i: usize) -> (u32, f64) {
        let near = grid.neighbors(i);
        let mut best: Option<(f64, usize)> = None;
        for (k, &j) in near.iter().enumerate() {
            if !self.is_below(i, j) {
                continue;
            }
            let drop = self.filled[i] - self.filled[j as usize];
            let slope = 1.0 + if k < 4 { drop } else { drop * FRAC_1_SQRT_2 };
            let score = slope * (0.75 + 0.5 * grid.scatter(i, k));
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, k));
            }
        }
        match best {
            Some((_, k)) => (near[k], RUNS[k]),
            None => (self.parent[i], run_to(grid, i, self.parent[i])),
        }
    }

    /// Adds the links that spread the water of a hillslope cell over its
    /// lower neighbors, by the slope to the power `SPREAD` times the contour
    /// length.
    fn spread(&self, grid: &impl Grid, i: usize, links: &mut Vec<Link>) {
        let first = links.len();
        let mut total = 0.0;
        for (k, &j) in grid.neighbors(i).iter().enumerate() {
            if !self.is_below(i, j) {
                continue;
            }
            let (run, contour) = (RUNS[k], CONTOUR[k / 4]);
            let weight = ((self.filled[i] - self.filled[j as usize]) / run).powf(SPREAD) * contour;
            total += weight;
            // Next to a cube corner, one cell can be two neighbors.
            match links[first..].iter_mut().find(|l| l.to == j) {
                Some(link) => link.weight += weight,
                None => links.push(Link { to: j, weight, run }),
            }
        }
        if total > 0.0 {
            links[first..].iter_mut().for_each(|l| l.weight /= total);
        } else {
            links.truncate(first);
            let to = self.parent[i];
            links.push(Link {
                to,
                weight: 1.0,
                run: run_to(grid, i, to),
            });
        }
    }
}

/// The distance from cell `i` to receiver `to`, in cells: the run to the
/// neighbor, or 1 for `OUT` or a cell that is not a neighbor.
fn run_to(grid: &impl Grid, i: usize, to: u32) -> f64 {
    let near = grid.neighbors(i);
    let k = (to != OUT).then(|| near.iter().position(|&j| j == to));
    k.flatten().map_or(1.0, |k| RUNS[k])
}

/// With a branching of 0.5, the water follows the levels plus a noise of
/// `ROUTE_NOISE` times the slope over `ROUTE_CELLS` cells, with features of
/// `ROUTE_CELLS` cells. Thus the streams of an even slope join, and the
/// valleys branch.
const ROUTE_NOISE: f64 = 1.0;
const ROUTE_CELLS: f64 = 8.0;

const SALT_ROUTE: u32 = 0x6a09_e667;

/// The noise of the flow at a direction, from about -1 to 1, on cells that
/// are `cell` radians wide.
pub(crate) fn flow_noise(dir: V3, cell: f64, seed: u32) -> f32 {
    fractal(dir, ROUTE_CELLS * cell, seed ^ SALT_ROUTE) as f32
}

/// The levels that the water follows with a branching from 0 to 1: each
/// level plus its `noise` of `flow_noise` times the slope. The noise is not
/// rounded, so it also acts below one level. With a branching of 0, the
/// result is `levels`.
pub(crate) fn route_noise(
    grid: &impl Grid,
    levels: &[f64],
    noise: &[f32],
    branching: f64,
) -> Vec<f64> {
    if branching <= 0.0 {
        return levels.to_vec();
    }
    let amount = 2.0 * branching.min(1.0) * ROUTE_NOISE * ROUTE_CELLS;
    crate::par::cells(levels.len(), |i| {
        let near = grid.neighbors(i);
        let level = levels[i];
        let at = |k: usize| match near[k] {
            NONE => level,
            j => levels[j as usize],
        };
        let (dx, dy) = ((at(0) - at(1)) * 0.5, (at(2) - at(3)) * 0.5);
        level + amount * dx.hypot(dy) * f64::from(noise[i])
    })
}

/// A fixed number from 0 to less than 1 for a key and a seed.
pub(crate) fn unit(key: u32, seed: u32) -> f64 {
    f64::from(mix(mix(seed) ^ key)) / 4_294_967_296.0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cube::{DEFAULT_ELEV_MAX, DEFAULT_ELEV_MIN, Elevation};
    use crate::math::{angle, dir_to_lonlat, lonlat_to_dir};

    pub(crate) const WORLD_KM: f64 = 6371.0;

    pub(crate) const OCEAN: f64 = -1000.0;

    /// The cube grid of `m` cells a side, with `lumpy` levels. The land
    /// cells are inside, and each sea cell next to land is a seed that
    /// drains out.
    fn lumpy_route(m: usize, channel_water: f64) -> (Vec<bool>, Vec<(usize, u32)>, Routing) {
        let grid = CubeGrid {
            m,
            solid: solid_angles(m),
        };
        let count = 6 * m * m;
        let levels: Vec<f64> = (0..count)
            .map(|i| f64::from(lumpy(index_dir(m, i))))
            .collect();
        let inside: Vec<bool> = (0..count).map(|i| levels[i] >= f64::from(sea())).collect();
        let seeds: Vec<(usize, u32)> = (0..count)
            .filter(|&i| !inside[i])
            .filter(|&i| grid.neighbors(i).iter().any(|&j| inside[j as usize]))
            .map(|i| (i, OUT))
            .collect();
        let mut routing = Routing::new(count);
        let water = vec![1.0; count];
        routing.route(&grid, &inside, &seeds, &levels, &water, channel_water, 5);
        (inside, seeds, routing)
    }

    #[test]
    fn no_branching_routes_on_the_levels() {
        let m = 16;
        let grid = CubeGrid {
            m,
            solid: solid_angles(m),
        };
        let count = 6 * m * m;
        let levels: Vec<f64> = (0..count)
            .map(|i| f64::from(lumpy(index_dir(m, i))) + 0.3)
            .collect();
        let noise: Vec<f32> = (0..count)
            .map(|i| flow_noise(index_dir(m, i), FRAC_PI_2 / m as f64, 7))
            .collect();
        assert!(noise.iter().any(|&n| n != 0.0));
        let bits = |levels: &[f64]| levels.iter().map(|l| l.to_bits()).collect::<Vec<_>>();
        for branching in [0.0, -1.0] {
            let routed = route_noise(&grid, &levels, &noise, branching);
            assert_eq!(bits(&routed), bits(&levels));
        }
        assert_ne!(route_noise(&grid, &levels, &noise, 0.5), levels);
    }

    #[test]
    fn the_routing_on_the_cube_grid_drains_each_land_cell() {
        let (inside, seeds, routing) = lumpy_route(32, 8.0);
        let lands = inside.iter().filter(|&&land| land).count();
        assert!(lands > 0 && lands < inside.len());
        for i in (0..inside.len()).filter(|&i| inside[i]) {
            assert!(routing.is_routed(i), "cell {i} is routed");
            let links = routing.links(i);
            let sum: f64 = links.iter().map(|l| l.weight).sum();
            assert!((sum - 1.0).abs() < 1e-12, "the parts sum to 1");
            for link in links {
                let j = link.to as usize;
                assert!(link.to != OUT && j != i);
                assert!(routing.rank[j] < routing.rank[i], "no cycles");
            }
        }
        // All the water reaches the seeds.
        let out: f64 = seeds.iter().map(|&(s, _)| routing.water[s]).sum();
        let want = (lands + seeds.len()) as f64;
        assert!((out - want).abs() < 1e-9 * want, "{out} {want}");
    }

    #[test]
    fn the_routing_crosses_face_edges_and_corners() {
        // Ground that rises away from a sink at a cube corner. Each cell
        // drains to the sink, over the edges and the corners of the faces.
        let m = 16;
        let grid = CubeGrid {
            m,
            solid: solid_angles(m),
        };
        let count = 6 * m * m;
        let corner = normalize([1.0, 1.0, 1.0]);
        let (face, x, y) = cell_at(m, corner);
        let sink = (face * m + y) * m + x;
        let levels: Vec<f64> = (0..count).map(|i| angle(index_dir(m, i), corner)).collect();
        let inside: Vec<bool> = (0..count).map(|i| i != sink).collect();
        let mut routing = Routing::new(count);
        let water = vec![1.0; count];
        for channel_water in [4.0, f64::MAX] {
            routing.route(
                &grid,
                &inside,
                &[(sink, OUT)],
                &levels,
                &water,
                channel_water,
                5,
            );
            assert!((routing.water[sink] - count as f64).abs() < 1e-9 * count as f64);
            let mut crossings = 0;
            for i in (0..count).filter(|&i| i != sink) {
                let links = routing.links(i);
                assert!(!links.is_empty(), "cell {i} is routed");
                for (k, link) in links.iter().enumerate() {
                    assert!(link.to as usize != i);
                    assert!(
                        links[..k].iter().all(|l| l.to != link.to),
                        "one link a cell"
                    );
                    if split(m, link.to as usize).0 != split(m, i).0 {
                        crossings += 1;
                    }
                }
            }
            assert!(crossings > 0);
            // Each corner cell of each face drains.
            for face in 0..6 {
                for (x, y) in [(0, 0), (m - 1, 0), (0, m - 1), (m - 1, m - 1)] {
                    let i = (face * m + y) * m + x;
                    if i != sink {
                        assert!(routing.primary(i).is_some(), "corner cell {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_channel_cell_has_one_receiver_on_the_cube_grid() {
        let channel_water = 8.0;
        let (inside, _, routing) = lumpy_route(32, channel_water);
        let grid = CubeGrid {
            m: 32,
            solid: solid_angles(32),
        };
        let (mut channels, mut spread) = (0, 0);
        for i in (0..inside.len()).filter(|&i| inside[i]) {
            let links = routing.links(i);
            if routing.water[i] >= channel_water {
                assert!(routing.channel[i]);
                assert_eq!(links.len(), 1, "cell {i} is a channel");
                let k = grid.neighbors(i).iter().position(|&j| j == links[0].to);
                assert_eq!(links[0].run, RUNS[k.expect("a neighbor")]);
                channels += 1;
            }
            if links.len() > 1 {
                spread += 1;
            }
        }
        assert!(channels > 0 && spread > 0, "{channels} {spread}");
    }

    #[test]
    fn window_heights_read_each_texel_as_get_does() {
        // 100 texels a side in tiles of 32: the last tiles are clipped.
        let n = 100;
        let mut map = Heightmap::with_tile_size(n, 32, 7);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    // The tiles of face 1 that this skips keep the base level.
                    if face != 1 || (x / 32 + y / 32) % 2 == 0 {
                        map.set(face, x, y, (face * 10007 + y * 131 + x * 7) as u16);
                    }
                }
            }
        }
        let edge = n as i64 - 40;
        for face in [0, 1] {
            for cell in [1, 2, 4] {
                for (x0, y0) in [(0, 0), (-40, 8), (edge, -40), (-40, edge)] {
                    let window = Window {
                        face,
                        x0: x0 / cell * cell,
                        y0: y0 / cell * cell,
                        cell: cell as usize,
                        cells: 72 / cell as usize,
                        face_size: n,
                    };
                    let heights = WindowHeights::new(&map, window);
                    for cy in 0..window.cells {
                        for cx in 0..window.cells {
                            let x = window.x0 + (cx as i64) * cell;
                            let y = window.y0 + (cy as i64) * cell;
                            let want = if cell == 1 {
                                map.get(face, x, y)
                            } else {
                                let (near, far) = (cell / 4, cell * 3 / 4);
                                let at = |dx, dy| u32::from(map.get(face, x + dx, y + dy));
                                let sum = at(near, near) + at(far, near) + at(near, far);
                                ((sum + at(far, far) + 2) / 4) as u16
                            };
                            assert_eq!(heights.level(cx, cy), want, "{window:?} {cx} {cy}");
                        }
                    }
                }
            }
        }
    }

    /// Heights from a function of the cell. The function gives meters.
    pub(crate) fn from_cells(
        m: usize,
        meters: impl Fn(usize, usize, usize) -> f64,
    ) -> CoarseHeights {
        CoarseHeights::from_fn(m, |d| {
            let (face, x, y) = cell_at(m, d);
            Elevation::default().level(meters(face, x, y))
        })
    }

    fn is_ocean(heights: &CoarseHeights, cell: (usize, usize, usize)) -> bool {
        heights.level(cell.0, cell.1, cell.2) < sea()
    }

    fn cells(m: usize) -> impl Iterator<Item = (usize, usize, usize)> {
        (0..FACES * m * m).map(move |i| split(m, i))
    }

    /// The cells from `start` down to the first ocean cell.
    fn path(flow: &FlowMap, start: (usize, usize, usize)) -> Vec<(usize, usize, usize)> {
        let mut path = vec![start];
        while let Some(next) = {
            let (face, x, y) = path[path.len() - 1];
            flow.receiver(face, x, y)
        } {
            path.push(next);
            assert!(path.len() <= flow.area.len(), "the receivers make a loop");
        }
        path
    }

    /// Land with hills and pits on about a third of the sphere.
    pub(crate) fn lumpy(d: V3) -> u16 {
        let wave = |k: f64, p: f64| (k * d[0] + p).sin() * (k * d[1] - p).cos() * (k * d[2]).cos();
        let meters =
            -250.0 + 1800.0 * wave(3.0, 0.4) + 900.0 * wave(7.0, 1.3) + 400.0 * wave(17.0, 2.1);
        Elevation::default().level(meters)
    }

    /// A strip of land on face 0, 7 cells wide. The middle row is a valley
    /// that goes down to the cell with the lowest `x`. `middle` gives the
    /// middle row for each `x`.
    fn valley(m: usize, middle: impl Fn(usize) -> f64) -> CoarseHeights {
        from_cells(m, |face, x, y| {
            let across = (y as f64 - middle(x)).abs();
            if face != 0 || !(8..m - 8).contains(&x) || across > 3.4 {
                return OCEAN;
            }
            100.0 + 20.0 * x as f64 + 300.0 * across
        })
    }

    #[test]
    fn the_cells_of_a_heightmap_are_the_means_of_its_tiles() {
        for n in [1000, 2048] {
            let mut map = Heightmap::new(n, 300);
            for (i, face) in [0, 2, 5].into_iter().enumerate() {
                let rect = TexelRect {
                    x0: 100 * i + 3,
                    y0: 7,
                    x1: 100 * i + 610,
                    y1: 515,
                };
                let area = (rect.x1 - rect.x0) * (rect.y1 - rect.y0);
                let texels = (0..area).map(|t| (t * 7919 % 60_000) as u16);
                map.store_rect(face, rect, &texels.collect::<Vec<_>>());
            }
            // The cells of the tiles one by one.
            let m = CoarseHeights::size_for(n);
            let mut each = CoarseHeights {
                m,
                levels: vec![map.base(); FACES * m * m],
                elevation: map.elevation(),
            };
            for (face, rect) in map.allocated_rects() {
                each.update(&map, face, rect);
            }
            assert!(CoarseHeights::new(&map).levels == each.levels, "{n}");
        }
    }

    #[test]
    fn coarse_follows_a_changed_rect() {
        assert_eq!(CoarseHeights::size_for(8192), 512);
        assert_eq!(CoarseHeights::size_for(1024), 512);
        assert_eq!(CoarseHeights::size_for(256), 256);
        assert_eq!(ChannelMap::size_for(8192), 1024);

        let mut map = Heightmap::new(2048, 100);
        let mut heights = CoarseHeights::new(&map);
        assert_eq!(heights.size(), 512);
        assert!(heights.levels.iter().all(|&level| level == 100));

        // The rectangle covers cells 100 to 119 and 200 to 219 on face 3.
        let rect = TexelRect {
            x0: 400,
            y0: 800,
            x1: 480,
            y1: 880,
        };
        map.store_rect(3, rect, &vec![9000; 80 * 80]);
        heights.update(&map, 3, rect);
        for (face, x, y) in cells(512) {
            let inside = face == 3 && (100..120).contains(&x) && (200..220).contains(&y);
            let expected = if inside { 9000 } else { 100 };
            assert_eq!(heights.level(face, x, y), expected, "{face} {x} {y}");
        }
        assert!(CoarseHeights::new(&map).levels == heights.levels);

        // A cell with a part of its texels changed holds a mean.
        map.set(3, 401, 801, 100);
        heights.update(&map, 3, rect);
        let mean = (9000 * 15 + 100 + 8) / 16;
        assert_eq!(u32::from(heights.level(3, 100, 200)), mean);
    }

    #[test]
    fn neighbours_cross_each_face_edge() {
        let m = 32;
        let step = std::f64::consts::FRAC_PI_2 / m as f64;
        for i in 0..FACES * m * m {
            let (face, x, y) = split(m, i);
            let near = neighbors(m, i);
            let here = cell_dir(m, face, x, y);
            for &j in &near {
                let (f, a, b) = split(m, j as usize);
                assert_ne!(j as usize, i);
                assert!(angle(here, cell_dir(m, f, a, b)) < 2.0 * step, "{i} {j}");
            }
            let near_corner = (x < 2 || x >= m - 2) && (y < 2 || y >= m - 2);
            if near_corner {
                continue;
            }
            for &j in &near {
                assert!(neighbors(m, j as usize).contains(&(i as u32)), "{i} {j}");
            }
            let on_edge = x == 0 || y == 0 || x == m - 1 || y == m - 1;
            let past = near.iter().filter(|&&j| j as usize / (m * m) != face);
            assert_eq!(past.count(), if on_edge { 3 } else { 0 });
        }
    }

    #[test]
    fn a_cone_drains_outward() {
        let m = 48;
        // The cone covers parts of 3 faces.
        let peak = lonlat_to_dir(38.0, 28.0);
        let heights = CoarseHeights::from_fn(m, |d| {
            let from_peak = angle(d, peak);
            Elevation::default().level(if from_peak < 0.6 {
                3100.0 - 5000.0 * from_peak
            } else {
                OCEAN
            })
        });
        let flow = FlowMap::new(&heights);
        let mut faces = [false; FACES];
        for (face, x, y) in cells(m) {
            let Some((f, a, b)) = flow.receiver(face, x, y) else {
                assert!(is_ocean(&heights, (face, x, y)));
                continue;
            };
            faces[face] = true;
            let here = angle(cell_dir(m, face, x, y), peak);
            assert!(angle(cell_dir(m, f, a, b), peak) > here, "{face} {x} {y}");
        }
        assert_eq!(faces.iter().filter(|&&land| land).count(), 3);
    }

    #[test]
    fn the_drained_area_sums_to_the_land_area() {
        let m = 48;
        let heights = CoarseHeights::from_fn(m, lumpy);
        let flow = FlowMap::new(&heights);
        let solid = solid_angles(m);
        let (mut land, mut drained) = (0.0, 0.0);
        for (face, x, y) in cells(m) {
            if is_ocean(&heights, (face, x, y)) {
                assert_eq!(flow.area(face, x, y), 0.0);
                continue;
            }
            land += solid[y * m + x];
            let to = flow
                .receiver(face, x, y)
                .expect("a land cell has a receiver");
            if is_ocean(&heights, to) {
                drained += flow.area(face, x, y);
            }
        }
        let sphere = 4.0 * std::f64::consts::PI;
        assert!(land > 0.2 * sphere && land < 0.5 * sphere, "{land}");
        assert!((drained - land).abs() / land < 1e-3, "{drained} {land}");
    }

    #[test]
    fn a_basin_drains_to_the_sea() {
        let m = 48;
        // An island with a pit in the middle, 2000 m below the rim.
        let middle = lonlat_to_dir(-20.0, 10.0);
        let heights = CoarseHeights::from_fn(m, |d| {
            let r = angle(d, middle);
            Elevation::default().level(if r < 0.5 {
                2500.0 - 8000.0 * (r - 0.25).abs()
            } else {
                OCEAN
            })
        });
        let pit = cell_at(m, middle);
        assert!(Elevation::default().meters(heights.level(pit.0, pit.1, pit.2)) < 800.0);
        let flow = FlowMap::new(&heights);
        for cell in cells(m).filter(|&cell| !is_ocean(&heights, cell)) {
            let path = path(&flow, cell);
            assert!(is_ocean(&heights, path[path.len() - 1]), "{cell:?}");
        }
        // The water of the land inside the rim leaves at one place.
        let most = cells(m).map(|(face, x, y)| flow.area(face, x, y));
        assert!(most.fold(0.0, f64::max) > 0.15);
        for heights in [CoarseHeights::from_fn(m, lumpy), valley(m, |_| 24.0)] {
            let flow = FlowMap::new(&heights);
            for cell in cells(m).filter(|&cell| !is_ocean(&heights, cell)) {
                let path = path(&flow, cell);
                assert!(is_ocean(&heights, path[path.len() - 1]), "{cell:?}");
            }
        }
    }

    #[test]
    fn a_world_with_no_sea_has_no_rivers() {
        let m = 32;
        let hills = |d: V3| Elevation::default().level(2000.0 + 1500.0 * (5.0 * d[0]).sin() * d[2]);
        for heights in [
            CoarseHeights::from_fn(m, hills),
            CoarseHeights::from_fn(m, |_| Elevation::default().level(OCEAN)),
        ] {
            let flow = FlowMap::new(&heights);
            for (face, x, y) in cells(m) {
                assert!(!flow.is_river(face, x, y));
                assert_eq!(flow.receiver(face, x, y), None);
            }
            let channels = channel_map(&heights, WORLD_KM);
            assert_eq!(channels.size(), 2 * m);
            assert!(!channels.has_rivers());
            assert!(channels.bytes() == ChannelMap::empty(2 * m).bytes());
        }
    }

    #[test]
    fn a_range_with_no_sea_drains_to_its_lowest_level() {
        let m = 64;
        for (min, max) in [(0.0, 3000.0), (200.0, 3000.0)] {
            let range = Elevation::new(min, max).unwrap();
            // Hills, with low ground at level 0 east of longitude 100.
            let mut heights = CoarseHeights::from_fn(m, |d| {
                let (lon, lat) = dir_to_lonlat(d);
                range.level(if lon > 100.0 {
                    min
                } else {
                    min + 1000.0 + 8.0 * (100.0 - lon).abs() + 5.0 * lat.abs()
                })
            });
            heights.elevation = range;
            let flow = FlowMap::new(&heights);
            let rivers: Vec<_> = cells(m)
                .filter(|&(f, x, y)| flow.is_river(f, x, y))
                .collect();
            assert!(!rivers.is_empty(), "{min}..{max}");
            for &start in &rivers {
                let path = path(&flow, start);
                let (face, x, y) = path[path.len() - 1];
                assert_eq!(heights.level(face, x, y), 0, "{min}..{max}");
            }
            assert!(channel_map(&heights, WORLD_KM).has_rivers());
        }
    }

    #[test]
    fn rivers_end_at_the_ground_at_0_m() {
        let m = 64;
        for (min, max) in [(DEFAULT_ELEV_MIN, DEFAULT_ELEV_MAX), (0.0, 3000.0)] {
            let range = Elevation::new(min, max).unwrap();
            // Hills, with ground at 0 m east of longitude 100.
            let mut heights = CoarseHeights::from_fn(m, |d| {
                let (lon, lat) = dir_to_lonlat(d);
                range.level(if lon > 100.0 {
                    0.0
                } else {
                    1000.0 + 8.0 * (100.0 - lon).abs() + 5.0 * lat.abs()
                })
            });
            heights.elevation = range;
            let flow = FlowMap::new(&heights);
            let zero = range.level(0.0);
            let rivers: Vec<_> = cells(m)
                .filter(|&(f, x, y)| flow.is_river(f, x, y))
                .collect();
            assert!(!rivers.is_empty(), "{min}..{max}");
            for &start in &rivers {
                assert!(heights.level(start.0, start.1, start.2) > zero);
                let path = path(&flow, start);
                let (face, x, y) = path[path.len() - 1];
                assert_eq!(heights.level(face, x, y), zero, "{min}..{max}");
            }
            for (face, x, y) in cells(m).filter(|&(f, x, y)| heights.level(f, x, y) == zero) {
                assert_eq!(flow.receiver(face, x, y), None, "{min}..{max}");
            }
        }
    }

    #[test]
    fn the_lines_of_a_plain_at_sea_level_fit_the_gpu_buffers() {
        // A world of flat land at 0 m that drains to one hole of sea.
        let m = FLOW_SIZE;
        let range = Elevation::new(-1000.0, 3000.0).unwrap();
        let hole = lonlat_to_dir(0.0, 0.0);
        let mut heights = CoarseHeights::from_fn(m, |d| {
            range.level(if angle(d, hole) < 0.05 { -800.0 } else { 0.0 })
        });
        heights.elevation = range;
        let channels = channel_map(&heights, WORLD_KM);
        let (lines, straight) = (
            channels.lines().to_gpu(),
            channels.straight_lines().to_gpu(),
        );
        let limit = 128 << 20;
        let curves = 4 * (lines.curves.len() + straight.curves.len());
        assert!(curves <= limit, "{curves}");
        let index = 4 * (lines.index.len() + straight.index.len() + (1 << 21));
        assert!(index <= limit, "{index}");
    }

    #[test]
    fn a_range_with_no_land_has_no_rivers() {
        let m = 32;
        for (min, max) in [(-6000.0, 0.0), (-6000.0, -200.0)] {
            let range = Elevation::new(min, max).unwrap();
            let mut heights = CoarseHeights::from_fn(m, |d| {
                range.level(max - 1500.0 - 1500.0 * (5.0 * d[0]).sin() * d[2])
            });
            heights.elevation = range;
            let flow = FlowMap::new(&heights);
            for (face, x, y) in cells(m) {
                assert_eq!(flow.receiver(face, x, y), None);
            }
            assert!(!channel_map(&heights, WORLD_KM).has_rivers());
        }
    }

    #[test]
    fn a_river_crosses_a_face_edge() {
        let m = 128;
        // A valley along the equator from face 2 down to face 0. The faces
        // meet at longitude 45.
        let heights = CoarseHeights::from_fn(m, |d| {
            let (lon, lat) = dir_to_lonlat(d);
            let across = (lat - 0.4).abs();
            Elevation::default().level(if lon > 10.0 && lon < 80.0 && across < 3.0 {
                100.0 + 20.0 * (lon - 10.0) + 300.0 * across
            } else {
                OCEAN
            })
        });
        let flow = FlowMap::new(&heights);
        let start = cell_at(m, lonlat_to_dir(75.0, 0.4));
        let path = path(&flow, start);
        assert_eq!(start.0, 2);
        assert_eq!(path[path.len() - 1].0, 0);
        assert!(is_ocean(&heights, path[path.len() - 1]));
        let changes = path.windows(2).filter(|pair| pair[0].0 != pair[1].0);
        assert_eq!(changes.count(), 1);
        let land = &path[..path.len() - 1];
        assert!(land.iter().all(|&(face, x, y)| flow.is_river(face, x, y)));

        // The texel `(k - 1, j)` of face 0 touches the texel `(j, k - 1)` of
        // face 2.
        let channels = flow.channels(WORLD_KM);
        let k = channels.size();
        let mut on_river = 0;
        for j in k / 2 - 12..k / 2 + 12 {
            let (a, b) = (channels.texel(0, k - 1, j), channels.texel(2, j, k - 1));
            assert!(a[0].abs_diff(b[0]) <= 32, "row {j}: {a:?} {b:?}");
            if a[0] < 32 && b[0] < 32 {
                assert!(a[1] > 0 && b[1] > 0);
                on_river += 1;
            }
        }
        assert!(on_river > 0);
        let mid = channels.texel(0, k - 1, k / 2);
        assert!(mid[0] < 32 && channels.texel(2, k / 2, k - 1)[0] < 32);
    }

    /// The only river of a straight valley is its middle row. The side rows
    /// are too short.
    fn straight(m: usize) -> (CoarseHeights, FlowMap) {
        let heights = valley(m, |_| (m / 2) as f64);
        let flow = FlowMap::new(&heights);
        for (face, x, y) in cells(m) {
            let on_river = face == 0 && y == m / 2 && (8..m - 9).contains(&x);
            assert_eq!(flow.is_river(face, x, y), on_river, "{face} {x} {y}");
        }
        (heights, flow)
    }

    #[test]
    fn a_line_along_a_river_gets_the_flow_at_its_lowest_point() {
        let m = 128;
        let (_, flow) = straight(m);
        // The line is one row off the river, and it goes down the valley.
        let line: Vec<V3> = [100, 60, 20].map(|x| cell_dir(m, 0, x, m / 2 + 1)).to_vec();
        let river = flow.area(0, 20, m / 2);
        let area = flow.line_area(&line);
        assert!((area - river).abs() < 0.1 * river, "{area} {river}");
        // The order of the vertices does not matter.
        let back: Vec<V3> = line.iter().rev().copied().collect();
        assert_eq!(flow.line_area(&back), area);
    }

    /// The straight valley of `valley` along row `m / 2`, and a side valley
    /// up column `m / 2` that falls into it from the rows above.
    fn confluence(m: usize) -> CoarseHeights {
        let mid = (m / 2) as f64;
        from_cells(m, |face, x, y| {
            let (x, y) = (x as f64, y as f64);
            if face != 0 || !(8.0..m as f64 - 8.0).contains(&x) {
                return OCEAN;
            }
            let main = (y - mid).abs();
            let side = (x - mid).abs();
            let main_h = (main <= 3.4).then_some(100.0 + 20.0 * x + 300.0 * main);
            let side_h = (side <= 3.4 && y >= mid && y < m as f64 - 12.0)
                .then_some(100.0 + 20.0 * mid + 30.0 * (y - mid) + 300.0 * side);
            match (main_h, side_h) {
                (Some(a), Some(b)) => a.min(b),
                (Some(h), None) | (None, Some(h)) => h,
                (None, None) => OCEAN,
            }
        })
    }

    #[test]
    fn a_line_profile_never_decreases_downstream() {
        let m = 128;
        let flow = FlowMap::new(&confluence(m));
        let line: Vec<V3> = [110, 64, 12].map(|x| cell_dir(m, 0, x, m / 2 + 1)).to_vec();
        let profile = flow.line_profile(&line);
        assert!(profile.windows(2).all(|w| w[1].area >= w[0].area));
        assert!(profile.windows(2).all(|w| w[1].along > w[0].along));
        // The river grows where the side valley joins it.
        let at = |x: usize| {
            let d = cell_dir(m, 0, x, m / 2 + 1);
            let near = |s: &&FlowSample| angle(s.dir, d);
            profile
                .iter()
                .min_by(|a, b| near(a).total_cmp(&near(b)))
                .unwrap()
                .area
        };
        assert!(at(56) > 1.5 * at(72), "{} {}", at(56), at(72));
        assert_eq!(profile.last().unwrap().area, flow.line_area(&line));
    }

    #[test]
    fn a_line_that_ends_in_the_sea_grows_toward_its_mouth() {
        let m = 128;
        let flow = FlowMap::new(&confluence(m));
        // The valley meets the sea at column 8. The line goes on past the
        // coast, so its last samples drain nothing.
        for line in [[110, 64, 2], [2, 64, 110]] {
            let line: Vec<V3> = line.map(|x| cell_dir(m, 0, x, m / 2 + 1)).to_vec();
            let profile = flow.line_profile(&line);
            let source = if line[0] == cell_dir(m, 0, 110, m / 2 + 1) {
                profile.first().unwrap()
            } else {
                profile.last().unwrap()
            };
            let largest = profile.iter().map(|s| s.area).fold(0.0, f64::max);
            assert!(source.area < 0.25 * largest, "{} {largest}", source.area);
        }
    }

    #[test]
    fn a_line_from_mouth_to_source_gets_the_same_profile() {
        let m = 128;
        let flow = FlowMap::new(&confluence(m));
        let line: Vec<V3> = [110, 64, 12].map(|x| cell_dir(m, 0, x, m / 2 + 1)).to_vec();
        let back: Vec<V3> = line.iter().rev().copied().collect();
        let (a, b) = (flow.line_profile(&line), flow.line_profile(&back));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter().rev()) {
            assert_eq!(x.area, y.area);
            assert!((x.along - (1.0 - y.along)).abs() < 1e-9);
        }
    }

    #[test]
    fn a_tributary_profile_ends_no_larger_than_the_main_river() {
        let m = 128;
        let flow = FlowMap::new(&confluence(m));
        let mid = m / 2;
        // The tributary goes down the side valley, one column off, to the
        // floor of the main valley.
        let tributary: Vec<V3> = [110, 80, mid].map(|y| cell_dir(m, 0, mid + 1, y)).to_vec();
        let profile = flow.line_profile(&tributary);
        let end = profile.last().unwrap().area;
        assert!(end >= RIVER_MIN_AREA, "{end}");
        // The main river above the confluence drains more than the tributary.
        let above = flow.area(0, mid + 2, mid);
        assert!(end <= above, "{end} {above}");
        let main: Vec<V3> = [110, 64, 12].map(|x| cell_dir(m, 0, x, mid + 1)).to_vec();
        let main = flow.line_profile(&main);
        let join = cell_dir(m, 0, mid, mid);
        let near = |s: &&FlowSample| angle(s.dir, join);
        let at_join = main
            .iter()
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .unwrap();
        assert!(end <= at_join.area, "{end} {}", at_join.area);
    }

    #[test]
    fn a_line_across_a_ridge_gets_less_than_the_river_threshold() {
        let m = 256;
        // Two valleys go down to the cells with the lowest `x`, and a ridge
        // at row 128 is between them.
        let floors = [118.0, 138.0];
        let heights = from_cells(m, |face, x, y| {
            let across = floors.map(|f| (y as f64 - f).abs());
            let across = across[0].min(across[1]);
            let outside = (y as f64) < floors[0] - 3.4 || (y as f64) > floors[1] + 3.4;
            if face != 0 || !(8..m - 8).contains(&x) || outside {
                return OCEAN;
            }
            100.0 + 20.0 * x as f64 + 300.0 * across
        });
        let flow = FlowMap::new(&heights);
        assert!(flow.is_river(0, 128, 118) && flow.is_river(0, 128, 138));
        let line = [cell_dir(m, 0, 128, 122), cell_dir(m, 0, 128, 134)];
        let area = flow.line_area(&line);
        assert!(area > 0.0 && area < RIVER_MIN_AREA, "{area}");
    }

    #[test]
    fn the_distance_grows_away_from_a_river() {
        let m = 128;
        let channels = straight(m).1.channels(WORLD_KM);
        assert!(channels.has_rivers());
        // The center of cell row `m / 2` is between texel rows `m` and
        // `m + 1`.
        for x in [40, 128, 200] {
            for up in [false, true] {
                for j in 0..12 {
                    let y = if up { m + 1 + j } else { m - j };
                    let [distance, flow] = channels.texel(0, x, y);
                    let expected = (j as f64 + 0.5) * CHANNEL_SCALE;
                    if expected < 250.0 {
                        assert!((f64::from(distance) - expected).abs() <= 2.0, "{x} {j}");
                        assert!(flow > 0);
                    } else {
                        assert_eq!([distance, flow], [255, 0], "{x} {j}");
                    }
                }
            }
        }
        // `sample` blends the distance bytes.
        let (near, flow) = channels.sample(0, 128.0, m as f64 + 0.5);
        assert!((near - 0.5).abs() < 0.1 && flow > 0, "{near}");
        let (far, _) = channels.sample(0, 128.0, m as f64 + 3.5);
        assert!((far - 3.0).abs() < 0.1, "{far}");
        let (on_edge, _) = channels.sample(0, -3.0, -3.0);
        assert_eq!(
            on_edge,
            f64::from(channels.texel(0, 0, 0)[0]) / CHANNEL_SCALE
        );
        let d = cell_dir(2 * m, 0, 128, m + 2);
        assert_eq!(
            channels.at(d).0,
            f64::from(channels.texel(0, 128, m + 2)[0]) / 32.0
        );
    }

    #[test]
    fn flow_byte_grows_downstream() {
        let m = 128;
        let (_, flow) = straight(m);
        let channels = flow.channels(WORLD_KM);
        let bytes: Vec<u8> = (20..2 * m - 20)
            .map(|x| channels.texel(0, x, m)[1])
            .collect();
        assert!(bytes.iter().all(|&byte| byte > 0));
        // The water goes to the low `x` end.
        assert!(bytes.windows(2).all(|pair| pair[0] >= pair[1]), "{bytes:?}");
        assert!(bytes[0] > bytes[bytes.len() - 1] + 40, "{bytes:?}");
        // The byte follows the area of the cell above the texel.
        let area = flow.area(0, 30, m / 2);
        assert_eq!(flow_byte(RIVER_MIN_AREA), 1);
        assert_eq!(flow_byte(RIVER_MIN_AREA * 64.0), 128);
        assert_eq!(flow_byte(1.0e3), 255);
        assert!(channels.texel(0, 60, m)[1].abs_diff(flow_byte(area)) <= 3);
    }

    #[test]
    fn a_curve_ends_where_the_next_curve_starts() {
        let flow = FlowMap::new(&CoarseHeights::from_fn(64, lumpy));
        let mut rivers = flow.rivers();
        rivers.smooth();
        let count = rivers.cells.len();
        let (mut joined, mut bent) = (0, 0);
        for k in 0..count {
            let [start, middle, end] = rivers.curve(k);
            let down = rivers.down[k] as usize;
            if rivers.donor[k] == NONE {
                assert_eq!(start, rivers.pos[k], "node {k}");
            }
            if down < count && rivers.donor[down] as usize == k {
                assert_eq!(end, rivers.curve(down)[0], "node {k}");
                joined += 1;
            } else {
                assert_eq!(end, rivers.pos[down], "node {k}");
            }
            // The middle is between the node and the straight line from the
            // start to the end.
            let chord = scale(add(start, end), 0.5);
            let at = rivers.pos[k];
            assert!(angle(middle, at) <= angle(chord, at) + 1e-12, "node {k}");
            bent += usize::from(angle(chord, at) > 1e-4);
        }
        assert!(joined > 20 && bent > 5, "{joined} {bent}");
    }

    #[test]
    fn a_stream_does_not_cut_the_valley_of_a_large_river() {
        let size = 64;
        let mut data = EMPTY.repeat(size * size);
        // A stream goes along a large river, 3 texels from it.
        draw_line(&mut data, size, (10.0, 30.0), (50.0, 30.0), 255);
        draw_line(&mut data, size, (10.0, 33.0), (50.0, 33.0), 1);
        let texel = |x: usize, y: usize| {
            let at = (y * size + x) * TEXEL;
            <[u8; TEXEL]>::try_from(&data[at..at + TEXEL]).unwrap()
        };
        let three = (3.0 * CHANNEL_SCALE) as u8;
        // The line is that of the stream. The valley is that of the river.
        assert_eq!(texel(30, 33), [0, 1, three, 255]);
        let depth = |y: usize| deepest(texel(30, y).map(f64::from));
        let alone = valley_depth(0.0, 1.0);
        assert!(depth(33) > 1.9 * alone, "{} {alone}", depth(33));
        // The valley goes up from the river on each texel row.
        for y in 30..36 {
            assert!(depth(y + 1) < depth(y), "row {y}");
        }
    }

    #[test]
    fn the_ridge_height_grows_from_a_river_to_the_reach() {
        let size = 64;
        let mut map = ChannelMap::empty(size);
        draw_line(
            &mut map.data[..size * size * TEXEL],
            size,
            (0.0, 32.0),
            (63.0, 32.0),
            9,
        );
        assert_eq!(map.ridge(0, 20.0, 32.0), 0.0);
        let heights: Vec<f64> = (0..=40)
            .map(|i| map.ridge(0, 20.0, 32.0 + f64::from(i) * 0.25))
            .collect();
        assert!(heights.is_sorted());
        // The height is the distance as a part of the reach.
        let half = map.ridge(0, 20.0, 32.0 + RIDGE_REACH / 2.0);
        assert!((half - 0.5).abs() < 0.01, "{half}");
        assert_eq!(heights[40], 1.0);
        // No river is near a place on another face.
        assert_eq!(map.ridge(1, 20.0, 32.0), 1.0);
    }

    #[test]
    fn the_valley_depth_has_no_step() {
        let flow = FlowMap::new(&CoarseHeights::from_fn(64, lumpy));
        let window = Window::centered(lonlat_to_dir(10.0, 20.0), 1024, 1, 64);
        let near = window_channels(&WindowHeights::from_fn(window, lumpy), &flow, WORLD_KM);
        let map = flow.channels(WORLD_KM);
        let (mut most, mut deepest) = (0.0_f64, 0.0_f64);
        for row in 0..40 {
            let v = 20.3 + 2.1 * row as f64;
            let at = |i: usize| 16.0 + 0.125 * i as f64;
            let on_map = (0..640).map(|i| map.valley(0, at(i), v));
            let on_window = (0..640).map(|i| near.valley(at(i), v).unwrap());
            for depths in [on_map.collect::<Vec<f64>>(), on_window.collect()] {
                for pair in depths.windows(2) {
                    most = most.max((pair[1] - pair[0]).abs());
                    deepest = deepest.max(pair[0]);
                }
            }
        }
        eprintln!("most {most} deepest {deepest}");
        assert!(deepest > 0.5 && most < 0.1, "{most} {deepest}");
    }

    #[test]
    fn smoothing_keeps_the_outlet_and_the_source() {
        let m = 128;
        // The valley has a step to the next row at each third cell.
        let heights = valley(m, |x| 40.0 + (x as f64 / 3.0).floor());
        let flow = FlowMap::new(&heights);
        let mut rivers = flow.rivers();
        let before = rivers.pos.clone();
        rivers.smooth();
        let count = rivers.cells.len();
        assert!(count > 50);
        let step = std::f64::consts::FRAC_PI_2 / m as f64;
        let (mut sources, mut outlets, mut moved) = (0, 0, 0);
        for (k, &old) in before.iter().enumerate() {
            let shift = angle(rivers.pos[k], old);
            assert!(shift < step, "node {k} moved {shift}");
            if k >= count {
                // The ocean cell at the end of a river.
                assert_eq!(rivers.pos[k], old);
                let cell = cell_at(m, rivers.pos[k]);
                assert!(is_ocean(&heights, cell));
                outlets += 1;
            } else if rivers.donor[k] == NONE {
                assert_eq!(rivers.pos[k], old);
                let cell = split(m, rivers.cells[k] as usize);
                assert_eq!(rivers.pos[k], cell_dir(m, cell.0, cell.1, cell.2));
                sources += 1;
            } else if shift > 0.05 * step {
                moved += 1;
            }
        }
        assert!(sources >= 1 && outlets >= 1);
        assert!(moved > count / 4, "{moved} of {count}");
    }

    /// The place of a direction on face 0 in cells of `m`.
    fn face_cells(m: usize, d: V3) -> (f64, f64) {
        let (face, a, b) = face_of(d);
        assert_eq!(face, 0);
        let at = |a: f64| (warp(a) + 1.0) * 0.5 * m as f64;
        (at(a), at(b))
    }

    #[test]
    fn a_slanted_river_has_no_zigzag() {
        // The 8 steps of the flow give a staircase along each of these
        // directions.
        for (dx, dy) in [(2.0, 1.0), (3.0, 1.0)] {
            slanted_river(dx, dy);
        }
    }

    /// A straight valley on face 0 in the direction `dx`, `dy` of the cells.
    /// It goes down to the sea at its lower end.
    fn slanted_river(dx: f64, dy: f64) {
        let m = 128;
        let (sx, sy) = (dx / dx.hypot(dy), dy / dx.hypot(dy));
        let middle = 0.5 * m as f64;
        let heights = CoarseHeights::from_fn(m, |d| {
            let (face, a, b) = face_of(d);
            if face != 0 {
                return Elevation::default().level(-1000.0);
            }
            let (x, y) = face_cells(m, d);
            let (x, y) = (x - middle, y - middle);
            let (along, across) = (x * sx + y * sy, (y * sx - x * sy).abs());
            let land = a.abs() < 0.9 && b.abs() < 0.9 && along > -40.0;
            Elevation::default().level(if land {
                100.0 + 10.0 * (along + 40.0) + 40.0 * across
            } else {
                -1000.0
            })
        });
        let flow = FlowMap::new(&heights);
        let mut rivers = flow.rivers();
        rivers.smooth();
        // The main river, from its mouth up.
        let count = rivers.cells.len();
        let area = |k: usize| flow.area[rivers.cells[k] as usize];
        let mouth = (0..count)
            .max_by(|&a, &b| area(a).total_cmp(&area(b)))
            .unwrap();
        let mut nodes = vec![mouth];
        while rivers.donor[*nodes.last().unwrap()] != NONE {
            nodes.push(rivers.donor[*nodes.last().unwrap()] as usize);
        }
        assert!(nodes.len() > 40, "{}", nodes.len());
        // The pieces of the curves, without the 4 nodes at each end.
        let mut points = Vec::new();
        for &k in nodes[4..nodes.len() - 4].iter().rev() {
            let [a, b, c] = rivers.curve(k).map(|p| face_cells(m, normalize(p)));
            points.extend([a, b, c]);
        }
        points.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9);
        // The river comes into the valley from the side at the upper end.
        points.retain(|p| (p.0 - middle) * sx + (p.1 - middle) * sy < 50.0);
        assert!(points.len() > 60, "{}", points.len());
        let step = |i: usize| (points[i + 1].0 - points[i].0, points[i + 1].1 - points[i].1);
        for i in 0..points.len() - 2 {
            let (a, b) = (step(i), step(i + 1));
            let turn = (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1);
            let turn = turn.abs().to_degrees();
            assert!(turn < 1.0, "{dx} {dy}: piece {i} turns {turn} degrees");
        }
        for p in &points {
            let offset = ((p.1 - middle) * sx - (p.0 - middle) * sy).abs();
            assert!(offset < 0.05, "{dx} {dy}: {p:?} is {offset} cells off");
        }
    }

    /// One large slope down to a sea, with low hills on it.
    fn slope_meters(d: V3) -> f64 {
        let low = lonlat_to_dir(160.0, -20.0);
        let along = d[0] * low[0] + d[1] * low[1] + d[2] * low[2];
        -300.0
            + 1300.0 * (1.0 - along)
            + 60.0 * (40.0 * d[0]).sin() * (40.0 * d[1]).cos()
            + 40.0 * (55.0 * d[2] + 20.0 * d[0]).sin()
            + 10.0 * (300.0 * d[1]).sin() * (300.0 * d[2]).cos()
    }

    fn slope(d: V3) -> u16 {
        Elevation::default().level(slope_meters(d))
    }

    /// A valley along the equator that goes down to the west, from face 2 to
    /// face 0.
    pub(crate) fn equator_valley(d: V3) -> u16 {
        let (lon, lat) = dir_to_lonlat(d);
        let across = (lat - 0.4).abs();
        Elevation::default().level(if lon > 10.0 && lon < 80.0 && across < 3.0 {
            100.0 + 20.0 * (lon - 10.0) + 300.0 * across
        } else {
            OCEAN
        })
    }

    impl WindowFlow {
        fn rivers_count(&self) -> usize {
            let rivers = self.area.iter().filter(|&&a| f64::from(a) >= self.min_area);
            rivers.count()
        }
    }

    #[test]
    fn window_place_is_the_inverse_of_the_cell_direction() {
        let past_edges = Window {
            face: 3,
            x0: -40,
            y0: 200,
            cell: 4,
            cells: 32,
            face_size: 256,
        };
        let centered = Window::centered(lonlat_to_dir(44.0, 30.0), 1024, 2, 48);
        assert_eq!((centered.face, centered.x0 % 2, centered.y0 % 2), (0, 0, 0));
        assert_eq!(centered.cell_at(lonlat_to_dir(44.0, 30.0)), Some((24, 24)));
        for window in [past_edges, centered] {
            for y in 0..window.cells {
                for x in 0..window.cells {
                    let d = window.cell_dir(x, y);
                    let (u, v) = window.place(d).expect("the cell has a place");
                    assert!((u - x as f64 - 0.5).abs() < 1e-9, "{x} {y}: {u}");
                    assert!((v - y as f64 - 0.5).abs() < 1e-9, "{x} {y}: {v}");
                    assert_eq!(window.cell_at(d), Some((x, y)));
                }
            }
            let behind = scale(window.cell_dir(0, 0), -1.0);
            assert_eq!(window.place(behind), None);
            // A texel of the heightmap, 5 and 7 texels from the first one.
            let cell = window.cell as f64;
            let d = window.dir(5.5 / cell, 7.5 / cell);
            let (u, v) = window.channel_of_dir(d).expect("the texel has a place");
            let exact = window.channel_of_texel(window.x0 + 5, window.y0 + 7);
            assert!((u - exact.0).abs() < 1e-9 && (v - exact.1).abs() < 1e-9);
        }

        // A window on one full face has the cells of that face.
        let m = 32;
        let face = Window {
            face: 4,
            x0: 0,
            y0: 0,
            cell: 8,
            cells: m,
            face_size: 256,
        };
        let solid = solid_angles(m);
        for (i, &solid) in solid.iter().enumerate() {
            let (x, y) = (i % m, i / m);
            assert!(angle(face.cell_dir(x, y), cell_dir(m, 4, x, y)) < 1e-12);
            assert!((face.cell_solid_angle(x, y) - solid).abs() < 1e-12);
        }
        assert!(face.covers(8.0, 55.0) && !face.covers(7.9, 55.0));
        assert!(!face.covers(8.0, 55.1));
    }

    #[test]
    fn a_window_has_more_rivers_than_the_global_map() {
        let m = 256;
        let global = FlowMap::new(&CoarseHeights::from_fn(m, slope));
        // A cell of the window is a quarter of a cell of the global map.
        let window = Window::centered(lonlat_to_dir(10.0, 5.0), 1024, 1, 128);
        let on_ground = cells(m).filter(|&(face, x, y)| {
            global.is_river(face, x, y) && window.cell_at(cell_dir(m, face, x, y)).is_some()
        });
        let coarse = on_ground.count();
        let flow = WindowFlow::new(&WindowHeights::from_fn(window, slope), Some(&global));
        let fine = flow.rivers_count();
        assert!(coarse > 10, "{coarse}");
        assert!(fine > 5 * coarse, "{fine} {coarse}");
    }

    #[test]
    fn a_window_with_no_sea_drains_to_its_border() {
        let window = Window::centered(lonlat_to_dir(10.0, 5.0), 1024, 2, 64);
        let land = |d: V3| Elevation::default().level(slope_meters(d) + 2000.0);
        let heights = WindowHeights::from_fn(window, land);
        assert!(heights.levels.iter().all(|&level| level >= sea()));
        let flow = WindowFlow::new(&heights, None);
        let cells = window.cells;
        for start in 0..cells * cells {
            let (mut i, mut steps) = (start, 0);
            while flow.receiver[i] != OUT {
                i = flow.receiver[i] as usize;
                steps += 1;
                assert!(steps <= cells * cells, "the receivers make a loop");
            }
            let (x, y) = (i % cells, i / cells);
            assert!(x == 0 || y == 0 || x == cells - 1 || y == cells - 1);
        }
        assert!(flow.rivers_count() > 50);
        assert!(flow.channels(WORLD_KM).has_rivers());
    }

    #[test]
    fn a_river_keeps_its_size_when_it_enters_a_window() {
        let global = FlowMap::new(&CoarseHeights::from_fn(64, equator_valley));
        // The window is 2 cells of the global map wide, on the low part of
        // the valley.
        let window = Window::centered(lonlat_to_dir(20.0, 0.4), 8192, 2, 128);
        let heights = WindowHeights::from_fn(window, equator_valley);
        let alone = WindowFlow::new(&heights, None).channels(WORLD_KM);
        let fed = window_channels(&heights, &global, WORLD_KM);
        let size = fed.size();
        let texels = |map: &ChannelWindow| {
            let all = (0..size * size).map(|i| map.texel(i % size, i / size));
            all.collect::<Vec<_>>()
        };
        let largest = |map: &ChannelWindow| texels(map).iter().map(|t| t[1]).max().unwrap();
        assert!(largest(&alone) < 220, "{}", largest(&alone));
        assert_eq!(largest(&fed), 255);
        // The large river goes on to the side of the window.
        let on_river = texels(&fed);
        let on_river = on_river.iter().filter(|t| t[0] < 32 && t[1] >= 250);
        assert!(on_river.count() > 100);
    }

    #[test]
    fn a_cell_has_the_same_streams_in_two_windows() {
        let first = Window::centered(lonlat_to_dir(10.0, 5.0), 1024, 2, 64);
        let second = Window {
            x0: first.x0 + 40,
            y0: first.y0 + 24,
            ..first
        };
        let flows = [first, second].map(|window| {
            let flow = WindowFlow::new(&WindowHeights::from_fn(window, slope), None);
            (window, flow)
        });
        // The receiver of a cell, as a place on the face in cells.
        let receiver = |(window, flow): &(Window, WindowFlow), x: i64, y: i64| {
            let (x0, y0) = (window.x0 / 2, window.y0 / 2);
            let to = flow.receiver[((y - y0) * 64 + x - x0) as usize] as i64;
            (to % 64 + x0, to / 64 + y0)
        };
        // The cells that are 10 cells or more from the sides of each window.
        let (mut same, mut all) = (0, 0);
        for y in second.y0 / 2 + 10..first.y0 / 2 + 54 {
            for x in second.x0 / 2 + 10..first.x0 / 2 + 54 {
                all += 1;
                same += usize::from(receiver(&flows[0], x, y) == receiver(&flows[1], x, y));
            }
        }
        assert!(all > 500);
        eprintln!("the same receiver: {same} of {all}");
        assert!(same * 100 >= all * 90, "{same} of {all}");
    }

    #[test]
    fn a_window_past_a_face_edge_follows_the_land_of_the_next_face() {
        let n = 256;
        let mut map = Heightmap::new(n, Elevation::default().level(OCEAN));
        for face in [0, 2] {
            let levels: Vec<u16> = (0..n * n)
                .map(|i| equator_valley(map.texel_dir(face, i % n, i / n)))
                .collect();
            let all = TexelRect {
                x0: 0,
                y0: 0,
                x1: n,
                y1: n,
            };
            map.store_rect(face, all, &levels);
        }
        // The faces meet at longitude 45.
        let window = Window::centered(lonlat_to_dir(44.0, 0.4), n, 1, 64);
        assert_eq!(window.face, 0);
        assert!(window.x0 + 64 > n as i64 + 20);
        let heights = WindowHeights::new(&map, window);
        for y in 0..64 {
            for x in 0..64 {
                let d = window.cell_dir(x, y);
                assert_eq!(heights.level(x, y), map.sample(d), "{x} {y}");
            }
        }
        let level_at = |lon: f64, lat: f64| {
            let (x, y) = window
                .cell_at(lonlat_to_dir(lon, lat))
                .expect("in the window");
            assert!(x as i64 + window.x0 >= n as i64);
            heights.level(x, y)
        };
        assert!(level_at(48.0, 0.4) >= sea() && level_at(48.0, 6.0) < sea());

        // The river is in each column of texels, on both sides of the edge.
        let channels = WindowFlow::new(&heights, None).channels(WORLD_KM);
        let edge = 2 * (n - window.x0 as usize);
        assert!(edge > 40 && edge < 100);
        for x in 8..104 {
            let nearest = (0..128).map(|y| channels.texel(x, y)[0]).min().unwrap();
            assert!(nearest < 32, "column {x}: {nearest}");
        }
    }

    /// Run with `--release --ignored --nocapture` for the time of a window
    /// of `WINDOW_CELLS` cells on a face of 8192 texels.
    #[test]
    #[ignore]
    fn window_time_at_the_full_size() {
        let n = 8192;
        let mut map = Heightmap::new(n, Elevation::default().level(OCEAN));
        let land = TexelRect {
            x0: 3000,
            y0: 3000,
            x1: 5400,
            y1: 5400,
        };
        let levels: Vec<u16> = (0..2400 * 2400)
            .map(|i| slope(map.texel_dir(0, 3000 + i % 2400, 3000 + i / 2400)))
            .collect();
        map.store_rect(0, land, &levels);
        let global = FlowMap::new(&CoarseHeights::new(&map));
        for cell in [1, 4] {
            let window = Window::centered(map.texel_dir(0, 4200, 4200), n, cell, WINDOW_CELLS);
            let start = std::time::Instant::now();
            let heights = WindowHeights::new(&map, window);
            let read = start.elapsed();
            let start = std::time::Instant::now();
            let channels = window_channels(&heights, &global, WORLD_KM);
            eprintln!(
                "cell {cell}: heights {read:?}, channels {:?}",
                start.elapsed()
            );
            assert!(channels.has_rivers());
        }
    }

    /// Run with `--release --ignored --nocapture` for the time of the flow
    /// and the channel map at the full size.
    #[test]
    #[ignore]
    fn flow_time_at_the_full_size() {
        let heights = CoarseHeights::from_fn(FLOW_SIZE, lumpy);
        let land = heights
            .levels
            .iter()
            .filter(|&&level| level >= sea())
            .count();
        let start = std::time::Instant::now();
        let flow = FlowMap::new(&heights);
        let flow_time = start.elapsed();
        let channels = flow.channels(WORLD_KM);
        let rivers = flow
            .area
            .iter()
            .filter(|&&a| f64::from(a) >= RIVER_MIN_AREA);
        eprintln!(
            "land {:.2}, river cells {}, flow {flow_time:?}, with channels {:?}",
            land as f64 / heights.levels.len() as f64,
            rivers.count(),
            start.elapsed()
        );
        assert!(channels.has_rivers());
    }

    /// One river along the nodes at `places`, which ends in the ocean at
    /// its last place.
    fn one_river(places: &[V3]) -> Rivers {
        let n = places.len() - 1;
        Rivers {
            cells: (0..n as u32).collect(),
            pos: places.to_vec(),
            down: (1..=n as u32).collect(),
            donor: (0..n)
                .map(|k| if k == 0 { NONE } else { k as u32 - 1 })
                .collect(),
        }
    }

    fn straightened(rivers: &Rivers) -> Rivers {
        rivers.straightened(FJORD_STRAIGHT, |sum, _| normalize(sum))
    }

    /// The sum of the turns of a line at its inner points, in radians.
    fn turning(places: &[V3]) -> f64 {
        let step = |a: V3, b: V3| add(b, scale(a, -1.0));
        let turns = places
            .windows(3)
            .map(|w| angle(step(w[0], w[1]), step(w[1], w[2])));
        turns.sum()
    }

    #[test]
    fn straightening_leaves_a_straight_river() {
        let places: Vec<V3> = (0..40)
            .map(|i| lonlat_to_dir(0.05 * f64::from(i), 0.0))
            .collect();
        let straight = straightened(&one_river(&places));
        for (a, b) in straight.pos.iter().zip(&places) {
            assert!(angle(*a, *b) < 1e-12, "{a:?} {b:?}");
        }
    }

    #[test]
    fn straightening_a_zigzag_keeps_it_near_its_axis_with_less_turning() {
        let amplitude = 0.02;
        let places: Vec<V3> = (0..60)
            .map(|i| {
                let lat = if i % 2 == 0 { amplitude } else { -amplitude };
                lonlat_to_dir(0.05 * f64::from(i), lat)
            })
            .collect();
        let rivers = one_river(&places);
        let straight = straightened(&rivers);
        assert!(straight.pos != rivers.pos);
        for p in &straight.pos {
            assert!(dir_to_lonlat(*p).1.abs() <= amplitude + 1e-9, "{p:?}");
        }
        assert!(turning(&straight.pos) < turning(&places));
        // The ends stay.
        assert_eq!(straight.pos[0], places[0]);
        assert_eq!(straight.pos[59], places[59]);
    }

    #[test]
    fn the_straightened_lines_are_the_same_for_the_same_ground() {
        let lines = || {
            let flow = FlowMap::new(&CoarseHeights::from_fn(64, equator_valley));
            let map = flow.channels(WORLD_KM);
            let window = Window::centered(lonlat_to_dir(20.0, 0.4), 8192, 2, 128);
            let heights = WindowHeights::from_fn(window, equator_valley);
            let channels = window_channels(&heights, &flow, WORLD_KM);
            (
                map.straight_lines().curves().to_vec(),
                channels.straight_lines().curves().to_vec(),
            )
        };
        let (map, window) = lines();
        assert!(!map.is_empty() && !window.is_empty());
        assert!((map, window) == lines());
    }
}
