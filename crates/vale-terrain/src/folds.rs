//! The folds brush. One stroke bends the rock layers, raises the ground, and
//! erodes it, a short way behind the pen.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::FRAC_PI_2;
use std::sync::{Arc, LazyLock};

use crate::channel::ChannelShape;
use crate::cube::{FACES, face_dir, unwarp};
use crate::erode::{ErodeBrush, Erosion, OuterFlow};
use crate::flow::{CoarseHeights, WINDOW_CELLS, Window, WindowHeights};
use crate::heightmap::{
    Heightmap, Limits, MAX_BRUSH_RADIUS, TILE_SIZE, TexelRect, brush_rect, noise3,
};
use crate::math::{V3, add, angle, normalize, scale};
use crate::par;
use crate::rain::Rain;
use crate::rock::{FoldPlace, LayerSet, ROCK_CELLS, RockMap, texel_at, texel_past};

mod axis;
mod shape;

/// The side of a block, in texels.
const BLOCK: usize = 64;

/// The face, the column, and the row of a block.
type BlockKey = (usize, usize, usize);

/// The block of a texel, and the number of the texel in it.
fn block_of(face: usize, x: usize, y: usize) -> (BlockKey, usize) {
    let at = (y % BLOCK) * BLOCK + x % BLOCK;
    ((face, x / BLOCK, y / BLOCK), at)
}

use axis::{Axis, Place};
use shape::{Folds, R, fractal, mix, smoothstep};

/// The default intensity, from 0 to 1.
pub const FOLDS_INTENSITY: f64 = 0.6;
/// The default length, from 0 to 1.
pub const FOLDS_LENGTH: f64 = 0.7;
/// The default asymmetry.
pub const FOLDS_ASYMMETRY: f64 = 0.6;
/// The default height, in meters.
pub const FOLDS_HEIGHT_M: f64 = 900.0;
/// The default height of the folds in the ground, in meters.
pub const FOLDS_FOLD_M: f64 = 600.0;
/// The default strength of the erosion.
pub const FOLDS_EROSION: f64 = 0.5;
/// The most points of a curve.
const MOST_POINTS: usize = 8;
/// The least distance between two points of a curve along the end.
const POINT_GAP: f64 = 0.03;

/// A smooth curve through points from (0, y) to (1, 1). Between two points, it
/// does not go past them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaperCurve {
    points: [[f64; 2]; MOST_POINTS],
    count: usize,
}

impl TaperCurve {
    /// The points are in order from the tip. The curve adds the end (1, 1).
    pub fn new(points: &[[f64; 2]]) -> TaperCurve {
        let mut all = [[1.0; 2]; MOST_POINTS];
        let mut count = 0;
        for &[x, y] in points.iter().take(MOST_POINTS - 1) {
            let x = if count == 0 { 0.0 } else { x };
            let after = count == 0 || x >= all[count - 1][0] + POINT_GAP - 1e-9;
            if after && x <= 1.0 - POINT_GAP + 1e-9 && y.is_finite() {
                all[count] = [x, y.clamp(0.0, 1.0)];
                count += 1;
            }
        }
        TaperCurve {
            points: all,
            count: count + 1,
        }
    }

    /// The points that can move, in order from the tip. The end (1, 1) is not
    /// one of them.
    pub fn points(&self) -> &[[f64; 2]] {
        &self.points[..self.count - 1]
    }

    /// Moves a point. It stays between the points beside it, and the point of
    /// the tip stays at the tip.
    pub fn move_to(&mut self, index: usize, [x, y]: [f64; 2]) {
        if index + 1 >= self.count || !x.is_finite() || !y.is_finite() {
            return;
        }
        let x = if index == 0 {
            0.0
        } else {
            let low = self.points[index - 1][0] + POINT_GAP;
            let high = self.points[index + 1][0] - POINT_GAP;
            x.min(high).max(low)
        };
        self.points[index] = [x, y.clamp(0.0, 1.0)];
    }

    /// The curve with its start at (0, 0) and with no point below the point
    /// before it, so the curve never goes down.
    pub fn rising(mut self) -> TaperCurve {
        self.points[0][1] = 0.0;
        for k in 1..self.count {
            self.points[k][1] = self.points[k][1].max(self.points[k - 1][1]);
        }
        self
    }

    /// Moves a point of a rising curve as `move_to` does, and keeps the curve
    /// rising. The start stays.
    pub fn move_rising(&mut self, index: usize, [x, y]: [f64; 2]) {
        if index == 0 || index + 1 >= self.count {
            return;
        }
        let (low, high) = (self.points[index - 1][1], self.points[index + 1][1]);
        self.move_to(index, [x, y.min(high).max(low)]);
    }

    /// Adds a point on the curve. `None`: there is no room for it.
    pub fn add(&mut self, x: f64) -> Option<usize> {
        let index = self.points[..self.count].partition_point(|p| p[0] <= x);
        let room = index > 0
            && index < self.count
            && self.count < MOST_POINTS
            && x - self.points[index - 1][0] >= POINT_GAP
            && self.points[index][0] - x >= POINT_GAP;
        if !room {
            return None;
        }
        let y = self.at(x);
        self.points.copy_within(index..self.count, index + 1);
        self.points[index] = [x, y];
        self.count += 1;
        Some(index)
    }

    /// Removes a point. The point of the tip stays.
    pub fn remove(&mut self, index: usize) {
        if index > 0 && index + 1 < self.count {
            self.points.copy_within(index + 1..self.count, index);
            self.count -= 1;
            self.points[self.count] = [1.0; 2];
        }
    }

    /// The value at `x`: a monotone cubic between the points beside it.
    pub fn at(&self, x: f64) -> f64 {
        let p = &self.points[..self.count];
        let k = p.partition_point(|p| p[0] <= x);
        if k == 0 {
            return p[0][1];
        }
        if k == p.len() {
            return 1.0;
        }
        let slope = |k: usize| (p[k + 1][1] - p[k][1]) / (p[k + 1][0] - p[k][0]);
        let tangent = |k: usize| {
            if k == 0 {
                return slope(0);
            }
            if k + 1 == p.len() {
                return slope(k - 1);
            }
            let (a, b) = (slope(k - 1), slope(k));
            if a * b <= 0.0 {
                0.0
            } else {
                2.0 * a * b / (a + b)
            }
        };
        let (a, b) = (p[k - 1], p[k]);
        let wide = b[0] - a[0];
        let t = (x - a[0]) / wide;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * a[1]
            + (t3 - 2.0 * t2 + t) * wide * tangent(k - 1)
            + (3.0 * t2 - 2.0 * t3) * b[1]
            + (t3 - t2) * wide * tangent(k)
    }
}

/// The two ends of a belt.
#[derive(Clone, Copy, Debug)]
pub struct Taper {
    /// The length of an end in brush radii. At 0, the ends are round.
    pub length: f64,
    /// The width and the height of the belt from the tip to the full belt.
    pub width: TaperCurve,
    pub height: TaperCurve,
}

impl Taper {
    /// The height and the width at a place.
    fn at(&self, x: f64) -> (f64, f64) {
        (self.height.at(x), self.width.at(x).max(TIP_WIDE))
    }

    pub const ROUND: Taper = {
        let line = TaperCurve {
            points: [
                [0.0, 0.0],
                [1.0; 2],
                [1.0; 2],
                [1.0; 2],
                [1.0; 2],
                [1.0; 2],
                [1.0; 2],
                [1.0; 2],
            ],
            count: 2,
        };
        Taper {
            length: 0.0,
            width: line,
            height: line,
        }
    };
}

/// A place folds when the settled points of the axis go past it by the length
/// of the fade less this length. The end of the stroke is at least this far
/// past them.
const SETTLE: f64 = 0.5 * R;
/// The belt fades in and out over this length at round ends.
const TAPER: f64 = R;
/// The rows of a long end stop before the tip by up to this part of the end.
const ROW_BACK: f64 = 0.5;
/// The least width of the belt at a tip, as a part of the full width.
const TIP_WIDE: f64 = 0.06;
/// The ends are round. They fade in while the distance to the end of the axis
/// gets larger than the distance to the axis by this length.
const ROUND: f64 = 0.36 * R;
/// The length of the belt that one step folds.
const REQUEST: f64 = 0.25 * R;
/// The ground of the stroke rises while the pen moves on by this length, so
/// the water does not run off a step at the head of the belt. The canvas
/// shows the full rise at once.
const GROW: f64 = 0.75 * R;
/// The erosion starts at this distance behind the head of the belt.
const CUT_LAG: f64 = 0.3 * R;
/// The number of folding steps for each step of the erosion.
const CUT_EVERY: u32 = 2;
/// The length of the belt that erodes.
const ZONE: f64 = R;
/// The half width of the belt.
const REACH: f64 = 1.2 * R;

/// The limits of the length of a long end, in brush radii.
pub const FOLDS_TAPER_LENGTH: std::ops::RangeInclusive<f64> = 1.0..=4.0;
/// How much the rows come together where the belt gets narrow: at 0, the belt
/// cuts off the outer rows, and at 1, all rows stay.
const GATHER: f64 = 0.5;

/// The strength of the erosion of a place by the whole stroke.
const EROSION: f64 = 36.0;
const EROSION_RADIUS: f64 = 1.15 * R;
const BRANCHING: f64 = 0.5;
/// The brush radius in cells of the erosion, if the texels are small enough.
const RADIUS_CELLS: f64 = 64.0;

/// Noise moves the places by about this distance, so the edges of the belt
/// are not smooth. The features of the noise have the size `WARP_SIZE`.
const WARP: f64 = 11.0;
const WARP_SIZE: f64 = 90.0;
/// No place moves farther than this.
const WARP_ROOM: f64 = 35.0;

/// The layers lie on the mean of the ground, as 3 box filters with this half
/// width.
const MEAN: f64 = 26.0;

/// Two texels side by side with places farther apart than this along the axis
/// are on the two arms of a bend.
const CREASE: f64 = 12.0;
/// The rock and the rise blend over this distance at a crease.
const BLEND: f64 = 14.0;

/// The belt gets a slope where it ends with a larger rise, in meters.
const STEP_M: f32 = 15.0;

/// The largest side of a rock cell of the erosion.
const CELL: f64 = 2.0;

/// The smallest distance between two rows of folds, in texels.
const GAP_TEXELS: f64 = 8.0;
/// The smallest radius, in texels.
const LEAST_TEXELS: f64 = 6.0;

/// The settings of a stroke of the folds brush.
#[derive(Clone, Copy, Debug)]
pub struct FoldsSpec {
    /// The brush radius as an angle, in radians.
    pub radius: f64,
    /// 0 gives a few wide, gentle folds, and 1 gives many tight, steep folds.
    pub intensity: f64,
    /// 0 gives short folds, and 1 gives long folds.
    pub length: f64,
    /// The angle of the folds to the line, from -1 to 1. The sign is the
    /// side.
    pub skew: f64,
    /// How much higher one side of the belt is, from -1 to 1. Above 0, the high
    /// side is on the right of the stroke.
    pub asymmetry: f64,
    /// The rise of the ground at the high side of the belt, in meters.
    pub height_m: f64,
    /// The height of the folds in the ground, in meters. With no rise and no
    /// folds in the ground, only the rock changes.
    pub fold_m: f64,
    /// The strength of the erosion, from 0 to 1.
    pub erosion: f64,
    pub taper: Taper,
    pub seed: u32,
    pub limits: Limits,
    pub rain: Rain,
    pub channel: ChannelShape,
}

type OuterJob = Box<dyn FnOnce() -> OuterFlow + Send>;

/// The texels of a block that the stroke folded.
struct Block {
    key: BlockKey,
    /// The place of each texel along the axis, in units. NaN: not folded.
    u: Vec<f32>,
    /// The top of the layers before the rise, in meters.
    base: Vec<f32>,
    /// `base` plus this is the lift of the layers from before the stroke,
    /// before the rise.
    under: Vec<f32>,
    /// The full rise and the rise so far, in meters.
    rise: Vec<f32>,
    risen: Vec<f32>,
    part: Vec<f32>,
    crack: Vec<f32>,
    /// The base and the full rise with no blend at the creases.
    raw: Vec<[f32; 2]>,
    /// The levels that the ground rose after the last erosion. It is empty
    /// with no rise.
    lifted: Vec<u16>,
    /// The largest place along the axis.
    last: f64,
    /// Whether the block can rise.
    grows: bool,
    /// Whether the rock differs from the rock of the map.
    stale: bool,
}

impl Block {
    fn new(key: BlockKey) -> Block {
        let zero = || vec![0.0; BLOCK * BLOCK];
        Block {
            key,
            u: vec![f32::NAN; BLOCK * BLOCK],
            base: zero(),
            under: zero(),
            rise: zero(),
            risen: zero(),
            part: zero(),
            crack: zero(),
            raw: vec![[0.0; 2]; BLOCK * BLOCK],
            lifted: Vec::new(),
            last: 0.0,
            grows: false,
            stale: false,
        }
    }

    /// The texels of the block on a face with `n` texels along one side.
    fn rect(&self, n: usize) -> TexelRect {
        block_rect(self.key, n)
    }
}

/// The tile of the rock that holds a block.
fn tile_of((face, bx, by): BlockKey) -> (usize, usize, usize) {
    let blocks = TILE_SIZE / BLOCK;
    (face, bx / blocks, by / blocks)
}

fn block_rect((_, bx, by): BlockKey, n: usize) -> TexelRect {
    TexelRect {
        x0: bx * BLOCK,
        y0: by * BLOCK,
        x1: ((bx + 1) * BLOCK).min(n),
        y1: ((by + 1) * BLOCK).min(n),
    }
}

/// The belt at one place, with lengths in units and heights in meters.
struct Belt {
    u: f64,
    d: f64,
    /// The distance from the axis as a part of the half width of the belt.
    out: f64,
    /// The fade toward the ends of the belt.
    taper: f64,
    /// The bend of the layers without the arch in the ground.
    bend: f64,
    /// The part of the bend that is a sink of the whole belt.
    sink: f64,
    /// The rise of the ground.
    rise: f64,
}

/// The shape of an end of the belt at one place. All the parts are 1 in the
/// middle of the belt.
struct Tip {
    /// The part of the full height that a short stroke gets.
    short: f64,
    /// The place from the tip, at 0, to the full belt, at 1.
    x: f64,
    high: f64,
    wide: f64,
    /// The distance between the folds of the full belt, as a multiple of the
    /// distance here.
    gather: f64,
    /// The strength and the width of the erosion.
    flow: f64,
    cut: f64,
}

/// A texel that a step folds.
struct Folded {
    at: usize,
    u: f64,
    base: f64,
    under: f64,
    rise: f64,
    part: f64,
    crack: f64,
}

/// The part of the belt of one step, in units along the axis.
struct Request {
    from: f64,
    to: f64,
    head: f64,
    /// The number of points of the axis that the step uses.
    count: usize,
    /// The length of a finished stroke.
    end: Option<f64>,
}

/// The mean of the ground around each cell of a window, in meters.
pub(crate) struct MeanGround {
    window: Window,
    meters: Vec<f32>,
}

impl MeanGround {
    fn new(map: &Heightmap, center: V3, unit_texels: f64) -> MeanGround {
        let room = 0.5 * REQUEST + REACH + WARP_ROOM + 2.0 * BLEND;
        MeanGround::around(map, center, MEAN * unit_texels, room * unit_texels)
    }

    /// The mean out to `room` texels from a direction. Each of the 3 box
    /// filters has the half width `half`, in texels.
    pub(crate) fn around(map: &Heightmap, center: V3, half: f64, room: f64) -> MeanGround {
        let mut cell = 1;
        while (2 * cell) as f64 <= half / 8.0 {
            cell *= 2;
        }
        let half = (half / cell as f64).round().max(1.0) as usize;
        let room = room / cell as f64;
        let cells = 2 * (room.ceil() as usize + 3 * half + 2);
        let window = clamped_window(center, map.face_size(), cell, cells);
        let cells = window.cells;
        let heights = WindowHeights::new(map, window);
        let (min, span) = (heights.elevation.min, heights.elevation.meters_per_level());
        let mut meters: Vec<f32> = (heights.levels.iter())
            .map(|&level| (min + f64::from(level) * span) as f32)
            .collect();
        // Each pass filters the rows and turns the square on its diagonal.
        for _ in 0..6 {
            let mut next = vec![0.0f32; meters.len()];
            par::rows(&mut meters, cells, |_, row| {
                let mut sums = Vec::with_capacity(cells + 1);
                sums.push(0.0);
                let mut sum = 0.0;
                for &v in row.iter() {
                    sum += f64::from(v);
                    sums.push(sum);
                }
                for (k, v) in row.iter_mut().enumerate() {
                    let (from, to) = (k.saturating_sub(half), (k + half + 1).min(cells));
                    *v = ((sums[to] - sums[from]) / (to - from) as f64) as f32;
                }
            });
            par::rows(&mut next, cells, |y, row| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = meters[x * cells + y];
                }
            });
            meters = next;
        }
        MeanGround { window, meters }
    }

    pub(crate) fn at(&self, dir: V3) -> f64 {
        let last = self.window.cells - 1;
        let Some((u, v)) = self.window.place(dir) else {
            return 0.0;
        };
        let place = |p: f64| {
            let p = (p - 0.5).clamp(0.0, last as f64);
            let k = (p as usize).min(last.saturating_sub(1));
            (k, p - k as f64)
        };
        let ((x, tx), (y, ty)) = (place(u), place(v));
        let cell = |x: usize, y: usize| f64::from(self.meters[y * self.window.cells + x]);
        let row = |y: usize| cell(x, y) * (1.0 - tx) + cell(x + 1, y) * tx;
        row(y) * (1.0 - ty) + row(y + 1) * ty
    }
}

/// A window around a direction. It ends less than half a face past the face
/// edge.
fn clamped_window(center: V3, n: usize, cell: usize, cells: usize) -> Window {
    let cells = cells.min(n / cell);
    let mut window = Window::centered(center, n, cell, cells);
    let past = (n as i64 / 2 - 1) / cell as i64 * cell as i64;
    let last = n as i64 + past - (cells * cell) as i64;
    window.x0 = window.x0.clamp(-past, last);
    window.y0 = window.y0.clamp(-past, last);
    window
}

/// The texels of one face around the new part of the belt, with a margin that
/// can go past the face edge.
struct Dense {
    face: usize,
    x0: i64,
    y0: i64,
    width: usize,
    texels: Vec<DenseTexel>,
}

impl Dense {
    /// The block of a texel that is on the face, and its number there.
    fn texel(&self, x: usize, y: usize) -> (BlockKey, usize) {
        let (x, y) = (self.x0 + x as i64, self.y0 + y as i64);
        block_of(self.face, x as usize, y as usize)
    }
}

#[derive(Clone, Copy, Default)]
struct DenseTexel {
    /// The place along the axis. `None`: not folded.
    u: Option<f32>,
    base: f32,
    rise: f32,
}

/// A stroke of the folds brush. It has its own copy of the ground. Each step
/// gives the texels that changed.
pub struct FoldsStroke {
    spec: FoldsSpec,
    /// The size of a unit in radians and in texels.
    unit: f64,
    unit_texels: f64,
    folds: Folds,
    axis: Axis,
    /// The ground from before the stroke.
    before: Heightmap,
    ground: Heightmap,
    /// The flow of the globe from before the stroke. A thread starts on it
    /// at the start of the stroke.
    outer: Arc<LazyLock<OuterFlow, OuterJob>>,
    erosion: Option<(Erosion, Window)>,
    blocks: Vec<Block>,
    /// The number of each block in `blocks`.
    index: HashMap<BlockKey, usize>,
    /// The rock from before the stroke. It is plain if the ground has no rock
    /// layers.
    old_rock: RockMap,
    /// The rock that the erosion reads. Its cells follow the brush radius.
    rock: RockMap,
    /// The length of the belt that the steps passed, and the length that
    /// they folded, in units.
    head: f64,
    folded: f64,
    /// The number of steps.
    steps: u32,
    /// The rectangles where the canvas is above the ground of the stroke.
    shown: Vec<(usize, TexelRect)>,
    /// Whether the pen moved after the last texels of the canvas.
    moved: bool,
}

impl FoldsStroke {
    /// Starts a stroke on `ground`. `coarse` is the coarse copy of the
    /// ground.
    pub fn new(spec: FoldsSpec, ground: Heightmap, coarse: CoarseHeights) -> FoldsStroke {
        let n = ground.face_size();
        let texel = FRAC_PI_2 / n as f64;
        let in_range = |v: f64, low: f64, high: f64| {
            if v.is_nan() {
                low.max(0.0)
            } else {
                v.clamp(low, high)
            }
        };
        let least = LEAST_TEXELS * texel;
        let spec = FoldsSpec {
            radius: in_range(spec.radius, least, MAX_BRUSH_RADIUS.max(least)),
            intensity: in_range(spec.intensity, 0.0, 1.0),
            length: in_range(spec.length, 0.0, 1.0),
            skew: in_range(spec.skew, -1.0, 1.0),
            asymmetry: in_range(spec.asymmetry, -1.0, 1.0),
            height_m: in_range(spec.height_m, 0.0, f64::MAX),
            fold_m: in_range(spec.fold_m, 0.0, f64::MAX),
            erosion: in_range(spec.erosion, 0.0, 1.0),
            taper: Taper {
                length: if spec.taper.length > 0.0 {
                    spec.taper
                        .length
                        .clamp(*FOLDS_TAPER_LENGTH.start(), *FOLDS_TAPER_LENGTH.end())
                } else {
                    0.0
                },
                ..spec.taper
            },
            ..spec
        };
        let unit = spec.radius / R;
        let unit_texels = unit / texel;
        let least_gap = GAP_TEXELS / unit_texels;
        let folds = Folds::new(
            spec.seed,
            spec.intensity,
            spec.length,
            spec.skew,
            spec.asymmetry,
            least_gap,
        );
        let job: OuterJob = Box::new(move || OuterFlow::global(&coarse, n));
        let outer = Arc::new(LazyLock::new(job));
        if spec.erosion > 0.0 && (spec.height_m > 0.0 || spec.fold_m > 0.0) {
            let outer = Arc::clone(&outer);
            std::thread::spawn(move || {
                LazyLock::force(&outer);
            });
        }
        let mut own = ground.snapshot();
        own.take_dirty_parts();
        let rock = ground.rock().cloned();
        let old_rock = rock.unwrap_or_else(|| RockMap::new(n, ROCK_CELLS[0]));
        // A small brush needs small cells.
        let cell = (ROCK_CELLS.into_iter().rev())
            .find(|&cell| cell as f64 <= CELL * unit_texels)
            .unwrap_or(ROCK_CELLS[0]);
        FoldsStroke {
            rock: old_rock.for_layers(cell, &LayerSet::folds()),
            old_rock,
            spec,
            unit,
            unit_texels,
            folds,
            axis: Axis::new(unit),
            before: ground,
            ground: own,
            outer,
            erosion: None,
            blocks: Vec::new(),
            index: HashMap::new(),
            head: 0.0,
            folded: 0.0,
            steps: 0,
            shown: Vec::new(),
            moved: false,
        }
    }

    /// Adds a point of the pen.
    pub fn push(&mut self, dir: V3) {
        self.axis.push(dir);
        self.moved = true;
    }

    /// The pen is up. The later steps complete the belt.
    pub fn end(&mut self) {
        self.axis.end();
        self.moved = true;
    }

    /// The length of a long end, in units. 0: the ends are round.
    fn end_length(&self) -> f64 {
        self.spec.taper.length * R
    }

    /// The part of the belt of the next step. A step uses the same points of
    /// the axis, whether the stroke went on past them or not.
    fn request(&self) -> Option<Request> {
        let head = self.head + REQUEST;
        let from = self.folded;
        let end = self.end_length();
        // The two ends of a shorter stroke share its length, so the first
        // step waits until both have room.
        let fade = end.max(TAPER);
        if let Some(count) = self.axis.settled_to((head + fade - SETTLE).max(2.0 * end)) {
            return Some(Request {
                from,
                to: head,
                head,
                count,
                end: None,
            });
        }
        let length = self.axis.length();
        let last = if self.raises() {
            length + CUT_LAG + ZONE
        } else {
            length
        };
        (self.axis.ended() && self.axis.len() > 1 && self.head < last).then(|| Request {
            from,
            to: head.min(length),
            head,
            count: self.axis.len(),
            end: Some(length),
        })
    }

    /// Runs one step: it folds and raises the ground a part of the radius
    /// farther, and some steps erode the belt behind it. Returns the levels
    /// of the rectangles that changed, with their faces. `None`: the stroke
    /// needs more points, or it is done.
    pub fn step(&mut self) -> Option<Vec<(usize, TexelRect, Vec<u16>)>> {
        self.run_step()?;
        let parts = self.ground.take_dirty_parts();
        Some(self.read(parts))
    }

    /// Runs one step as `step` does, and gives the texels of the canvas. The
    /// canvas shows the belt up to the pen, with its full rise, before the
    /// ground of the stroke has it. After the last step, both are equal.
    /// `None`: the canvas shows all the points.
    pub fn step_live(&mut self) -> Option<Vec<(usize, TexelRect, Vec<u16>)>> {
        let ran = self.run_step().is_some();
        if !ran && !std::mem::take(&mut self.moved) {
            return None;
        }
        let above = self.above();
        let mut parts = self.ground.take_dirty_parts();
        parts.append(&mut self.shown);
        let n = self.ground.face_size();
        self.shown = above
            .keys()
            .map(|&key| (key.0, block_rect(key, n)))
            .collect();
        parts.extend(&self.shown);
        if !ran && parts.is_empty() {
            return None;
        }
        // A block can be in more than one of the lists.
        let blocks: BTreeSet<BlockKey> = (parts.iter())
            .flat_map(|&(face, rect)| {
                let columns = rect.x0 / BLOCK..rect.x1.div_ceil(BLOCK);
                (rect.y0 / BLOCK..rect.y1.div_ceil(BLOCK))
                    .flat_map(move |by| columns.clone().map(move |bx| (face, bx, by)))
            })
            .collect();
        let mut texels = self.read(blocks.iter().map(|&key| (key.0, block_rect(key, n))));
        for (key, (_, _, levels)) in blocks.iter().zip(&mut texels) {
            for (level, &up) in levels.iter_mut().zip(above.get(key).into_iter().flatten()) {
                let old = f64::from(*level);
                let new = (old + f64::from(up)).min(65535.0);
                *level = self.spec.limits.apply(old, new) as u16;
            }
        }
        Some(texels)
    }

    fn read(
        &self,
        parts: impl IntoIterator<Item = (usize, TexelRect)>,
    ) -> Vec<(usize, TexelRect, Vec<u16>)> {
        let read = |(face, rect)| {
            let mut levels = Vec::new();
            self.ground.read_rect(face, rect, &mut levels);
            (face, rect, levels)
        };
        parts.into_iter().map(read).collect()
    }

    fn run_step(&mut self) -> Option<()> {
        let request = self.request()?;
        self.head = request.head;
        if request.to > request.from {
            self.fold(&request);
            self.folded = request.to;
        }
        if self.raises() {
            self.raise(request.head);
        }
        self.steps += 1;
        if self.raises() && self.spec.erosion > 0.0 && self.steps.is_multiple_of(CUT_EVERY) {
            self.store_rock();
            self.erode(&request);
        }
        Some(())
    }

    /// The levels that the belt adds to each block between the steps and the
    /// pen.
    fn front(&self) -> BTreeMap<BlockKey, Vec<u16>> {
        let mut axis = self.axis.clone();
        axis.end();
        let length = axis.length();
        if !self.raises() || axis.len() < 2 || length <= self.folded {
            return BTreeMap::new();
        }
        let request = Request {
            from: self.folded,
            to: length,
            head: length,
            count: axis.len(),
            end: Some(length),
        };
        let points = near_points(&axis, &request);
        let keys = self.near_blocks(&points);
        let found = par::tasks(keys.len(), |k| {
            self.front_block(&axis, &request, keys[k], &points)
        });
        let blocks = keys.into_iter().zip(found);
        blocks.filter(|(_, ups)| !ups.is_empty()).collect()
    }

    /// The levels that each block of the canvas is above the ground of the
    /// stroke: the rest of the rise behind the head of the steps, and the
    /// belt in front of it.
    fn above(&self) -> BTreeMap<BlockKey, Vec<u16>> {
        let n = self.ground.face_size();
        let span = self.ground.elevation().meters_per_level();
        let mut above = self.front();
        for block in self.blocks.iter().filter(|block| block.grows) {
            let rect = block.rect(n);
            let width = rect.x1 - rect.x0;
            let rest = |i: usize| {
                let at = i / width * BLOCK + i % width;
                let rest = f64::from(block.rise[at] - block.risen[at]) / span;
                rest.round().max(0.0) as u16
            };
            let ups = above
                .entry(block.key)
                .or_insert_with(|| vec![0; width * (rect.y1 - rect.y0)]);
            for (i, up) in ups.iter_mut().enumerate() {
                *up += rest(i);
            }
        }
        above.retain(|_, ups| ups.iter().any(|&up| up > 0));
        above
    }

    /// The rise is smooth, so it comes from every second texel.
    fn front_block(
        &self,
        axis: &Axis,
        request: &Request,
        key: BlockKey,
        points: &[V3],
    ) -> Vec<u16> {
        let n = self.ground.face_size();
        let rect = block_rect(key, n);
        let (center, half) = self.block_circle(key.0, rect);
        if nearest(points, center) / self.unit > REACH + WARP_ROOM + 0.05 * R + half {
            return Vec::new();
        }
        let pieces = axis.pieces_near(request.count, center, half + WARP_ROOM);
        let (width, height) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
        let (wide, high) = (width / 2 + 2, height / 2 + 2);
        let coarse: Vec<f64> = (0..wide * high)
            .map(|k| {
                // The last places can be past the edge of the face.
                let (x, y) = (rect.x0 + 2 * (k % wide), rect.y0 + 2 * (k / wide));
                let dir = self.ground.texel_dir(key.0, x.min(n - 1), y.min(n - 1));
                let moved = self.moved(dir);
                let place = axis.place(&pieces, moved);
                self.belt(axis, request, place, moved)
                    .map_or(0.0, |belt| belt.rise)
            })
            .collect();
        let span = self.ground.elevation().meters_per_level();
        let seen = self.index.get(&key).map(|&k| &self.blocks[k].u);
        let mut ups = vec![0; width * height];
        for (i, up) in ups.iter_mut().enumerate() {
            let (x, y) = (i % width, i / width);
            if seen.is_some_and(|u| !u[y * BLOCK + x].is_nan()) {
                continue;
            }
            let at = |x: usize, y: usize| coarse[y * wide + x];
            let (a, b) = (x / 2, y / 2);
            let (c, d) = (a + x % 2, b + y % 2);
            let rise = 0.25 * (at(a, b) + at(c, b) + at(a, d) + at(c, d));
            *up = (rise / span).round() as u16;
        }
        if ups.iter().all(|&up| up == 0) {
            return Vec::new();
        }
        ups
    }

    /// Whether the stroke changes the ground.
    fn raises(&self) -> bool {
        self.spec.height_m > 0.0 || self.spec.fold_m > 0.0
    }

    /// Whether the pen is up and no step is left.
    pub fn done(&self) -> bool {
        self.axis.ended() && self.request().is_none()
    }

    /// The rock layers after the last step. `None`: the ground has no rock
    /// layers.
    pub fn rock(&self) -> Option<RockMap> {
        let old = self.before.rock()?;
        let mut new = old.for_layers(old.cell_size(), &LayerSet::folds());
        let folded = self.blocks.iter().map(|block| tile_of(block.key));
        // The erosion reaches a short distance past the folds.
        let near = |(face, column, row): (usize, usize, usize)| {
            let n = self.ground.face_size();
            let place = |k: usize, step: i64| {
                (k * TILE_SIZE) as i64 + step * TILE_SIZE as i64 + TILE_SIZE as i64 / 2
            };
            (0..9i64).map(move |k| {
                let (x, y) = (place(column, k % 3 - 1), place(row, k / 3 - 1));
                let (face, x, y) = texel_past(n, face, x, y);
                (face, x / TILE_SIZE, y / TILE_SIZE)
            })
        };
        let mut keys: Vec<_> = folded.flat_map(near).collect();
        keys.sort_unstable();
        keys.dedup();
        if keys.is_empty() {
            return Some(old.clone());
        }
        let header = new.untouched();
        new.set_folds(
            old,
            &LayerSet::folds(),
            &keys,
            |key| {
                let ground = |map: &Heightmap| map.rock_ground(&header, key);
                (ground(&self.before), Some(ground(&self.ground)))
            },
            |face, x, y| self.fold_place(face, x, y),
        );
        Some(new)
    }

    /// The rectangle of each face around the new part of the belt, with
    /// `room` units more to each side.
    fn rects(&self, request: &Request, room: f64) -> [Option<TexelRect>; FACES] {
        let n = self.ground.face_size();
        let radius = (REACH + WARP_ROOM + room) * self.unit;
        rects_of(n, &near_points(&self.axis, request), radius)
    }

    /// The blocks that the belt at `points` can reach.
    fn near_blocks(&self, points: &[V3]) -> Vec<BlockKey> {
        let n = self.ground.face_size();
        let radius = (REACH + WARP_ROOM) * self.unit;
        let mut keys = Vec::new();
        for (face, rect) in rects_of(n, points, radius).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for by in rect.y0 / BLOCK..rect.y1.div_ceil(BLOCK) {
                keys.extend((rect.x0 / BLOCK..rect.x1.div_ceil(BLOCK)).map(|bx| (face, bx, by)));
            }
        }
        keys
    }

    /// The center of a rectangle, and the distance from it to the farthest
    /// corner in units.
    fn block_circle(&self, face: usize, rect: TexelRect) -> (V3, f64) {
        let dir = |x, y| self.ground.texel_dir(face, x, y);
        let center = dir((rect.x0 + rect.x1) / 2, (rect.y0 + rect.y1) / 2);
        let (x1, y1) = (rect.x1 - 1, rect.y1 - 1);
        let corners = [(rect.x0, rect.y0), (x1, rect.y0), (rect.x0, y1), (x1, y1)];
        let far = corners.into_iter().map(|(x, y)| angle(center, dir(x, y)));
        (center, far.fold(0.0, f64::max) / self.unit)
    }

    /// The belt at a place of `axis`. `moved` is the direction of the place,
    /// with the noise. `None`: the belt does not reach the place.
    fn belt(&self, axis: &Axis, request: &Request, place: Place, moved: V3) -> Option<Belt> {
        let u = place.u;
        if place.d.abs() > REACH {
            return None;
        }
        let past = request.end.map_or(f64::MAX, |end| end - u).min(u);
        let tip = self.tip(request, past);
        // Where the nearest place jumps from an end to another part of a bent
        // axis, the end is as far away as that part. The belt is 0 there, so
        // it has no step.
        let ends = [Some(axis.first()), request.end.map(|_| axis.last())];
        let taper = (ends.into_iter().flatten())
            .map(|end| angle(end, moved) / self.unit - place.d.abs())
            .map(|far| smoothstep(0.0, ROUND, far))
            .fold(tip.high, |all, fade| all * fade);
        if taper <= 0.0 {
            return None;
        }
        let long = self.end_length() > 0.0;
        let wide = if long {
            // The edge of a long end is uneven.
            let uneven = fractal(u, place.d, 0.7 * R, 4, u64::from(self.spec.seed) + 77);
            REACH * tip.wide * (1.0 + 0.7 * (1.0 - tip.x) * uneven).max(0.3)
        } else {
            REACH * (0.45 + 0.55 * taper)
        };
        let out = place.d.abs() / wide;
        let soft = if long { mix(0.2, 0.82, tip.x) } else { 0.82 };
        let part = 1.0 - smoothstep(soft, 1.0, out);
        if part <= 0.0 && !long {
            return None;
        }
        let d = place.d * self.folds.side * tip.gather;
        // Each row of folds ends at its own place.
        let first = request.end.is_none_or(|end| u < 0.5 * end);
        let row = |k: i64, across: f64| {
            if tip.x >= 1.0 {
                return tip.short;
            }
            let back = ROW_BACK * self.folds.row_end(k, i64::from(first));
            let x = tip.x - back * (1.0 - tip.x);
            if x <= 0.0 {
                return 0.0;
            }
            let (high, wide) = self.spec.taper.at(x);
            let room = (REACH * wide - across.abs() / tip.gather) / self.folds.gap();
            let inside = mix(smoothstep(-0.3, 1.0, room), 1.0, smoothstep(0.6, 1.0, x));
            tip.short * high * inside * smoothstep(0.0, 0.1, x)
        };
        let (bend, humps) = self.folds.bend(u, d, &row);
        let arch = self.spec.fold_m * self.folds.arch(humps);
        let up = self.spec.height_m * self.folds.rise(u, d);
        let sink = self.folds.sink(d);
        let fade = part * taper;
        let (bend, rise) = if long {
            // The rows have their own ends, so the edge of the belt does not
            // cut them.
            let whole = 1.0 - smoothstep(0.82, 1.0, place.d.abs() / REACH);
            let whole = whole
                * if tip.high > 0.0 {
                    taper / tip.high
                } else {
                    0.0
                };
            (
                (bend - humps) * fade + (humps - arch) * whole,
                up * fade + arch * whole,
            )
        } else {
            ((bend - arch) * fade, (up + arch) * fade)
        };
        Some(Belt {
            u,
            d,
            out,
            taper,
            bend,
            sink: sink * fade,
            rise,
        })
    }

    /// The end of the belt at the distance `past` from it.
    fn tip(&self, request: &Request, past: f64) -> Tip {
        let taper = &self.spec.taper;
        let half = request.end.map_or(f64::MAX, |end| 0.5 * end);
        let length = self.end_length().min(half);
        if length <= 0.0 {
            let high = smoothstep(0.0, TAPER, past);
            let wide = 0.45 + 0.55 * high;
            return Tip {
                short: 1.0,
                x: 1.0,
                high,
                wide,
                gather: 1.0,
                flow: 1.0,
                cut: 1.0,
            };
        }
        let x = (past / length).clamp(0.0, 1.0);
        let (high, wide) = taper.at(x);
        // A short stroke stays low, as with round ends.
        let short = smoothstep(0.0, TAPER, length);
        let high = high * short;
        Tip {
            short,
            x,
            high,
            wide,
            gather: wide.powf(-GATHER),
            // Flat ground beside a low tip stays as it is.
            flow: smoothstep(0.0, 0.6, high),
            cut: (wide + 0.1).min(1.0),
        }
    }

    /// The direction with the noise of the place.
    fn moved(&self, p: V3) -> V3 {
        let seed = self.spec.seed.wrapping_mul(0x9e37_79b9) ^ 0x0f01_d5a7;
        let moved = (0..3u32).fold(p, |sum, octave| {
            let fine = f64::from(1 << octave);
            let at = scale(p, fine / (WARP_SIZE * self.unit));
            let noise = noise3(at, seed.wrapping_add(octave));
            add(sum, scale(noise, WARP * self.unit / fine))
        });
        normalize(moved)
    }

    /// Folds the texels with a place in the new part of the belt.
    fn fold(&mut self, request: &Request) {
        let points = near_points(&self.axis, request);
        let Some(&center) = points.get(points.len() / 2) else {
            return;
        };
        let mean = MeanGround::new(&self.before, center, self.unit_texels);
        let keys = self.near_blocks(&points);
        let found = par::tasks(keys.len(), |k| {
            let seen = self.index.get(&keys[k]).map(|&k| &self.blocks[k].u[..]);
            self.fold_block(request, keys[k], seen, &points, &mean)
        });
        for (key, texels) in keys.into_iter().zip(found) {
            if texels.is_empty() {
                continue;
            }
            let block = self.block_mut(key);
            for t in texels {
                block.u[t.at] = t.u as f32;
                block.base[t.at] = t.base as f32;
                block.under[t.at] = t.under as f32;
                block.rise[t.at] = t.rise as f32;
                block.part[t.at] = t.part as f32;
                block.crack[t.at] = t.crack as f32;
                block.raw[t.at] = [t.base as f32, t.rise as f32];
                block.last = block.last.max(t.u);
            }
            block.grows = true;
            block.stale = true;
        }
        self.blend(request);
        if request.end == Some(request.to) {
            self.add_slope(request, &mean);
        }
    }

    fn fold_block(
        &self,
        request: &Request,
        key: BlockKey,
        seen: Option<&[f32]>,
        points: &[V3],
        mean: &MeanGround,
    ) -> Vec<Folded> {
        let n = self.ground.face_size();
        let rect = block_rect(key, n);
        let face = key.0;
        let (center, half) = self.block_circle(face, rect);
        // The points are closer together than the added part.
        let near = REACH + WARP_ROOM + 0.05 * R;
        if nearest(points, center) / self.unit > near + half {
            return Vec::new();
        }
        let pieces = self
            .axis
            .pieces_near(request.count, center, half + WARP_ROOM);
        let mut out = Vec::new();
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let (_, at) = block_of(face, x, y);
                if seen.is_some_and(|u| !u[at].is_nan()) {
                    continue;
                }
                let dir = self.ground.texel_dir(face, x, y);
                if nearest(points, dir) / self.unit > near {
                    continue;
                }
                let moved = self.moved(dir);
                let place = self.axis.place(&pieces, moved);
                if place.u < request.from || place.u > request.to {
                    continue;
                }
                let Some(belt) = self.belt(&self.axis, request, place, moved) else {
                    continue;
                };
                // The new layers end toward the edge of the belt.
                let edge = 1.0 - smoothstep(0.55, 1.0, belt.out);
                let mean = mean.at(dir);
                out.push(Folded {
                    at,
                    u: belt.u,
                    // The bend has the arch in the ground, and the rise adds it.
                    base: mean + belt.bend,
                    under: belt.sink - mean,
                    rise: belt.rise,
                    part: edge * smoothstep(0.0, 0.5, belt.taper),
                    crack: self.folds.crack(belt.u, belt.d),
                });
            }
        }
        out
    }

    /// The texels of a face that a blend at the new part of the belt can
    /// read.
    fn dense(&self, face: usize, rect: TexelRect, margin: usize) -> Dense {
        let n = self.ground.face_size();
        let m = margin as i64;
        let (x0, y0) = (rect.x0 as i64 - m, rect.y0 as i64 - m);
        let width = rect.x1 - rect.x0 + 2 * margin;
        let height = rect.y1 - rect.y0 + 2 * margin;
        let mut texels = vec![DenseTexel::default(); width * height];
        par::rows(&mut texels, width, |row, out| {
            let mut last: Option<(BlockKey, Option<&Block>)> = None;
            for (k, out) in out.iter_mut().enumerate() {
                let (face, x, y) = texel_past(n, face, x0 + k as i64, y0 + row as i64);
                let (key, at) = block_of(face, x, y);
                let block = match last {
                    Some((old, block)) if old == key => block,
                    _ => self.index.get(&key).map(|&k| &self.blocks[k]),
                };
                last = Some((key, block));
                if let Some(block) = block
                    && !block.u[at].is_nan()
                {
                    *out = DenseTexel {
                        u: Some(block.u[at]),
                        base: block.raw[at][0],
                        rise: block.raw[at][1],
                    };
                }
            }
        });
        Dense {
            face,
            x0,
            y0,
            width,
            texels,
        }
    }

    /// Blends the two arms of a bend where texels touch texels with another
    /// place along the axis. It does all the blends again that read the new
    /// texels, so the steps leave no edge in a blend.
    fn blend(&mut self, request: &Request) {
        let reach = self.blend_texels();
        let crease = CREASE.max(3.0 / self.unit_texels) as f32;
        let mut new = Vec::new();
        for (face, rect) in self.rects(request, BLEND).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            let dense = self.dense(face, rect, 2 * reach);
            new.extend(blend_face(&dense, reach, crease));
        }
        for ((key, at), base, rise) in new {
            let block = &mut self.blocks[self.index[&key]];
            if (block.base[at], block.rise[at]) != (base, rise) {
                (block.base[at], block.rise[at]) = (base, rise);
                block.grows = true;
                block.stale = true;
            }
        }
    }

    /// The distance of a blend in texels.
    fn blend_texels(&self) -> usize {
        (BLEND * self.unit_texels).round().max(2.0) as usize
    }

    /// Adds a slope outside the belt where the belt ends in a step. If the
    /// axis bends near its end, the steps before the end can leave one.
    fn add_slope(&mut self, request: &Request, mean: &MeanGround) {
        let n = self.ground.face_size();
        let reach = 2 * self.blend_texels();
        let mut new = Vec::new();
        for (face, rect) in self.rects(request, 2.0 * BLEND).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            new.extend(slope_face(&self.dense(face, rect, reach), reach));
        }
        for ((key, at), rise) in new {
            let block = self.block_mut(key);
            let (x, y) = (key.1 * BLOCK + at % BLOCK, key.2 * BLOCK + at / BLOCK);
            let ground = mean.at(face_dir(key.0, flat_of(n, x), flat_of(n, y))) as f32;
            if block.u[at].is_nan() {
                // Plain rock stays plain here, and layers go up with the ground.
                block.u[at] = request.to as f32;
                (block.base[at], block.under[at]) = (ground, -ground);
            }
            block.rise[at] = rise;
            block.last = block.last.max(request.to);
            block.grows = true;
            block.stale = true;
        }
    }

    fn block_mut(&mut self, key: BlockKey) -> &mut Block {
        let index = *self.index.entry(key).or_insert_with(|| {
            self.blocks.push(Block::new(key));
            self.blocks.len() - 1
        });
        &mut self.blocks[index]
    }

    /// Raises the ground and its rock to the rise at the head of the belt.
    fn raise(&mut self, head: f64) {
        let n = self.ground.face_size();
        let span = self.ground.elevation().meters_per_level();
        let limits = self.spec.limits;
        let ground = &self.ground;
        let blocks = &self.blocks;
        let found = par::tasks(blocks.len(), |k| {
            let block = &blocks[k];
            if !block.grows {
                return None;
            }
            let rect = block.rect(n);
            let mut levels = Vec::new();
            ground.read_rect(block.key.0, rect, &mut levels);
            let mut lifted = vec![0u16; BLOCK * BLOCK];
            let mut any = false;
            let width = rect.x1 - rect.x0;
            for (i, level) in levels.iter_mut().enumerate() {
                let at = i / width * BLOCK + i % width;
                let u = f64::from(block.u[at]);
                if u.is_nan() {
                    continue;
                }
                let full = f64::from(block.rise[at]) * smoothstep(0.0, GROW, head - u);
                let up = ((full - f64::from(block.risen[at])) / span).round();
                if up > 0.0 {
                    let old = f64::from(*level);
                    let new = limits.apply(old, (old + up).min(65535.0));
                    lifted[at] = (new - old) as u16;
                    *level = new as u16;
                    any |= new > old;
                }
            }
            any.then_some((rect, levels, lifted))
        });
        for (block, found) in self.blocks.iter_mut().zip(found) {
            block.grows &= head < block.last + GROW;
            let Some((rect, levels, lifted)) = found else {
                continue;
            };
            self.ground.store_rect(block.key.0, rect, &levels);
            self.ground.mark_dirty(block.key.0, rect);
            for (risen, &up) in block.risen.iter_mut().zip(&lifted) {
                *risen += (f64::from(up) * span) as f32;
            }
            if block.lifted.is_empty() {
                block.lifted = lifted;
            } else {
                block
                    .lifted
                    .iter_mut()
                    .zip(lifted)
                    .for_each(|(sum, up)| *sum += up);
            }
            block.stale = true;
        }
    }

    /// The fold at a texel. `None`: the stroke did not fold it.
    fn fold_place(&self, face: usize, x: usize, y: usize) -> Option<FoldPlace> {
        let (key, at) = block_of(face, x, y);
        let block = &self.blocks[*self.index.get(&key)?];
        (!block.u[at].is_nan()).then(|| {
            let top = block.base[at] + block.risen[at];
            FoldPlace {
                top,
                up: top + block.under[at],
                part: block.part[at],
                crack: block.crack[at],
            }
        })
    }

    /// Writes the rock of the blocks that changed after the last call, for the
    /// erosion.
    fn store_rock(&mut self) {
        let stale = self.blocks.iter().filter(|block| block.stale);
        let mut keys: Vec<_> = stale.map(|block| tile_of(block.key)).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut rock = self.rock.clone();
        let header = rock.untouched();
        rock.set_folds(
            &self.old_rock,
            &LayerSet::folds(),
            &keys,
            |key| (self.before.rock_ground(&header, key), None),
            |face, x, y| self.fold_place(face, x, y),
        );
        self.rock = rock;
        self.blocks.iter_mut().for_each(|block| block.stale = false);
    }

    /// The window of the erosion around a direction.
    fn window(&self, center: V3) -> Window {
        let n = self.ground.face_size();
        let texels = R * self.unit_texels;
        let mut cell = 1;
        while texels / (2 * cell) as f64 >= RADIUS_CELLS {
            cell *= 2;
        }
        clamped_window(center, n, cell, 2 * WINDOW_CELLS)
    }

    /// Whether a direction is too near to the side of a window.
    fn near_side(&self, window: &Window, center: V3) -> bool {
        let Some((u, v)) = window.place(center) else {
            return true;
        };
        let cells = window.cells as f64;
        let room = (2.8 * R * self.unit_texels / window.cell as f64).min(cells / 4.0);
        u.min(v).min(cells - u).min(cells - v) < room
    }

    /// Lifts the cells of the erosion as the ground rose, and erodes the belt
    /// behind its head.
    fn erode(&mut self, request: &Request) {
        let (head, count) = (request.head, request.count);
        let brushes = |step: usize, radius: f64, from: f64, to: f64| -> Vec<ErodeBrush> {
            (self.axis.places_in(count, step, from, to))
                .map(|(u, center)| {
                    let past = request.end.map_or(f64::MAX, |end| end - u).min(u);
                    let tip = self.tip(request, past);
                    ErodeBrush {
                        center,
                        radius: radius * self.unit * tip.cut,
                        hardness: 0.4,
                        flow: tip.flow,
                    }
                })
                .collect()
        };
        let lifted = self.axis.points_in(count, 8, head - GROW - R, head + R);
        let last = request.end.map_or(f64::MAX, |end| end - 0.4 * R);
        let (from, to) = (head - CUT_LAG - ZONE, head - CUT_LAG);
        let cut = brushes(2, EROSION_RADIUS, from.max(0.4 * R), to.min(last));
        if cut.is_empty() && self.erosion.is_none() {
            // The first window reads the raised ground.
            self.blocks
                .iter_mut()
                .for_each(|block| block.lifted.clear());
            return;
        }
        let Some(center) = lifted
            .last()
            .copied()
            .or(cut.last().map(|brush| brush.center))
        else {
            return;
        };
        let n = self.ground.face_size();
        let outer = Arc::clone(&self.outer);
        let outer: &OuterFlow = &outer;
        let limits = self.spec.limits;
        let (mut erosion, window) = match self.erosion.take() {
            None => {
                let window = self.window(center);
                let heights = WindowHeights::new(&self.ground, window);
                let mut erosion = Erosion::window_in(&heights, outer);
                erosion.set_limits(limits);
                erosion.set_rain(self.spec.rain);
                erosion.set_branching(self.spec.seed, BRANCHING);
                (erosion, window)
            }
            Some((mut erosion, window)) => {
                erosion.lift_near(&lifted, 1.75 * R * self.unit, |dir, level| {
                    let (face, x, y) = texel_at(n, dir);
                    let (key, at) = block_of(face, x, y);
                    let block = &self.blocks[*self.index.get(&key)?];
                    let up = *block.lifted.get(at)?;
                    let old = f64::from(level);
                    let new = limits.apply(old, (old + f64::from(up)).min(65535.0));
                    (up > 0).then_some(new as u16)
                });
                let next = self.window(center);
                if self.near_side(&window, center) && next != window {
                    let heights = WindowHeights::new(&self.ground, next);
                    (erosion.moved(&heights, Some(outer)), next)
                } else {
                    (erosion, window)
                }
            }
        };
        if !cut.is_empty() {
            erosion.set_channel(self.spec.channel);
            erosion.set_rock(Some(self.rock.clone()));
            // A place is under the brushes of this number of steps.
            let visits = (ZONE + 1.5 * R) / (REQUEST * f64::from(CUT_EVERY));
            // With little height, there is little to erode.
            let high = self.spec.height_m + self.spec.fold_m;
            let rate = 2.0 * self.spec.erosion * EROSION / visits * smoothstep(0.0, 500.0, high);
            let step = erosion.steps(&cut, rate, 1);
            self.ground.erode(&step);
        }
        self.erosion = Some((erosion, window));
        for block in &mut self.blocks {
            block.lifted.clear();
        }
    }
}

/// The flat coordinate of the center of a texel.
fn flat_of(n: usize, texel: usize) -> f64 {
    unwarp((texel as f64 + 0.5) / n as f64 * 2.0 - 1.0)
}

/// The points of the axis at the new part of the belt.
fn near_points(axis: &Axis, request: &Request) -> Vec<V3> {
    let room = 0.1 * R;
    axis.points_in(request.count, 1, request.from - room, request.to + room)
}

/// The rectangle of each face with `n` texels along one side that holds the
/// circles around `points`.
fn rects_of(n: usize, points: &[V3], radius: f64) -> [Option<TexelRect>; FACES] {
    std::array::from_fn(|face| {
        (points.iter())
            .filter_map(|&p| brush_rect(n, face, p, radius))
            .reduce(TexelRect::union)
    })
}

/// The distance from a direction to the nearest of `points`.
fn nearest(points: &[V3], p: V3) -> f64 {
    let far = |q: &V3| {
        let d = add(p, scale(*q, -1.0));
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    points.iter().map(far).fold(f64::MAX, f64::min).sqrt()
}

/// The sums of the base, of the rise, and of the count of the folded texels
/// above and to the left of each texel.
struct Sums {
    wide: usize,
    sums: Vec<[f64; 3]>,
}

impl Sums {
    fn new(dense: &Dense) -> Sums {
        let width = dense.width;
        let wide = width + 1;
        let height = dense.texels.len() / width;
        let mut sums = vec![[0.0f64; 3]; wide * (height + 1)];
        for y in 0..height {
            let mut row = [0.0; 3];
            for x in 0..width {
                let t = dense.texels[y * width + x];
                let add = match t.u {
                    Some(_) => [f64::from(t.base), f64::from(t.rise), 1.0],
                    None => [0.0; 3],
                };
                for c in 0..3 {
                    row[c] += add[c];
                    sums[(y + 1) * wide + x + 1][c] = sums[y * wide + x + 1][c] + row[c];
                }
            }
        }
        Sums { wide, sums }
    }

    /// The sums over the square with `half` texels to each side of a texel.
    fn square(&self, x: usize, y: usize, half: usize) -> [f64; 3] {
        let at = |x: usize, y: usize| self.sums[y * self.wide + x];
        let (a, b) = (at(x - half, y - half), at(x + half + 1, y - half));
        let (c, d) = (at(x - half, y + half + 1), at(x + half + 1, y + half + 1));
        [0, 1, 2].map(|k| d[k] - b[k] - c[k] + a[k])
    }
}

/// The rise of each texel of one face that a slope beside a step of the belt
/// raises. The slope goes down to 0 at `reach` texels from the step.
fn slope_face(dense: &Dense, reach: usize) -> Vec<((BlockKey, usize), f32)> {
    let width = dense.width;
    let height = dense.texels.len() / width;
    let texels = &dense.texels;
    let is_step = |i: usize| {
        texels[i].u.is_some()
            && texels[i].rise > STEP_M
            && ([i - 1, i + 1, i - width, i + width].iter()).any(|&j| texels[j].u.is_none())
    };
    let steps = par::tasks(height - 2, |row| {
        let row = (row + 1) * width;
        (row + 1..row + width - 1)
            .filter(|&i| is_step(i))
            .collect::<Vec<_>>()
    });
    let mut slope = BTreeMap::new();
    for i in steps.concat() {
        let (x, y) = (i % width, i / width);
        let around = |x: usize, size: usize| {
            x.saturating_sub(reach).max(reach)..(x + reach + 1).min(size - reach)
        };
        for b in around(y, height) {
            for a in around(x, width) {
                let far = (a.abs_diff(x) as f64).hypot(b.abs_diff(y) as f64);
                let part = 1.0 - smoothstep(0.0, 1.0, far / reach as f64);
                let rise = texels[i].rise * part as f32;
                let j = b * width + a;
                if rise > texels[j].rise {
                    let most = slope.entry(j).or_insert(rise);
                    *most = rise.max(*most);
                }
            }
        }
    }
    (slope.into_iter())
        .map(|(i, rise)| (dense.texel(i % width, i / width), rise))
        .collect()
}

/// The new base and the new rise of the texels of one face near a crease. A
/// texel gets the mean of a square that ends at the edge of the blend.
fn blend_face(dense: &Dense, reach: usize, crease: f32) -> Vec<((BlockKey, usize), f32, f32)> {
    let width = dense.width;
    let height = dense.texels.len() / width;
    let texels = &dense.texels;
    let is_crease = par::cells(texels.len(), |i| {
        let (x, y) = (i % width, i / width);
        let Some(u) = texels[i].u else {
            return false;
        };
        if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
            return false;
        }
        [i - 1, i + 1, i - width, i + width]
            .into_iter()
            .any(|j| (texels[j].u).is_some_and(|other| (other - u).abs() > crease))
    });
    if !is_crease.contains(&true) {
        return Vec::new();
    }
    // The distance to the nearest crease along each row.
    let none = reach + 1;
    let mut across = vec![none; texels.len()];
    par::rows(&mut across, width, |y, row| {
        let mut far = none;
        for (x, out) in row.iter_mut().enumerate() {
            far = if is_crease[y * width + x] {
                0
            } else {
                (far + 1).min(none)
            };
            *out = far;
        }
        let mut far = none;
        for (x, out) in row.iter_mut().enumerate().rev() {
            far = if is_crease[y * width + x] {
                0
            } else {
                (far + 1).min(none)
            };
            *out = far.min(*out);
        }
    });
    let sums = Sums::new(dense);
    let margin = 2 * reach;
    let rows = par::tasks(height - 2 * margin, |row| {
        let y = row + margin;
        let mut out = Vec::new();
        for x in margin..width - margin {
            if texels[y * width + x].u.is_none() {
                continue;
            }
            let far = (y - reach..=y + reach)
                .filter_map(|j| {
                    let side = across[j * width + x];
                    let far = (side * side + j.abs_diff(y).pow(2)) as f64;
                    (side <= reach).then_some(far)
                })
                .fold(f64::MAX, f64::min)
                .sqrt();
            if far > reach as f64 {
                continue;
            }
            let half = (reach as f64 - far) as usize;
            let sum = sums.square(x, y, half);
            out.push((
                dense.texel(x, y),
                (sum[0] / sum[2]) as f32,
                (sum[1] / sum[2]) as f32,
            ));
        }
        out
    });
    rows.concat()
}

#[cfg(test)]
mod tests;
