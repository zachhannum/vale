//! The meander brush.
//!
//! The user paints an area. The rivers of the flow map in the area bend into
//! meanders by the migration model of Howard and Knutson (1984). Each point of
//! the center line of a river moves sideways at a rate from the curvature of
//! the line upstream, so the bends grow and move downstream. A loop that
//! closes is cut off, and it becomes an oxbow lake. The bends stay on the
//! valley floor, and steep reaches keep their path. Then the brush fills the
//! old channel to the floor and cuts the new one.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use crate::area::{AreaGrid, Plane};
use crate::channel::ChannelShape;
use crate::cube::{Elevation, FACES};
use crate::flow::{CoarseHeights, FlowMap, NONE, Window, WindowFlow, WindowHeights, fill_at, unit};
use crate::heightmap::{Heightmap, Limits, TexelRect};
use crate::line::smoothstep;
use crate::math::{V3, add, normalize};

/// The range of the strength, and its default.
pub const MEANDER_STRENGTH_RANGE: (f64, f64) = (0.0, 1.0);
pub const MEANDER_STRENGTH: f64 = 0.5;
/// The steps of the migration at full strength.
const MOST_STEPS: f64 = 400.0;
/// The room around the area on its grid, in texels.
const PAD: f64 = 4.0;
const MOST_NODES: usize = 3_000_000;
/// The most cells along one side of the window.
const MOST_CELLS: usize = 1024;
/// The weight of the local curvature in the rate of migration.
const OMEGA: f64 = -1.0;
/// The weight of the curvature upstream.
const GAMMA: f64 = 2.5;
/// The length over which the weight of the curvature upstream falls by a
/// factor of e, in channel widths.
const DECAY: f64 = 2.0;
/// The weight upstream ends where it falls below this part.
const LEAST_WEIGHT: f64 = 1.0e-3;
/// The move of one step at a rate of 1, in channel widths.
const RATE: f64 = 0.25;
/// The largest move of one point in one step, in channel widths.
const MOST_MOVE: f64 = 0.25;
/// The distance between two points of a line, in channel widths.
const SPACING: f64 = 0.5;
/// The bed slopes, in meters for each meter, where the migration slows
/// and where it stops.
const SLOPES: (f64, f64) = (2.0e-3, 1.0e-2);
/// The nodes to each side over which the slope of the bed is measured.
const SLOPE_NODES: usize = 10;
/// The slope of the ground from the river, in meters for each meter, below
/// which the ground beside a river is valley floor.
const FLOOR_SLOPE: f64 = 4.0e-3;
/// The most cells from a cell to its river along the flow.
const FLOOR_REACH: usize = 64;
/// The width of the fade inside the edge of the area, in cells.
const FADE_CELLS: f64 = 12.0;
/// The length at each end of a river where the migration fades in, in
/// channel widths.
const END_WIDTHS: f64 = 5.0;
/// The least depth of the new bed of a river with the widest bends below
/// the floor, in meters. A smaller river has half of it at least.
const DEPTH_M: f64 = 15.0;
/// The shortest river that bends, in channel widths.
const SHORTEST: f64 = 12.0;
/// The size of the seeded bends, in channel widths.
const NUDGE: f64 = 0.5;
/// The size of the seeded wave of each step, in channel widths.
const STIR: f64 = 0.02;
/// The passes that smooth the old line before the steps.
const SMOOTH_PASSES: usize = 40;
/// The steps between two searches for loops to cut off.
const CUT_EVERY: usize = 4;
/// The shortest loop that can be cut off, in channel widths.
const SHORTEST_LOOP: f64 = 4.0;
/// The length that each end of an oxbow gives up, so that ground stays
/// between the oxbow and the river, in channel widths.
const PLUG: f64 = 3.0;
/// The drained area, in cells, of a river with bends of one cell.
const BEND_CELLS: f64 = 4096.0;
/// The largest width for the bends, in cells.
const MOST_BEND: f64 = 4.0;
/// The widths for the bends, in cells, below which a river does not bend
/// and above which it bends freely.
const LEAST_BEND: (f64, f64) = (0.5, 1.0);
/// A distance farther than each line, in cells.
const FAR: f64 = 1.0e9;
/// The size of a bin of the lines, in cells.
const BIN: f64 = 8.0;

/// The settings of a meander stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct MeanderArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the paint.
    pub anchor: V3,
    /// 0 changes nothing, and 1 gives the most steps of the migration.
    pub strength: f64,
    /// The width of the channel for each drained area, as for Carve.
    pub channel: ChannelShape,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
    pub seed: u32,
}

/// The sizes of the rivers of an area.
#[derive(Clone, Copy, Debug)]
struct Scale {
    shape: ChannelShape,
    /// The angle of one cell, in radians.
    cell_rad: f64,
    /// The length of one cell, in meters.
    cell_m: f64,
    /// The least depth of the new bed, in levels.
    depth: f64,
}

/// A place of a line: a point in window cells, and the part of the length
/// of the old line where it comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    p: [f64; 2],
    t: f64,
}

/// The values along the old line of a river, by the part of its length.
#[derive(Clone, Debug, Default)]
struct Profile {
    /// The part of the length of each node, from 0 to 1.
    t: Vec<f64>,
    /// The width of the channel for the bends, in cells.
    width: Vec<f64>,
    /// The half-width of the cut, in cells.
    half: Vec<f64>,
    /// The depth of the new bed below the floor, in levels.
    depth: Vec<f64>,
    /// From 0 on a steep reach to 1 on a low slope.
    mobility: Vec<f64>,
}

impl Profile {
    fn at(&self, values: &[f64], t: f64) -> f64 {
        let k = self.t.partition_point(|&x| x < t);
        if k == 0 {
            return values[0];
        }
        if k >= self.t.len() {
            return values[values.len() - 1];
        }
        let (t0, t1) = (self.t[k - 1], self.t[k]);
        let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        values[k - 1] + (values[k] - values[k - 1]) * f
    }
}

/// One river in the area: its old line, its new line, and its oxbows.
#[derive(Clone, Debug, Default)]
struct River {
    profile: Profile,
    old: Vec<Point>,
    line: Vec<Point>,
    oxbows: Vec<Vec<Point>>,
}

/// The kind of a segment of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Old,
    New,
    Oxbow,
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    a: Point,
    b: Point,
    /// The distance of each end from the other line of its river, in cells:
    /// from the new line for the old line, and from the old line for the new
    /// line. An oxbow has the distance `FAR`.
    apart: [f64; 2],
    /// The level of the bed of an oxbow: one level, so the oxbow is one
    /// lake. Other lines have none.
    bed: f64,
    river: u32,
    kind: Kind,
}

/// The change of a painted area, ready to lay.
#[derive(Clone)]
pub struct Meander {
    area: MeanderArea,
    grid: AreaGrid,
    window: Window,
    /// The flow of the whole globe, for the rivers that come into the window.
    flow: Arc<FlowMap>,
    /// The Deposit fill level of each cell of the window.
    fill: Vec<u16>,
    /// The level of each cell of the window.
    levels: Vec<u16>,
    rivers: Vec<River>,
    segments: Vec<Segment>,
    /// The segments near each bin of the window.
    bins: Vec<Vec<u32>>,
    bins_across: usize,
    /// The width of the fade inside the edge, in radians.
    fade: f64,
    /// One texel, in cells.
    texel: f64,
    elevation: Elevation,
}

impl std::fmt::Debug for Meander {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Meander")
            .field("area", &self.area)
            .field("rivers", &self.rivers.len())
            .finish_non_exhaustive()
    }
}

impl Meander {
    /// Builds the change of an area. `map` holds the ground from before
    /// the stroke.
    pub fn new(area: MeanderArea, map: &Heightmap) -> Meander {
        Meander::grow(area, map, None)
    }

    /// The same as `new`. `base` is an earlier change on the same ground,
    /// and its flow of the globe is used again.
    pub fn grow(area: MeanderArea, map: &Heightmap, base: Option<&Meander>) -> Meander {
        let area = MeanderArea {
            strength: area
                .strength
                .clamp(MEANDER_STRENGTH_RANGE.0, MEANDER_STRENGTH_RANGE.1),
            world_km: area.world_km.max(1.0),
            ..area
        };
        let n = map.face_size();
        let texel_rad = FRAC_PI_2 / n as f64;
        let pad = PAD * texel_rad;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let mut cell = texel_rad;
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            },
        );
        let flow = match base {
            Some(base) => Arc::clone(&base.flow),
            None => Arc::new(FlowMap::new(&CoarseHeights::new(map))),
        };
        let window = window_of(&area.rings, n);
        let heights = WindowHeights::new(map, window).with_elevation(map.elevation());
        let water = WindowFlow::new(&heights, Some(&flow));
        let cell_rad = FRAC_PI_2 * window.cell as f64 / n as f64;
        let mut meander = Meander {
            fade: FADE_CELLS * cell_rad,
            texel: 1.0 / window.cell as f64,
            elevation: map.elevation(),
            fill: water.fill.clone(),
            levels: heights.levels.clone(),
            rivers: Vec::new(),
            segments: Vec::new(),
            bins: Vec::new(),
            bins_across: 0,
            area,
            grid,
            window,
            flow,
        };
        let floor = meander.floor(&heights, &water, cell_rad);
        meander.rivers = meander.rivers_of(&heights, &water, cell_rad);
        let steps = (meander.area.strength * MOST_STEPS).round() as usize;
        let mut rivers = std::mem::take(&mut meander.rivers);
        if steps > 0 {
            let seed = meander.area.seed;
            let cells = window.cells;
            let edge = meander.edge_cells(cell_rad);
            // The rivers bend from the largest to the smallest. A river does
            // not move onto the new path of a larger river. The rivers of the
            // least width bend at the same time.
            let widest = |r: &River| r.profile.width.iter().cloned().fold(0.0, f64::max);
            let mut order: Vec<usize> = (0..rivers.len()).collect();
            order.sort_by(|&i, &j| {
                widest(&rivers[j])
                    .total_cmp(&widest(&rivers[i]))
                    .then(i.cmp(&j))
            });
            let small = order.partition_point(|&i| widest(&rivers[i]) > 1.0);
            let mut taken = vec![false; cells * cells];
            let place_in = |taken: &[bool], p: [f64; 2]| {
                let free = !floor_at(taken, cells, p);
                (free && floor_at(&floor, cells, p), edge_at(&edge, cells, p))
            };
            for &i in &order[..small] {
                let river = &mut rivers[i];
                meander_river(river, steps, seed, &|p| place_in(&taken, p));
                take(&mut taken, cells, river);
            }
            let mut rest: Vec<(usize, River)> = order[small..]
                .iter()
                .map(|&i| (i, std::mem::take(&mut rivers[i])))
                .collect();
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            let chunk = rest.len().div_ceil(threads).max(1);
            let taken = &taken;
            let place_in = &place_in;
            std::thread::scope(|scope| {
                for part in rest.chunks_mut(chunk) {
                    scope.spawn(move || {
                        for (_, river) in part {
                            meander_river(river, steps, seed, &|p| place_in(taken, p));
                        }
                    });
                }
            });
            for (i, river) in rest {
                rivers[i] = river;
            }
        }
        meander.rivers = rivers;
        meander.bin_segments();
        meander
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &MeanderArea {
        &self.area
    }

    /// The rectangle of each face that holds the texels of the area.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.grid.face_rects(map)
    }

    /// The distance to the edge of the area at the center of each cell of
    /// the window, in cells, positive inside.
    fn edge_cells(&self, cell_rad: f64) -> Vec<f32> {
        let cells = self.window.cells;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let rows = cells.div_ceil(threads).max(1);
        let mut edge = vec![0.0f32; cells * cells];
        std::thread::scope(|scope| {
            for (k, part) in edge.chunks_mut(rows * cells).enumerate() {
                scope.spawn(move || {
                    for (i, slot) in part.iter_mut().enumerate() {
                        let i = k * rows * cells + i;
                        let p = [(i % cells) as f64 + 0.5, (i / cells) as f64 + 0.5];
                        *slot = self.inside_cells(p, cell_rad) as f32;
                    }
                });
            }
        });
        edge
    }

    /// The distance to the edge of the area at a place of the window, in
    /// cells, positive inside.
    fn inside_cells(&self, [u, v]: [f64; 2], cell_rad: f64) -> f64 {
        self.grid
            .sample_at(&self.grid.signed, self.window.dir(u, v))
            / cell_rad
    }

    /// The valley floor: each land cell below the Deposit fill level, or
    /// beside a river with ground that rises less than `FLOOR_SLOPE` from
    /// the bed of the river.
    fn floor(&self, heights: &WindowHeights, water: &WindowFlow, cell_rad: f64) -> Vec<bool> {
        let cells = self.window.cells;
        let sea = self.elevation.sea_level();
        let cell_m = cell_rad * self.area.world_km * 1000.0;
        let per_level = self.elevation.meters_per_level();
        (0..cells * cells)
            .map(|i| {
                let level = heights.levels[i];
                if level < sea {
                    return false;
                }
                if water.fill[i] > 0 && level <= water.fill[i] {
                    return true;
                }
                let mut at = i;
                for _ in 0..FLOOR_REACH {
                    if f64::from(water.area[at]) >= water.min_area {
                        let rise = (f64::from(level) - f64::from(water.filled[at])) * per_level;
                        let (dx, dy) = (
                            (i % cells) as f64 - (at % cells) as f64,
                            (i / cells) as f64 - (at / cells) as f64,
                        );
                        return rise <= FLOOR_SLOPE * dx.hypot(dy) * cell_m;
                    }
                    let to = water.receiver[at];
                    if to as usize >= cells * cells {
                        return false;
                    }
                    at = to as usize;
                }
                false
            })
            .collect()
    }

    /// The rivers of the flow map in the area, each from the first to the
    /// last node of a run of nodes inside the area.
    fn rivers_of(&self, heights: &WindowHeights, water: &WindowFlow, cell_rad: f64) -> Vec<River> {
        let mut nodes = water.rivers();
        nodes.smooth_flat();
        let count = nodes.cells.len();
        let sea = self.elevation.sea_level();
        let cell_m = cell_rad * self.area.world_km * 1000.0;
        let per_level = self.elevation.meters_per_level();
        let shape = self.area.channel;
        let scale = Scale {
            shape,
            cell_rad,
            cell_m,
            depth: DEPTH_M / per_level,
        };
        let mut rivers = Vec::new();
        for start in (0..count).filter(|&k| nodes.donor[k] == NONE) {
            // The chain from the source to the node where it joins a larger
            // river or leaves the window.
            let mut chain = vec![start];
            let mut k = start;
            loop {
                let down = nodes.down[k] as usize;
                chain.push(down);
                if down >= count || nodes.donor[down] as usize != k {
                    break;
                }
                k = down;
            }
            // The cell of each node. The last node can have no cell.
            let cell_of = |j: usize| {
                let k = chain[j];
                (k < count).then(|| nodes.cells[k] as usize)
            };
            let place = |j: usize| [nodes.pos[chain[j]][0], nodes.pos[chain[j]][1]];
            let inside = |j: usize| {
                cell_of(j).is_some_and(|c| heights.levels[c] >= sea)
                    && self.inside_cells(place(j), cell_rad) > 0.0
            };
            let mut j = 0;
            while j < chain.len() {
                if !inside(j) {
                    j += 1;
                    continue;
                }
                let first = j;
                while j < chain.len() && inside(j) {
                    j += 1;
                }
                let run: Vec<usize> = (first..j).collect();
                if let Some(river) = self.river_of(&run, &place, &cell_of, water, &scale) {
                    rivers.push(river);
                }
            }
        }
        rivers
    }

    /// The river of a run of nodes, or `None` if it is too short.
    fn river_of(
        &self,
        run: &[usize],
        place: &impl Fn(usize) -> [f64; 2],
        cell_of: &impl Fn(usize) -> Option<usize>,
        water: &WindowFlow,
        scale: &Scale,
    ) -> Option<River> {
        let Scale {
            shape,
            cell_rad,
            cell_m,
            depth,
        } = *scale;
        let pts: Vec<[f64; 2]> = run.iter().map(|&j| place(j)).collect();
        let mut s = vec![0.0];
        for k in 1..pts.len() {
            s.push(s[k - 1] + dist(pts[k - 1], pts[k]));
        }
        let length = *s.last()?;
        let cells: Vec<usize> = run.iter().map(|&j| cell_of(j).unwrap()).collect();
        let area = |k: usize| f64::from(water.area[cells[k]]);
        // The width for the bends, in cells. It grows with the square root
        // of the area, as the width of a channel does, and it is one cell at
        // least.
        // A river of `BEND_CELLS` cells has bends of one cell. A river of
        // less than a quarter of it does not bend.
        let bend = |k: usize| {
            let cells = area(k) / (cell_rad * cell_rad * BEND_CELLS);
            let carved = shape.width_at(area(k)) / cell_rad;
            cells.sqrt().min(MOST_BEND).max(carved)
        };
        let width: Vec<f64> = (0..pts.len()).map(|k| bend(k).max(1.0)).collect();
        let widest = width.iter().cloned().fold(1.0, f64::max);
        if length < SHORTEST * widest {
            return None;
        }
        let half: Vec<f64> = (0..pts.len())
            .map(|k| (0.5 * shape.width_at(area(k)) / cell_rad).max(0.5 * self.texel))
            .collect();
        // The bed goes down along the flow.
        let mut low = f64::INFINITY;
        let beds: Vec<f64> = cells
            .iter()
            .map(|&c| {
                low = low.min(f64::from(water.filled[c]));
                low
            })
            .collect();
        // The new bed is deeper for a larger river.
        let depth: Vec<f64> = (0..pts.len())
            .map(|k| {
                let least = depth * (0.5 + 0.5 * (bend(k) / MOST_BEND).min(1.0));
                (f64::from(water.fill[cells[k]]) - beds[k]).max(least)
            })
            .collect();
        let per_level = self.elevation.meters_per_level();
        // The slope of the bed over `SLOPE_NODES` nodes to each side.
        let mobility = (0..pts.len())
            .map(|k| {
                let (a, b) = (
                    k.saturating_sub(SLOPE_NODES),
                    (k + SLOPE_NODES).min(pts.len() - 1),
                );
                let run_m = (s[b] - s[a]) * cell_m;
                let slope = if run_m > 0.0 {
                    (beds[a] - beds[b]) * per_level / run_m
                } else {
                    0.0
                };
                (1.0 - smoothstep(SLOPES.0, SLOPES.1, slope))
                    * smoothstep(LEAST_BEND.0, LEAST_BEND.1, bend(k))
            })
            .collect();
        let t: Vec<f64> = s.iter().map(|&x| x / length.max(1e-9)).collect();
        let old: Vec<Point> = (0..pts.len())
            .map(|k| Point { p: pts[k], t: t[k] })
            .collect();
        Some(River {
            profile: Profile {
                t,
                width,
                half,
                depth,
                mobility,
            },
            line: old.clone(),
            old,
            oxbows: Vec::new(),
        })
    }

    /// Puts each segment of the lines in the bins that it comes near.
    fn bin_segments(&mut self) {
        let mut segments = Vec::new();
        for (r, river) in self.rivers.iter().enumerate() {
            let reach = 4.0 * river.profile.width.iter().cloned().fold(1.0, f64::max);
            let mut add_line = |line: &[Point], apart: Vec<f64>, kind: Kind, bed: f64| {
                for (k, pair) in line.windows(2).enumerate() {
                    segments.push(Segment {
                        a: pair[0],
                        b: pair[1],
                        apart: [apart[k], apart[k + 1]],
                        bed,
                        river: r as u32,
                        kind,
                    });
                }
            };
            add_line(
                &river.old,
                distances(&river.old, &river.line, reach),
                Kind::Old,
                f64::NAN,
            );
            add_line(
                &river.line,
                distances(&river.line, &river.old, reach),
                Kind::New,
                f64::NAN,
            );
            let profile = &river.profile;
            for oxbow in &river.oxbows {
                let bed = (oxbow.iter())
                    .map(|pt| self.floor_level(pt.p) - profile.at(&profile.depth, pt.t))
                    .fold(f64::INFINITY, f64::min);
                add_line(oxbow, vec![FAR; oxbow.len()], Kind::Oxbow, bed);
            }
        }
        let across = (self.window.cells as f64 / BIN).ceil() as usize;
        let mut bins = vec![Vec::new(); across * across];
        for (k, seg) in segments.iter().enumerate() {
            let profile = &self.rivers[seg.river as usize].profile;
            let reach = self
                .reach(profile, seg.a.t)
                .max(self.reach(profile, seg.b.t));
            let bin = |x: f64| ((x / BIN).floor().max(0.0) as usize).min(across - 1);
            let (x0, x1) = (seg.a.p[0].min(seg.b.p[0]), seg.a.p[0].max(seg.b.p[0]));
            let (y0, y1) = (seg.a.p[1].min(seg.b.p[1]), seg.a.p[1].max(seg.b.p[1]));
            for by in bin(y0 - reach)..=bin(y1 + reach) {
                for bx in bin(x0 - reach)..=bin(x1 + reach) {
                    bins[by * across + bx].push(k as u32);
                }
            }
        }
        self.segments = segments;
        self.bins = bins;
        self.bins_across = across;
    }

    /// The level of the valley floor at a place of the window: the Deposit
    /// fill level, or the ground where it is lower.
    fn floor_level(&self, [u, v]: [f64; 2]) -> f64 {
        let cells = self.window.cells;
        let (x, y) = (
            (u.max(0.0) as usize).min(cells - 1),
            (v.max(0.0) as usize).min(cells - 1),
        );
        let ground = f64::from(self.levels[y * cells + x]);
        let fill = fill_at(&self.fill, cells, u - 0.5, v - 0.5);
        if fill > 0.0 { fill.min(ground) } else { ground }
    }

    /// The reach of the change of a line at a place, in cells.
    fn reach(&self, profile: &Profile, t: f64) -> f64 {
        profile.at(&profile.width, t) + 1.0 + self.texel
    }

    fn level_of(&self, start: u16, p: V3) -> u16 {
        let limits = self.area.limits;
        let sea = self.elevation.sea_level();
        if !limits.holds(f64::from(start)) || start < sea || self.segments.is_empty() {
            return start;
        }
        let inside = self.grid.sample_at(&self.grid.signed, p);
        if inside <= 0.0 {
            return start;
        }
        let Some((u, v)) = self.window.place(p) else {
            return start;
        };
        let across = self.bins_across;
        let (bx, by) = ((u / BIN).floor(), (v / BIN).floor());
        if bx < 0.0 || by < 0.0 || bx >= across as f64 || by >= across as f64 {
            return start;
        }
        // The nearest place of each kind of line: its distance and its
        // river and part of the length.
        let mut nearest = [None::<(f64, u32, f64, f64, f64)>; 3];
        for &k in &self.bins[by as usize * across + bx as usize] {
            let seg = &self.segments[k as usize];
            let (d, f) = to_segment([u, v], seg.a.p, seg.b.p);
            let slot = &mut nearest[seg.kind as usize];
            if slot.is_none_or(|(best, ..)| d < best) {
                let t = seg.a.t + (seg.b.t - seg.a.t) * f;
                let apart = seg.apart[0] + (seg.apart[1] - seg.apart[0]) * f;
                *slot = Some((d, seg.river, t, apart, seg.bed));
            }
        }
        let weight = |d: f64, half: f64| 1.0 - ((d - half) / self.texel).clamp(0.0, 1.0);
        // Where the new line keeps the old path, the ground does not
        // change. The change grows from half a channel width past the
        // half-width to its full size one width farther.
        let moved = |r: u32, t: f64, apart: f64| {
            let profile = &self.rivers[r as usize].profile;
            let half = profile.at(&profile.half, t);
            let width = profile.at(&profile.width, t);
            smoothstep(half + 0.5 * width, half + 1.5 * width, apart)
        };
        let old = f64::from(start);
        let mut level = old;
        if let Some((d, r, t, apart, _)) = nearest[Kind::Old as usize] {
            let profile = &self.rivers[r as usize].profile;
            let w = weight(d, profile.at(&profile.width, t)) * moved(r, t, apart);
            let fill = fill_at(&self.fill, self.window.cells, u - 0.5, v - 0.5);
            if w > 0.0 && fill > level {
                level += (fill - level) * w;
            }
        }
        for kind in [Kind::New, Kind::Oxbow] {
            if let Some((d, r, t, apart, bed)) = nearest[kind as usize] {
                let profile = &self.rivers[r as usize].profile;
                let w = weight(d, profile.at(&profile.half, t)) * moved(r, t, apart);
                let bed = if kind == Kind::Oxbow {
                    bed
                } else {
                    let fill = fill_at(&self.fill, self.window.cells, u - 0.5, v - 0.5);
                    let floor = if fill > 0.0 { fill.min(old) } else { old };
                    floor - profile.at(&profile.depth, t)
                };
                if w > 0.0 && level > bed {
                    level -= (level - bed) * w;
                }
            }
        }
        let fade = smoothstep(0.0, self.fade, inside);
        let new = limits.apply(old, old + fade * (level - old));
        (new.round().clamp(0.0, 65535.0) as u16).max(start.min(sea))
    }
}

impl Heightmap {
    /// Lays a meander change on `ground`, or on the ground from before the
    /// stroke if `ground` is `None`. Returns the rectangle of each face that
    /// holds the texels that changed.
    pub fn meander(
        &mut self,
        meander: &Meander,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        let rects = [meander.rects(self)];
        self.lay_over(&rects, ground, |start, p| meander.level_of(start, p))
            .1
    }
}

/// The window of the cells of an area. The cell is the smallest that holds
/// the rings in at most `MOST_CELLS` cells along a side.
fn window_of(rings: &[Vec<V3>], n: usize) -> Window {
    let center = normalize(rings.iter().flatten().fold([0.0; 3], |sum, &p| add(sum, p)));
    let mut cell = 1;
    loop {
        let cells = MOST_CELLS.min(n / cell);
        let mut window = Window::centered(center, n, cell, cells);
        // The window ends less than half a face past the face edge.
        let step = cell as i64;
        let past = (n as i64 / 2 - 1) / step * step;
        let last = n as i64 + past - (cells * cell) as i64;
        window.x0 = window.x0.clamp(-past, last);
        window.y0 = window.y0.clamp(-past, last);
        let room = |c: f64| (2.0..=cells as f64 - 2.0).contains(&c);
        let fits = (rings.iter().flatten())
            .all(|&p| window.place(p).is_some_and(|(u, v)| room(u) && room(v)));
        if fits || cells * cell >= n {
            return window;
        }
        cell *= 2;
    }
}

/// Marks the cells within one channel width of the new line and the
/// oxbows of a river.
fn take(taken: &mut [bool], cells: usize, river: &River) {
    let profile = &river.profile;
    for pt in river.line.iter().chain(river.oxbows.iter().flatten()) {
        let reach = profile.at(&profile.width, pt.t);
        let r = reach.ceil() as i64;
        let (u, v) = (pt.p[0].floor() as i64, pt.p[1].floor() as i64);
        for y in v - r..=v + r {
            for x in u - r..=u + r {
                let center = [x as f64 + 0.5, y as f64 + 0.5];
                if (0..cells as i64).contains(&x)
                    && (0..cells as i64).contains(&y)
                    && dist(center, pt.p) <= reach
                {
                    taken[y as usize * cells + x as usize] = true;
                }
            }
        }
    }
}

/// The distance to the edge of the area at a place of the window, from the
/// nearest cell. A place outside the window is outside the area.
fn edge_at(edge: &[f32], cells: usize, [u, v]: [f64; 2]) -> f64 {
    if u < 0.0 || v < 0.0 || u >= cells as f64 || v >= cells as f64 {
        return -1.0;
    }
    f64::from(edge[v as usize * cells + u as usize])
}

/// Whether a place of the window is on the valley floor.
fn floor_at(floor: &[bool], cells: usize, [u, v]: [f64; 2]) -> bool {
    if u < 0.0 || v < 0.0 || u >= cells as f64 || v >= cells as f64 {
        return false;
    }
    floor[v as usize * cells + u as usize]
}

/// The distance from each point of `points` to the polyline `line`, up to
/// `reach`. A point farther than `reach` gets `reach`.
fn distances(points: &[Point], line: &[Point], reach: f64) -> Vec<f64> {
    let key = |p: [f64; 2]| ((p[0] / reach).floor() as i64, (p[1] / reach).floor() as i64);
    let mut bins: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, pair) in line.windows(2).enumerate() {
        let (a, b) = (key(pair[0].p), key(pair[1].p));
        for x in a.0.min(b.0)..=a.0.max(b.0) {
            for y in a.1.min(b.1)..=a.1.max(b.1) {
                bins.entry((x, y)).or_default().push(k);
            }
        }
    }
    points
        .iter()
        .map(|pt| {
            let (bx, by) = key(pt.p);
            let mut best = reach;
            for x in bx - 1..=bx + 1 {
                for y in by - 1..=by + 1 {
                    for &k in bins.get(&(x, y)).into_iter().flatten() {
                        best = best.min(to_segment(pt.p, line[k].p, line[k + 1].p).0);
                    }
                }
            }
            best
        })
        .collect()
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The distance from `p` to the segment from `a` to `b`, and the part of the
/// segment at the nearest place.
fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let f = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (dist(p, [a[0] + dx * f, a[1] + dy * f]), f)
}

/// The points of a line at equal steps of `step` along it. The first and
/// the last point stay.
fn resample(line: &[Point], step: f64) -> Vec<Point> {
    let mut s = vec![0.0];
    for k in 1..line.len() {
        s.push(s[k - 1] + dist(line[k - 1].p, line[k].p));
    }
    let length = s[s.len() - 1];
    let count = ((length / step).round() as usize).max(1);
    let mut out = Vec::with_capacity(count + 1);
    let mut k = 0;
    for i in 0..=count {
        let at = length * i as f64 / count as f64;
        while k + 2 < line.len() && s[k + 1] < at {
            k += 1;
        }
        let span = s[k + 1] - s[k];
        let f = if span > 0.0 {
            ((at - s[k]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (line[k], line[k + 1]);
        out.push(Point {
            p: [
                a.p[0] + (b.p[0] - a.p[0]) * f,
                a.p[1] + (b.p[1] - a.p[1]) * f,
            ],
            t: a.t + (b.t - a.t) * f,
        });
    }
    out[0] = line[0];
    out[count] = line[line.len() - 1];
    out
}

/// The signed curvature at each point of a line with equal steps, positive
/// for a turn to the left. The differences span 2 steps to each side, so the
/// steps of the migration can be larger. The ends have none.
fn curvature(line: &[Point]) -> Vec<f64> {
    let n = line.len();
    let mut c = vec![0.0; n];
    for i in 2..n.saturating_sub(2) {
        let (a, b, d) = (line[i - 2].p, line[i].p, line[i + 2].p);
        let (dx, dy) = ((d[0] - a[0]) * 0.5, (d[1] - a[1]) * 0.5);
        let (ddx, ddy) = (d[0] - 2.0 * b[0] + a[0], d[1] - 2.0 * b[1] + a[1]);
        let speed = dx.hypot(dy);
        if speed > 0.0 {
            c[i] = (dx * ddy - dy * ddx) / speed.powi(3);
        }
    }
    c
}

/// The rate of migration of each point of a line by Howard and Knutson
/// (1984): the local term and a weighted sum of the curvature upstream.
/// `r0` is the curvature times the channel width. The first point is the
/// upstream end. `step` is the distance between two points.
fn migration(r0: &[f64], width: &[f64], step: f64) -> Vec<f64> {
    (0..r0.len())
        .map(|i| {
            let decay = DECAY * width[i];
            let reach = ((-LEAST_WEIGHT.ln()) * decay / step).ceil() as usize;
            let ratio = (-step / decay).exp();
            let (mut sum, mut total, mut g) = (0.0, 0.0, 1.0);
            for j in 1..=reach.min(i) {
                g *= ratio;
                sum += r0[i - j] * g;
                total += g;
            }
            let upstream = if total > 0.0 { sum / total } else { 0.0 };
            OMEGA * r0[i] + GAMMA * upstream
        })
        .collect()
}

/// Cuts off each loop where two points that are more than
/// `SHORTEST_LOOP` widths apart along the line come closer than the
/// channel width. Returns the cut loops, each without the ends near the
/// neck.
fn cut_off(line: &mut Vec<Point>, profile: &Profile, step: f64) -> Vec<Vec<Point>> {
    let mut oxbows = Vec::new();
    loop {
        let widest = profile.width.iter().cloned().fold(1.0, f64::max);
        let key = |p: [f64; 2]| {
            (
                (p[0] / widest).floor() as i64,
                (p[1] / widest).floor() as i64,
            )
        };
        let mut bins: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (k, pt) in line.iter().enumerate() {
            bins.entry(key(pt.p)).or_default().push(k);
        }
        let mut cut = None;
        'search: for i in 0..line.len() {
            let width = profile.at(&profile.width, line[i].t);
            let apart = (SHORTEST_LOOP * width / step).ceil() as usize;
            let (bx, by) = key(line[i].p);
            let mut last = None;
            for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
                for &j in bins.get(&(bx + dx, by + dy)).into_iter().flatten() {
                    if j > i + apart
                        && dist(line[i].p, line[j].p) < width
                        && last.is_none_or(|l| j > l)
                    {
                        last = Some(j);
                    }
                }
            }
            if let Some(j) = last {
                cut = Some((i, j));
                break 'search;
            }
        }
        let Some((i, j)) = cut else { break };
        let neck = line[i].p;
        let width = profile.at(&profile.width, line[i].t);
        let mut oxbow: Vec<Point> = line[i + 1..j].to_vec();
        line.drain(i + 1..j);
        let far = |pt: &Point| dist(pt.p, neck) > PLUG * width;
        let first = oxbow.iter().position(far);
        let last = oxbow.iter().rposition(far);
        if let (Some(a), Some(b)) = (first, last)
            && b > a
        {
            oxbow = oxbow[a..=b].to_vec();
            oxbows.push(oxbow);
        }
    }
    oxbows
}

/// Bends the line of a river by `steps` steps of the migration. `place`
/// gives for a point whether it is on the valley floor, and its distance to
/// the edge of the area in cells.
fn meander_river(
    river: &mut River,
    steps: usize,
    seed: u32,
    place: &impl Fn([f64; 2]) -> (bool, f64),
) {
    let profile = river.profile.clone();
    let narrowest = profile.width.iter().cloned().fold(f64::INFINITY, f64::min);
    let step = SPACING * narrowest;
    let mut line = resample(&river.old, step);
    let mobility = |line: &[Point], i: usize| {
        let pt = line[i];
        let width = profile.at(&profile.width, pt.t);
        let ends = END_WIDTHS * width;
        let s = i as f64 * step;
        let left = (line.len() - 1 - i) as f64 * step;
        let edge = place(pt.p).1;
        profile.at(&profile.mobility, pt.t)
            * smoothstep(0.0, FADE_CELLS, edge)
            * smoothstep(0.0, ends, s)
            * smoothstep(0.0, ends, left)
    };
    // The old line follows the cells, with a kink at each cell. Smoothing
    // takes the kinks out, so the bends come from the seed and from the
    // larger turns of the old line.
    let mobile: Vec<f64> = (0..line.len()).map(|i| mobility(&line, i)).collect();
    for _ in 0..SMOOTH_PASSES {
        let old = line.clone();
        for i in 1..line.len() - 1 {
            let p = [0, 1].map(|k| {
                let mean = 0.5 * (old[i - 1].p[k] + old[i + 1].p[k]);
                old[i].p[k] + 0.5 * mobile[i] * (mean - old[i].p[k])
            });
            if place(p).0 {
                line[i].p = p;
            }
        }
    }
    // The seed bends a straight line a little: a sum of waves along it.
    let key = ((river.old[0].p[0] * 64.0) as i64 as u32)
        ^ ((river.old[0].p[1] * 64.0) as i64 as u32).rotate_left(16);
    let waves: Vec<(f64, f64)> = (0..3)
        .map(|k| {
            let length = (8.0 + 8.0 * unit(key ^ (2 * k), seed)) * narrowest;
            let phase = TAU * unit(key ^ (2 * k + 1), seed);
            (length, phase)
        })
        .collect();
    let normals = right_normals(&line);
    let nudged: Vec<Point> = (0..line.len())
        .map(|i| {
            let width = profile.at(&profile.width, line[i].t);
            let s = i as f64 * step;
            let wave: f64 = waves
                .iter()
                .map(|&(length, phase)| (TAU * s / length + phase).sin())
                .sum();
            let off = NUDGE * width * wave * mobility(&line, i);
            let p = [
                line[i].p[0] + normals[i][0] * off,
                line[i].p[1] + normals[i][1] * off,
            ];
            Point {
                p: if place(p).0 { p } else { line[i].p },
                t: line[i].t,
            }
        })
        .collect();
    line = nudged;
    let width_of = |line: &[Point]| -> Vec<f64> {
        line.iter()
            .map(|pt| profile.at(&profile.width, pt.t))
            .collect()
    };
    for n in 0..steps {
        line = resample(&line, step);
        let width = width_of(&line);
        // A seeded wave along the line in each step, as the small changes
        // of the flow and the banks in nature.
        let k = key ^ (n as u32).wrapping_mul(0x9e37_79b9);
        let length = (8.0 + 8.0 * unit(k, seed ^ 0x51ed)) * narrowest;
        let phase = TAU * unit(k, seed ^ 0x2b1f);
        let c = curvature(&line);
        let r0: Vec<f64> = c.iter().zip(&width).map(|(c, w)| c * w).collect();
        let rate = migration(&r0, &width, step);
        let normals = right_normals(&line);
        let moved: Vec<Point> = (0..line.len())
            .map(|i| {
                let pt = line[i];
                let m = mobility(&line, i);
                if m <= 0.0 {
                    return pt;
                }
                let most = MOST_MOVE * width[i];
                let wave = STIR * (TAU * i as f64 * step / length + phase).sin();
                let off = (RATE * rate[i] + wave) * width[i] * m;
                let off = off.clamp(-most, most);
                // The right-hand normal: a positive rate moves the point to
                // the right of the flow.
                let p = [pt.p[0] + normals[i][0] * off, pt.p[1] + normals[i][1] * off];
                if place(p).0 { Point { p, t: pt.t } } else { pt }
            })
            .collect();
        line = moved;
        if n % CUT_EVERY == 0 || n + 1 == steps {
            let oxbows = cut_off(&mut line, &profile, step);
            river.oxbows.extend(oxbows);
        }
    }
    river.line = resample(&line, step);
    // A loop that the river came back to is gone.
    let line = &river.line;
    river.oxbows.retain(|oxbow| {
        let near = PLUG * narrowest;
        distances(oxbow, line, near).iter().all(|&d| d >= near)
    });
}

/// The unit normal to the right of the flow at each point of a line.
fn right_normals(line: &[Point]) -> Vec<[f64; 2]> {
    let n = line.len();
    (0..n)
        .map(|i| {
            let (a, b) = (line[i.saturating_sub(1)].p, line[(i + 1).min(n - 1)].p);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy);
            if len > 0.0 {
                [dy / len, -dx / len]
            } else {
                [0.0, 0.0]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 512;

    /// A disk of `radius` degrees at the middle of face 0.
    fn area(radius: f64, strength: f64, seed: u32) -> MeanderArea {
        let ring: Vec<V3> = (0..48)
            .map(|k| {
                let a = TAU * k as f64 / 48.0;
                lonlat_to_dir(radius * a.cos(), radius * a.sin())
            })
            .collect();
        MeanderArea {
            anchor: ring[0],
            rings: vec![ring],
            strength,
            channel: ChannelShape::default(),
            world_km: KM,
            limits: Limits::default(),
            seed,
        }
    }

    /// The ground of face 0 from a function of the place in km, east and
    /// north of the middle. The other faces are at sea level.
    fn ground(m: impl Fn(f64, f64) -> f64) -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let level = if face == 0 {
                        let p = map.texel_dir(0, x, y);
                        let (lon, lat) = crate::math::dir_to_lonlat(p);
                        let k = KM.to_radians();
                        e.level(m(lon * k, lat * k))
                    } else {
                        e.sea_level()
                    };
                    map.set(face, x, y, level);
                }
            }
        }
        map
    }

    /// A wide plain that falls to the east.
    fn plain() -> Heightmap {
        ground(|x, y| 300.0 - 0.1 * x + 0.02 * y.abs() + 2.0 * (x / 90.0).sin() * (y / 70.0).cos())
    }

    fn lay(area: MeanderArea, map: &Heightmap) -> (Meander, Heightmap) {
        let m = Meander::new(area, map);
        let mut after = map.snapshot();
        after.begin_stroke();
        after.meander(&m, None);
        after.end_stroke();
        (m, after)
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    /// The largest distance from a point of `line` to the polyline `to`.
    fn farthest(line: &[Point], to: &[Point]) -> f64 {
        line.iter()
            .map(|pt| {
                (to.windows(2))
                    .map(|s| to_segment(pt.p, s[0].p, s[1].p).0)
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max)
    }

    /// A straight river along x from 0 to `length`, with a width of 1 and
    /// the mobility of `mobility` at each part of its length.
    fn straight(length: f64, mobility: impl Fn(f64) -> f64) -> River {
        let count = 200;
        let t: Vec<f64> = (0..=count).map(|k| k as f64 / count as f64).collect();
        let old: Vec<Point> = t
            .iter()
            .map(|&t| Point {
                p: [t * length, 0.0],
                t,
            })
            .collect();
        River {
            profile: Profile {
                width: vec![1.0; t.len()],
                half: vec![0.5; t.len()],
                depth: vec![1.0; t.len()],
                mobility: t.iter().map(|&t| mobility(t)).collect(),
                t,
            },
            line: old.clone(),
            old,
            oxbows: Vec::new(),
        }
    }

    #[test]
    fn the_rivers_of_the_flow_map_bend_with_no_drawn_line() {
        let map = plain();
        let (m, after) = lay(area(20.0, 1.0, 1), &map);
        assert!(!m.rivers.is_empty());
        let moved = (m.rivers.iter())
            .map(|r| farthest(&r.line, &r.old))
            .fold(0.0, f64::max);
        assert!(moved > 2.0, "the bends move {moved} cells");
        assert_ne!(levels(&map), levels(&after));
    }

    #[test]
    fn a_line_on_a_low_slope_moves_and_a_steep_reach_keeps_its_path() {
        // The first half is steep, the second half is low.
        let mut river = straight(300.0, |t| if t < 0.5 { 0.0 } else { 1.0 });
        meander_river(&mut river, 300, 3, &|_| (true, 1.0e9));
        let steep: Vec<Point> = (river.line.iter().copied())
            .filter(|pt| pt.t < 0.45)
            .collect();
        let low: Vec<Point> = (river.line.iter().copied())
            .filter(|pt| pt.t > 0.6 && pt.t < 0.9)
            .collect();
        assert!(farthest(&steep, &river.old) < 1e-6);
        assert!(farthest(&low, &river.old) > 1.0);
    }

    #[test]
    fn the_bends_stay_on_the_valley_floor() {
        let mut river = straight(300.0, |_| 1.0);
        let floor = |p: [f64; 2]| p[1].abs() < 3.0;
        meander_river(&mut river, 400, 5, &|p| (floor(p), 1.0e9));
        assert!(farthest(&river.line, &river.old) > 1.0);
        for pt in river.line.iter().chain(river.oxbows.iter().flatten()) {
            assert!(floor(pt.p), "{:?} is off the floor", pt.p);
        }
    }

    #[test]
    fn the_floor_is_below_the_deposit_fill_level_or_on_low_slopes() {
        // A narrow V valley: the floor is the bottom of the valley.
        let valley = ground(|x, y| 800.0 - 0.1 * x + 40.0 * y.abs().min(100.0));
        let m = Meander::new(area(20.0, 1.0, 1), &valley);
        let w = m.window;
        let heights = WindowHeights::new(&valley, w).with_elevation(valley.elevation());
        let water = WindowFlow::new(&heights, Some(&m.flow));
        let cell_rad = FRAC_PI_2 * w.cell as f64 / N as f64;
        let floor = m.floor(&heights, &water, cell_rad);
        let mid = w.cells / 2;
        let rows = mid - 4..mid + 4;
        let across: Vec<bool> = rows.map(|y| floor[y * w.cells + mid]).collect();
        let wide = across.iter().filter(|&&f| f).count();
        assert!((1..=3).contains(&wide), "the floor is {wide} cells wide");
        // A wide plain: most of the ground near the river is floor.
        let map = plain();
        let m = Meander::new(area(20.0, 1.0, 1), &map);
        let heights = WindowHeights::new(&map, w).with_elevation(map.elevation());
        let water = WindowFlow::new(&heights, Some(&m.flow));
        let floor = m.floor(&heights, &water, cell_rad);
        let rows = mid - 30..mid + 30;
        let across: Vec<bool> = rows.map(|y| floor[y * w.cells + mid]).collect();
        let wide = across.iter().filter(|&&f| f).count();
        assert!(wide > 20, "the floor is {wide} cells wide");
    }

    #[test]
    fn a_loop_closer_than_the_channel_width_is_cut_off() {
        // A line with a loop: its neck is 0.6 widths wide.
        let mut pts = vec![[0.0, 0.0], [10.0, 0.0]];
        for k in 0..=40 {
            let a = -FRAC_PI_2 + TAU * 0.9 * k as f64 / 40.0;
            pts.push([10.3 + 6.0 * a.cos(), 6.0 + 6.0 * a.sin()]);
        }
        pts.push([10.6, 0.0]);
        pts.push([25.0, 0.0]);
        let count = pts.len() as f64;
        let line: Vec<Point> = (pts.iter().enumerate())
            .map(|(k, &p)| Point {
                p,
                t: k as f64 / count,
            })
            .collect();
        let river = straight(25.0, |_| 1.0);
        let mut line = resample(&line, 0.5);
        let before = line.len();
        let oxbows = cut_off(&mut line, &river.profile, 0.5);
        assert_eq!(oxbows.len(), 1);
        assert!(line.len() < before / 2);
        assert!(line.windows(2).all(|s| dist(s[0].p, s[1].p) < 1.5));
    }

    #[test]
    fn a_cut_loop_becomes_a_lake() {
        let map = plain();
        let (m, after) = lay(area(20.0, 1.0, 2), &map);
        let oxbows: Vec<&Point> = (m.rivers.iter())
            .flat_map(|r| r.oxbows.iter().flatten())
            .collect();
        assert!(!oxbows.is_empty(), "no loop is cut off");
        let w = m.window;
        let heights = WindowHeights::new(&after, w).with_elevation(after.elevation());
        let flow = crate::flow::drain(&w, &heights.levels, &[], heights.elevation.sea_level());
        let lakes = crate::lake::lake_levels(
            &w,
            &heights.levels,
            &flow.filled,
            heights.elevation.sea_level(),
            0.0,
        );
        let wet = (oxbows.iter())
            .filter(|pt| {
                let (u, v) = (pt.p[0] as usize, pt.p[1] as usize);
                lakes[v * w.cells + u] > 0
            })
            .count();
        assert!(
            wet * 2 > oxbows.len(),
            "{wet} of {} oxbow points are lake",
            oxbows.len()
        );
    }

    #[test]
    fn the_old_channel_fills_the_new_one_is_cut_and_the_ends_stay() {
        let map = plain();
        let (m, after) = lay(area(20.0, 1.0, 1), &map);
        let mut raised = 0;
        let mut lowered = 0;
        for river in &m.rivers {
            assert_eq!(river.line[0].p, river.old[0].p);
            assert_eq!(river.line.last().unwrap().p, river.old.last().unwrap().p);
            for pt in &river.old {
                let near_new = (m.rivers.iter())
                    .flat_map(|r| std::iter::once(&r.line).chain(&r.oxbows))
                    .any(|line| farthest(&[*pt], line) < 3.0);
                let (face, x, y) = map.texel_of(m.window.dir(pt.p[0], pt.p[1]));
                let (x, y) = (x as i64, y as i64);
                let (old, new) = (map.get(face, x, y), after.get(face, x, y));
                if !near_new {
                    assert!(new >= old);
                    raised += usize::from(new > old);
                }
            }
            for pt in &river.line {
                let (face, x, y) = map.texel_of(m.window.dir(pt.p[0], pt.p[1]));
                let (x, y) = (x as i64, y as i64);
                lowered += usize::from(after.get(face, x, y) < map.get(face, x, y));
            }
        }
        assert!(
            raised > 0 && lowered > 0,
            "{raised} raised, {lowered} lowered"
        );
    }

    #[test]
    fn equal_ground_area_and_settings_give_equal_results() {
        let map = plain();
        let one = levels(&lay(area(20.0, 0.6, 4), &map).1);
        let two = levels(&lay(area(20.0, 0.6, 4), &map).1);
        assert_eq!(one, two);
        let other = levels(&lay(area(20.0, 0.6, 5), &map).1);
        assert_ne!(one, other);
    }

    #[test]
    fn zero_strength_and_texels_outside_the_area_do_not_change() {
        let map = plain();
        let (_, after) = lay(area(20.0, 0.0, 1), &map);
        assert_eq!(levels(&map), levels(&after));
        let (m, after) = lay(area(20.0, 1.0, 1), &map);
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    if m.grid.signed_at(p) <= 0.0 {
                        let (x, y) = (x as i64, y as i64);
                        assert_eq!(map.get(face, x, y), after.get(face, x, y));
                    }
                }
            }
        }
    }
}
