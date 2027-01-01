//! The erode brush.
//!
//! A step lowers each cell under the brush toward the cell that takes its
//! water. The sea level has no effect: the water drains over the land and
//! the sea floor to the lowest ground. The rule is stream power: the change grows with the area that
//! drains through the cell and with the slope to the receiver. The cells are
//! the cells of the coarse copy of the heightmap or the cells of a window.

mod fine_tiles;
mod particle_step;

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

pub use fine_tiles::FineTile;
pub use particle_step::ParticleBrush;
pub(crate) use particle_step::Uneven;

use crate::basin_evolve::{Sediment, Valley, spread};
use crate::channel::{ChannelCut, ChannelLines, ChannelShape};
use crate::cube::{Elevation, FACES, face_dir, face_of, unwarp, warp};
use crate::flow::{
    CoarseHeights, CubeGrid, FlowMap, Grid, NONE, OUT, RIVER_MIN_AREA, RIVER_MIN_CELLS, RUNS,
    Routing, Window, WindowHeights, box_neighbors, cell_past_edge, drop_curves, flow_noise,
    index_corners, index_dir, route_noise, solid_angles,
};
use crate::heightmap::{
    Limits, MAX_BRUSH_RADIUS, Mode, Stamp, TexelRect, UpliftRate, brush_rect, falloff, mode_octaves,
};
use crate::margin::{reach_window, window_reach};
use crate::math::{V3, add, dot, normalize};
use crate::par;
use crate::particles::RunWater;
use crate::rain::{Rain, TRACE_SPACING};
use crate::rock::{ErodeRock, RockMap, same_rock};

/// The number of cells at each side of a window where the effect of the
/// brush goes down to 0.
const FADE: usize = 4;

/// The smallest number of cells between the cells of the brushes and the
/// side of the rectangle that gives the flow of a step of `Erosion::steps`.
const NEAR_ROOM: usize = 8;

/// The number of cells between two places where a step computes the rain.
/// The rain of a cell is a blend of the 4 places around it.
const RAIN_STRIDE: usize = 8;

/// The number of small steps of one step with deposition. Each small step
/// erodes and then deposits, so that a deposit spreads.
const DEPOSIT_STEPS: usize = 8;

/// `Erosion::brush_step` computes the flow of the whole window again when the
/// brush is this number of its radii from its place at the last such flow.
/// The rivers that come to a brush that holds still do not change.
const FLOW_REACH: f64 = 3.0;

/// The cells that give the flow of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    All,
    /// The cells of a window near the brushes. No water comes in.
    Near,
    /// The cells of a window near the brushes. The rivers of the last flow of
    /// all the cells come in.
    Rivers,
}

/// One touch of the erode brush on the sphere.
#[derive(Clone, Copy, Debug)]
pub struct ErodeBrush {
    /// The brush center, a unit vector.
    pub center: V3,
    /// The brush radius as an angle, in radians.
    pub radius: f64,
    /// The part of the radius with full effect, from 0 to 1.
    pub hardness: f64,
    /// The effect at the center, from 0 to 1.
    pub flow: f64,
}

/// The cells of an erosion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErodeGrid {
    /// The cells of a `CoarseHeights`, with `size` cells along one side of a
    /// face.
    Global {
        size: usize,
    },
    Window(Window),
}

/// The weights of a quadratic B-spline for 3 cells, at the distance `t` from
/// the center of the middle one.
fn spline_weights(t: f64) -> [f64; 3] {
    [
        0.5 * (0.5 - t) * (0.5 - t),
        0.75 - t * t,
        0.5 * (0.5 + t) * (0.5 + t),
    ]
}

/// The change of one step.
#[derive(Clone)]
pub struct ErodeStep {
    grid: ErodeGrid,
    drops: Vec<u16>,
    /// The number of levels that each cell goes up, in the order of `drops`.
    /// Empty if no cell goes up.
    rises: Vec<u16>,
    /// The level of each cell of a window after the step, in the order of
    /// `drops`, if the fine relief of the texels wears down with the cells.
    /// Empty: the texels keep their fine relief.
    levels: Vec<u16>,
    rects: [Option<TexelRect>; FACES],
    limits: Limits,
    /// With `lines`, the drops of the cells away from the rivers. A river
    /// cell has the mean drop of the cells next to it that are not rivers.
    hill: Vec<u16>,
    /// The channels of the rivers of a step on the global grid. The level of
    /// a curve is its drop.
    lines: Option<ChannelLines>,
    channel: ChannelShape,
}

impl ErodeStep {
    /// The limits of the erosion of the step.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub fn grid(&self) -> ErodeGrid {
        self.grid
    }

    /// The number of levels that each cell goes down. The cells are in the
    /// order of `CoarseHeights` or of `WindowHeights`.
    pub fn drops(&self) -> &[u16] {
        &self.drops
    }

    /// The number of levels that each cell goes up, in the order of `drops`.
    /// Empty if no cell goes up.
    pub fn rises(&self) -> &[u16] {
        &self.rises
    }

    /// The rectangle of the cells of a window that change.
    #[cfg(feature = "gpu")]
    pub(crate) fn changed_cells(&self, side: usize) -> Option<TexelRect> {
        let mut out: Option<TexelRect> = None;
        for changes in [&self.drops, &self.rises] {
            for (y, row) in changes.chunks(side).enumerate() {
                let Some(first) = row.iter().position(|&c| c > 0) else {
                    continue;
                };
                let last = row.iter().rposition(|&c| c > 0).unwrap_or(first);
                let rect = TexelRect {
                    x0: first,
                    y0: y,
                    x1: last + 1,
                    y1: y + 1,
                };
                out = Some(out.map_or(rect, |out| out.union(rect)));
            }
        }
        out
    }

    pub(crate) fn set_rects(&mut self, rects: [Option<TexelRect>; FACES]) {
        self.rects = rects;
    }

    /// The step with the rises `rises`, in the order of `drops`. The texels
    /// that the step can change stay the same.
    pub fn with_rises(mut self, rises: Vec<u16>) -> ErodeStep {
        assert_eq!(rises.len(), self.drops.len(), "the number of cells");
        self.rises = rises;
        self
    }

    /// The texels of each face that the step can change: the circle of each
    /// brush and one cell around it.
    pub fn rects(&self) -> [Option<TexelRect>; FACES] {
        self.rects
    }

    /// The drops that the texels blend. With `lines`, a river cell has the
    /// drop of the ground beside it, and the channel of the river gives the
    /// drop of the texels near the river.
    pub fn hill(&self) -> &[u16] {
        if self.lines.is_some() {
            &self.hill
        } else {
            &self.drops
        }
    }

    /// The channels of the rivers. Only a step on the global grid has them.
    pub fn lines(&self) -> Option<&ChannelLines> {
        self.lines.as_ref()
    }

    /// The width of the channels.
    pub fn channel(&self) -> ChannelShape {
        self.channel
    }

    /// Whether no cell changes.
    pub fn is_empty(&self) -> bool {
        self.rects.iter().all(Option::is_none)
    }

    /// The parts `parts` of `count` equal parts of the step. All the parts
    /// together change each cell as the step does. A step with channels has
    /// all its change in the last part.
    pub fn part(&self, parts: std::ops::Range<usize>, count: usize) -> ErodeStep {
        let (start, end) = (parts.start as u32, parts.end as u32);
        let count = count.max(1) as u32;
        let last = end == count;
        let share = |&change: &u16| {
            if self.lines.is_some() {
                return if last { change } else { 0 };
            }
            let change = u32::from(change);
            (change * end / count - change * start / count) as u16
        };
        let lines = self.lines.is_some() && last;
        ErodeStep {
            drops: self.drops.iter().map(share).collect(),
            rises: self.rises.iter().map(share).collect(),
            levels: self.levels_after(end, count),
            hill: self.hill.iter().map(share).collect(),
            lines: lines.then(|| self.lines.clone()).flatten(),
            ..*self
        }
    }

    /// The levels after the first `end` of `count` equal parts of the step.
    fn levels_after(&self, end: u32, count: u32) -> Vec<u16> {
        let rest = |change: u16| {
            let change = u32::from(change);
            change - change * end / count
        };
        let cells = self.levels.iter().zip(&self.drops).enumerate();
        cells
            .map(|(i, (&level, &drop))| {
                let rise = self.rises.get(i).copied().unwrap_or(0);
                (u32::from(level) + rest(drop)).saturating_sub(rest(rise)) as u16
            })
            .collect()
    }

    /// Adds the drops and the rises of `other` to those of this step, and
    /// nets them in each cell. The sum of two drops or two rises stops at the
    /// largest level. Returns `false` and changes nothing if the two steps
    /// have different cells or if a step has channels.
    pub fn merge(&mut self, other: &ErodeStep) -> bool {
        if self.grid != other.grid || self.lines.is_some() || other.lines.is_some() {
            return false;
        }
        for (drop, add) in self.drops.iter_mut().zip(&other.drops) {
            *drop = drop.saturating_add(*add);
        }
        if !other.rises.is_empty() {
            self.rises.resize(self.drops.len(), 0);
            for (rise, add) in self.rises.iter_mut().zip(&other.rises) {
                *rise = rise.saturating_add(*add);
            }
        }
        self.net();
        if !other.is_empty() {
            self.levels.clone_from(&other.levels);
        }
        for (rect, add) in self.rects.iter_mut().zip(other.rects) {
            *rect = match (*rect, add) {
                (Some(a), Some(b)) => Some(a.union(b)),
                (a, b) => a.or(b),
            };
        }
        true
    }

    /// Takes the smaller of the drop and the rise of each cell from both.
    /// Empties `rises` if no cell goes up.
    fn net(&mut self) {
        for (drop, rise) in self.drops.iter_mut().zip(&mut self.rises) {
            let both = (*drop).min(*rise);
            *drop -= both;
            *rise -= both;
        }
        if self.rises.iter().all(|&rise| rise == 0) {
            self.rises = Vec::new();
        }
    }

    /// The step on the cells of the window `whole` with the drops and the
    /// rises of `parts`.
    /// Each part is a step on a window of the cells of `whole`, and no two
    /// parts have a cell in common. A cell of no part has no drop. With no
    /// parts, the step has `limits` and `channel`.
    pub(crate) fn of_parts(
        whole: Window,
        parts: &[ErodeStep],
        limits: Limits,
        channel: ChannelShape,
    ) -> ErodeStep {
        let mut drops = vec![0; whole.cells * whole.cells];
        let mut rises = Vec::new();
        if parts.iter().any(|part| !part.rises.is_empty()) {
            rises = vec![0; drops.len()];
        }
        let mut rects = [None; FACES];
        for part in parts {
            let ErodeGrid::Window(window) = part.grid else {
                panic!("a part is not on a window");
            };
            assert!(
                window.face == whole.face && window.cell == whole.cell,
                "a part has other cells"
            );
            let cell = whole.cell as i64;
            let x = ((window.x0 - whole.x0) / cell) as usize;
            let y = ((window.y0 - whole.y0) / cell) as usize;
            for (row, drop) in part.drops.chunks_exact(window.cells).enumerate() {
                let start = (y + row) * whole.cells + x;
                drops[start..start + window.cells].copy_from_slice(drop);
            }
            for (row, rise) in part.rises.chunks_exact(window.cells).enumerate() {
                let start = (y + row) * whole.cells + x;
                rises[start..start + window.cells].copy_from_slice(rise);
            }
            for (rect, add) in rects.iter_mut().zip(part.rects) {
                *rect = match (*rect, add) {
                    (Some(a), Some(b)) => Some(TexelRect::union(a, b)),
                    (a, b) => a.or(b),
                };
            }
        }
        let first = parts.first();
        ErodeStep {
            grid: ErodeGrid::Window(whole),
            drops,
            rises,
            levels: Vec::new(),
            rects,
            limits: first.map_or(limits, |p| p.limits),
            hill: Vec::new(),
            lines: None,
            channel: first.map_or(channel, |p| p.channel),
        }
    }

    /// The drop and the rise of a cell. `x` and `y` can be one cell past the
    /// end of the grid. Past a face edge of the global grid, the cell is the
    /// nearest cell of the face that is there. A cell past the side of a
    /// window does not change.
    pub(crate) fn cell_change(&self, face: usize, x: i64, y: i64) -> (u16, u16) {
        let i = match self.grid {
            ErodeGrid::Global { size } => {
                let m = size as i64;
                let (face, x, y) = if x >= 0 && y >= 0 && x < m && y < m {
                    (face, x as usize, y as usize)
                } else {
                    cell_past_edge(size, face, x, y)
                };
                let i = (face * size + y) * size + x;
                return (self.hill()[i], self.rises.get(i).copied().unwrap_or(0));
            }
            ErodeGrid::Window(window) => {
                let cells = window.cells as i64;
                if x < 0 || y < 0 || x >= cells || y >= cells {
                    return (0, 0);
                }
                y as usize * window.cells + x as usize
            }
        };
        (self.drops[i], self.rises.get(i).copied().unwrap_or(0))
    }

    /// The place of a texel on the cell grid, in cells. The center of the
    /// first cell is at 0. The face has `n` texels along one side. A texel
    /// too far from the face of a window has no place.
    pub(crate) fn place(&self, n: usize, face: usize, x: usize, y: usize) -> Option<(f64, f64)> {
        match self.grid {
            ErodeGrid::Global { size } => {
                let at = |x: usize| (x as f64 + 0.5) * size as f64 / n as f64 - 0.5;
                Some((at(x), at(y)))
            }
            // On the face of the window, the place is exact.
            ErodeGrid::Window(window) if window.face == face => {
                let at = |x: usize, first: i64| {
                    ((x as i64 - first) as f64 + 0.5) / window.cell as f64 - 0.5
                };
                Some((at(x, window.x0), at(y, window.y0)))
            }
            ErodeGrid::Window(window) => {
                let flat = |x: usize| unwarp((x as f64 + 0.5) / n as f64 * 2.0 - 1.0);
                let (u, v) = window.place(face_dir(face, flat(x), flat(y)))?;
                Some((u - 0.5, v - 0.5))
            }
        }
    }

    /// The drop and the rise at a texel, in levels. If a cell is one texel
    /// wide, each is that of the 4 cells around the texel, in the ratio of
    /// its distances to their centers. If a cell is wider, each is a smooth
    /// blend of the 9 cells around the texel, with the weights of a quadratic
    /// B-spline. That blend has no edge at a cell and no corner between two
    /// cells, so a channel one cell wide has no row of dots. With `lines`,
    /// the drop is the larger of that blend and the drop of the channels.
    pub(crate) fn change_at(&self, n: usize, face: usize, x: usize, y: usize) -> (f64, f64) {
        let (blend, rise) = self.blend_at(n, face, x, y);
        let Some(lines) = &self.lines else {
            return (blend, rise);
        };
        let flat = |x: usize| unwarp((x as f64 + 0.5) / n as f64 * 2.0 - 1.0);
        let p = face_dir(face, flat(x), flat(y));
        let cut = ChannelCut {
            shape: self.channel,
            depth: 0.0,
            texel: FRAC_PI_2 / n as f64,
        };
        let channel = match lines.texel_bin(face, x, y, n) {
            Some(bin) => lines.channel_drop(bin, p, &cut),
            None => 0.0,
        };
        (blend.max(channel), rise)
    }

    /// Whether the step has the levels of its cells.
    #[cfg(feature = "gpu")]
    pub(crate) fn has_levels(&self) -> bool {
        !self.levels.is_empty()
    }

    /// The level of a cell of the window after the step. Past the side of the
    /// window, it is that of the nearest cell.
    pub(crate) fn cell_level(&self, x: i64, y: i64) -> u16 {
        let ErodeGrid::Window(window) = self.grid else {
            unreachable!("only a step on a window has levels");
        };
        let last = window.cells as i64 - 1;
        let (x, y) = (x.clamp(0, last) as usize, y.clamp(0, last) as usize);
        self.levels[y * window.cells + x]
    }

    /// The smooth surface of the cells at a texel after the step, in levels.
    /// The weights are those of `blend_at`.
    fn surface_at(&self, n: usize, face: usize, x: usize, y: usize) -> Option<f64> {
        let (u, v) = self.place(n, face, x, y)?;
        let (i, j) = ((u + 0.5).floor(), (v + 0.5).floor());
        let (wu, wv) = (spline_weights(u - i), spline_weights(v - j));
        let mut surface = 0.0;
        for (dv, wv) in wv.into_iter().enumerate() {
            for (du, wu) in wu.into_iter().enumerate() {
                let level = self.cell_level(i as i64 + du as i64 - 1, j as i64 + dv as i64 - 1);
                surface += wu * wv * f64::from(level);
            }
        }
        Some(surface)
    }

    /// The number of levels that a texel goes down, rounded half up. `old`
    /// gives the level of the texel before the step.
    ///
    /// Without `levels`, it is the drop less the rise. With `levels`, the
    /// height of the texel above or below the surface of the cells gets
    /// smaller by the drop and by the rise. Without this, the part of a
    /// steep slope that is in one cell stays when the cell wears down. Its
    /// high side is then a wall, and its low side is a pit.
    pub(crate) fn net_at(
        &self,
        n: usize,
        face: usize,
        x: usize,
        y: usize,
        old: impl FnOnce() -> u16,
    ) -> f64 {
        let (drop, rise) = self.change_at(n, face, x, y);
        let mut net = drop - rise;
        if drop + rise > 0.0
            && !self.levels.is_empty()
            && let Some(after) = self.surface_at(n, face, x, y)
        {
            let old = f64::from(old());
            let above = old - (after + net);
            let left = (above.abs() - drop - rise).max(0.0).copysign(above);
            net = old - (after + left);
        }
        (net + 0.5).floor()
    }

    /// The blends of the drops and of the rises of the cells around a texel.
    fn blend_at(&self, n: usize, face: usize, x: usize, y: usize) -> (f64, f64) {
        let Some((u, v)) = self.place(n, face, x, y) else {
            return (0.0, 0.0);
        };
        let wide = match self.grid {
            ErodeGrid::Global { size } => size < n,
            ErodeGrid::Window(window) => window.cell > 1,
        };
        if !wide {
            let (i, j) = (u.floor(), v.floor());
            let (tu, tv) = (u - i, v - j);
            let cell = |du: i64, dv: i64| self.cell_change(face, i as i64 + du, j as i64 + dv);
            let (c00, c10, c01, c11) = (cell(0, 0), cell(1, 0), cell(0, 1), cell(1, 1));
            let blend = |of: fn((u16, u16)) -> u16| {
                let at = |c| f64::from(of(c));
                let top = at(c00) * (1.0 - tu) + at(c10) * tu;
                let bottom = at(c01) * (1.0 - tu) + at(c11) * tu;
                top * (1.0 - tv) + bottom * tv
            };
            return (blend(|c| c.0), blend(|c| c.1));
        }
        let (i, j) = ((u + 0.5).floor(), (v + 0.5).floor());
        let (wu, wv) = (spline_weights(u - i), spline_weights(v - j));
        let (mut drop, mut rise) = (0.0, 0.0);
        for (dv, wv) in wv.into_iter().enumerate() {
            for (du, wu) in wu.into_iter().enumerate() {
                let (d, r) =
                    self.cell_change(face, i as i64 + du as i64 - 1, j as i64 + dv as i64 - 1);
                drop += wu * wv * f64::from(d);
                rise += wu * wv * f64::from(r);
            }
        }
        (drop, rise)
    }
}

enum Cells {
    Global(CubeGrid),
    Window {
        window: Window,
        /// The water of the global rivers that come into the window.
        inflow: Vec<(usize, f64)>,
        /// The solid angle of each cell, in steradians.
        solid: Vec<f64>,
    },
}

/// The cells of a window with the solid angle of each cell. A step asks for
/// each solid angle, and the window computes it with tangents.
struct WindowGrid<'a> {
    window: &'a Window,
    solid: &'a [f64],
}

/// A rectangle of the cells of a window. The water leaves it at its sides.
struct BoxGrid<'a> {
    window: &'a Window,
    solid: &'a [f64],
    /// The first cell of the rectangle in the window, and its width.
    x0: usize,
    y0: usize,
    width: usize,
    height: usize,
}

impl BoxGrid<'_> {
    /// The index of a cell of the rectangle in the window.
    fn cell(&self, i: usize) -> usize {
        (self.y0 + i / self.width) * self.window.cells + self.x0 + i % self.width
    }
}

impl Grid for BoxGrid<'_> {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        box_neighbors(self.width, self.height, i)
    }

    fn key(&self, i: usize) -> u32 {
        self.window.key(self.cell(i))
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.solid[self.cell(i)]
    }
}

/// A grid where the water of each cell is its solid angle times its rain.
struct Rainy<'a, G> {
    grid: &'a G,
    rain: &'a [f32],
}

impl<G: Grid> Grid for Rainy<'_, G> {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        self.grid.neighbors(i)
    }

    fn key(&self, i: usize) -> u32 {
        self.grid.key(i)
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.grid.solid_angle(i) * f64::from(self.rain[i])
    }
}

impl Grid for WindowGrid<'_> {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        self.window.neighbors(i)
    }

    fn key(&self, i: usize) -> u32 {
        self.window.key(i)
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.solid[i]
    }
}

/// The flow of the ground around the window of a stroke. It gives the water
/// that comes into that window from outside. The window must be wider than
/// one cell of the ground.
pub struct OuterFlow {
    grid: ErodeGrid,
    /// The flat coordinate of each cell center along `u` and along `v`.
    flat_u: Vec<f64>,
    flat_v: Vec<f64>,
    flow: Routing,
    /// The number of cells along one side of a face of the global map.
    global_size: usize,
    /// The rivers of the global map that start outside the window of `grid`:
    /// the cell, its receiver, and the solid angle that the cell drains.
    rivers: Vec<(u32, u32, f32)>,
}

impl OuterFlow {
    /// The flow of the cells of the coarse copy. `face_size` is the number
    /// of texels along one side of a face of the heightmap.
    pub fn global(heights: &CoarseHeights, face_size: usize) -> OuterFlow {
        OuterFlow::of(Erosion::global(heights, face_size), heights.m, Vec::new())
    }

    /// The flow of the cells of a window. `global` gives the rivers that
    /// come into the window from outside.
    pub fn window(heights: &WindowHeights, global: &FlowMap) -> OuterFlow {
        let (window, m) = (heights.window, global.size());
        let rivers = global.river_cells().filter_map(|(from, to, area)| {
            let outside = window.cell_at(index_dir(m, from)).is_none();
            outside.then_some((from as u32, to as u32, area as f32))
        });
        OuterFlow::of(Erosion::window(heights, global), m, rivers.collect())
    }

    fn of(erosion: Erosion, global_size: usize, rivers: Vec<(u32, u32, f32)>) -> OuterFlow {
        OuterFlow {
            grid: erosion.grid(),
            flow: erosion.route(),
            flat_u: erosion.flat_u,
            flat_v: erosion.flat_v,
            global_size,
            rivers,
        }
    }

    /// The directions of the 4 corners of a cell.
    fn corners(&self, i: usize) -> [V3; 4] {
        match self.grid {
            ErodeGrid::Global { size } => index_corners(size, i),
            ErodeGrid::Window(window) => {
                let (x, y) = ((i % window.cells) as f64, (i / window.cells) as f64);
                [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                    .map(|(dx, dy)| window.dir(x + dx, y + dy))
            }
        }
    }

    /// The water that comes into the window of `inner` from outside: a cell
    /// of the window and a solid angle. A cell outside the window with a
    /// receiver in the window gives its part of the area that it drains to
    /// that receiver. The water goes
    /// to the lowest cell of the window in the square of the receiver, so a
    /// river comes in at its channel.
    fn inflow(&self, inner: &WindowHeights) -> Vec<(usize, f64)> {
        let window = inner.window;
        let end = window.cells as f64;
        let center = window.dir(end / 2.0, end / 2.0);
        // No direction of the window is farther from the center than a
        // corner.
        let corners = [(0.0, 0.0), (end, 0.0), (0.0, end), (end, end)];
        let reach = corners.map(|(u, v)| dot(center, window.dir(u, v)));
        let reach = reach.into_iter().fold(1.0, f64::min);

        let (side, view) = match self.grid {
            ErodeGrid::Global { size } => (size, None),
            ErodeGrid::Window(view) => (view.cells, Some(view)),
        };
        let dir = |i: usize| {
            let face = view.map_or(i / (side * side), |view| view.face);
            face_dir(face, self.flat_u[i % side], self.flat_v[i / side % side])
        };
        let mut inflow = Vec::new();
        for &from in &self.flow.order {
            let from = from as usize;
            for link in self.flow.links(from) {
                if link.to == OUT {
                    continue;
                }
                let to = link.to as usize;
                let d = dir(to);
                if dot(center, d) < reach {
                    continue;
                }
                if let Some(cell) = window.entry(dir(from), d) {
                    let cell = lowest_in(inner, self.corners(to), cell);
                    inflow.push((cell, self.flow.water[from] * link.weight));
                }
            }
        }

        // A river of the global map can come into a part of the window that
        // is outside the window of `self`.
        let Some(view) = view else {
            return inflow;
        };
        let m = self.global_size;
        for &(from, to, area) in &self.rivers {
            let (from, to) = (from as usize, to as usize);
            let d = index_dir(m, to);
            if dot(center, d) < reach {
                continue;
            }
            let Some(cell) = window.entry(index_dir(m, from), d) else {
                continue;
            };
            // A cell of `self` outside the window of `inner` has this water
            // in its area.
            let counted = view
                .cell_at(d)
                .is_some_and(|(x, y)| window.cell_at(view.cell_dir(x, y)).is_none());
            if !counted {
                let cell = lowest_in(inner, index_corners(m, to), cell);
                inflow.push((cell, f64::from(area)));
            }
        }
        inflow
    }
}

/// The height of a cell after the implicit step of stream power with n = 1
/// (Braun and Willett 2013). `lower` gives the new height, the weight, and
/// the run of each receiver that is lower than `height`. The weights are
/// scaled to sum to 1. `power` is the stream power of the cell.
fn lowered(height: f64, lower: &[(f64, f64, f64)], power: f64) -> f64 {
    let total: f64 = lower.iter().map(|&(_, weight, _)| weight).sum();
    let (mut sum, mut pull, mut floor) = (0.0, 0.0, f64::MAX);
    for &(below, weight, run) in lower {
        let f = power * weight / total / run;
        sum += f;
        pull += f * below;
        floor = floor.min(below);
    }
    ((height + pull) / (1.0 + sum)).clamp(floor, height)
}

/// The stream power of one of `count` small steps that together lower a
/// cell with fixed receivers as one step with `power` does. `factor` is
/// Σ w/L of the receivers: (1 + p·factor)^count = 1 + power·factor.
fn split_power(power: f64, factor: f64, count: usize) -> f64 {
    let f = power * factor;
    if f <= 0.0 {
        return power / count as f64;
    }
    power * ((1.0 + f).powf(1.0 / count as f64) - 1.0) / f
}

/// The settings of `deposit_on`.
struct DepositRun<'a> {
    /// The part of the excess sediment that a cell at the full effect of the
    /// brush keeps.
    keep: f64,
    /// The rate of the whole step.
    rate: f64,
    min_area: f64,
    limits: Limits,
    /// The effect of the brushes at each cell.
    weights: &'a [f32],
}

/// Sends the sediment of a small step down the receivers of `flow`, each
/// cell before its receivers, and deposits a part of it. `cell` gives the
/// index in `heights` of a cell of the flow, and the `start` of `work` gives the
/// height of each cell of the flow before the small step.
///
/// The load of a cell is the sediment from upstream and the ground that the
/// cell lost. Its transport capacity is C = P · Σ w/L·(h − h_r) · A, where P
/// is the stream power of the small step, and A is the water. A cell with more load than C keeps the part `keep` times the brush
/// effect of the excess. A channel cell spreads its deposit over the floor
/// of its valley, as the Basin brush does. A slope cell keeps half, up to
/// its highest neighbor, and gives half to its receivers by weight, each up
/// to the cell. The sediment that goes to a cell outside the brushes, or out
/// of the flow, is lost.
fn deposit_on(
    grid: &impl Grid,
    flow: &Routing,
    cell: &impl Fn(u32) -> usize,
    run: &DepositRun,
    work: &mut DepositWork,
    heights: &mut [f32],
) {
    let at = |k: usize| cell(k as u32);
    if work.area.is_empty() {
        work.area = (0..flow.water.len()).map(|k| grid.solid_angle(k)).collect();
    }
    let DepositWork {
        fixed,
        inside,
        active,
        area,
        start,
        h,
        sediment,
    } = work;
    let (fixed, inside, area) = (&fixed[..], &inside[..], &area[..]);
    for &k in active.iter() {
        let k = k as usize;
        h[k] = f64::from(heights[at(k)]);
        sediment.load[k] = 0.0;
        sediment.raised[k] = 0.0;
    }
    let valley = Valley {
        cell_area: area,
        channel_water: run.min_area,
    };
    for &k in active.iter() {
        let k = k as usize;
        let mut out = sediment.load[k] + area[k] * (start[k] - (h[k] - sediment.raised[k]));
        let links = flow.links(k);
        let slope: f64 = (links.iter())
            .map(|link| link.weight / link.run * (h[k] - h[link.to as usize]))
            .sum();
        let factor = links.iter().map(|link| link.weight / link.run).sum();
        let water = flow.water[k];
        let power = run.rate * f64::from(run.weights[at(k)]) * (water / run.min_area).sqrt();
        let power = split_power(power, factor, DEPOSIT_STEPS);
        let capacity = power * slope.max(0.0) * water;
        let keep = run.keep * f64::from(run.weights[at(k)]);
        if out > capacity && keep > 0.0 {
            let kept = keep * (out - capacity);
            out -= if flow.channel[k] {
                spread(
                    grid,
                    inside,
                    &valley,
                    flow,
                    fixed,
                    &[],
                    k,
                    kept,
                    sediment,
                    h,
                )
            } else {
                slope_deposit(grid, flow, fixed, area, k, kept, sediment, h)
            };
        }
        for link in flow.links(k) {
            if link.to != OUT && !fixed[link.to as usize] {
                sediment.load[link.to as usize] += out * link.weight;
            }
        }
    }
    for &k in active.iter() {
        let k = k as usize;
        let i = at(k);
        let old = f64::from(heights[i]);
        if h[k] != old {
            heights[i] = run.limits.apply(old, h[k].min(65535.0)) as f32;
            h[k] = f64::from(heights[i]);
        }
        start[k] = h[k];
    }
}

/// The work data of `deposit_on` for the small steps of one step. The
/// cells are those of the flow.
struct DepositWork {
    /// The cells that keep their heights: the cells outside the brushes,
    /// and the cells that drain out of the flow.
    fixed: Vec<bool>,
    inside: Vec<bool>,
    /// The cells that are not fixed, each before its receivers.
    active: Vec<u32>,
    area: Vec<f64>,
    /// The height of each active cell before the small step.
    start: Vec<f64>,
    /// The heights of the small step.
    h: Vec<f64>,
    sediment: Sediment,
}

impl DepositWork {
    fn new(
        flow: &Routing,
        cell: &impl Fn(u32) -> usize,
        weights: &[f32],
        heights: &[f32],
    ) -> DepositWork {
        let count = flow.water.len();
        let fixed: Vec<bool> = (0..count)
            .map(|k| {
                let links = flow.links(k);
                let out = links.is_empty() || links.iter().any(|l| l.to == OUT);
                weights[cell(k as u32)] <= 0.0 || out
            })
            .collect();
        let active = flow.order.iter().rev();
        let active = active.copied().filter(|&k| !fixed[k as usize]).collect();
        let h: Vec<f64> = (0..count)
            .map(|k| f64::from(heights[cell(k as u32)]))
            .collect();
        DepositWork {
            inside: fixed.iter().map(|&f| !f).collect(),
            fixed,
            active,
            area: Vec::new(),
            start: h.clone(),
            h,
            sediment: Sediment::new(count),
        }
    }
}

/// Deposits `volume` on slope cell `k` and its receivers, as `deposit_on`
/// gives, and gives the part that fits.
#[allow(clippy::too_many_arguments)]
fn slope_deposit(
    grid: &impl Grid,
    flow: &Routing,
    fixed: &[bool],
    area: &[f64],
    k: usize,
    volume: f64,
    sediment: &mut Sediment,
    h: &mut [f64],
) -> f64 {
    let top = (grid.neighbors(k).into_iter())
        .filter(|&j| j != NONE)
        .map(|j| h[j as usize])
        .fold(f64::MIN, f64::max);
    let own = (0.5 * volume / area[k]).min(top - h[k]).max(0.0);
    h[k] += own;
    let mut fitted = own * area[k];
    for link in flow.links(k) {
        let j = link.to as usize;
        if link.to == OUT || fixed[j] {
            continue;
        }
        let rise = (0.5 * volume * link.weight / area[j])
            .min(h[k] - h[j])
            .max(0.0);
        h[j] += rise;
        sediment.raised[j] += rise;
        fitted += rise * area[j];
    }
    fitted
}

/// The lowest cell of `heights` with its center in the square with these
/// corners. `middle` is the cell at the middle of the square. Of two cells
/// at one level, the result is the cell nearer to `middle`.
fn lowest_in(heights: &WindowHeights, corners: [V3; 4], middle: usize) -> usize {
    let window = heights.window;
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for corner in corners {
        let Some((u, v)) = window.place(corner) else {
            return middle;
        };
        low = [low[0].min(u), low[1].min(v)];
        high = [high[0].max(u), high[1].max(v)];
    }
    let last = (window.cells - 1) as f64;
    let span = |axis: usize| {
        let first = (low[axis] - 0.5).ceil().clamp(0.0, last) as usize;
        first..=(high[axis] - 0.5).floor().clamp(0.0, last) as usize
    };
    let (mx, my) = (middle % window.cells, middle / window.cells);
    let mut best = (heights.levels[middle], 0, middle);
    for y in span(1) {
        for x in span(0) {
            let i = y * window.cells + x;
            let far = x.abs_diff(mx).pow(2) + y.abs_diff(my).pow(2);
            best = best.min((heights.levels[i], far, i));
        }
    }
    best.2
}

/// The flat coordinate of each cell center of a window along `u` and along
/// `v`.
fn window_flat(window: &Window) -> [Vec<f64>; 2] {
    let flat = |first: i64| {
        let cells = 0..window.cells;
        let flat = cells.map(|i| unwarp(window.angle_at(first, i as f64 + 0.5)));
        flat.collect::<Vec<f64>>()
    };
    [flat(window.x0), flat(window.y0)]
}

/// The solid angle of each cell of a window, in row order.
fn window_solid(window: &Window, flat_u: &[f64], flat_v: &[f64]) -> Vec<f64> {
    // The steps of `Window::cell_solid_angle`.
    let step = |f: f64| (1.0 + f * f) * FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
    let mut solid = Vec::with_capacity(window.cells * window.cells);
    for &fv in flat_v {
        for &fu in flat_u {
            let r = 1.0 + fu * fu + fv * fv;
            solid.push(step(fu) * step(fv) / (r * r.sqrt()));
        }
    }
    solid
}

/// Calls `visit` for each cell in the circle of each brush, as
/// `Erosion::cells_under`, on cells with the flat coordinates `flat` along
/// `u` and along `v`, `side` cells along one side, and the faces `faces`.
fn cells_under(
    [flat_u, flat_v]: [&[f64]; 2],
    side: usize,
    faces: std::ops::Range<usize>,
    global: bool,
    brushes: &[ErodeBrush],
    mut visit: impl FnMut(usize, usize, usize, f64),
) {
    for (index, brush) in brushes.iter().enumerate() {
        let radius = brush.radius.clamp(1e-6, MAX_BRUSH_RADIUS);
        let hard = brush.hardness.clamp(0.0, 0.999);
        let (sin_radius, cos_radius) = radius.sin_cos();
        let c = brush.center;
        for (square, face) in faces.clone().enumerate() {
            let axis = face / 2;
            let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
            let (cn, cu, cv) = (c[axis] * sign, c[(axis + 1) % 3], c[(axis + 2) % 3]);
            // A face point is at most 54.74 degrees from the face center.
            if global && cn < (0.9554 + radius).cos() {
                continue;
            }
            // The rows or the columns that the brush circle can touch. A
            // row is on a great circle.
            let near = |flat: &[f64], along: f64| {
                let touches = |&f: &f64| (along - f * cn).abs() < sin_radius * (1.0 + f * f).sqrt();
                let first = flat.iter().position(touches)?;
                Some(first..=flat.iter().rposition(touches)?)
            };
            let (Some(xs), Some(ys)) = (near(flat_u, cu), near(flat_v, cv)) else {
                continue;
            };
            for y in ys {
                let fv = flat_v[y];
                let row = square * side + y;
                for x in xs.clone() {
                    let fu = flat_u[x];
                    let cos_angle = (cn + fu * cu + fv * cv) / (1.0 + fu * fu + fv * fv).sqrt();
                    if cos_angle <= cos_radius {
                        continue;
                    }
                    let k = cos_angle.min(1.0).acos() / radius;
                    visit(index, row, x, falloff(k, hard) * brush.flow);
                }
            }
        }
    }
}

/// The rectangle of `Erosion::near` on cells with `side` cells along one
/// side.
fn near_rect(spans: &[Option<(usize, usize)>], side: usize) -> (usize, usize, usize, usize) {
    let rows = || {
        spans
            .iter()
            .enumerate()
            .filter_map(|(y, span)| Some((y, (*span)?)))
    };
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for (y, (first, last)) in rows() {
        (x0, x1) = (x0.min(first), x1.max(last));
        (y0, y1) = (y0.min(y), y1.max(y));
    }
    let room = ((x1 - x0).max(y1 - y0) / 4).max(NEAR_ROOM);
    let last = side - 1;
    let (x0, y0) = (x0.saturating_sub(room), y0.saturating_sub(room));
    let (x1, y1) = ((x1 + room).min(last), (y1 + room).min(last));
    (x0, y0, x1 - x0 + 1, y1 - y0 + 1)
}

/// The smallest part of the rectangle `near` that holds its cells that are
/// not `fixed` and the 2 cells around them, on cells with `side` cells along
/// one side: the first cell and the size. The water leaves at the first of
/// the 2 cells, and the slope there needs the second.
fn open_rect(
    near: (usize, usize, usize, usize),
    fixed: &[bool],
    side: usize,
) -> Option<(usize, usize, usize, usize)> {
    let (x0, y0, width, height) = near;
    let (mut xs, mut ys) = ((usize::MAX, 0), (usize::MAX, 0));
    for y in y0..y0 + height {
        let row = &fixed[y * side + x0..][..width];
        let (Some(first), Some(last)) =
            (row.iter().position(|&f| !f), row.iter().rposition(|&f| !f))
        else {
            continue;
        };
        xs = (xs.0.min(x0 + first), xs.1.max(x0 + last));
        ys = (ys.0.min(y), y);
    }
    if xs.0 == usize::MAX {
        return None;
    }
    let (x, y) = (
        xs.0.saturating_sub(2).max(x0),
        ys.0.saturating_sub(2).max(y0),
    );
    let (x1, y1) = ((xs.1 + 3).min(x0 + width), (ys.1 + 3).min(y0 + height));
    Some((x, y, x1 - x, y1 - y))
}

/// The first cell of the rectangle of the flow of a step with `brushes` on
/// the cells of `window`, as `Erosion::near` gives it. `None`: no brush has
/// an effect on a cell.
pub(crate) fn near_start(window: &Window, brushes: &[ErodeBrush]) -> Option<[usize; 2]> {
    let side = window.cells;
    let [flat_u, flat_v] = window_flat(window);
    let mut spans = vec![None; side];
    let faces = window.face..window.face + 1;
    cells_under(
        [&flat_u, &flat_v],
        side,
        faces,
        false,
        brushes,
        |_, y, x, weight| {
            // The fade of `Erosion::weights` at the sides of a window.
            let edge = x.min(y).min(side - 1 - x).min(side - 1 - y);
            if weight * (edge.min(FADE) as f64) <= 0.0 {
                return;
            }
            let (first, last) = spans[y].unwrap_or((x, x));
            spans[y] = Some((first.min(x), last.max(x)));
        },
    );
    if spans.iter().all(Option::is_none) {
        return None;
    }
    let (x0, y0, _, _) = near_rect(&spans, side);
    Some([x0, y0])
}

/// Puts the whole levels that the cells of `spans` moved into `levels` and
/// into the drops and the rises of `step`. Returns whether a cell changed.
fn add_changes(
    heights: &[f32],
    levels: &mut [u16],
    spans: &[Option<(usize, usize)>],
    side: usize,
    step: &mut ErodeStep,
) -> bool {
    let mut changed = false;
    for (row, span) in spans.iter().enumerate() {
        let Some((first, last)) = *span else {
            continue;
        };
        for i in row * side + first..=row * side + last {
            let level = heights[i].round() as u16;
            if level < levels[i] {
                step.drops[i] = levels[i] - level;
            } else if level > levels[i] {
                if step.rises.is_empty() {
                    step.rises = vec![0; heights.len()];
                }
                step.rises[i] = level - levels[i];
            }
            changed |= level != levels[i];
            levels[i] = level;
        }
    }
    changed
}

/// The cells of one stroke of the erode brush. The heights are fractions of
/// a level, so a weak brush adds up over the steps.
pub struct Erosion {
    cells: Cells,
    /// The level from which the cells get no rain in `steps`, or none.
    dry: Option<u16>,
    /// The number of cells along one side of a face or of the window.
    side: usize,
    /// The number of texels along one side of a face of the heightmap.
    face_size: usize,
    /// The flat coordinate of each cell center along `u` and along `v`.
    flat_u: Vec<f64>,
    flat_v: Vec<f64>,
    /// The area that gives a stream power of 1, in steradians.
    min_area: f64,
    heights: Vec<f32>,
    /// The heights as whole levels, after the last step.
    levels: Vec<u16>,
    /// The water drains to the cells below this level. They are the cells at
    /// the lowest level of the grid, and they do not change.
    outlet: u16,
    /// The flow of the last step with the flow of all the cells.
    flow: Option<Routing>,
    /// Whether steps near the brushes came after `flow`.
    flow_old: bool,
    /// The last brush of the step that computed `flow`.
    flow_place: V3,
    /// The flow of the last step near the brushes. Only its memory is of use.
    near_flow: Option<Routing>,
    /// Whether `levels` changed after `flow`.
    stale: bool,
    limits: Limits,
    /// The width of the channels of a step on the global grid.
    channel: ChannelShape,
    rain: Rain,
    /// The rain of each cell, from the heights of the first step after a
    /// change of `rain`. It is empty when each cell gets the same rain.
    rain_cells: Vec<f32>,
    /// A cell of the window on the rain grid. `None`: the rain grid starts
    /// at the first cell of the rain.
    rain_grid: Option<[i64; 2]>,
    /// The seed of the noise of the flow.
    route_seed: u32,
    /// The branching, from 0 to 1. Zero: the flow follows the levels.
    branching: f64,
    /// The deposition of `step` and `steps`, from 0 for none to 1.
    deposition: f64,
    /// The noise of the flow of each cell, from about -1 to 1. NaN: not
    /// computed.
    route: Vec<f32>,
    /// The elevation range of the levels.
    elevation: Elevation,
    /// The water of the steps with particles.
    water: Option<Box<particle_step::Water>>,
    /// The rise of each cell in the stroke, in meters, for the steps with
    /// particles. Empty: the stroke raises no land.
    risen: Vec<f32>,
    /// How fast each cell erodes in the steps with particles if the layer has
    /// no rock. Empty: plain rock.
    hidden_rock: Vec<f32>,
    /// The device that runs the water. `None`: the CPU.
    water_device: Option<Arc<dyn RunWater>>,
    /// The rock layers. `None`: all the ground erodes at one rate.
    rock: Option<ErodeRock>,
}

/// The effect of the brushes of one step.
struct Weights {
    /// The effect at each cell.
    cells: Vec<f32>,
    /// The first and the last cell with an effect in each row.
    spans: Vec<Option<(usize, usize)>>,
    /// Whether each brush has an effect on a cell.
    hits: Vec<bool>,
}

impl Erosion {
    /// An erosion of the cells of the coarse copy. `face_size` is the number
    /// of texels along one side of a face of the heightmap.
    pub fn global(heights: &CoarseHeights, face_size: usize) -> Erosion {
        let m = heights.m;
        let flat: Vec<f64> = (0..m)
            .map(|i| unwarp((i as f64 + 0.5) / m as f64 * 2.0 - 1.0))
            .collect();
        let grid = CubeGrid {
            m,
            solid: solid_angles(m),
        };
        Erosion::new(
            Cells::Global(grid),
            m,
            face_size,
            [flat.clone(), flat],
            RIVER_MIN_AREA,
            &heights.levels,
            heights.elevation,
        )
    }

    /// An erosion of the cells of a window. `global` gives the rivers that
    /// come into the window from outside.
    pub fn window(heights: &WindowHeights, global: &FlowMap) -> Erosion {
        Erosion::of_window(heights, heights.window.inflow(global))
    }

    /// An erosion of the cells of a window that no river comes into from
    /// outside.
    pub fn window_alone(heights: &WindowHeights) -> Erosion {
        Erosion::of_window(heights, Vec::new())
    }

    fn of_window(heights: &WindowHeights, inflow: Vec<(usize, f64)>) -> Erosion {
        let window = heights.window;
        let [flat_u, flat_v] = window_flat(&window);
        let solid = window_solid(&window, &flat_u, &flat_v);
        let min_area = RIVER_MIN_CELLS * solid.iter().sum::<f64>() / solid.len() as f64;
        let cells = Cells::Window {
            window,
            inflow,
            solid,
        };
        Erosion::new(
            cells,
            window.cells,
            window.face_size,
            [flat_u, flat_v],
            min_area,
            &heights.levels,
            heights.elevation,
        )
    }

    /// An erosion of the cells of a window in the ground of `outer`. The
    /// water of `outer` comes into the window from outside.
    pub fn window_in(heights: &WindowHeights, outer: &OuterFlow) -> Erosion {
        Erosion::of_window(heights, outer.inflow(heights))
    }

    /// An erosion of the cells of a window, for a stroke that leaves the
    /// window of `self`. A cell that the window of `self` holds keeps the
    /// height that the stroke gave it there. Each other cell has the height
    /// of `heights`. The water of `outer` comes into the new window from
    /// outside. With no `outer`, no river comes in. `self` must be an
    /// erosion of a window.
    pub fn moved(&self, heights: &WindowHeights, outer: Option<&OuterFlow>) -> Erosion {
        let Cells::Window { window: old, .. } = &self.cells else {
            panic!("the erosion has no window");
        };
        let (window, side) = (heights.window, self.side);
        let last = (side - 1) as f64;
        let kept: Vec<f32> = par::cells(heights.levels.len(), |i| {
            let outside = f32::from(heights.levels[i]);
            let dir = window.cell_dir(i % window.cells, i / window.cells);
            let Some((u, v)) = old.place(dir) else {
                return outside;
            };
            let (u, v) = (u - 0.5, v - 0.5);
            if u < 0.0 || v < 0.0 || u > last || v > last {
                return outside;
            }
            // The height between the centers of the 4 old cells around.
            let (x, y) = ((u as usize).min(side - 2), (v as usize).min(side - 2));
            let (tu, tv) = ((u - x as f64) as f32, (v - y as f64) as f32);
            let at = |x: usize, y: usize| self.heights[y * side + x];
            let top = at(x, y) * (1.0 - tu) + at(x + 1, y) * tu;
            let bottom = at(x, y + 1) * (1.0 - tu) + at(x + 1, y + 1) * tu;
            top * (1.0 - tv) + bottom * tv
        });
        let levels: Vec<u16> = kept.iter().map(|h| h.round() as u16).collect();
        let heights = WindowHeights {
            window,
            levels,
            elevation: heights.elevation,
        };
        let inflow = outer.map_or_else(Vec::new, |outer| outer.inflow(&heights));
        let mut erosion = Erosion::of_window(&heights, inflow);
        erosion.heights = kept;
        erosion.limits = self.limits;
        erosion.rain = self.rain;
        erosion.route_seed = self.route_seed;
        erosion.branching = self.branching;
        if old.face == window.face && old.cell == window.cell {
            let cell = window.cell as i64;
            let from = [(window.x0 - old.x0) / cell, (window.y0 - old.y0) / cell];
            let moved = |water: &particle_step::Water| Box::new(water.moved(window.cells, from));
            erosion.water = self.water.as_deref().map(moved);
        }
        erosion.water_device = self.water_device.clone();
        erosion.rock = self.rock.as_ref().map(ErodeRock::moved);
        erosion
    }

    fn new(
        cells: Cells,
        side: usize,
        face_size: usize,
        [flat_u, flat_v]: [Vec<f64>; 2],
        min_area: f64,
        levels: &[u16],
        elevation: Elevation,
    ) -> Erosion {
        Erosion {
            cells,
            side,
            face_size,
            flat_u,
            flat_v,
            min_area,
            heights: levels.iter().map(|&level| f32::from(level)).collect(),
            levels: levels.to_vec(),
            outlet: levels
                .iter()
                .min()
                .map_or(0, |&lowest| lowest.saturating_add(1)),
            flow: None,
            flow_old: false,
            flow_place: [0.0; 3],
            near_flow: None,
            stale: true,
            limits: Limits::default(),
            channel: ChannelShape::default(),
            rain: Rain::default(),
            rain_cells: Vec::new(),
            rain_grid: None,
            route_seed: 0,
            branching: 0.0,
            deposition: 0.0,
            route: Vec::new(),
            dry: None,
            elevation,
            water: None,
            risen: Vec::new(),
            hidden_rock: Vec::new(),
            water_device: None,
            rock: None,
        }
    }

    /// Sets the cell of the window on which a corner of the rain grid of
    /// each later step falls. The cell can be outside the window.
    pub(crate) fn set_rain_grid(&mut self, cell: [i64; 2]) {
        if self.rain_grid != Some(cell) {
            self.rain_grid = Some(cell);
            self.rain_cells.clear();
        }
    }

    /// Gives the rivers of a window the stream power that they have in the
    /// larger window `whole`, which holds the cells of the window.
    pub(crate) fn share_rivers(&mut self, whole: &Window) {
        let [flat_u, flat_v] = window_flat(whole);
        let solid = window_solid(whole, &flat_u, &flat_v);
        self.min_area = RIVER_MIN_CELLS * solid.iter().sum::<f64>() / solid.len() as f64;
    }

    /// Sets the level from which the cells get no rain in each later step of
    /// `steps`, or none. Their water does not add to the flow below them.
    pub fn set_dry_above(&mut self, level: Option<u16>) {
        self.dry = level;
    }

    /// Sets the flow noise of each later step: the seed, and the branching
    /// from 0 to 1.
    pub fn set_branching(&mut self, seed: u32, branching: f64) {
        let branching = if branching.is_nan() { 0.0 } else { branching };
        self.branching = branching.clamp(0.0, 1.0);
        if seed != self.route_seed {
            self.route_seed = seed;
            self.route.clear();
        }
    }

    /// Sets the deposition of each later step of `step` and `steps`, from 0
    /// to 1. A cell with more sediment than its transport capacity keeps a
    /// part of the excess, which grows with the deposition and with the
    /// effect of the brush. 0 is no deposit.
    pub fn set_deposition(&mut self, deposition: f64) {
        let deposition = if deposition.is_nan() { 0.0 } else { deposition };
        self.deposition = deposition.clamp(0.0, 1.0);
    }

    /// Sets the limits of each later step and of each later call of `raise`.
    /// A step and `raise` do not change a cell outside the limits, and they
    /// do not move a cell past a limit.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    /// Sets the width of the channels of each later step on the global
    /// grid.
    pub fn set_channel(&mut self, channel: ChannelShape) {
        self.channel = channel;
    }

    /// Sets the rock layers of each later step, as they are at the start of
    /// the stroke. Hard rock erodes slower than plain rock, and soft rock
    /// erodes faster. With `None`, and at 0 m and below, the ground has no
    /// layers.
    pub fn set_rock(&mut self, rock: Option<RockMap>) {
        if !same_rock(self.rock.as_ref().map(ErodeRock::map), rock.as_ref()) {
            self.rock = rock.map(ErodeRock::new);
        }
    }

    /// Reads the rock of each cell with a weight.
    fn fill_rock(&mut self, weights: &[f32]) {
        if let Some(mut rock) = self.rock.take() {
            rock.fill(weights, |i| self.cell_dir(i));
            self.rock = Some(rock);
        }
    }

    /// How fast the rock of each cell of `order` erodes at the height of the
    /// cell. A step lowers a cell one time, from this height.
    fn rock_factors(
        &self,
        order: &[u32],
        cell: &(impl Fn(u32) -> usize + Sync),
        weights: &[f32],
    ) -> Option<Vec<f64>> {
        let rock = self.rock.as_ref().filter(|rock| !rock.map().is_empty())?;
        Some(par::cells(order.len(), |k| {
            let i = cell(order[k]);
            if weights[i] <= 0.0 {
                return 1.0;
            }
            let level = f64::from(self.heights[i]);
            rock.factor(
                i,
                self.elevation.min + level * self.elevation.meters_per_level(),
            )
        }))
    }

    /// Sets the rain of each later step.
    pub fn set_rain(&mut self, rain: Rain) {
        if rain != self.rain {
            self.rain = rain;
            self.rain_cells.clear();
            self.stale = true;
        }
    }

    /// The rain of each later step.
    pub(crate) fn rain(&self) -> Rain {
        self.rain
    }

    /// The rain of each cell of a window, in row order.
    pub(crate) fn cell_rain(&self) -> Vec<f32> {
        self.rain_of(0, 0, self.side, self.side)
    }

    /// The rain of the cells of a rectangle of each square, in the order of
    /// the squares, the rows, and the cells. The rectangle has its first
    /// cell at `x0` and `y0`, and `width` by `height` cells. The rain is
    /// computed at the corners of squares of `RAIN_STRIDE` cells, and a cell
    /// takes a blend of the 4 corners around it. A corner on a face edge is
    /// one direction on the sphere for the two faces, so the rain is
    /// continuous across the edge.
    fn rain_of(&self, x0: usize, y0: usize, width: usize, height: usize) -> Vec<f32> {
        let side = self.side;
        let (step, global) = match &self.cells {
            Cells::Global(grid) => (FRAC_PI_2 / grid.m as f64, true),
            Cells::Window { window, .. } => (
                FRAC_PI_2 * window.cell as f64 / window.face_size as f64,
                false,
            ),
        };
        let at = |x: usize, y: usize| f64::from(self.levels[y * side + x]);
        // The level at a place on the cells of one square. The center of
        // the first cell is at 0.
        let blend = |square: usize, u: f64, v: f64| {
            let (i, j) = (u.floor(), v.floor());
            let (tu, tv) = (u - i, v - j);
            let (i, j) = (i as i64, j as i64);
            let cell = |x: i64, y: i64| {
                let last = side as i64 - 1;
                if global {
                    let (face, x, y) = if (0..=last).contains(&x) && (0..=last).contains(&y) {
                        (square, x as usize, y as usize)
                    } else {
                        cell_past_edge(side, square, x, y)
                    };
                    f64::from(self.levels[(face * side + y) * side + x])
                } else {
                    at(x.clamp(0, last) as usize, y.clamp(0, last) as usize)
                }
            };
            let top = cell(i, j) * (1.0 - tu) + cell(i + 1, j) * tu;
            let bottom = cell(i, j + 1) * (1.0 - tu) + cell(i + 1, j + 1) * tu;
            top * (1.0 - tv) + bottom * tv
        };
        let level = |d: V3| match &self.cells {
            Cells::Global(_) => {
                let (face, a, b) = face_of(d);
                let place = |a: f64| (warp(a) + 1.0) * 0.5 * side as f64 - 0.5;
                Some(blend(face, place(a), place(b)))
            }
            Cells::Window { window, .. } => {
                let (u, v) = window.place(d)?;
                Some(blend(0, u - 0.5, v - 0.5))
            }
        };
        // The corner places along one side, in cells from the first cell:
        // the first cell, each cell on the rain grid, and the end.
        let corners = |count: usize, first: usize, anchor: Option<i64>| {
            let anchor = anchor.unwrap_or(first as i64);
            let on_grid = |k: &usize| (first as i64 + *k as i64 - anchor) % RAIN_STRIDE as i64 == 0;
            let mut places = vec![0];
            places.extend((1..count).filter(on_grid));
            places.push(count);
            places
        };
        let us = corners(width, x0, self.rain_grid.map(|g| g[0]));
        let vs = corners(height, y0, self.rain_grid.map(|g| g[1]));
        let mut rain = Vec::with_capacity(self.faces().len() * width * height);
        for face in self.faces() {
            let dir = |x: usize, y: usize| match &self.cells {
                Cells::Global(_) => {
                    let flat = |i: usize| unwarp(i as f64 / side as f64 * 2.0 - 1.0);
                    face_dir(face, flat(x0 + x), flat(y0 + y))
                }
                Cells::Window { window, .. } => window.dir((x0 + x) as f64, (y0 + y) as f64),
            };
            let mut corner = Vec::with_capacity(us.len() * vs.len());
            for &v in &vs {
                for &u in &us {
                    corner.push(self.rain.at(
                        dir(u, v),
                        step * TRACE_SPACING,
                        self.elevation,
                        level,
                    ));
                }
            }
            // The corner before a place and the part of the way to the next.
            let between = |places: &[usize], p: f64| {
                let k = places.partition_point(|&q| q as f64 <= p);
                let k = k.saturating_sub(1).min(places.len() - 2);
                let (a, b) = (places[k] as f64, places[k + 1] as f64);
                (k, ((p - a) / (b - a)).clamp(0.0, 1.0))
            };
            for y in 0..height {
                let (j, tv) = between(&vs, y as f64 + 0.5);
                for x in 0..width {
                    let (i, tu) = between(&us, x as f64 + 0.5);
                    let c = |i: usize, j: usize| corner[j * us.len() + i];
                    let top = c(i, j) * (1.0 - tu) + c(i + 1, j) * tu;
                    let bottom = c(i, j + 1) * (1.0 - tu) + c(i + 1, j + 1) * tu;
                    rain.push((top * (1.0 - tv) + bottom * tv) as f32);
                }
            }
        }
        rain
    }

    /// The cells of the erosion.
    pub fn grid(&self) -> ErodeGrid {
        match &self.cells {
            Cells::Global(grid) => ErodeGrid::Global { size: grid.m },
            Cells::Window { window, .. } => ErodeGrid::Window(*window),
        }
    }

    /// The face of each square of `side` by `side` cells.
    fn faces(&self) -> std::ops::Range<usize> {
        match &self.cells {
            Cells::Global(_) => 0..FACES,
            Cells::Window { window, .. } => window.face..window.face + 1,
        }
    }

    /// The flow of all the cells.
    fn route(&self) -> Routing {
        let mut routing = Routing::new(self.levels.len());
        self.route_into(&mut routing);
        routing
    }

    /// Computes the flow of all the cells into `routing`.
    fn route_into(&self, routing: &mut Routing) {
        let levels: Vec<f64> = self.levels.iter().map(|&l| f64::from(l)).collect();
        let rain = &self.rain_cells;
        let (noise, branching) = (&self.route, self.branching);
        match &self.cells {
            Cells::Global(grid) => {
                let levels = route_noise(grid, &levels, noise, branching);
                self.route_on(grid, None, &levels, &[], rain, routing);
            }
            Cells::Window {
                window,
                inflow,
                solid,
            } => {
                let grid = WindowGrid { window, solid };
                let levels = route_noise(&grid, &levels, noise, branching);
                let width = Some(window.cells);
                self.route_on(&grid, width, &levels, inflow, rain, routing);
            }
        }
    }

    /// Whether the flow follows the noise of `set_branching`.
    fn routes(&self) -> bool {
        self.branching > 0.0
    }

    /// Computes the noise of the flow of the cells that do not have it.
    fn fill_route(&mut self, cells: impl Iterator<Item = usize>) {
        if self.route.is_empty() {
            self.route = vec![f32::NAN; self.levels.len()];
        }
        let cell = self.cell_angle();
        let (side, first_face) = (self.side, self.faces().start);
        for i in cells {
            if self.route[i].is_nan() {
                let (row, x) = (i / side, i % side);
                let dir = face_dir(
                    first_face + row / side,
                    self.flat_u[x],
                    self.flat_v[row % side],
                );
                self.route[i] = flow_noise(dir, cell, self.route_seed);
            }
        }
    }

    /// The flow on a grid. The cells at the outlet level or above drain to
    /// the cells below it and past the end of the grid. The water of a cell
    /// is its solid angle times its rain, and `inflow` adds water from
    /// outside. With no `rain`, each cell gets the same rain. A cell with
    /// the water of a river has one receiver. A grid with `width` is a
    /// rectangle of that width, and the water leaves at its sides.
    #[allow(clippy::too_many_arguments)]
    fn route_on(
        &self,
        grid: &impl Grid,
        width: Option<usize>,
        levels: &[f64],
        inflow: &[(usize, f64)],
        rain: &[f32],
        routing: &mut Routing,
    ) {
        let outlet = f64::from(self.outlet);
        let inside: Vec<bool> = levels.iter().map(|&l| l >= outlet).collect();
        // The cells that can drain out: the cells next to the cells below
        // the outlet level, and the cells at the sides of a rectangle.
        let count = levels.len();
        let mut edge = Vec::new();
        for sink in (0..count).filter(|&i| !inside[i]) {
            let near = grid.neighbors(sink).into_iter().filter(|&j| j != NONE);
            edge.extend(near.map(|j| j as usize).filter(|&j| inside[j]));
        }
        if let Some(width) = width {
            let height = count / width;
            edge.extend((0..width).flat_map(|x| [x, (height - 1) * width + x]));
            edge.extend((0..height).flat_map(|y| [y * width, y * width + width - 1]));
        }
        edge.sort_unstable();
        edge.dedup();
        // A river that comes in at a side of a rectangle does not leave
        // there if the ground inside is lower.
        let mut entry = vec![false; count];
        for &(i, _) in inflow {
            let near = grid.neighbors(i);
            entry[i] = near
                .iter()
                .any(|&j| j != NONE && inside[j as usize] && levels[j as usize] < levels[i]);
        }
        let mut seeds = Vec::new();
        for i in edge.into_iter().filter(|&i| inside[i]) {
            let near = grid.neighbors(i);
            let out = |&&j: &&u32| (j == NONE && !entry[i]) || (j != NONE && !inside[j as usize]);
            if let Some(&j) = near.iter().find(out) {
                seeds.push((i, if j == NONE { OUT } else { j }));
            }
        }
        let mut water: Vec<f64> = if rain.is_empty() {
            (0..levels.len()).map(|i| grid.solid_angle(i)).collect()
        } else {
            let rainy = Rainy { grid, rain };
            (0..levels.len()).map(|i| rainy.solid_angle(i)).collect()
        };
        for &(i, solid) in inflow {
            water[i] += solid;
        }
        // With no branching, the seed does not change the flow.
        let seed = if self.routes() { self.route_seed } else { 0 };
        routing.set_single(true);
        routing.route(grid, &inside, &seeds, levels, &water, self.min_area, seed);
    }

    fn neighbors(&self, i: usize) -> [u32; 8] {
        match &self.cells {
            Cells::Global(grid) => grid.neighbors(i),
            Cells::Window { window, .. } => window.neighbors(i),
        }
    }

    /// Calls `visit` for each cell in the circle of each brush. It gives the
    /// index of the brush, the row and the column of the cell, and the effect
    /// of the brush there.
    fn cells_under(&self, brushes: &[ErodeBrush], visit: impl FnMut(usize, usize, usize, f64)) {
        let global = matches!(self.cells, Cells::Global(_));
        let flat = [&self.flat_u[..], &self.flat_v[..]];
        cells_under(flat, self.side, self.faces(), global, brushes, visit);
    }

    /// The effect of the brushes at each cell.
    fn weights(&self, brushes: &[ErodeBrush]) -> Weights {
        let side = self.side;
        let global = matches!(self.cells, Cells::Global(_));
        let mut weights = vec![0.0f32; self.heights.len()];
        let mut spans = vec![None; self.faces().len() * side];
        let mut hits = vec![false; brushes.len()];
        self.cells_under(brushes, |brush, row, x, mut weight| {
            if !global {
                let y = row % side;
                let edge = x.min(y).min(side - 1 - x).min(side - 1 - y);
                weight *= edge.min(FADE) as f64 / FADE as f64;
            }
            if weight <= 0.0 {
                return;
            }
            let cell = &mut weights[row * side + x];
            *cell = cell.max(weight as f32);
            let (first, last) = spans[row].unwrap_or((x, x));
            spans[row] = Some((first.min(x), last.max(x)));
            hits[brush] = true;
        });
        Weights {
            cells: weights,
            spans,
            hits,
        }
    }

    /// The effect of the brushes at each cell of a window, and the first and
    /// the last cell of each row with an effect, as `weights` gives them,
    /// computed on all threads.
    fn window_weights(&self, brushes: &[ErodeBrush]) -> (Vec<f32>, Vec<Option<(usize, usize)>>) {
        let side = self.side;
        let mut weights = vec![0.0f32; self.levels.len()];
        self.rows_under(brushes, &mut weights, |cell, x, y, weight| {
            let edge = x.min(y).min(side - 1 - x).min(side - 1 - y);
            let weight = weight * (edge.min(FADE) as f64 / FADE as f64);
            *cell = cell.max(weight as f32);
        });
        let spans = (weights.chunks(side))
            .map(|row| {
                let first = row.iter().position(|&w| w > 0.0)?;
                Some((first, row.iter().rposition(|&w| w > 0.0)?))
            })
            .collect();
        (weights, spans)
    }

    /// Raises the cells under the brushes, as raise stamps with this
    /// strength raise the texels. The effects of the brushes add up. The
    /// next step has no drop for a cell that only went up.
    pub fn raise(&mut self, brushes: &[ErodeBrush], strength: f64) {
        self.raise_at(brushes, strength, |_| (), |(), _, _| 1.0);
    }

    /// Raises the cells under the brushes, as uplift stamps with the
    /// strength and the noise of `stamp` raise the texels. The rest is as for
    /// `raise`.
    pub fn uplift(&mut self, brushes: &[ErodeBrush], stamp: &Stamp) {
        if stamp.relief <= 0.0 && stamp.irregularity <= 0.0 {
            return self.raise(brushes, stamp.strength);
        }
        let octaves = mode_octaves(Mode::Uplift, stamp.scale, self.face_size);
        let place = |p| UpliftRate::new(p, stamp, octaves);
        self.raise_at(brushes, stamp.strength, place, |place, p, brush| {
            let stamp = Stamp {
                center: brush.center,
                radius: brush.radius,
                hardness: brush.hardness,
                ..*stamp
            };
            place.at(p, &stamp)
        });
    }

    /// Raises the cells under the brushes by `strength` times `rate`, which
    /// gets the `place` of the direction of the cell, that direction, and the
    /// brush.
    fn raise_at<T: Copy + Default + Send>(
        &mut self,
        brushes: &[ErodeBrush],
        strength: f64,
        place: impl Fn(V3) -> T + Sync,
        rate: impl Fn(T, V3, &ErodeBrush) -> f64,
    ) {
        if strength.is_nan() || strength <= 0.0 {
            return;
        }
        let side = self.side;
        let mut rises = Vec::new();
        self.cells_under(brushes, |brush, row, x, weight| {
            rises.push((row * side + x, brush, weight * strength));
        });
        // The brushes of a stroke share most of their cells.
        let mut under: Vec<usize> = rises.iter().map(|&(i, ..)| i).collect();
        under.sort_unstable();
        under.dedup();
        let found = par::cells(under.len(), |k| {
            let p = self.cell_dir(under[k]);
            (p, place(p))
        });
        let mut places = vec![0; self.levels.len()];
        for (k, &i) in under.iter().enumerate() {
            places[i] = k;
        }
        let limits = self.limits;
        for (i, brush, rise) in rises {
            let old = f64::from(self.heights[i]);
            let (p, place) = found[places[i]];
            let rise = rise * rate(place, p, &brushes[brush]);
            let height = limits.apply(old, (old + rise).min(65535.0)) as f32;
            self.heights[i] = height;
            let level = height.round() as u16;
            if level != self.levels[i] {
                self.levels[i] = level;
                self.stale = true;
            }
        }
    }

    /// The window of the cells, if they are in one.
    pub(crate) fn window_grid(&self) -> Option<Window> {
        match self.grid() {
            ErodeGrid::Window(window) => Some(window),
            ErodeGrid::Global { .. } => None,
        }
    }

    /// The width of a cell at the center of a face, in radians.
    pub(crate) fn cell_angle(&self) -> f64 {
        match &self.cells {
            Cells::Global(grid) => FRAC_PI_2 / grid.m as f64,
            Cells::Window { window, .. } => FRAC_PI_2 * window.cell as f64 / self.face_size as f64,
        }
    }

    /// Sets each cell under the brushes one time. `level` gives the new
    /// level of a cell from its direction and its level. With `None`, the
    /// cell does not change. The next step has no drop for a cell that only
    /// went up.
    pub fn lift(&mut self, brushes: &[ErodeBrush], level: impl Fn(V3, u16) -> Option<u16>) {
        let side = self.side;
        let mut cells = Vec::new();
        self.cells_under(brushes, |_, row, x, _| cells.push((row, x)));
        cells.sort_unstable();
        cells.dedup();
        let first = self.faces().start;
        for (row, x) in cells {
            let face = first + row / side;
            let dir = face_dir(face, self.flat_u[x], self.flat_v[row % side]);
            let i = row * side + x;
            let Some(new) = level(dir, self.levels[i]) else {
                continue;
            };
            self.heights[i] = f32::from(new);
            if new != self.levels[i] {
                self.levels[i] = new;
                self.stale = true;
            }
        }
    }

    /// Sets the cells of a window near `centers` as `lift` does, on all
    /// threads. `radius` is an angle in radians.
    pub(crate) fn lift_near(
        &mut self,
        centers: &[V3],
        radius: f64,
        level: impl Fn(V3, u16) -> Option<u16> + Sync,
    ) {
        let Cells::Window { window, .. } = &self.cells else {
            panic!("the erosion has no window");
        };
        let cells = window.cells as f64;
        // A cell is smallest at the corners of a face.
        let room = 2.0 * radius / self.cell_angle();
        let mut sides = [cells, cells, 0.0, 0.0];
        for &center in centers {
            let (u, v) = window.place(center).unwrap_or((0.5 * cells, 0.5 * cells));
            let room = if window.place(center).is_some() {
                room
            } else {
                cells
            };
            sides = [
                sides[0].min(u - room),
                sides[1].min(v - room),
                sides[2].max(u + room),
                sides[3].max(v + room),
            ];
        }
        let [x0, y0, x1, y1] = sides.map(|side| side.clamp(0.0, cells) as usize);
        let width = x1.saturating_sub(x0);
        let cell = |k: usize| (y0 + k / width) * self.side + x0 + k % width;
        let new = par::cells(width * y1.saturating_sub(y0), |k| {
            let i = cell(k);
            level(self.cell_dir(i), self.levels[i])
        });
        let new: Vec<(usize, u16)> = (new.into_iter().enumerate())
            .filter_map(|(k, new)| Some((cell(k), new?)))
            .collect();
        for (i, new) in new {
            self.heights[i] = f32::from(new);
            self.stale |= new != self.levels[i];
            self.levels[i] = new;
        }
    }

    /// The branching of `set_branching`, from 0 to 1.
    pub(crate) fn branching(&self) -> f64 {
        self.branching
    }

    /// The unit direction of the center of cell `i`.
    pub(crate) fn cell_dir(&self, i: usize) -> V3 {
        let row = i / self.side;
        let face = self.faces().start + row / self.side;
        face_dir(
            face,
            self.flat_u[i % self.side],
            self.flat_v[row % self.side],
        )
    }

    /// The number of cells along one side of a face or of the window.
    pub(crate) fn side(&self) -> usize {
        self.side
    }

    /// The levels of the cells.
    pub(crate) fn levels(&self) -> &[u16] {
        &self.levels
    }

    /// Sets the cells under the brushes one time, as `lift` does. `level`
    /// also gets the number of each cell.
    pub(crate) fn lift_cells(
        &mut self,
        brushes: &[ErodeBrush],
        level: impl Fn(usize, V3, u16) -> Option<u16>,
    ) {
        let side = self.side;
        let mut cells = Vec::new();
        self.cells_under(brushes, |_, row, x, _| cells.push((row, x)));
        cells.sort_unstable();
        cells.dedup();
        let first = self.faces().start;
        for (row, x) in cells {
            let face = first + row / side;
            let dir = face_dir(face, self.flat_u[x], self.flat_v[row % side]);
            let i = row * side + x;
            let Some(new) = level(i, dir, self.levels[i]) else {
                continue;
            };
            self.heights[i] = f32::from(new);
            if new != self.levels[i] {
                self.levels[i] = new;
                self.stale = true;
            }
        }
    }

    /// The value of `f` for the direction of each cell of a window that is
    /// under the brushes and where `wanted` holds for its number, computed on
    /// all threads. Other cells have `None`.
    pub(crate) fn cells_under_with<T: Send + Copy>(
        &self,
        brushes: &[ErodeBrush],
        wanted: impl Fn(usize) -> bool + Sync,
        f: impl Fn(V3) -> Option<T> + Sync,
    ) -> Vec<Option<T>> {
        let mut out: Vec<(bool, Option<T>)> = vec![(false, None); self.levels.len()];
        self.rows_under(brushes, &mut out, |cell, _, _, _| cell.0 = true);
        par::rows(&mut out, self.side, |y, row| {
            for (x, cell) in row.iter_mut().enumerate() {
                let i = y * self.side + x;
                if cell.0 && wanted(i) {
                    cell.1 = f(self.cell_dir(i));
                }
            }
        });
        out.into_iter().map(|(_, value)| value).collect()
    }

    /// Calls `visit` for each cell of a window in the circle of each brush,
    /// on all threads. It gives the value of the cell in `out`, the column
    /// and the row of the cell, and the effect of the brush there.
    fn rows_under<T: Send>(
        &self,
        brushes: &[ErodeBrush],
        out: &mut [T],
        visit: impl Fn(&mut T, usize, usize, f64) + Sync,
    ) {
        let face = self.faces().start;
        par::rows(out, self.side, |y, row| {
            let flat = [&self.flat_u[..], &self.flat_v[y..=y]];
            cells_under(
                flat,
                self.side,
                face..face + 1,
                false,
                brushes,
                |_, _, x, weight| visit(&mut row[x], x, y, weight),
            );
        });
    }

    /// The change of the cells from the levels `before`, as one step: each
    /// cell drops by the levels that it is lower now. The step changes the
    /// texels under the brushes.
    pub(crate) fn drops_since(&self, before: &[u16], brushes: &[ErodeBrush]) -> ErodeStep {
        self.drops_since_to(before, &self.levels, brushes)
    }

    /// The change from the levels `before` to the levels `after`, as
    /// `drops_since` gives it.
    pub(crate) fn drops_since_to(
        &self,
        before: &[u16],
        after: &[u16],
        brushes: &[ErodeBrush],
    ) -> ErodeStep {
        let drops = before
            .iter()
            .zip(after)
            .map(|(&b, &now)| b.saturating_sub(now))
            .collect();
        ErodeStep {
            grid: self.grid(),
            drops,
            rises: Vec::new(),
            levels: Vec::new(),
            rects: self.rects(brushes, &vec![true; brushes.len()]),
            limits: self.limits,
            hill: Vec::new(),
            lines: None,
            channel: self.channel,
        }
    }

    /// The texels of each face that the cells under the brushes can change.
    /// A texel takes the drops of the cells around it, so the circle of each
    /// brush grows by the width of a cell and a half.
    pub(crate) fn rects(
        &self,
        brushes: &[ErodeBrush],
        hits: &[bool],
    ) -> [Option<TexelRect>; FACES] {
        let n = self.face_size;
        let cell = self.cell_angle();
        let mut rects = [None; FACES];
        for (brush, _) in brushes.iter().zip(hits).filter(|&(_, &hit)| hit) {
            let radius = brush.radius.clamp(1e-6, MAX_BRUSH_RADIUS) + 1.5 * cell;
            for (face, rect) in rects.iter_mut().enumerate() {
                if let Some(new) = brush_rect(n, face, brush.center, radius) {
                    *rect = Some(rect.map_or(new, |rect: TexelRect| rect.union(new)));
                }
            }
        }
        rects
    }

    /// Lowers the cells under the brushes one time. `rate` is the
    /// strength of the step. The step computes the flow from the heights
    /// that the step before it left.
    ///
    /// The water of a hillslope cell spreads to its lower neighbors, and a
    /// cell with the water of a river has one receiver. A cell goes down to
    /// the height that `lowered` gives from the new heights of its
    /// receivers that are lower than it. Thus a cell does not go below its
    /// lowest receiver at any rate. A cell that is not above a receiver does
    /// not change. Thus a flat sea floor stays, and the floor of a pit stays
    /// until the rim comes down to it.
    ///
    /// On the global grid, a river cell goes down in a channel at the full
    /// resolution of the heightmap, and the ground beside the channel goes
    /// down as the cells beside the river do.
    pub fn step(&mut self, brushes: &[ErodeBrush], rate: f64) -> ErodeStep {
        let mut step = self.step_on(brushes, rate, Reach::All, self.deposition);
        self.add_channels(&mut step);
        step
    }

    /// The same as `step`, for a stroke with many steps. In a window, most
    /// steps compute the flow of the cells near the brushes only, with the
    /// rivers that come in there. Thus the time of a step follows the size of
    /// the brushes.
    pub fn brush_step(&mut self, brushes: &[ErodeBrush], rate: f64) -> ErodeStep {
        let mut step = self.step_on(brushes, rate, Reach::Rivers, self.deposition);
        self.add_channels(&mut step);
        step
    }

    /// The water that comes into a rectangle of window cells: a cell of the
    /// rectangle and a solid angle.
    fn rivers_into(
        &self,
        flow: &Routing,
        (x0, y0, width, height): (usize, usize, usize, usize),
    ) -> Vec<(usize, f64)> {
        let side = self.side;
        let inside = |i: usize| {
            let (x, y) = (i % side, i / side);
            let (x, y) = (x.checked_sub(x0)?, y.checked_sub(y0)?);
            (x < width && y < height).then_some(y * width + x)
        };
        let mut rivers = Vec::new();
        if let Cells::Window { inflow, .. } = &self.cells {
            let own = inflow.iter();
            rivers.extend(own.filter_map(|&(i, water)| Some((inside(i)?, water))));
        }
        // The cells around the rectangle.
        let (left, top) = (x0.checked_sub(1), y0.checked_sub(1));
        let (right, bottom) = (x0 + width, y0 + height);
        let xs = left.unwrap_or(0)..=right.min(side - 1);
        let rows = [top, (bottom < side).then_some(bottom)];
        let columns = [left, (right < side).then_some(right)];
        let rows = (rows.into_iter().flatten()).flat_map(|y| xs.clone().map(move |x| y * side + x));
        let columns =
            (columns.into_iter().flatten()).flat_map(|x| (y0..bottom).map(move |y| y * side + x));
        for i in rows.chain(columns) {
            for link in flow.links(i) {
                if link.to != OUT
                    && let Some(to) = inside(link.to as usize)
                {
                    rivers.push((to, flow.water[i] * link.weight));
                }
            }
        }
        rivers
    }

    /// Gives a step on the global grid the channels of its rivers, from the
    /// flow of the last step.
    fn add_channels(&self, step: &mut ErodeStep) {
        let (Cells::Global(grid), Some(flow)) = (&self.cells, &self.flow) else {
            return;
        };
        if step.is_empty() {
            return;
        }
        let river = |i: usize| flow.is_routed(i) && flow.water[i] >= self.min_area;
        step.hill = (0..step.drops.len())
            .map(|i| {
                if !river(i) {
                    return step.drops[i];
                }
                let beside = grid.neighbors(i).into_iter().map(|j| j as usize);
                let (sum, count) = beside
                    .filter(|&j| !river(j))
                    .fold((0u32, 0u32), |(sum, count), j| {
                        (sum + u32::from(step.drops[j]), count + 1)
                    });
                (sum + count / 2).checked_div(count).unwrap_or(0) as u16
            })
            .collect();
        step.channel = self.channel;
        let (receiver, area) = flow.tree();
        let curves = drop_curves(grid.m, &receiver, &area, self.min_area, &step.drops);
        // The curves have no floodplain, so the world size has no effect.
        step.lines = Some(ChannelLines::faces(curves, grid.m, 6371.0));
    }

    /// The rectangle of window cells around the cells of `spans`: the first
    /// cell and the size. The room at each side is a quarter of the larger
    /// side of the cells, and `NEAR_ROOM` cells at least.
    fn near(&self, spans: &[Option<(usize, usize)>]) -> (usize, usize, usize, usize) {
        near_rect(spans, self.side)
    }

    /// Lowers the cells under the brushes by the implicit step of the
    /// stream power on `flow`. `cell` gives the index of a cell of the flow.
    /// Each receiver has its new height before the cells above it.
    ///
    /// With a `count` above 1, the step is one of `count` steps that together
    /// lower a cell with fixed receivers as one step at `rate` does.
    fn lower(
        &mut self,
        flow: &Routing,
        cell: &(impl Fn(u32) -> usize + Sync),
        weights: &[f32],
        rate: f64,
        count: usize,
    ) {
        let limits = self.limits;
        let mut lower = Vec::new();
        let rock = self.rock_factors(&flow.order, cell, weights);
        for (k, &at) in flow.order.iter().enumerate() {
            let i = cell(at);
            let links = flow.links(at as usize);
            if weights[i] <= 0.0 || links.iter().any(|link| link.to == OUT) {
                continue;
            }
            let height = f64::from(self.heights[i]);
            lower.clear();
            for link in links {
                let to = cell(link.to);
                let below = f64::from(self.heights[to]);
                if below < height {
                    lower.push((below, link.weight, link.run));
                }
            }
            if lower.is_empty() && self.routes() {
                // The noise of the flow gave no receiver that is lower. The
                // cell drains to its lowest neighbor.
                let near = self.neighbors(i);
                let lowest = (0..8).filter(|&k| near[k] != NONE).min_by(|&a, &b| {
                    let at = |k: usize| self.heights[near[k] as usize];
                    at(a).total_cmp(&at(b))
                });
                if let Some(k) = lowest {
                    let below = f64::from(self.heights[near[k] as usize]);
                    if below < height {
                        lower.push((below, 1.0, RUNS[k]));
                    }
                }
            }
            if lower.is_empty() {
                continue;
            }
            let area = flow.water[at as usize] / self.min_area;
            let mut power = rate * f64::from(weights[i]) * area.sqrt();
            if let Some(rock) = &rock {
                power *= rock[k];
            }
            if count > 1 {
                let total: f64 = lower.iter().map(|&(_, weight, _)| weight).sum();
                let factor = lower.iter().map(|&(_, w, run)| w / total / run).sum();
                power = split_power(power, factor, count);
            }
            let new = lowered(height, &lower, power);
            self.heights[i] = limits.apply(height, new) as f32;
        }
    }

    /// One step. If `reach` is not `All` and the cells are those of a window,
    /// the flow is that of the cells near the brushes only: the water leaves
    /// at the sides of a rectangle around them. Thus the time of the step
    /// follows the size of the brushes, and not the size of the window.
    ///
    /// With `deposition`, the step has `DEPOSIT_STEPS` small steps on one
    /// flow, and each erodes and then deposits, as `deposit_on` does. A cell
    /// that goes up has a rise.
    fn step_on(
        &mut self,
        brushes: &[ErodeBrush],
        rate: f64,
        reach: Reach,
        deposition: f64,
    ) -> ErodeStep {
        let weights = self.weights(brushes);
        self.step_under(&weights, brushes, rate, reach, deposition)
    }

    /// A step that changes no cell.
    fn empty_step(&self) -> ErodeStep {
        ErodeStep {
            grid: self.grid(),
            drops: vec![0; self.heights.len()],
            rises: Vec::new(),
            levels: Vec::new(),
            rects: [None; FACES],
            limits: self.limits,
            hill: Vec::new(),
            lines: None,
            channel: self.channel,
        }
    }

    /// The step of `step_on` with the `weights` of the brushes.
    fn step_under(
        &mut self,
        weights: &Weights,
        brushes: &[ErodeBrush],
        rate: f64,
        reach: Reach,
        deposition: f64,
    ) -> ErodeStep {
        let mut step = self.empty_step();
        if rate.is_nan() || rate <= 0.0 {
            return step;
        }
        let Weights {
            cells: weights,
            spans,
            hits,
        } = weights;
        if spans.iter().all(Option::is_none) {
            return step;
        }
        self.fill_rock(weights);
        let window = matches!(self.cells, Cells::Window { .. });
        let near = window
            && match reach {
                Reach::All => false,
                Reach::Near => true,
                Reach::Rivers => {
                    self.flow.is_some()
                        && brushes.last().is_some_and(|brush| {
                            let moved = dot(self.flow_place, brush.center).clamp(-1.0, 1.0).acos();
                            moved < FLOW_REACH * brush.radius
                        })
                }
            };
        let near = near.then(|| self.near(spans));
        let side = self.side;
        let box_cells = |(x0, y0, width, height): (usize, usize, usize, usize)| {
            (y0..y0 + height).flat_map(move |y| (0..width).map(move |x| y * side + x0 + x))
        };
        if self.routes() {
            match near {
                Some(rect) => self.fill_route(box_cells(rect)),
                None if self.flow.is_none() || self.stale || self.flow_old => {
                    self.fill_route(0..self.levels.len())
                }
                None => {}
            }
        }
        // The flow, and the index in the grid of each cell of the flow.
        let (flow, place) = match (&self.cells, near) {
            (Cells::Window { window, solid, .. }, Some(rect)) => {
                let (x0, y0, width, height) = rect;
                let grid = BoxGrid {
                    window,
                    solid,
                    x0,
                    y0,
                    width,
                    height,
                };
                let levels: Vec<f64> = box_cells(rect).map(|i| f64::from(self.levels[i])).collect();
                let noise: Vec<f32> = if self.routes() {
                    box_cells(rect).map(|i| self.route[i]).collect()
                } else {
                    Vec::new()
                };
                let levels = route_noise(&grid, &levels, &noise, self.branching);
                let rivers = match &self.flow {
                    Some(flow) if reach == Reach::Rivers => self.rivers_into(flow, rect),
                    _ => Vec::new(),
                };
                let mut rain = if self.rain.is_even() {
                    Vec::new()
                } else if reach == Reach::Rivers && !self.rain_cells.is_empty() {
                    box_cells(rect).map(|i| self.rain_cells[i]).collect()
                } else {
                    self.rain_of(x0, y0, width, height)
                };
                if let Some(dry) = self.dry {
                    if rain.is_empty() {
                        rain = vec![1.0; levels.len()];
                    }
                    for (rain, &level) in rain.iter_mut().zip(&levels) {
                        if level >= f64::from(dry) {
                            *rain = 0.0;
                        }
                    }
                }
                let mut flow = (self.near_flow.take())
                    .filter(|flow| flow.water.len() == levels.len())
                    .unwrap_or_else(|| Routing::new(levels.len()));
                self.route_on(&grid, Some(width), &levels, &rivers, &rain, &mut flow);
                if reach == Reach::Rivers {
                    self.flow_old = true;
                } else {
                    self.flow = None;
                }
                (flow, Some((x0, y0, width)))
            }
            _ => {
                let flow = match self.flow.take() {
                    Some(flow) if !self.stale && !self.flow_old => flow,
                    old => {
                        if !self.rain.is_even() && self.rain_cells.is_empty() {
                            self.rain_cells = self.rain_of(0, 0, self.side, self.side);
                        }
                        let mut flow = old.unwrap_or_else(|| Routing::new(self.levels.len()));
                        self.route_into(&mut flow);
                        self.flow_old = false;
                        flow
                    }
                };
                (flow, None)
            }
        };
        self.stale = false;
        let limits = self.limits;
        let cell = |i: u32| match place {
            Some((x0, y0, width)) => (y0 + i as usize / width) * side + x0 + i as usize % width,
            None => i as usize,
        };
        if deposition > 0.0 {
            let run = DepositRun {
                keep: deposition / DEPOSIT_STEPS as f64,
                rate,
                min_area: self.min_area,
                limits,
                weights,
            };
            let count = flow.water.len();
            let mut work = DepositWork::new(&flow, &cell, weights, &self.heights);
            for _ in 0..DEPOSIT_STEPS {
                self.lower(&flow, &cell, weights, rate, DEPOSIT_STEPS);
                let heights = &mut self.heights;
                match (&self.cells, place) {
                    (Cells::Window { window, solid, .. }, Some((x0, y0, width))) => {
                        let grid = BoxGrid {
                            window,
                            solid,
                            x0,
                            y0,
                            width,
                            height: count / width,
                        };
                        deposit_on(&grid, &flow, &cell, &run, &mut work, heights);
                    }
                    (Cells::Window { window, solid, .. }, None) => {
                        let grid = WindowGrid { window, solid };
                        deposit_on(&grid, &flow, &cell, &run, &mut work, heights);
                    }
                    (Cells::Global(grid), _) => {
                        deposit_on(grid, &flow, &cell, &run, &mut work, heights);
                    }
                }
            }
        } else {
            self.lower(&flow, &cell, weights, rate, 1);
        }
        if place.is_none() {
            self.flow = Some(flow);
            self.flow_place = brushes.last().map_or([0.0; 3], |brush| brush.center);
        } else {
            self.near_flow = Some(flow);
        }

        // A cell goes down by whole levels. The rest stays in `heights`.
        for (row, span) in spans.iter().enumerate() {
            let Some((first, last)) = *span else {
                continue;
            };
            for i in row * self.side + first..=row * self.side + last {
                let level = self.heights[i].round() as u16;
                if level < self.levels[i] {
                    step.drops[i] = self.levels[i] - level;
                    self.levels[i] = level;
                    self.stale = true;
                } else if deposition > 0.0 && level > self.levels[i] {
                    if step.rises.is_empty() {
                        step.rises = vec![0; self.heights.len()];
                    }
                    step.rises[i] = level - self.levels[i];
                    self.levels[i] = level;
                    self.stale = true;
                }
            }
        }
        if self.stale {
            step.rects = self.rects(brushes, hits);
        }
        step
    }

    /// Lowers the cells under the brushes `count` times. The strengths of
    /// the steps add up to `rate`. The result has the sums of the drops and
    /// of the rises, netted in each cell. Each
    /// step computes the flow again, so the valleys of one step collect the
    /// water of the next step. In a window, the flow is that of the cells
    /// near the brushes only.
    pub fn steps(&mut self, brushes: &[ErodeBrush], rate: f64, count: usize) -> ErodeStep {
        self.steps_with(brushes, rate, count, self.deposition)
    }

    /// The same as `steps` with no deposit.
    pub(crate) fn steps_without_deposits(
        &mut self,
        brushes: &[ErodeBrush],
        rate: f64,
        count: usize,
    ) -> ErodeStep {
        self.steps_with(brushes, rate, count, 0.0)
    }

    /// Runs `count` steps with no deposits, each with the strength `rate`, in
    /// a window. No step changes the cells of `fixed`, and the water leaves
    /// at them. Thus the time of a step follows the number of the other
    /// cells.
    pub(crate) fn cut_steps(
        &mut self,
        brushes: &[ErodeBrush],
        rate: f64,
        count: usize,
        fixed: &[bool],
    ) {
        if !matches!(self.cells, Cells::Window { .. }) {
            return;
        }
        let (weights, spans) = self.window_weights(brushes);
        if spans.iter().all(Option::is_none) {
            return;
        }
        self.fill_rock(&weights);
        let side = self.side;
        let near = self.near(&spans);
        let Some((x0, y0, width, height)) = open_rect(near, fixed, side) else {
            return;
        };
        let cell = |k: u32| (y0 + k as usize / width) * side + x0 + k as usize % width;
        let cells = width * height;
        let mut routing = Routing::new(cells);
        routing.set_single(true);
        // With no branching, the seed does not change the flow.
        let seed = if self.routes() { self.route_seed } else { 0 };
        let open: Vec<bool> = par::cells(cells, |k| !fixed[cell(k as u32)]);
        let mut water = Vec::new();
        let (mut inside, mut seeds, mut own) = (Vec::new(), Vec::new(), Vec::new());
        let mut noise: Vec<f32> = Vec::new();
        for step in 0..count {
            let Cells::Window { window, solid, .. } = &self.cells else {
                return;
            };
            let grid = BoxGrid {
                window,
                solid,
                x0,
                y0,
                width,
                height,
            };
            if step == 0 {
                // The open cells and the fixed cells next to them. The water
                // leaves at a fixed cell and at the sides of the rectangle.
                inside = par::cells(cells, |k| {
                    open[k] || (grid.neighbors(k).iter()).any(|&j| j != NONE && open[j as usize])
                });
                let at_side = |k: usize| {
                    let (x, y) = (k % width, k / width);
                    x == 0 || y == 0 || x + 1 == width || y + 1 == height
                };
                seeds = (0..cells)
                    .filter(|&k| inside[k] && (!open[k] || at_side(k)))
                    .map(|k| (k, OUT))
                    .collect();
                own = (0..cells as u32).filter(|&k| open[k as usize]).collect();
                if self.routes() {
                    // No water goes over the cells that are not inside.
                    let (angle, seed) = (self.cell_angle(), self.route_seed);
                    noise = par::cells(cells, |k| {
                        if inside[k] {
                            flow_noise(self.cell_dir(cell(k as u32)), angle, seed)
                        } else {
                            0.0
                        }
                    });
                }
            }
            if step == 0 || !self.rain.is_even() {
                let rain = if self.rain.is_even() {
                    Vec::new()
                } else {
                    // The blend of the rain starts at the first cell, so it
                    // is that of the full rectangle.
                    let all = self.rain_of(near.0, near.1, near.2, near.3);
                    par::cells(cells, |k| {
                        let (x, y) = (x0 + k % width - near.0, y0 + k / width - near.1);
                        all[y * near.2 + x]
                    })
                };
                water = par::cells(cells, |k| {
                    if !inside[k] {
                        0.0
                    } else if rain.is_empty() {
                        grid.solid_angle(k)
                    } else {
                        Rainy {
                            grid: &grid,
                            rain: &rain,
                        }
                        .solid_angle(k)
                    }
                });
            }
            let levels: Vec<f64> = par::cells(cells, |k| f64::from(self.levels[cell(k as u32)]));
            let levels = if self.routes() {
                route_noise(&grid, &levels, &noise, self.branching)
            } else {
                levels
            };
            routing.route(&grid, &inside, &seeds, &levels, &water, self.min_area, seed);
            self.lower(&routing, &cell, &weights, rate, 1);
            // A cell goes down by whole levels. The rest stays in `heights`.
            for &k in &own {
                let i = cell(k);
                let level = self.heights[i].round() as u16;
                self.levels[i] = self.levels[i].min(level);
            }
        }
        self.flow = None;
        self.stale = true;
    }

    fn steps_with(
        &mut self,
        brushes: &[ErodeBrush],
        rate: f64,
        count: usize,
        deposition: f64,
    ) -> ErodeStep {
        let count = count.max(1);
        let weights = self.weights(brushes);
        let rate = rate / count as f64;
        let mut sum = self.step_under(&weights, brushes, rate, Reach::Near, deposition);
        for _ in 1..count {
            let step = self.step_under(&weights, brushes, rate, Reach::Near, deposition);
            for (sum, drop) in sum.drops.iter_mut().zip(&step.drops) {
                *sum += drop;
            }
            if !step.rises.is_empty() {
                sum.rises.resize(sum.drops.len(), 0);
                for (sum, rise) in sum.rises.iter_mut().zip(&step.rises) {
                    *sum += rise;
                }
            }
            for (sum, rect) in sum.rects.iter_mut().zip(step.rects) {
                *sum = match (*sum, rect) {
                    (Some(a), Some(b)) => Some(a.union(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        sum.net();
        self.add_channels(&mut sum);
        sum
    }
}

/// The radius of the brush has this number of cells of the fine pass or
/// more, if the texels of the heightmap are small enough.
const FINE_RADIUS_CELLS: f64 = 256.0;

/// The number of steps of the fine pass. The first one makes the small
/// valleys, and the second one collects their water.
const FINE_STEPS: usize = 2;

/// The rate of the fine pass, as a part of the rate of the stroke.
const FINE_PART: f64 = 0.5;

/// The largest rate of the fine pass. A long stroke at one place gets no
/// stronger pass, because a strong pass cuts the ridges away.
const FINE_MOST: f64 = 10.0;

/// One brush of a step of a stroke.
#[derive(Clone, Copy, Debug)]
struct Touch {
    brush: ErodeBrush,
    /// The number of the step. The brushes of one step do not add up.
    step: usize,
    rate: f64,
}

/// The steps of an erode stroke, for the fine pass after it. The stroke has
/// large cells, and the fine pass cuts the small valleys.
#[derive(Clone, Debug, Default)]
pub struct FineErosion {
    touches: Vec<Touch>,
    steps: usize,
}

/// The touches of one window of the fine pass.
pub struct FinePart {
    window: Window,
    touches: Vec<Touch>,
}

impl FinePart {
    pub fn window(&self) -> Window {
        self.window
    }
}

impl FineErosion {
    /// Adds a step of the stroke, with the brushes and the rate of
    /// `Erosion::step`.
    pub fn push(&mut self, brushes: &[ErodeBrush], rate: f64) {
        // A pen that holds still repeats its brush.
        if let ([brush], Some(last)) = (brushes, self.touches.last_mut())
            && last.step + 1 == self.steps
            && (last.brush.center, last.brush.radius) == (brush.center, brush.radius)
            && (last.brush.hardness, last.brush.flow) == (brush.hardness, brush.flow)
        {
            last.rate += rate;
            return;
        }
        let step = self.steps;
        self.touches
            .extend(brushes.iter().map(|&brush| Touch { brush, step, rate }));
        self.steps += 1;
    }

    /// The windows of the fine pass on a heightmap with this face size.
    /// `cell` is the width of a cell of the stroke, in texels. There are none
    /// if the cells of the stroke are as small as those of the fine pass.
    /// Each touch is in one part, and a long stroke has more than one part.
    pub fn parts(&self, cell: usize, face_size: usize) -> Vec<FinePart> {
        let radius = (self.touches.iter())
            .map(|touch| touch.brush.radius)
            .fold(0.0, f64::max);
        let texels = radius * face_size as f64 / FRAC_PI_2;
        let mut fine = 1;
        while 2 * fine < cell && texels / (2 * fine) as f64 >= FINE_RADIUS_CELLS {
            fine *= 2;
        }
        if fine >= cell {
            return Vec::new();
        }
        let most = window_reach(fine, face_size);
        let end = |center: V3, touch: &Touch| {
            dot(center, touch.brush.center).clamp(-1.0, 1.0).acos() + touch.brush.radius
        };
        let mut parts = Vec::new();
        let mut rest = self.touches.clone();
        while let Some(first) = rest.first() {
            // The window is around the middle of the touches near the first
            // one, so it holds many touches.
            let start = first.brush.center;
            let sum = (rest.iter())
                .filter(|touch| end(start, touch) <= most)
                .fold([0.0; 3], |sum, touch| add(sum, touch.brush.center));
            let middle = normalize(add(sum, start));
            let holds = |center: V3| rest.iter().any(|touch| end(center, touch) <= most);
            let center = if holds(middle) { middle } else { start };
            let (touches, others): (Vec<Touch>, Vec<Touch>) =
                (rest.iter()).partition(|touch| end(center, touch) <= most);
            if touches.is_empty() {
                // The brush is larger than a window.
                rest.remove(0);
                continue;
            }
            let reach = (touches.iter())
                .map(|touch| end(center, touch))
                .fold(0.0, f64::max);
            let window = reach_window(center, reach, fine, face_size);
            parts.push(FinePart { window, touches });
            rest = others;
        }
        parts
    }
}

impl Erosion {
    /// The sum of the rates that the touches of a stroke gave each cell.
    fn sum_touches(&self, touches: &[Touch]) -> Vec<f32> {
        let side = self.side;
        let face = self.faces().start;
        let mut cells = vec![0.0f32; self.levels.len()];
        par::rows(&mut cells, side, |y, row| {
            let flat = [&self.flat_u[..], &self.flat_v[y..=y]];
            let mut near = vec![0.0f64; side];
            for step in touches.chunk_by(|a, b| a.step == b.step) {
                let (mut first, mut last) = (side, 0);
                for touch in step {
                    let brush = [touch.brush];
                    cells_under(
                        flat,
                        side,
                        face..face + 1,
                        false,
                        &brush,
                        |_, _, x, weight| {
                            near[x] = near[x].max(weight);
                            (first, last) = (first.min(x), last.max(x + 1));
                        },
                    );
                }
                for x in first..last {
                    row[x] += (near[x] * step[0].rate) as f32;
                    near[x] = 0.0;
                }
            }
        });
        cells
    }

    /// Erodes the cells of the window of `part`, as one part of the fine
    /// pass of a stroke. The strength at a cell follows the sum of the rates
    /// that the stroke gave it.
    pub fn fine(&mut self, part: &FinePart) -> ErodeStep {
        let side = self.side;
        let mut cells = self.sum_touches(&part.touches);
        par::rows(&mut cells, side, |y, row| {
            for (x, cell) in row.iter_mut().enumerate() {
                let edge = x.min(y).min(side - 1 - x).min(side - 1 - y);
                let rate = (f64::from(*cell) * FINE_PART / FINE_MOST).min(1.0);
                *cell = (rate * edge.min(FADE) as f64 / FADE as f64) as f32;
            }
        });
        let spans = (cells.chunks(side))
            .map(|row| {
                let first = row.iter().position(|&w| w > 0.0)?;
                Some((first, row.iter().rposition(|&w| w > 0.0)?))
            })
            .collect();
        let brushes: Vec<ErodeBrush> = part.touches.iter().map(|touch| touch.brush).collect();
        let weights = Weights {
            cells,
            spans,
            hits: vec![true; brushes.len()],
        };
        let rate = FINE_MOST / FINE_STEPS as f64;
        let mut sum = self.step_under(&weights, &brushes, rate, Reach::All, self.deposition);
        for _ in 1..FINE_STEPS {
            let step = self.step_under(&weights, &brushes, rate, Reach::All, self.deposition);
            sum.merge(&step);
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::SQRT_2;

    use crate::cube::Elevation;
    use crate::flow::tests::{OCEAN, equator_valley, from_cells, lumpy};
    use crate::flow::{FLOW_SIZE, WINDOW_CELLS, cell_at, cell_dir, sea};
    use crate::heightmap::{Heightmap, Mode, Stamp};
    use crate::math::{angle, lonlat_to_dir, normalize};

    const _: fn() = || {
        fn is_send<T: Send>() {}
        is_send::<Erosion>();
    };

    /// A strip of land on face 0, 7 cells wide. The middle row is a valley
    /// that goes down to the cell with the lowest `x`, by `fall` meters for
    /// each cell.
    fn strip(m: usize, fall: f64) -> CoarseHeights {
        from_cells(m, |face, x, y| {
            let across = (y as f64 - 24.0).abs();
            if face != 0 || !(8..m - 8).contains(&x) || across > 3.4 {
                return OCEAN;
            }
            100.0 + fall * x as f64 + 300.0 * across
        })
    }

    /// The drop of the valley cell at `x` after one step of a brush that
    /// covers that cell only.
    fn drop_of_one_cell(heights: &CoarseHeights, x: usize) -> u16 {
        let m = heights.size();
        let mut erosion = Erosion::global(heights, 8192);
        let brush = ErodeBrush {
            center: cell_dir(m, 0, x, 24),
            radius: 0.02,
            hardness: 1.0,
            flow: 1.0,
        };
        let step = erosion.step(&[brush], 0.01);
        let cell = 24 * m + x;
        let others = step.drops().iter().enumerate().filter(|&(i, _)| i != cell);
        assert!(others.into_iter().all(|(_, &drop)| drop == 0));
        assert_eq!(step.grid(), ErodeGrid::Global { size: m });
        step.drops()[cell]
    }

    /// Brushes on the 26 directions of the faces, the edges, and the corners
    /// of a cube.
    fn brushes_on_all_sides() -> Vec<ErodeBrush> {
        let mut brushes = Vec::new();
        for i in (0..27).filter(|&i| i != 13) {
            let part = |k: i32| f64::from(i / k % 3 - 1);
            brushes.push(ErodeBrush {
                center: normalize([part(1), part(3), part(9)]),
                radius: 0.3,
                hardness: 0.3,
                flow: 1.0,
            });
        }
        brushes
    }

    /// The cells that a step left below their receivers.
    fn pit_cells(erosion: &Erosion) -> usize {
        let flow = erosion.flow.as_ref().expect("a step ran");
        let cells = flow.order.iter().filter(|&&i| {
            let to = flow.receiver(i as usize).unwrap_or(OUT);
            to != OUT && erosion.levels[i as usize] < erosion.levels[to as usize]
        });
        cells.count()
    }

    #[test]
    fn the_drop_grows_with_the_area_and_with_the_slope() {
        let m = 48;
        let (gentle, steep) = (strip(m, 20.0), strip(m, 40.0));
        // The valley has one slope. The cell at 14 drains more land than the
        // cell at 30.
        let high = drop_of_one_cell(&gentle, 30);
        let low = drop_of_one_cell(&gentle, 14);
        assert!(high > 0 && low > high, "{low} {high}");
        // The two valleys drain the same area at one cell.
        assert!(drop_of_one_cell(&steep, 30) > high);
    }

    #[test]
    fn the_flow_follows_the_lowered_land() {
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
        // The brushes cover the pit and the path of its water to the sea.
        let flow = FlowMap::new(&heights);
        let mut cell = cell_at(m, middle);
        let mut brushes = Vec::new();
        while let Some(next) = flow.receiver(cell.0, cell.1, cell.2) {
            brushes.push(ErodeBrush {
                center: cell_dir(m, cell.0, cell.1, cell.2),
                radius: 0.3,
                hardness: 1.0,
                flow: 1.0,
            });
            cell = next;
        }
        let mut erosion = Erosion::global(&heights, 8192);
        erosion.step(&brushes, 1e-9);
        let first = erosion.flow.as_ref().expect("a step ran");
        let (receiver, area) = first.tree();
        let lake = pit_cells(&erosion);
        assert!(lake > 50, "{lake}");
        for _ in 0..30 {
            erosion.step(&brushes, 0.05);
        }
        let last = erosion.flow.as_ref().expect("a step ran");
        let (last_receiver, last_area) = last.tree();
        assert!(last_receiver != receiver && last_area != area);
        // The rim goes down, and the pit drains.
        let lake_after = pit_cells(&erosion);
        assert!(lake_after < lake / 2, "{lake_after} of {lake}");
    }

    #[test]
    fn a_cell_stays_above_its_receiver_at_each_rate() {
        let heights = CoarseHeights::from_fn(48, lumpy);
        let brushes = brushes_on_all_sides();
        let sea = sea();
        for rate in [0.01, 0.1, 1.0, 10.0, 1e3, 1e6] {
            let mut erosion = Erosion::global(&heights, 8192);
            let (mut land, mut sea_floor) = (0, 0);
            for _ in 0..4 {
                let before = erosion.heights.clone();
                let step = erosion.step(&brushes, rate);
                for (&drop, &level) in step.drops().iter().zip(&heights.levels) {
                    land += usize::from(drop > 0 && level >= sea);
                    sea_floor += usize::from(drop > 0 && level < sea);
                }
                let flow = erosion.flow.as_ref().expect("a step ran");
                for &i in &flow.order {
                    let i = i as usize;
                    assert!(erosion.heights[i] <= before[i], "rate {rate}, cell {i}");
                    // The lowest of the receivers that are lower than the
                    // cell before its step.
                    let lower = flow.links(i).iter().filter(|link| link.to != OUT);
                    let lower = lower
                        .map(|link| link.to as usize)
                        .filter(|&to| erosion.heights[to] < before[i]);
                    let lowest =
                        lower.min_by(|&a, &b| erosion.heights[a].total_cmp(&erosion.heights[b]));
                    let Some(to) = lowest else {
                        continue;
                    };
                    assert!(
                        erosion.heights[i] >= erosion.heights[to],
                        "rate {rate}, cell {i}"
                    );
                    assert!(
                        erosion.levels[i] >= erosion.levels[to],
                        "rate {rate}, cell {i}"
                    );
                }
            }
            assert!(
                land > 100 && sea_floor > 100,
                "rate {rate}: {land} {sea_floor}"
            );
        }
    }

    /// `strip` with a sea floor past the mouth of the valley. The floor goes
    /// down from 290 m below the sea to 920 m below it. The other sea floor
    /// is flat.
    fn strip_with_a_shelf(m: usize) -> CoarseHeights {
        from_cells(m, |face, x, y| {
            let across = (y as f64 - 24.0).abs();
            if face != 0 || x >= m - 8 || across > 3.4 {
                return OCEAN;
            }
            if x < 8 {
                return -200.0 - 90.0 * (8 - x) as f64;
            }
            100.0 + 20.0 * x as f64 + 300.0 * across
        })
    }

    #[test]
    fn a_river_mouth_and_a_sloped_sea_floor_go_down() {
        let m = 48;
        let heights = strip_with_a_shelf(m);
        let sea = sea();
        let cell = |x: usize| 24 * m + x;
        assert!(heights.levels[cell(8)] > sea && heights.levels[cell(7)] < sea);
        let mut erosion = Erosion::global(&heights, 8192);
        // The brush covers the mouth of the river, the sea floor that goes
        // down from it, and a part of the flat sea floor.
        let brush = ErodeBrush {
            center: cell_dir(m, 0, 6, 24),
            radius: 0.3,
            hardness: 1.0,
            flow: 1.0,
        };
        for _ in 0..5 {
            assert!(!erosion.step(&[brush], 0.2).is_empty());
        }
        // The cell at the coast is under water, so the coast is at a new
        // place.
        assert!(erosion.levels[cell(8)] < sea, "{}", erosion.levels[cell(8)]);
        // The valley goes on down the sea floor.
        for x in 2..8 {
            assert!(erosion.levels[cell(x)] < heights.levels[cell(x)], "{x}");
        }
        let flat = Elevation::default().level(OCEAN);
        let mut under_the_brush = 0;
        for (i, (&old, &new)) in heights.levels.iter().zip(&erosion.levels).enumerate() {
            assert!(new >= flat && new <= old, "cell {i}");
            if old == flat {
                assert_eq!(new, old, "cell {i}");
                let d = cell_dir(m, i / (m * m), i % m, i / m % m);
                under_the_brush += usize::from(angle(d, brush.center) < 0.25);
            }
        }
        assert!(under_the_brush > 100, "{under_the_brush}");
    }

    /// `lumpy`, moved down so that the low ground is at level 0.
    fn deep(d: V3) -> u16 {
        lumpy(d).saturating_sub(25_000)
    }

    #[test]
    fn no_cell_goes_below_level_0() {
        let heights = CoarseHeights::from_fn(48, deep);
        let at_0 = heights.levels.iter().filter(|&&level| level == 0).count();
        assert!(at_0 > 500, "{at_0}");
        let brushes = brushes_on_all_sides();
        let mut erosion = Erosion::global(&heights, 8192);
        for _ in 0..10 {
            let before = erosion.levels.clone();
            let step = erosion.step(&brushes, 1e6);
            for (i, (&old, &new)) in before.iter().zip(&erosion.levels).enumerate() {
                assert_eq!(old - step.drops()[i], new, "cell {i}");
                assert!(erosion.heights[i] >= 0.0, "cell {i}");
            }
        }
        let to_0 = heights.levels.iter().zip(&erosion.levels);
        let to_0 = to_0.filter(|&(&old, &new)| old > 0 && new == 0).count();
        assert!(to_0 > 100, "{to_0}");
    }

    #[test]
    fn a_step_lowers_the_cells_of_a_window_and_of_the_global_map() {
        let n = 8192;
        let coarse = CoarseHeights::from_fn(64, equator_valley);
        let center = lonlat_to_dir(20.0, 0.4);
        let brush = |radius: f64| ErodeBrush {
            center,
            radius,
            hardness: 0.5,
            flow: 1.0,
        };

        let mut far = Erosion::global(&coarse, n);
        let step = far.step(&[brush(0.1)], 1.0);
        assert_eq!(step.grid(), ErodeGrid::Global { size: 64 });
        let lowered = step.drops().iter().filter(|&&drop| drop > 0).count();
        assert!(lowered > 10, "{lowered}");
        // The texels of each lowered cell are in the rectangle of its face.
        for (i, _) in step.drops().iter().enumerate().filter(|&(_, &d)| d > 0) {
            let (face, x, y) = (i / (64 * 64), i % 64, i / 64 % 64);
            let rect = step.rects()[face].expect("the face has a rectangle");
            let texels = n / 64;
            assert!(rect.x0 <= x * texels && rect.x1 >= (x + 1) * texels);
            assert!(rect.y0 <= y * texels && rect.y1 >= (y + 1) * texels);
            assert!(angle(cell_dir(64, face, x, y), center) < 0.1);
        }
        let rect = step.rects()[0].expect("the brush is on face 0");
        assert!(rect.x1 - rect.x0 < n / 4 && rect.y1 - rect.y0 < n / 4);

        // The window is 2 cells of the global map wide, on the low part of
        // the valley.
        let window = Window::centered(center, n, 2, 128);
        let heights = WindowHeights::from_fn(window, equator_valley);
        let global = FlowMap::new(&coarse);
        let dry = FlowMap::new(&CoarseHeights::from_fn(64, |_| {
            Elevation::default().level(OCEAN)
        }));
        // The sum of the heights that 5 steps take away.
        let lowered = |global: &FlowMap| {
            let mut near = Erosion::window(&heights, global);
            let mut cells = 0;
            for _ in 0..5 {
                let step = near.step(&[brush(0.015)], 1.0);
                assert_eq!(step.grid(), ErodeGrid::Window(window));
                let rect = step.rects()[window.face].expect("the window has a rectangle");
                for (i, _) in step.drops().iter().enumerate().filter(|&(_, &d)| d > 0) {
                    cells += 1;
                    let (x, y) = (i % 128, i / 128);
                    // No cell at a side of the window changes.
                    assert!((1..127).contains(&x) && (1..127).contains(&y));
                    let (x, y) = (window.x0 as usize + 2 * x, window.y0 as usize + 2 * y);
                    assert!(rect.x0 <= x && rect.x1 >= x + 2 && rect.y0 <= y && rect.y1 >= y + 2);
                }
            }
            assert!(cells > 100, "{cells}");
            let sum = heights.levels.iter().zip(&near.heights);
            sum.map(|(&old, &new)| f64::from(old) - f64::from(new))
                .sum::<f64>()
        };
        // The river that comes in from the global map makes the drop larger.
        let (alone, fed) = (lowered(&dry), lowered(&global));
        assert!(alone > 0.0 && fed > 1.05 * alone, "{fed} {alone}");
    }

    /// A heightmap with `level` at each texel, in tiles of 64 texels.
    fn map_of(n: usize, level: impl Fn(V3) -> u16) -> Heightmap {
        let mut map = Heightmap::with_tile_size(n, 64, 0);
        for face in 0..FACES {
            let levels: Vec<u16> = (0..n * n)
                .map(|i| level(map.texel_dir(face, i % n, i / n)))
                .collect();
            map.store_face(face, &levels);
        }
        map.take_dirty();
        map
    }

    fn texels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size();
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        };
        let mut out = Vec::new();
        for face in 0..FACES {
            map.read_rect(face, all, &mut out);
        }
        out
    }

    /// A step on the global grid with a drop for each cell, on all texels.
    fn step_of(m: usize, n: usize, drop: impl Fn(usize, V3) -> u16) -> ErodeStep {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        };
        let cells = 0..FACES * m * m;
        let drops = cells.map(|i| drop(i, cell_dir(m, i / (m * m), i % m, i / m % m)));
        ErodeStep {
            grid: ErodeGrid::Global { size: m },
            drops: drops.collect(),
            rises: Vec::new(),
            levels: Vec::new(),
            rects: [Some(all); FACES],
            limits: Limits::default(),
            hill: Vec::new(),
            lines: None,
            channel: ChannelShape::default(),
        }
    }

    /// The largest difference of the drops of two neighbor cells.
    fn largest_cell_step(step: &ErodeStep, m: usize) -> f64 {
        let grid = CubeGrid {
            m,
            solid: Vec::new(),
        };
        let mut largest = 0;
        for (i, &drop) in step.drops().iter().enumerate() {
            for j in grid.neighbors(i) {
                largest = largest.max(drop.abs_diff(step.drops()[j as usize]));
            }
        }
        f64::from(largest)
    }

    #[test]
    fn erode_lowers_the_sea_floor_and_stops_at_level_0() {
        let n = 256;
        let mut map = map_of(n, deep);
        let before = texels(&map);
        let sea = sea();
        assert!(before.iter().all(|&level| level < sea));
        let mut erosion = Erosion::global(&CoarseHeights::from_fn(64, deep), n);
        let brushes = brushes_on_all_sides();
        let mut changed = 0;
        for _ in 0..30 {
            changed += map.erode(&erosion.step(&brushes, 100.0));
        }
        assert!(changed > 10_000, "{changed}");
        let after = texels(&map);
        let mut to_0 = 0;
        for (&old, &new) in before.iter().zip(&after) {
            // A level that goes below 0 comes back as a high level.
            assert!(new <= old, "{old} {new}");
            to_0 += usize::from(old > 0 && new == 0);
        }
        assert!(to_0 > 1000, "{to_0}");
        assert!(map.take_dirty().iter().flatten().count() >= 3);

        // A texel that is lower than its cell stops at 0.
        let mut low = Heightmap::new(n, 3);
        let step = step_of(16, n, |_, _| 500);
        assert_eq!(low.erode(&step), FACES * n * n);
        assert!(texels(&low).iter().all(|&level| level == 0));
    }

    #[test]
    fn a_step_with_rises_raises_the_texels() {
        let (m, n) = (16, 64);
        let rise = |drop: u16, rise: u16| {
            let cells = FACES * m * m;
            step_of(m, n, |_, _| drop).with_rises(vec![rise; cells])
        };
        let mut map = Heightmap::new(n, 1000);
        assert_eq!(map.erode(&rise(0, 300)), FACES * n * n);
        assert!(texels(&map).iter().all(|&level| level == 1300));
        // The rise and the drop of a cell net.
        assert_eq!(map.erode(&rise(100, 300)), FACES * n * n);
        assert!(texels(&map).iter().all(|&level| level == 1500));
        assert_eq!(map.erode(&rise(300, 300)), 0);
        // A texel stops at the ceiling of the step and at the top level.
        let ceiling = Limits {
            floor: 0,
            ceiling: 1600,
        };
        let mut capped = rise(0, 300);
        capped.limits = ceiling;
        assert_eq!(map.erode(&capped), FACES * n * n);
        assert!(texels(&map).iter().all(|&level| level == 1600));
        assert_eq!(map.erode(&capped), 0);
        let mut high = Heightmap::new(n, 65_000);
        assert_eq!(high.erode(&rise(0, 1000)), FACES * n * n);
        assert!(texels(&high).iter().all(|&level| level == 65_535));
    }

    #[test]
    fn the_drop_of_the_texels_has_no_cell_step() {
        let (m, n) = (16, 256);
        // The drops of two neighbor cells are far apart.
        let step = step_of(m, n, |i, _| (i * 7919 % 1000) as u16);
        let largest = largest_cell_step(&step, m);
        assert!(largest > 900.0);
        let mut map = Heightmap::new(n, 60_000);
        assert!(map.erode(&step) > FACES * n * n * 9 / 10);
        let drop = |face: usize, x: usize, y: usize| {
            60_000.0 - f64::from(map.get(face, x as i64, y as i64))
        };
        // A cell is 16 texels wide, so a texel has a 16th of the cell step.
        let limit = largest / (n / m) as f64 + 1.0;
        let mut most: f64 = 0.0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n - 1 {
                    let along = (drop(face, x + 1, y) - drop(face, x, y)).abs();
                    let across = (drop(face, y, x + 1) - drop(face, y, x)).abs();
                    most = most.max(along).max(across);
                }
            }
        }
        assert!(most <= limit && most > 0.5 * limit, "{most} {limit}");
        // The texel at a cell center has the drop of the cell.
        assert_eq!(
            step.change_at(m, 2, 2, 4).0,
            f64::from(step.drops()[(2 * m + 4) * m + 2])
        );
    }

    #[test]
    fn a_channel_one_cell_wide_has_no_dots_and_no_diamonds() {
        let (m, n) = (16, 256);
        let width = n / m;
        // The least and the most drop on the texels of the diagonal of face
        // 0, between the centers of cells 3 and 12.
        let range = |step: &ErodeStep| {
            let on = (3 * width + width / 2..12 * width + width / 2)
                .map(|x| step.change_at(n, 0, x, x).0);
            on.fold((f64::MAX, f64::MIN), |(least, most), drop| {
                (least.min(drop), most.max(drop))
            })
        };
        // The cells of a diagonal of each face have a drop. With the blend
        // of 4 cells, the least drop is half of the most.
        let channel = step_of(m, n, |i, _| if i % m == i / m % m { 800 } else { 0 });
        let (least, most) = range(&channel);
        assert!(least > 0.8 * most && most > 400.0, "{least} {most}");
        // The cells of a diagonal have no drop, and each other cell has one.
        let ridge = step_of(m, n, |i, _| if i % m == i / m % m { 0 } else { 800 });
        let (least, most) = range(&ridge);
        assert!(800.0 - most > 0.8 * (800.0 - least), "{least} {most}");
        // The slope of the drop has no jump from one texel to the next. With
        // the blend of 4 cells, the slope changes by 100 at a cell center.
        let limit = 2.0 * 800.0 / (width * width) as f64 * 1.01;
        for step in [&channel, &ridge] {
            for y in width..n - width {
                for x in width..n - width - 2 {
                    let at = |x: usize| step.change_at(n, 0, x, y).0;
                    let bend = at(x + 2) - 2.0 * at(x + 1) + at(x);
                    assert!(bend.abs() <= limit, "{x} {y} {bend}");
                }
            }
        }
    }

    #[test]
    fn the_drop_of_the_texels_has_no_seam_at_a_face_edge() {
        let (m, n) = (16, 256);
        let width = (n / m) as f64;
        let wave = |d: V3| 600.0 + 500.0 * (4.0 * d[0] + 1.0).sin() * (3.0 * d[1] - d[2]).cos();
        let step = step_of(m, n, |_, d| wave(d) as u16);
        let largest = largest_cell_step(&step, m);
        assert!(largest > 50.0 && largest < 250.0, "{largest}");
        let mut map = Heightmap::new(n, 60_000);
        map.erode(&step);
        let drop = |face: usize, x: i64, y: i64| 60_000.0 - f64::from(map.get(face, x, y));
        let last = n as i64 - 1;
        let (mut middle, mut end, mut corner): (f64, f64, f64) = (0.0, 0.0, 0.0);
        for face in 0..FACES {
            for i in 0..n as i64 {
                // The texel pairs across the 4 edges of the face.
                let pairs = [
                    ((last, i), (last + 1, i)),
                    ((0, i), (-1, i)),
                    ((i, last), (i, last + 1)),
                    ((i, 0), (i, -1)),
                ];
                for (a, b) in pairs {
                    let seam = (drop(face, a.0, a.1) - drop(face, b.0, b.1)).abs();
                    // The middle half of the edge.
                    if (n as i64 / 4..3 * n as i64 / 4).contains(&i) {
                        middle = middle.max(seam);
                    } else {
                        end = end.max(seam);
                    }
                }
            }
            // The 3 texels that meet at a cube corner.
            for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
                let (dx, dy) = (if x == 0 { -1 } else { 1 }, if y == 0 { -1 } else { 1 });
                let here = drop(face, x, y);
                for there in [drop(face, x + dx, y), drop(face, x, y + dy)] {
                    corner = corner.max((here - there).abs());
                }
            }
        }
        // In the middle half of an edge, the cells of the two faces are in
        // line, and the seam is as smooth as the inside of a face.
        assert!(middle > 0.0 && middle <= largest / width + 1.0, "{middle}");
        // Toward a corner, the cell past the edge can be half a cell to one
        // side. Thus the seam can be larger by half a cell step.
        assert!(end <= largest / width + largest / 2.0 + 1.0, "{end}");
        // At a corner, the difference is one cell step at most.
        assert!(corner <= largest + 1.0, "{corner}");
    }

    /// A wide valley along the equator with gentle sides, from face 2 to
    /// face 0.
    fn gentle_valley(d: V3) -> u16 {
        let (lon, lat) = crate::math::dir_to_lonlat(d);
        let across = (lat - 0.4).abs();
        Elevation::default().level(if lon > 10.0 && lon < 80.0 && across < 10.0 {
            100.0 + 20.0 * (lon - 10.0) + 40.0 * across
        } else {
            OCEAN
        })
    }

    #[test]
    fn a_global_step_has_the_channels_of_its_rivers() {
        let n = 2048;
        let mut map = Heightmap::new(n, Elevation::default().level(OCEAN));
        for face in [0, 2] {
            let levels: Vec<u16> = (0..n * n)
                .map(|i| gentle_valley(map.texel_dir(face, i % n, i / n)))
                .collect();
            map.store_face(face, &levels);
        }
        let heights = CoarseHeights::new(&map);
        let mut erosion = Erosion::global(&heights, n);
        let center = lonlat_to_dir(40.0, 0.4);
        let brushes = [ErodeBrush {
            center,
            radius: 0.1,
            hardness: 0.8,
            flow: 1.0,
        }];
        let step = erosion.step(&brushes, 2.0);
        let lines = step.lines().expect("a global step has channels");
        assert!(lines.has_curves());
    }

    #[test]
    fn erode_in_a_window_lowers_the_texels_of_two_faces() {
        let n = 256;
        let mut map = map_of(n, equator_valley);
        let before = texels(&map);
        // The faces meet at longitude 45.
        let window = Window::centered(lonlat_to_dir(44.0, 0.4), n, 1, 64);
        assert_eq!(window.face, 0);
        let global = FlowMap::new(&CoarseHeights::from_fn(64, equator_valley));
        let mut erosion = Erosion::window(&WindowHeights::new(&map, window), &global);
        let brush = ErodeBrush {
            center: lonlat_to_dir(45.0, 0.4),
            radius: 0.05,
            hardness: 0.5,
            flow: 1.0,
        };
        let step = erosion.step(&[brush], 1.0);
        assert!(map.erode(&step) > 100);
        let dirty = map.take_dirty();
        assert!(dirty[0].is_some() && dirty[2].is_some());
        let after = texels(&map);
        let mut lowered = [0; FACES];
        for (i, (&old, &new)) in before.iter().zip(&after).enumerate() {
            let (face, x, y) = (i / (n * n), i % n, i / n % n);
            let cell = window.cell_at(map.texel_dir(face, x, y));
            if face == 0 {
                // A cell is one texel of the face of the window.
                let drop = cell.map_or(0, |(x, y)| step.drops()[y * 64 + x]);
                assert_eq!(old - new, drop, "{x} {y}");
            }
            if new != old {
                assert!(cell.is_some(), "{face} {x} {y}");
                lowered[face] += 1;
            }
        }
        assert!(lowered[0] > 50 && lowered[2] > 50, "{lowered:?}");
    }

    #[test]
    fn raise_lifts_the_cells_and_a_step_cuts_only_the_lifted_land() {
        let m = 64;
        let flat = CoarseHeights::from_fn(m, |_| Elevation::default().level(OCEAN));
        let floor = Elevation::default().level(OCEAN);
        let center = lonlat_to_dir(10.0, 5.0);
        let brush = ErodeBrush {
            center,
            radius: 0.2,
            hardness: 0.5,
            flow: 0.5,
        };
        let (face, x, y) = cell_at(m, center);
        let middle = (face * m + y) * m + x;
        let run = || {
            let mut erosion = Erosion::global(&flat, 1024);
            // A raise without a strength changes nothing.
            erosion.raise(&[brush], 0.0);
            assert!(erosion.levels.iter().all(|&level| level == floor));
            // The effects of two brushes add up: 2 times 0.5 times 4000.
            erosion.raise(&[brush, brush], 4000.0);
            assert_eq!(erosion.levels[middle], floor + 4000);
            let lifted: Vec<bool> = erosion.levels.iter().map(|&l| l > floor).collect();
            let hill = erosion.levels.clone();
            for (i, _) in lifted.iter().enumerate().filter(|&(_, &lifted)| lifted) {
                let dir = cell_dir(m, i / (m * m), i % m, i / m % m);
                assert!(angle(dir, center) < 0.2);
            }
            assert!(lifted.iter().filter(|&&lifted| lifted).count() > 100);

            // The rise is not a drop of the step, and no cell goes below the
            // floor around the hill.
            let step = erosion.step(&[brush], 4.0);
            let mut cut = 0;
            for (i, &drop) in step.drops().iter().enumerate() {
                assert!(drop == 0 || lifted[i], "cell {i}");
                assert!(hill[i] - drop >= floor, "cell {i}");
                assert_eq!(erosion.levels[i], hill[i] - drop);
                cut += usize::from(drop > 0);
            }
            assert!(cut > 50, "{cut}");
            erosion.levels.clone()
        };
        // Two equal runs give equal levels.
        assert!(run() == run());
    }

    /// The mean part of the flow of the flank cells of a straight ridge
    /// along the ridge, over the mean part down the flanks. The ridge is at
    /// `deg` degrees to the rows of face 0 and falls `k` meters per cell.
    fn ridge_lean(deg: f64, k: f64) -> f64 {
        let m = 128;
        let (s, c) = deg.to_radians().sin_cos();
        let place = |x: usize, y: usize| {
            let (px, py) = (x as f64 - 64.0, y as f64 - 64.0);
            (px * s + py * c, px * c - py * s)
        };
        let heights = from_cells(m, |face, x, y| {
            let (along, across) = place(x, y);
            if face != 0 || along.abs() > 50.0 || across.abs() > 25.0 {
                return OCEAN;
            }
            10.0 + k * (25.0 - across.abs())
        });
        let routing = Erosion::global(&heights, 1024).route();
        let (mut along_sum, mut down_sum) = (0.0, 0.0);
        for (y, x) in (0..m).flat_map(|y| (0..m).map(move |x| (y, x))) {
            let (along, across) = place(x, y);
            if along.abs() > 30.0 || !(2.0..22.0).contains(&across.abs()) {
                continue;
            }
            let (mut fx, mut fy) = (0.0, 0.0);
            for link in routing.links(y * m + x) {
                let j = link.to as usize;
                fx += link.weight * ((j % m) as f64 - x as f64);
                fy += link.weight * ((j / m % m) as f64 - y as f64);
            }
            along_sum += fx * s + fy * c;
            down_sum += (fx * c - fy * s) * across.signum();
        }
        along_sum / down_sum
    }

    #[test]
    fn the_flow_on_the_flanks_of_a_straight_ridge_does_not_lean_along_it() {
        // The gentlest slope has flat steps of whole levels.
        for deg in [0.0, 15.0, 30.0, 45.0] {
            for k in [0.02, 0.3, 5.0] {
                let lean = ridge_lean(deg, k);
                assert!(lean.abs() < 0.03, "{deg} {k}: {lean}");
            }
        }
    }

    /// An erosion of a plane slope of face 0 that goes down to the west,
    /// with the branching of `branching`, and the brush of a step on it.
    /// `bend` adds a valley along the middle row.
    fn slope(branching: Option<(u32, f64)>, bend: f64) -> (Erosion, ErodeBrush) {
        let m = 128;
        let heights = from_cells(m, |face, x, y| {
            if face != 0 || !(8..m - 8).contains(&x) || !(8..m - 8).contains(&y) {
                return OCEAN;
            }
            100.0 + 20.0 * x as f64 + bend * (y as f64 - 64.0).abs()
        });
        let mut erosion = Erosion::global(&heights, 8192);
        if let Some((seed, branching)) = branching {
            erosion.set_branching(seed, branching);
        }
        let brush = ErodeBrush {
            center: cell_dir(m, 0, 64, 64),
            radius: 0.7,
            hardness: 1.0,
            flow: 1.0,
        };
        (erosion, brush)
    }

    /// The drops of a step and of 4 steps after it on a slope with a
    /// valley, with `branching`.
    fn slope_drops(branching: Option<(u32, f64)>) -> Vec<u16> {
        let (mut erosion, brush) = slope(branching, 5.0);
        let mut drops = erosion.step(&[brush], 2.0).drops().to_vec();
        drops.extend_from_slice(erosion.steps(&[brush], 2.0, 4).drops());
        drops
    }

    #[test]
    fn a_branching_of_0_gives_the_drops_of_no_branching() {
        let plain = slope_drops(None);
        assert!(plain.iter().any(|&d| d > 0));
        assert!(slope_drops(Some((7, 0.0))) == plain);
        assert!(slope_drops(Some((7, -1.0))) == plain);
    }

    #[test]
    fn equal_seeds_and_branchings_give_equal_drops() {
        let drops = slope_drops(Some((7, 0.5)));
        assert!(slope_drops(Some((7, 0.5))) == drops);
        assert!(slope_drops(Some((8, 0.5))) != drops);
        assert!(slope_drops(Some((7, 1.0))) != drops);
    }

    #[test]
    fn a_new_seed_gives_new_noise_and_the_same_seed_keeps_it() {
        let (mut erosion, brush) = slope(Some((7, 0.5)), 5.0);
        erosion.step(&[brush], 2.0);
        let noise = erosion.route.clone();
        assert!(noise.iter().all(|n| !n.is_nan()));
        erosion.set_branching(7, 1.0);
        assert!(erosion.route.iter().zip(&noise).all(|(a, b)| a == b));
        erosion.set_branching(8, 1.0);
        assert!(erosion.route.is_empty());
    }

    #[test]
    fn lift_sets_the_cells_under_the_brushes_once() {
        let m = 64;
        let floor = Elevation::default().level(OCEAN);
        let flat = CoarseHeights::from_fn(m, |_| floor);
        let center = lonlat_to_dir(10.0, 5.0);
        let brush = ErodeBrush {
            center,
            radius: 0.2,
            hardness: 0.5,
            flow: 0.5,
        };
        let mut erosion = Erosion::global(&flat, 1024);
        let calls = std::cell::RefCell::new(Vec::new());
        // Two brushes on the same cells visit each cell one time. Cells
        // north of the center do not change.
        erosion.lift(&[brush, brush], |dir, level| {
            calls.borrow_mut().push(dir);
            assert_eq!(level, floor);
            (dir[2] < center[2]).then_some(floor + 1000)
        });
        let calls = calls.into_inner();
        let mut lifted = 0;
        for (i, &level) in erosion.levels.iter().enumerate() {
            let dir = cell_dir(m, i / (m * m), i % m, i / m % m);
            let under = angle(dir, center) < 0.2;
            let count = calls.iter().filter(|&&d| angle(d, dir) < 1e-9).count();
            assert_eq!(count, usize::from(under), "cell {i}");
            if under && dir[2] < center[2] {
                assert_eq!(level, floor + 1000, "cell {i}");
                lifted += 1;
            } else {
                assert_eq!(level, floor, "cell {i}");
            }
        }
        assert!(lifted > 50, "{lifted}");
        // The lift is not a drop of the next step.
        let step = erosion.step(&[brush], 4.0);
        assert!(
            step.drops()
                .iter()
                .zip(&erosion.levels)
                .all(|(&drop, &level)| { drop == 0 || level + drop == floor + 1000 })
        );
    }

    #[test]
    fn merge_adds_the_drops_of_two_steps() {
        let (m, n) = (8, 64);
        let small = TexelRect {
            x0: 70,
            y0: 2,
            x1: 80,
            y1: 9,
        };
        let mut a = step_of(m, n, |i, _| (i % 7) as u16);
        a.rects[1] = None;
        a.rects[2] = None;
        let mut b = step_of(m, n, |i, _| if i == 3 { u16::MAX } else { (i % 5) as u16 });
        b.rects[0] = Some(small);
        b.rects[1] = Some(small);
        b.rects[2] = None;
        let mut sum = step_of(m, n, |i, _| (i % 7) as u16);
        sum.rects = a.rects;
        assert!(sum.merge(&b));
        for (i, &drop) in sum.drops().iter().enumerate() {
            let expected = a.drops()[i].saturating_add(b.drops()[i]);
            assert_eq!(drop, expected, "cell {i}");
        }
        for (face, rect) in sum.rects().into_iter().enumerate() {
            let joined = match (a.rects()[face], b.rects()[face]) {
                (Some(x), Some(y)) => Some(x.union(y)),
                (x, y) => x.or(y),
            };
            assert_eq!(rect, joined, "face {face}");
        }
        // A rise nets with a drop.
        let rises = (0..sum.drops.len()).map(|i| (i % 3) as u16 * 4).collect();
        let before = sum.drops.clone();
        assert!(sum.merge(&step_of(m, n, |_, _| 0).with_rises(rises)));
        for (i, (&drop, &rise)) in sum.drops().iter().zip(sum.rises()).enumerate() {
            let net = i32::from(before[i]) - (i % 3) as i32 * 4;
            assert_eq!(i32::from(drop) - i32::from(rise), net, "cell {i}");
            assert!(drop == 0 || rise == 0, "cell {i}");
        }
        // Steps of other cells do not merge.
        let other = step_of(2 * m, n, |_, _| 1);
        assert!(!sum.merge(&other));
        assert_eq!(sum.drops()[3], u16::MAX);
    }

    #[test]
    fn a_step_with_a_floor_leaves_no_cell_and_no_texel_below_it() {
        let (m, n) = (48, 96);
        let heights = CoarseHeights::from_fn(m, lumpy);
        let mut sorted = heights.levels.clone();
        sorted.sort_unstable();
        // Half of the cells are above the floor.
        let limits = Limits {
            floor: sorted[sorted.len() / 2],
            ..Limits::default()
        };
        let brushes = brushes_on_all_sides();
        let mut erosion = Erosion::global(&heights, n);
        erosion.set_limits(limits);
        let mut free = Erosion::global(&heights, n);
        let mut map = map_of(n, lumpy);
        // The texels with the drops of the steps and no floor.
        let mut loose = map_of(n, lumpy);
        let first = texels(&map);
        for _ in 0..10 {
            let before = erosion.heights.clone();
            let step = erosion.step(&brushes, 1e6);
            free.step(&brushes, 1e6);
            assert_eq!(step.limits(), limits);
            let floor = f32::from(limits.floor);
            for (i, (&old, &new)) in before.iter().zip(&erosion.heights).enumerate() {
                assert!(new >= old.min(floor), "cell {i}: {old} {new}");
            }
            let old = texels(&map);
            map.erode(&step);
            for (i, (&old, &new)) in old.iter().zip(&texels(&map)).enumerate() {
                assert!(new >= old.min(limits.floor), "texel {i}: {old} {new}");
            }
            loose.erode(&ErodeStep {
                limits: Limits::default(),
                drops: step.drops.clone(),
                ..step
            });
        }
        // The floor stops cells and texels that go below it with no floor.
        let cells = heights.levels.iter().zip(&erosion.levels).zip(&free.levels);
        let stopped = cells.filter(|&((&old, &new), &free)| {
            old > limits.floor && new == limits.floor && free < limits.floor
        });
        assert!(stopped.count() > 100);
        let last = texels(&map);
        let all = first.iter().zip(&last).zip(texels(&loose));
        let stopped = all.filter(|&((&old, &new), loose)| {
            old > limits.floor && new == limits.floor && loose < limits.floor
        });
        assert!(stopped.count() > 100);
        assert!(first.iter().zip(&last).any(|(old, new)| new < old));
    }

    #[test]
    fn a_moved_erosion_keeps_the_limits() {
        let n = 256;
        let map = map_of(n, equator_valley);
        let window = |lon: f64| Window::centered(lonlat_to_dir(lon, 0.4), n, 1, 64);
        let limits = Limits {
            floor: 1000,
            ceiling: 50_000,
        };
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window(10.0)));
        erosion.set_limits(limits);
        let moved = erosion.moved(&WindowHeights::new(&map, window(12.0)), None);
        assert_eq!(moved.limits, limits);
    }

    #[test]
    fn raise_with_a_ceiling_stops_the_cells_at_it() {
        let m = 64;
        let floor = Elevation::default().level(OCEAN);
        let flat = CoarseHeights::from_fn(m, |_| floor);
        let center = lonlat_to_dir(10.0, 5.0);
        let brush = ErodeBrush {
            center,
            radius: 0.2,
            hardness: 0.5,
            flow: 0.5,
        };
        let (face, x, y) = cell_at(m, center);
        let middle = (face * m + y) * m + x;
        let mut erosion = Erosion::global(&flat, 1024);
        erosion.set_limits(Limits {
            ceiling: floor + 1500,
            ..Limits::default()
        });
        // With no ceiling, the cell in the middle goes up by 4000 levels.
        erosion.raise(&[brush, brush], 4000.0);
        assert_eq!(erosion.levels[middle], floor + 1500);
        assert!(erosion.levels.iter().all(|&level| level <= floor + 1500));
        let between = |&&level: &&u16| level > floor && level < floor + 1500;
        assert!(erosion.levels.iter().filter(between).count() > 20);

        // A cell above the ceiling does not go up.
        let hill = erosion.levels.clone();
        erosion.set_limits(Limits {
            ceiling: floor + 500,
            ..Limits::default()
        });
        erosion.raise(&[brush], 4000.0);
        for (i, (&old, &new)) in hill.iter().zip(&erosion.levels).enumerate() {
            assert!(new >= old && new <= old.max(floor + 500), "cell {i}");
        }
        assert_eq!(erosion.levels[middle], floor + 1500);
        assert!(erosion.levels != hill);
    }

    #[test]
    fn a_moved_erosion_keeps_the_heights_of_the_stroke() {
        let n = 1024;
        let floor = Elevation::default().level(OCEAN);
        let ground = |window: Window| WindowHeights::from_fn(window, |_| floor);
        // The window is near the edge of its face.
        let first = Window::centered(lonlat_to_dir(38.0, 0.0), n, 1, 128);
        let center = first.cell_dir(100, 64);
        let brush = ErodeBrush {
            center,
            radius: 0.02,
            hardness: 0.5,
            flow: 1.0,
        };
        let mut erosion = Erosion::window_alone(&ground(first));
        erosion.raise(&[brush], 4000.0);
        erosion.steps(&[brush], 8.0, 4);

        // The next window is 60 cells to the side on the same face.
        let next = Window {
            x0: first.x0 + 60,
            ..first
        };
        let moved = erosion.moved(&ground(next), None);
        assert_eq!(moved.grid(), ErodeGrid::Window(next));
        let mut hill = 0;
        for y in 0..128 {
            for x in 0..128 {
                let new = moved.heights[y * 128 + x];
                if x + 60 < 128 {
                    assert_eq!(new, erosion.heights[y * 128 + x + 60], "{x} {y}");
                    hill += usize::from(new > f32::from(floor) + 100.0);
                } else {
                    assert_eq!(new, f32::from(floor), "{x} {y}");
                }
                assert_eq!(moved.levels[y * 128 + x], new.round() as u16);
            }
        }
        assert!(hill > 50, "{hill}");

        // A window on the next face keeps the hill at its place on the
        // sphere.
        let far = Window::centered(lonlat_to_dir(50.0, 0.0), n, 1, 512);
        assert!(far.face != first.face);
        let moved = erosion.moved(&ground(far), None);
        let (x, y) = far.cell_at(center).unwrap();
        let (old_x, old_y) = first.cell_at(center).unwrap();
        let (new, old) = (
            moved.heights[y * 512 + x],
            erosion.heights[old_y * 128 + old_x],
        );
        assert!(old > f32::from(floor) + 1000.0);
        assert!(
            (new - old).abs() < 0.2 * (old - f32::from(floor)),
            "{new} {old}"
        );
    }

    /// The largest water that comes into an erosion of a window from
    /// outside: the cell, the solid angle of the water, and the solid angle
    /// that drains through the cell.
    fn largest_inflow(erosion: &Erosion) -> (usize, f64, f64) {
        let Cells::Window { inflow, .. } = &erosion.cells else {
            panic!("the erosion has no window");
        };
        let largest = inflow.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let &(cell, water) = largest.expect("water comes in");
        (cell, water, erosion.route().water[cell])
    }

    #[test]
    fn a_river_that_comes_in_at_a_side_flows_through_the_window() {
        let window = Window::centered(lonlat_to_dir(20.0, 0.4), 8192, 2, 64);
        // The ground goes down from the left side to the right side.
        let levels = (0..64 * 64)
            .map(|i| 30_000 - 10 * (i % 64) as u16)
            .collect();
        let heights = WindowHeights {
            window,
            levels,
            elevation: Elevation::default(),
        };
        let entry = 32 * 64;
        let river = 1000.0 * window.cell_solid_angle(0, 32);
        let flow = Erosion::of_window(&heights, vec![(entry, river)]).route();
        assert!(flow.links(entry).iter().all(|link| link.to != OUT));
        assert!(flow.water[entry + 1] > river, "{}", flow.water[entry + 1]);
    }

    /// The direction of a cell of a window.
    fn dir_of(window: Window, cell: usize) -> V3 {
        window.cell_dir(cell % window.cells, cell / window.cells)
    }

    /// The ocean on all of the sphere.
    fn dry() -> FlowMap {
        FlowMap::new(&CoarseHeights::from_fn(64, |_| {
            Elevation::default().level(OCEAN)
        }))
    }

    #[test]
    fn a_stream_of_the_view_keeps_its_area_in_the_window_of_the_brush() {
        let n = 8192;
        let center = lonlat_to_dir(20.0, 0.4);
        // The window of the brush is 16 cells of the view wide.
        let view = WindowHeights::from_fn(Window::centered(center, n, 16, 128), equator_valley);
        let inner = WindowHeights::from_fn(Window::centered(center, n, 2, 128), equator_valley);
        let outer = OuterFlow::window(&view, &dry());
        let erosion = Erosion::window_in(&inner, &outer);
        let (cell, water, inside) = largest_inflow(&erosion);
        // The stream drains a large part of the view.
        let view_cell = view.window.cell_solid_angle(64, 64);
        assert!(water > 500.0 * view_cell, "{water} {view_cell}");
        // The area in the view at the place where the stream comes in.
        let (x, y) = view.window.cell_at(dir_of(inner.window, cell)).unwrap();
        let outside = outer.flow.water[y * 128 + x];
        eprintln!("the area inside and outside: {inside} {outside}");
        assert!(inside >= water && (inside / outside - 1.0).abs() < 0.05);
        // Without the view, the stream is small.
        let alone = Erosion::window_alone(&inner).route().tree().1;
        let alone = alone.iter().fold(0.0f32, |a, &b| a.max(b));
        assert!(f64::from(alone) < 0.2 * inside, "{alone} {inside}");
    }

    #[test]
    fn a_global_river_keeps_its_area_in_the_window_of_the_brush() {
        let n = 8192;
        let coarse = CoarseHeights::from_fn(64, equator_valley);
        let global = FlowMap::new(&coarse);
        // The area of the global map at a cell of a window.
        let global_area = |window: Window, cell: usize| {
            let (face, x, y) = cell_at(64, dir_of(window, cell));
            global.area(face, x, y)
        };
        let check = |inner: &WindowHeights, outer: &OuterFlow| {
            let erosion = Erosion::window_in(inner, outer);
            let (cell, water, inside) = largest_inflow(&erosion);
            let outside = global_area(inner.window, cell);
            eprintln!("the area inside and outside: {inside} {outside}");
            assert!(water >= RIVER_MIN_AREA, "{water}");
            assert!(inside >= water && (inside / outside - 1.0).abs() < 0.05);
            // No water counts two times.
            let Cells::Window { inflow, .. } = &erosion.cells else {
                panic!("the erosion has no window");
            };
            let sum: f64 = inflow.iter().map(|&(_, water)| water).sum();
            eprintln!("the sum {sum} {water}");
            assert!(sum < 1.05 * outside, "{sum} {outside}");
            cell
        };

        // The window of the brush is 4 cells of the global map wide.
        let center = lonlat_to_dir(20.0, 0.4);
        let inner = WindowHeights::from_fn(Window::centered(center, n, 2, 256), equator_valley);
        check(&inner, &OuterFlow::global(&coarse, n));

        // The east half of the window of the brush is outside the view. The
        // river comes into that half.
        let view = WindowHeights::from_fn(Window::centered(center, n, 16, 64), equator_valley);
        let east = view.window.dir(64.0, 32.0);
        let inner = WindowHeights::from_fn(Window::centered(east, n, 2, 256), equator_valley);
        let cell = check(&inner, &OuterFlow::window(&view, &global));
        assert!(view.window.cell_at(dir_of(inner.window, cell)).is_none());
    }

    #[test]
    fn a_moved_erosion_keeps_the_heights_and_the_river_of_the_ground() {
        let n = 8192;
        let coarse = CoarseHeights::from_fn(64, equator_valley);
        let outer = OuterFlow::global(&coarse, n);
        let ground = |window: Window| WindowHeights::from_fn(window, equator_valley);
        let center = lonlat_to_dir(20.0, 0.4);
        let first = Window::centered(center, n, 2, 256);
        let brush = ErodeBrush {
            center,
            radius: 0.01,
            hardness: 0.5,
            flow: 1.0,
        };
        let mut erosion = Erosion::window_in(&ground(first), &outer);
        for _ in 0..4 {
            erosion.step(&[brush], 1.0);
        }

        // The next window is 60 cells to the side.
        let next = Window {
            x0: first.x0 + 120,
            ..first
        };
        let moved = erosion.moved(&ground(next), Some(&outer));
        assert_eq!(moved.grid(), ErodeGrid::Window(next));
        let fresh = ground(next);
        let mut lowered = 0;
        for y in 0..256 {
            for x in 0..256 {
                let i = y * 256 + x;
                let new = moved.heights[i];
                if x + 60 < 256 {
                    assert_eq!(new, erosion.heights[i + 60], "{x} {y}");
                    lowered += usize::from(new < f32::from(fresh.levels[i]) - 2.0);
                } else {
                    assert_eq!(new, f32::from(fresh.levels[i]), "{x} {y}");
                }
            }
        }
        assert!(lowered > 50, "{lowered}");

        let (_, water, inside) = largest_inflow(&moved);
        assert!(water >= RIVER_MIN_AREA && inside >= water, "{water}");
        let (_, same, _) = largest_inflow(&Erosion::window_in(&fresh, &outer));
        assert!((water / same - 1.0).abs() < 0.05, "{water} {same}");
        // With no ground around the window, no river comes in.
        let alone = erosion.moved(&ground(next), None);
        let Cells::Window { inflow, .. } = &alone.cells else {
            panic!("the erosion has no window");
        };
        assert!(inflow.is_empty());
    }

    #[test]
    fn steps_give_the_sum_of_the_drops_of_each_step() {
        let m = 128;
        let flat = CoarseHeights::from_fn(m, |_| Elevation::default().level(OCEAN));
        let brush = ErodeBrush {
            center: lonlat_to_dir(10.0, 5.0),
            radius: 0.2,
            hardness: 0.5,
            flow: 1.0,
        };
        let hill = || {
            let mut erosion = Erosion::global(&flat, 1024);
            erosion.raise(&[brush], 4000.0);
            erosion
        };
        let mut together = hill();
        let before = together.levels.clone();
        let sum = together.steps(&[brush], 8.0, 4);
        assert!(!sum.is_empty());
        for (i, &drop) in sum.drops().iter().enumerate() {
            assert_eq!(together.levels[i], before[i] - drop, "cell {i}");
        }

        let mut apart = hill();
        for _ in 0..4 {
            apart.step(&[brush], 2.0);
        }
        assert!(apart.levels == together.levels);

        // In a window, the flow of the steps is that of the cells near the
        // brush, and the cells far from the brush do not change.
        let window = Window::centered(brush.center, 1024, 1, 512);
        let ground = WindowHeights::from_fn(window, lumpy);
        let small = ErodeBrush {
            radius: 0.03,
            ..brush
        };
        let mut near = Erosion::window_alone(&ground);
        near.raise(&[small], 4000.0);
        let before = near.levels.clone();
        let sum = near.steps(&[small], 8.0, 4);
        let lowered = sum.drops().iter().filter(|&&drop| drop > 0).count();
        assert!(lowered > 100, "{lowered}");
        for (i, &drop) in sum.drops().iter().enumerate() {
            assert_eq!(near.levels[i], before[i] - drop, "cell {i}");
            let dir = window.cell_dir(i % 512, i / 512);
            assert!(drop == 0 || angle(dir, small.center) < 0.03, "cell {i}");
        }

        // The flow of a step follows the valleys of the step before it.
        let mut one = hill();
        one.step(&[brush], 8.0);
        assert!(one.levels != together.levels);
    }

    #[test]
    fn one_undo_puts_back_a_stroke_of_many_steps() {
        let n = 256;
        let mut map = map_of(n, lumpy);
        let before = texels(&map);
        let mut erosion = Erosion::global(&CoarseHeights::from_fn(64, lumpy), n);
        let brushes = brushes_on_all_sides();
        map.begin_stroke();
        let mut changed = 0;
        for _ in 0..5 {
            changed += map.erode(&erosion.step(&brushes, 1.0));
        }
        assert!(changed > 1000, "{changed}");
        assert!(map.end_stroke());
        let after = texels(&map);
        assert!(after != before);
        assert!(map.undo() && !map.can_undo());
        assert!(texels(&map) == before);
        assert!(map.redo());
        assert!(texels(&map) == after);

        // A stamp of the erode mode changes nothing.
        let stamp = Stamp {
            center: [1.0, 0.0, 0.0],
            radius: 0.2,
            hardness: 0.5,
            flow: 1.0,
            mode: Mode::Erode,
            level: 0,
            strength: 1000.0,
            lower: 0.0,
            talus: 0.0,
            scale: 0.1,
            seed: 1,
            motion: [0.0; 3],
            ridged: false,
            relief: 0.0,
            grain: 0.0,
            channel: crate::channel::ChannelShape::default(),
            invert: false,
            inlet: crate::Inlet::default(),
            irregularity: 0.0,
            profile: None,
            limits: Limits::default(),
        };
        map.begin_stroke();
        assert_eq!(map.stamp(&stamp), 0);
        assert!(!map.end_stroke());
    }

    /// Run with `--release --ignored --nocapture` for the time of one step
    /// at the full size.
    #[test]
    #[ignore]
    fn step_time_at_the_full_size() {
        let heights = CoarseHeights::from_fn(FLOW_SIZE, lumpy);
        let mut erosion = Erosion::global(&heights, 8192);
        let brushes = brushes_on_all_sides();
        for brushes in [&brushes[..1], &brushes[..]] {
            let start = std::time::Instant::now();
            let step = erosion.step(brushes, 1.0);
            let lowered = step.drops().iter().filter(|&&drop| drop > 0).count();
            eprintln!(
                "brushes {}, lowered cells {lowered}, step {:?}",
                brushes.len(),
                start.elapsed()
            );
        }
        assert!(erosion.stale);
    }

    /// A direction on the equator where `lumpy` is land.
    fn land_center() -> V3 {
        let land = Elevation::default().level(500.0);
        (0..72)
            .map(|k| lonlat_to_dir(5.0 * k as f64, 0.0))
            .find(|&d| lumpy(d) > land)
            .expect("land on the equator")
    }

    /// An erosion of a window of 128 cells on `lumpy` land, and a brush in
    /// its middle.
    fn lumpy_window() -> (Erosion, ErodeBrush) {
        let center = land_center();
        let heights = WindowHeights::from_fn(Window::centered(center, 8192, 16, 128), lumpy);
        let brush = ErodeBrush {
            center,
            radius: 0.05,
            hardness: 1.0,
            flow: 1.0,
        };
        (Erosion::window_alone(&heights), brush)
    }

    #[test]
    fn the_cells_rise_as_the_texels_under_irregular_uplift_stamps() {
        let n = 1024;
        let mut map = Heightmap::new(n, 20_000);
        let window = Window::centered(lonlat_to_dir(0.0, 0.0), n, 1, 256);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        let stamp = Stamp {
            center: lonlat_to_dir(0.0, 0.0),
            radius: 0.1,
            hardness: 0.3,
            flow: 1.0,
            mode: Mode::Uplift,
            level: 0,
            strength: 4000.0,
            lower: 0.0,
            talus: 0.0,
            scale: 0.07,
            seed: 3,
            motion: [0.0; 3],
            ridged: false,
            invert: false,
            relief: 1.0,
            irregularity: 1.0,
            grain: 0.0,
            channel: Default::default(),
            inlet: Default::default(),
            profile: None,
            limits: Limits::default(),
        };
        let stamps = [0.0, 1.0, 2.0].map(|lon| Stamp {
            center: lonlat_to_dir(lon, 0.0),
            ..stamp
        });
        let brushes = stamps.map(|stamp| ErodeBrush {
            center: stamp.center,
            radius: stamp.radius,
            hardness: stamp.hardness,
            flow: stamp.flow,
        });
        map.uplift_all(&stamps);
        // One request has more than one brush and the first stamp.
        erosion.uplift(&brushes, &stamps[0]);
        let texels = WindowHeights::new(&map, window);
        let texels = Erosion::window_alone(&texels).levels;
        let far = erosion.levels.iter().zip(&texels);
        let far = far.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(texels.iter().any(|&level| level > 24_000));
        assert!(far <= 2, "{far}");
    }

    #[test]
    fn the_step_uses_the_weights_of_the_receivers() {
        // A cell at 10 drains to a side neighbor at 4 with 3 parts of its
        // water and to a diagonal neighbor at 6 with 1 part.
        let lower = [(4.0, 3.0, 1.0), (6.0, 1.0, SQRT_2)];
        let (f1, f2) = (2.0 * 0.75, 0.5 / SQRT_2);
        let want = (10.0 + (f1 * 4.0 + f2 * 6.0)) / (1.0 + (f1 + f2));
        assert_eq!(lowered(10.0, &lower, 2.0), want);
        // With one receiver, the cell goes to r + (h - r) / (1 + f).
        assert_eq!(lowered(10.0, &[(4.0, 0.5, 1.0)], 3.0), 5.5);
        for power in [0.0, 1.0, 1e9] {
            let new = lowered(10.0, &lower, power);
            assert!((4.0..=10.0).contains(&new), "{power} {new}");
        }

        // A step of a window gives each cell with a lower receiver the
        // height of `lowered`.
        let (mut erosion, brush) = lumpy_window();
        let rate = 0.5;
        let before = erosion.heights.clone();
        erosion.step(&[brush], rate);
        let flow = erosion.flow.as_ref().expect("a step ran");
        let weights = erosion.weights(&[brush]).cells;
        let mut checked = 0;
        for &i in &flow.order {
            let i = i as usize;
            let height = f64::from(before[i]);
            let links = flow.links(i);
            if weights[i] <= 0.0 || links.iter().any(|link| link.to == OUT) {
                continue;
            }
            let lower: Vec<(f64, f64, f64)> = links
                .iter()
                .map(|l| (f64::from(erosion.heights[l.to as usize]), l.weight, l.run))
                .filter(|&(below, _, _)| below < height)
                .collect();
            if lower.is_empty() {
                continue;
            }
            let area = flow.water[i] / erosion.min_area;
            let power = rate * f64::from(weights[i]) * area.sqrt();
            assert_eq!(erosion.heights[i], lowered(height, &lower, power) as f32);
            checked += 1;
        }
        assert!(checked > 10, "{checked}");
    }

    #[test]
    fn equal_input_gives_equal_steps() {
        let center = land_center();
        let brushes = [ErodeBrush {
            center,
            radius: 0.3,
            hardness: 0.5,
            flow: 1.0,
        }];
        let global = CoarseHeights::from_fn(48, lumpy);
        for branching in [0.0, 0.5] {
            let run = |mut erosion: Erosion, brushes: &[ErodeBrush]| {
                erosion.set_branching(7, branching);
                let mut drops = erosion.step(brushes, 1.0).drops().to_vec();
                drops.extend_from_slice(erosion.steps(brushes, 1.0, 3).drops());
                (drops, erosion.heights)
            };
            let a = run(Erosion::global(&global, 8192), &brushes);
            assert!(a.0.iter().any(|&drop| drop > 0));
            assert!(a == run(Erosion::global(&global, 8192), &brushes));
            let (erosion, brush) = lumpy_window();
            let a = run(erosion, &[brush]);
            assert!(a.0.iter().any(|&drop| drop > 0));
            assert!(a == run(lumpy_window().0, &[brush]));
        }
    }

    /// The brushes of `equal_input_gives_equal_steps` on the global map.
    fn global_brushes() -> Vec<ErodeBrush> {
        vec![ErodeBrush {
            center: land_center(),
            radius: 0.3,
            hardness: 0.5,
            flow: 1.0,
        }]
    }

    /// The drops, the rises, and the heights of a step and of 3 steps with
    /// `deposition`. With `uplift`, `raise` lifts the cells before the steps.
    fn deposit_run(
        mut erosion: Erosion,
        brushes: &[ErodeBrush],
        deposition: Option<f64>,
        uplift: f64,
    ) -> (Vec<u16>, Vec<u16>, Vec<f32>) {
        if let Some(deposition) = deposition {
            erosion.set_deposition(deposition);
        }
        let mut drops = Vec::new();
        let mut rises = Vec::new();
        if uplift == 0.0 {
            let step = erosion.step(brushes, 1.0);
            drops.extend_from_slice(step.drops());
            rises.extend_from_slice(step.rises());
        }
        erosion.raise(brushes, uplift);
        let step = erosion.steps(brushes, 1.0, 3);
        drops.extend_from_slice(step.drops());
        rises.extend_from_slice(step.rises());
        (drops, rises, erosion.heights)
    }

    #[test]
    fn with_no_deposition_a_step_is_unchanged() {
        let global = CoarseHeights::from_fn(48, lumpy);
        let brushes = global_brushes();
        let before = deposit_run(Erosion::global(&global, 8192), &brushes, None, 0.0);
        assert!(before.0.iter().any(|&drop| drop > 0));
        assert!(before.1.is_empty());
        for deposition in [0.0, -1.0, f64::NAN] {
            let mut erosion = Erosion::global(&global, 8192);
            erosion.set_deposition(0.5);
            let after = deposit_run(erosion, &brushes, Some(deposition), 0.0);
            assert!(before == after, "{deposition}");
        }
        let (erosion, brush) = lumpy_window();
        let before = deposit_run(erosion, &[brush], None, 0.0);
        assert!(before.1.is_empty());
        assert!(before == deposit_run(lumpy_window().0, &[brush], Some(0.0), 0.0));
    }

    #[test]
    fn uplift_with_no_deposition_is_unchanged() {
        let (erosion, brush) = lumpy_window();
        let before = deposit_run(erosion, &[brush], None, 3000.0);
        assert!(before.0.iter().any(|&drop| drop > 0));
        assert!(before.1.is_empty());
        assert!(before == deposit_run(lumpy_window().0, &[brush], Some(0.0), 3000.0));
    }

    #[test]
    fn equal_input_gives_equal_steps_with_deposition() {
        let global = CoarseHeights::from_fn(48, lumpy);
        let brushes = global_brushes();
        for uplift in [0.0, 3000.0] {
            let run = || deposit_run(Erosion::global(&global, 8192), &brushes, Some(0.5), uplift);
            let a = run();
            assert!(a.1.iter().any(|&rise| rise > 0), "{uplift}");
            assert!(a == run(), "{uplift}");
            let (erosion, brush) = lumpy_window();
            let a = deposit_run(erosion, &[brush], Some(0.5), uplift);
            assert!(a.0.iter().any(|&drop| drop > 0), "{uplift}");
            assert!(a == deposit_run(lumpy_window().0, &[brush], Some(0.5), uplift));
        }
    }

    /// Whether cell `i` is higher than each of its neighbors.
    fn is_peak(erosion: &Erosion, levels: &[u16], i: usize) -> bool {
        let near = erosion.neighbors(i).into_iter().filter(|&j| j != NONE);
        near.into_iter().all(|j| levels[j as usize] < levels[i])
    }

    #[test]
    fn a_deposit_makes_no_new_peak() {
        let global = CoarseHeights::from_fn(48, lumpy);
        let brushes = global_brushes();
        let mut rises = 0;
        for rate in [0.1, 1.0, 4.0] {
            let mut erosion = Erosion::global(&global, 8192);
            erosion.set_deposition(1.0);
            for _ in 0..4 {
                let before = erosion.levels.clone();
                let step = erosion.steps(&brushes, rate, 2);
                for (i, &rise) in step.rises().iter().enumerate() {
                    if rise == 0 {
                        continue;
                    }
                    rises += 1;
                    let new = is_peak(&erosion, &erosion.levels, i);
                    assert!(!new || is_peak(&erosion, &before, i), "{rate}: cell {i}");
                }
            }
        }
        assert!(rises > 20, "{rises}");
    }

    #[test]
    fn a_cell_has_one_key_in_each_grid_of_a_stroke() {
        let center = lonlat_to_dir(20.0, 0.4);
        let window = Window::centered(center, 8192, 2, 64);
        let moved = Window::centered(lonlat_to_dir(20.1, 0.4), 8192, 2, 64);
        let solid = vec![0.0; 64 * 64];
        let near = BoxGrid {
            window: &window,
            solid: &solid,
            x0: 10,
            y0: 20,
            width: 30,
            height: 12,
        };
        let mut shared = 0;
        for i in 0..30 * 12 {
            let cell = near.cell(i);
            assert_eq!(near.key(i), window.key(cell));
            let dir = window.cell_dir(cell % 64, cell / 64);
            if let Some((x, y)) = moved.cell_at(dir) {
                assert_eq!(moved.key(y * 64 + x), window.key(cell));
                shared += 1;
            }
        }
        assert!(shared > 0);
    }

    #[test]
    fn each_cell_of_an_erode_step_has_one_receiver() {
        let (mut erosion, brush) = lumpy_window();
        erosion.step(&[brush], 0.5);
        let flow = erosion.flow.as_ref().expect("a step ran");
        let mut channels = 0;
        for &i in &flow.order {
            let i = i as usize;
            let links = flow.links(i);
            assert_eq!(links.len(), 1, "cell {i}");
            assert_eq!(links[0].weight, 1.0);
            assert_eq!(flow.receiver(i), Some(links[0].to));
            if !flow.is_river(i) {
                assert_eq!(flow.channel[i], flow.water[i] >= erosion.min_area);
            }
            channels += usize::from(flow.channel[i]);
        }
        assert!(channels > 0);
    }

    /// Run with `--release --ignored --nocapture` for the time of a step of
    /// the global map and of 4 steps of the window of a brush, at the sizes
    /// of the app, with no deposition and with deposition.
    #[test]
    #[ignore]
    fn manual_erode_step_time() {
        let n = 8192;
        let global = CoarseHeights::from_fn(FLOW_SIZE, lumpy);
        let land = Elevation::default().level(500.0);
        let center = (0..72)
            .map(|k| lonlat_to_dir(5.0 * k as f64, 0.0))
            .find(|&d| lumpy(d) > land)
            .expect("land on the equator");
        let brush = |radius: f64| ErodeBrush {
            center,
            radius,
            hardness: 0.5,
            flow: 1.0,
        };

        for deposition in [0.0, 0.5] {
            let mut erosion = Erosion::global(&global, n);
            erosion.set_deposition(deposition);
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let step = erosion.step(&[brush(0.05)], 1.0);
                let lowered = step.drops().iter().filter(|&&drop| drop > 0).count();
                eprintln!(
                    "global, deposition {deposition}: lowered cells {lowered}, step {:?}",
                    start.elapsed()
                );
            }
        }

        let radius = 20.0 * std::f64::consts::FRAC_PI_2 / n as f64;
        let view = WindowHeights::from_fn(Window::centered(center, n, 4, WINDOW_CELLS), lumpy);
        let heights = WindowHeights::from_fn(Window::centered(center, n, 1, WINDOW_CELLS), lumpy);
        let flow = FlowMap::new(&global);
        let start = std::time::Instant::now();
        let outer = OuterFlow::window(&view, &flow);
        eprintln!("window: the flow of the view {:?}", start.elapsed());
        for deposition in [0.0, 0.5] {
            let start = std::time::Instant::now();
            let mut erosion = Erosion::window_in(&heights, &outer);
            eprintln!("window: the erosion of the window {:?}", start.elapsed());
            erosion.set_deposition(deposition);
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let step = erosion.steps(&[brush(radius)], 1.0, 4);
                let lowered = step.drops().iter().filter(|&&drop| drop > 0).count();
                eprintln!(
                    "window, deposition {deposition}: lowered cells {lowered}, 4 steps {:?}",
                    start.elapsed()
                );
            }
        }
    }

    const WEST_WIND: Rain = Rain {
        wind: 270.0,
        shadow: 1.0,
    };

    /// A range from north to south on face 0, with sea at each side. The
    /// range is 2,500 m high, and it has a ridge at each 4 cells along its
    /// sides, so the slopes drain in many valleys.
    fn ridge_range(m: usize) -> CoarseHeights {
        from_cells(m, |face, x, y| {
            let across = (x as f64 - m as f64 / 2.0 + 0.5).abs();
            if face != 0 || across > 14.0 || !(m / 4..3 * m / 4).contains(&y) {
                return OCEAN;
            }
            let ribs = 150.0 * ((y as f64 * std::f64::consts::FRAC_PI_2).sin() + 1.0);
            100.0 + 2400.0 * (1.0 - across / 14.0) + ribs
        })
    }

    /// The sum of the drops of the cells to the west and to the east of the
    /// crest, after 4 weak steps of a brush over the range.
    fn west_and_east_drops(rain: Rain) -> (u64, u64) {
        let m = 64;
        let heights = ridge_range(m);
        let mut erosion = Erosion::global(&heights, 8192);
        erosion.set_rain(rain);
        let brush = ErodeBrush {
            center: cell_dir(m, 0, m / 2, m / 2),
            radius: 0.45,
            hardness: 0.9,
            flow: 1.0,
        };
        let (mut west, mut east) = (0, 0);
        for _ in 0..4 {
            let step = erosion.step(&[brush], 0.02);
            for (i, &drop) in step.drops().iter().enumerate().take(m * m) {
                // The coast cells drop to the sea floor, so they are left out.
                let across = (i % m) as f64 - m as f64 / 2.0 + 0.5;
                if across.abs() > 12.0 {
                    continue;
                }
                if across < 0.0 {
                    west += u64::from(drop);
                } else {
                    east += u64::from(drop);
                }
            }
        }
        (west, east)
    }

    #[test]
    fn the_wind_side_of_a_range_gets_more_rain_and_deeper_valleys() {
        let m = 64;
        let mut erosion = Erosion::global(&ridge_range(m), 8192);
        erosion.set_rain(WEST_WIND);
        let rain = erosion.rain_of(0, 0, m, m);
        let row = m / 2 * m;
        let (mut wet, mut dry) = (0.0, 0.0);
        for k in 3..12 {
            let (west, east) = (rain[row + m / 2 - 1 - k], rain[row + m / 2 + k]);
            assert!(west > east, "{k} {west} {east}");
            (wet, dry) = (wet + west, dry + east);
        }
        assert!(wet > 1.5 * dry, "{wet} {dry}");

        // The two sides of the range erode about the same with no wind. The
        // wind takes much more from the erosion of the east side.
        let (west, east) = west_and_east_drops(Rain::default());
        assert!(west.abs_diff(east) * 4 < west + east, "{west} {east}");
        let (wet, dry) = west_and_east_drops(WEST_WIND);
        assert!(wet > dry, "{wet} {dry}");
        let loss = |rain: u64, even: u64| 1.0 - rain as f64 / even as f64;
        assert!(
            loss(dry, east) > 2.0 * loss(wet, west),
            "{wet} {west} {dry} {east}"
        );
    }

    #[test]
    fn no_rain_shadow_erodes_as_before() {
        let m = 64;
        let heights = ridge_range(m);
        let brush = ErodeBrush {
            center: cell_dir(m, 0, m / 2, m / 2),
            radius: 0.45,
            hardness: 0.5,
            flow: 1.0,
        };
        let mut before = Erosion::global(&heights, 8192);
        let mut after = Erosion::global(&heights, 8192);
        after.set_rain(Rain {
            shadow: 0.0,
            ..WEST_WIND
        });
        for _ in 0..5 {
            assert_eq!(
                before.step(&[brush], 0.5).drops(),
                after.step(&[brush], 0.5).drops()
            );
        }
        let window = Window::centered(cell_dir(m, 0, m / 2, m / 2), 8192, 32, 128);
        let heights = WindowHeights::from_fn(window, lumpy);
        let mut before = Erosion::window_alone(&heights);
        let mut after = Erosion::window_alone(&heights);
        after.set_rain(Rain {
            shadow: 0.0,
            ..WEST_WIND
        });
        assert_eq!(
            before.steps(&[brush], 1.0, 4).drops(),
            after.steps(&[brush], 1.0, 4).drops()
        );
    }

    #[test]
    fn the_rain_is_continuous_across_a_face_edge() {
        let m = 64;
        // A range from north to south that crosses the edge of face 0 and
        // face 4, with the wind from the west.
        let heights = CoarseHeights::from_fn(m, |d| {
            let (lon, lat) = crate::math::dir_to_lonlat(d);
            let meters = if lon < -30.0 {
                OCEAN
            } else {
                300.0 + 2500.0 * (1.0 - lon.abs() / 12.0).max(0.0) + 3.0 * lat
            };
            Elevation::default().level(meters)
        });
        let mut erosion = Erosion::global(&heights, 8192);
        erosion.set_rain(WEST_WIND);
        let rain = erosion.rain_of(0, 0, m, m);
        let at = |face: usize, x: usize, y: usize| f64::from(rain[(face * m + y) * m + x]);
        let (mut across, mut along) = (0.0f64, 0.0f64);
        for x in 0..m {
            // The last row of face 0 and the cell past it on face 4.
            let (face, px, py) = cell_past_edge(m, 0, x as i64, m as i64);
            let here = at(0, x, m - 1);
            across = across.max((here - at(face, px, py)).abs());
            along = along.max((here - at(0, x, m - 2)).abs());
            if x > 0 {
                along = along.max((here - at(0, x - 1, m - 1)).abs());
            }
        }
        assert!(along > 0.0);
        assert!(across < 1.5 * along, "{across} {along}");
    }

    /// Run with `--release --ignored --nocapture` for the time of the steps
    /// with and without the rain. The first step of a stroke computes the
    /// rain.
    #[test]
    #[ignore]
    fn manual_rain_step_time() {
        let heights = CoarseHeights::from_fn(FLOW_SIZE, lumpy);
        let brushes = brushes_on_all_sides();
        let window = Window::centered([1.0, 0.0, 0.0], 8192, 4, crate::flow::WINDOW_CELLS);
        let window = WindowHeights::from_fn(window, lumpy);
        for rain in [Rain::default(), WEST_WIND] {
            let mut erosion = Erosion::global(&heights, 8192);
            erosion.set_rain(rain);
            let start = std::time::Instant::now();
            erosion.step(&brushes, 1.0);
            let global = start.elapsed();
            let start = std::time::Instant::now();
            erosion.step(&brushes, 1.0);
            let second = start.elapsed();
            let mut erosion = Erosion::window_alone(&window);
            erosion.set_rain(rain);
            let brush = ErodeBrush {
                center: [1.0, 0.0, 0.0],
                radius: 0.01,
                ..brushes[0]
            };
            let start = std::time::Instant::now();
            erosion.step(&[brush], 1.0);
            let window_step = start.elapsed();
            let start = std::time::Instant::now();
            erosion.steps(&[brush], 1.0, 4);
            let near = start.elapsed();
            eprintln!(
                "shadow {}: global {global:?}, second {second:?}, window {window_step:?}, 4 near steps {near:?}",
                rain.shadow
            );
        }
    }

    #[test]
    fn a_brush_step_near_the_brush_has_the_rivers_from_outside() {
        let n = 2048;
        let center = lonlat_to_dir(0.0, 0.0);
        let window = Window::centered(center, n, 1, WINDOW_CELLS);
        // A valley that leads the water of the whole window to the brush.
        let heights = WindowHeights::from_fn(window, |dir| {
            let (u, v) = window.place(dir).unwrap();
            (2000.0 + 4.0 * u + 3.0 * (v - WINDOW_CELLS as f64 / 2.0).abs()) as u16
        });
        let brushes = [ErodeBrush {
            center,
            radius: 20.0 * FRAC_PI_2 / n as f64,
            hardness: 0.5,
            flow: 1.0,
        }];
        let sum = |step: &ErodeStep| step.drops.iter().map(|&d| f64::from(d)).sum::<f64>();
        let run = |reach: Reach| {
            let mut erosion = Erosion::window_alone(&heights);
            erosion.step_on(&brushes, 0.05, Reach::All, 0.0);
            sum(&erosion.step_on(&brushes, 0.05, reach, 0.0))
        };
        let (all, near, rivers) = (run(Reach::All), run(Reach::Near), run(Reach::Rivers));
        eprintln!("all {all}, near {near}, rivers {rivers}");
        assert!((rivers / all - 1.0).abs() < 0.02);
        assert!(near < 0.9 * all);
    }

    #[test]
    fn the_parts_of_a_step_add_up_to_the_step() {
        let window = Window::centered(lonlat_to_dir(0.0, 0.0), 1024, 1, 64);
        let step = ErodeStep {
            grid: ErodeGrid::Window(window),
            drops: (0..64 * 64).map(|i| (i % 97) as u16).collect(),
            rises: Vec::new(),
            levels: Vec::new(),
            rects: [None; FACES],
            limits: Limits::default(),
            hill: Vec::new(),
            lines: None,
            channel: ChannelShape::default(),
        };
        let mut sum = step.part(0..2, 5);
        assert!(sum.merge(&step.part(2..3, 5)));
        assert!(sum.merge(&step.part(3..5, 5)));
        assert_eq!(sum.drops(), step.drops());
    }
}
