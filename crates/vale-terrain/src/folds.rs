//! The folds brush. One stroke bends the rock layers, raises the ground, and
//! erodes it, a short way behind the pen.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;

use crate::channel::ChannelShape;
use crate::cube::{FACES, face_dir, unwarp};
use crate::erode::{ErodeBrush, Erosion, OuterFlow};
use crate::flow::{CoarseHeights, WINDOW_CELLS, Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, MAX_BRUSH_RADIUS, TexelRect, brush_rect, noise3};
use crate::math::{V3, add, angle, normalize, scale};
use crate::par;
use crate::rain::Rain;
use crate::rock::{BLOCK, BlockKey, RockMap, RockTile, block_of, texel_at, texel_past};

mod axis;
mod shape;

use axis::Axis;
use shape::{Folds, R, smoothstep};

/// The default intensity, from 0 to 1.
pub const FOLDS_INTENSITY: f64 = 0.6;
/// The default length, from 0 to 1.
pub const FOLDS_LENGTH: f64 = 0.7;
/// The default height, in meters.
pub const FOLDS_HEIGHT_M: f64 = 900.0;
/// The default height of the folds in the ground, in meters.
pub const FOLDS_FOLD_M: f64 = 600.0;
/// The default strength of the erosion.
pub const FOLDS_EROSION: f64 = 0.3;

/// A place folds when the axis is this far past it.
const LAG: f64 = 0.5 * R;
/// The belt fades in and out over this length at the ends of the stroke.
const TAPER: f64 = R;
/// The length of the belt that one step folds.
const REQUEST: f64 = 0.25 * R;
/// The ground rises while the pen moves on by this length.
const GROW: f64 = 1.5 * R;
/// The erosion starts at this distance behind the head of the belt.
const CUT_LAG: f64 = 0.6 * R;
/// The length of the belt that erodes.
const ZONE: f64 = 2.5 * R;
/// The half width of the belt.
const REACH: f64 = 1.2 * R;

/// The strength of the erosion of a place by the whole stroke.
const EROSION: f64 = 60.0;
const EROSION_STEPS: usize = 3;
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

/// The smallest distance between two rows of folds, in texels.
const GAP_TEXELS: f64 = 6.0;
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
    /// The rise of the ground at the high side of the belt, in meters.
    pub height_m: f64,
    /// The height of the folds in the ground, in meters. With no rise and no
    /// folds in the ground, only the rock changes.
    pub fold_m: f64,
    /// The strength of the erosion, from 0 to 1.
    pub erosion: f64,
    pub seed: u32,
    pub limits: Limits,
    pub rain: Rain,
    pub channel: ChannelShape,
}

/// The texels of a block that the stroke folded.
struct Block {
    key: BlockKey,
    /// The place of each texel along the axis, in units. NaN: not folded.
    u: Vec<f32>,
    /// The top of the layers before the rise, in meters.
    base: Vec<f32>,
    /// The full rise and the rise so far, in meters.
    rise: Vec<f32>,
    risen: Vec<f32>,
    part: Vec<f32>,
    crack: Vec<f32>,
    /// Whether the last fold set the texel.
    fresh: Vec<bool>,
    /// The levels that the last rise added. It is empty with no rise.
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
            rise: zero(),
            risen: zero(),
            part: zero(),
            crack: zero(),
            fresh: vec![false; BLOCK * BLOCK],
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

fn block_rect((_, bx, by): BlockKey, n: usize) -> TexelRect {
    TexelRect {
        x0: bx * BLOCK,
        y0: by * BLOCK,
        x1: ((bx + 1) * BLOCK).min(n),
        y1: ((by + 1) * BLOCK).min(n),
    }
}

/// A texel that a step folds.
struct Folded {
    at: usize,
    u: f64,
    base: f64,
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
struct MeanGround {
    window: Window,
    meters: Vec<f32>,
}

impl MeanGround {
    fn new(map: &Heightmap, center: V3, unit_texels: f64) -> MeanGround {
        let mut cell = 1;
        while (2 * cell) as f64 <= MEAN * unit_texels / 8.0 {
            cell *= 2;
        }
        let half = (MEAN * unit_texels / cell as f64).round().max(1.0) as usize;
        let room = (0.5 * REQUEST + REACH + WARP_ROOM + 2.0 * BLEND) * unit_texels / cell as f64;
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

    fn at(&self, dir: V3) -> f64 {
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

#[derive(Clone, Copy, Default)]
struct DenseTexel {
    /// The place along the axis. `None`: not folded.
    u: Option<f32>,
    fresh: bool,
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
    coarse: CoarseHeights,
    outer: Option<OuterFlow>,
    erosion: Option<(Erosion, Window)>,
    blocks: Vec<Block>,
    /// The number of each block in `blocks`.
    index: HashMap<BlockKey, usize>,
    rock: RockMap,
    /// The length of the belt that the steps passed, and the length that
    /// they folded, in units.
    head: f64,
    folded: f64,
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
            height_m: in_range(spec.height_m, 0.0, f64::MAX),
            fold_m: in_range(spec.fold_m, 0.0, f64::MAX),
            erosion: in_range(spec.erosion, 0.0, 1.0),
            ..spec
        };
        let unit = spec.radius / R;
        let unit_texels = unit / texel;
        let least_gap = GAP_TEXELS / unit_texels;
        let folds = Folds::new(spec.seed, spec.intensity, spec.length, spec.skew, least_gap);
        let mut own = ground.snapshot();
        own.take_dirty_parts();
        FoldsStroke {
            spec,
            unit,
            unit_texels,
            folds,
            axis: Axis::new(unit),
            rock: ground.rock().clone(),
            before: ground,
            ground: own,
            coarse,
            outer: None,
            erosion: None,
            blocks: Vec::new(),
            index: HashMap::new(),
            head: 0.0,
            folded: 0.0,
        }
    }

    /// Adds a point of the pen.
    pub fn push(&mut self, dir: V3) {
        self.axis.push(dir);
    }

    /// The pen is up. The later steps complete the belt.
    pub fn end(&mut self) {
        self.axis.end();
    }

    /// The part of the belt of the next step. A step uses the same points of
    /// the axis, whether the stroke went on past them or not.
    fn request(&self) -> Option<Request> {
        let head = self.head + REQUEST;
        let from = self.folded;
        if let Some(count) = self.axis.settled_to(head + LAG) {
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

    /// Runs one step: it folds, raises, and erodes the ground a part of the
    /// radius farther. Returns the levels of the rectangles that changed,
    /// with their faces. `None`: the stroke needs more points, or it is done.
    pub fn step(&mut self) -> Option<Vec<(usize, TexelRect, Vec<u16>)>> {
        let request = self.request()?;
        self.head = request.head;
        if request.to > request.from {
            self.fold(&request);
            self.folded = request.to;
        }
        if self.raises() {
            self.raise(request.head);
        }
        self.store_rock();
        if self.raises() && self.spec.erosion > 0.0 {
            self.erode(&request);
        }
        let parts = self.ground.take_dirty_parts();
        let read = |(face, rect)| {
            let mut levels = Vec::new();
            self.ground.read_rect(face, rect, &mut levels);
            (face, rect, levels)
        };
        Some(parts.into_iter().map(read).collect())
    }

    /// Whether the stroke changes the ground.
    fn raises(&self) -> bool {
        self.spec.height_m > 0.0 || self.spec.fold_m > 0.0
    }

    /// Whether the pen is up and no step is left.
    pub fn done(&self) -> bool {
        self.axis.ended() && self.request().is_none()
    }

    /// The rock layers after the last step.
    pub fn rock(&self) -> RockMap {
        self.rock.clone()
    }

    /// The rectangle of each face around the new part of the belt, with
    /// `room` units more to each side.
    fn rects(&self, request: &Request, room: f64) -> [Option<TexelRect>; FACES] {
        let n = self.ground.face_size();
        let radius = (REACH + WARP_ROOM + room) * self.unit;
        let points = self.near_points(request);
        std::array::from_fn(|face| {
            (points.iter())
                .filter_map(|&p| brush_rect(n, face, p, radius))
                .reduce(TexelRect::union)
        })
    }

    /// The points of the axis at the new part of the belt.
    fn near_points(&self, request: &Request) -> Vec<V3> {
        let room = 0.1 * R;
        let (from, to) = (request.from - room, request.to + room);
        self.axis.points_in(request.count, 1, from, to)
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
        for block in &mut self.blocks {
            block.fresh.fill(false);
        }
        let n = self.ground.face_size();
        let points = self.near_points(request);
        let Some(&center) = points.get(points.len() / 2) else {
            return;
        };
        let mean = MeanGround::new(&self.before, center, self.unit_texels);
        let mut keys: Vec<BlockKey> = Vec::new();
        for (face, rect) in self.rects(request, 0.0).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for by in rect.y0 / BLOCK..rect.y1.div_ceil(BLOCK) {
                keys.extend((rect.x0 / BLOCK..rect.x1.div_ceil(BLOCK)).map(|bx| (face, bx, by)));
            }
        }
        let found = par::tasks(keys.len(), |k| {
            let seen = self.index.get(&keys[k]).map(|&k| &self.blocks[k].u[..]);
            self.fold_block(request, keys[k], seen, &points, &mean)
        });
        for (key, texels) in keys.into_iter().zip(found) {
            if texels.is_empty() {
                continue;
            }
            let index = *self.index.entry(key).or_insert_with(|| {
                self.blocks.push(Block::new(key));
                self.blocks.len() - 1
            });
            let block = &mut self.blocks[index];
            for t in texels {
                block.u[t.at] = t.u as f32;
                block.base[t.at] = t.base as f32;
                block.rise[t.at] = t.rise as f32;
                block.part[t.at] = t.part as f32;
                block.crack[t.at] = t.crack as f32;
                block.fresh[t.at] = true;
                block.last = block.last.max(t.u);
            }
            block.grows = true;
            block.stale = true;
        }
        self.blend(n, request, &mean);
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
        let center = self
            .ground
            .texel_dir(face, (rect.x0 + rect.x1) / 2, (rect.y0 + rect.y1) / 2);
        let corners = [
            (rect.x0, rect.y0),
            (rect.x1 - 1, rect.y0),
            (rect.x0, rect.y1 - 1),
            (rect.x1 - 1, rect.y1 - 1),
        ];
        let half = (corners.iter())
            .map(|&(x, y)| angle(center, self.ground.texel_dir(face, x, y)))
            .fold(0.0, f64::max)
            / self.unit;
        // The points are closer together than the added part.
        let near = REACH + WARP_ROOM + 0.05 * R;
        let nearest = |p: V3| {
            let far = |q: &V3| {
                let d = add(p, scale(*q, -1.0));
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
            };
            points.iter().map(far).fold(f64::MAX, f64::min).sqrt() / self.unit
        };
        if nearest(center) > near + half {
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
                if nearest(dir) > near {
                    continue;
                }
                let place = self.axis.place(&pieces, self.moved(dir));
                let u = place.u;
                if u < request.from || u > request.to || place.d.abs() > REACH {
                    continue;
                }
                let past = request.end.map_or(f64::MAX, |end| end - u).min(u);
                // Past an end, the nearest place can jump from the end to
                // another part of a bent axis. The belt is 0 on both sides.
                let moved = self.moved(dir);
                let fade = |far: f64, along: f64, clear: (f64, f64)| {
                    let near = smoothstep(0.0, TAPER, far);
                    near + (1.0 - near) * smoothstep(clear.0 * R, clear.1 * R, along)
                };
                let start = fade(self.axis.past_start(moved), u, (1.5, 2.5));
                let end = request.end.map_or(1.0, |end| {
                    fade(self.axis.before_end(moved), end - u, (0.6, 1.0))
                });
                let taper = smoothstep(0.0, TAPER, past) * start * end;
                let wide = REACH * (0.45 + 0.55 * taper);
                let part = 1.0 - smoothstep(0.82, 1.0, place.d.abs() / wide);
                if taper <= 0.0 || part <= 0.0 {
                    continue;
                }
                let d = place.d * self.folds.side;
                let (bend, humps) = self.folds.bend(u, d);
                let fade = part * taper;
                let arch = self.spec.fold_m * self.folds.arch(humps);
                let rise = self.spec.height_m * self.folds.rise(u, d);
                // The layers change to plain rock toward the edge of the belt.
                let edge = 1.0 - smoothstep(0.55, 1.0, d.abs() / wide);
                out.push(Folded {
                    at,
                    u,
                    // The bend has the arch in the ground, and the rise adds it.
                    base: mean.at(dir) + (bend - arch) * fade,
                    rise: (rise + arch) * fade,
                    part: edge * smoothstep(0.0, 0.5, taper),
                    crack: self.folds.crack(u, d),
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
                        fresh: block.fresh[at],
                        base: block.base[at],
                        rise: block.rise[at],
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

    /// Blends the two arms of a bend where the new texels touch texels with
    /// another place along the axis. Near the start of the stroke, it also
    /// blends a step between the belt and the old ground.
    fn blend(&mut self, n: usize, request: &Request, mean: &MeanGround) {
        let reach = (BLEND * self.unit_texels).round().max(2.0) as usize;
        let crease = CREASE.max(3.0 / self.unit_texels) as f32;
        let edge = (request.to < 2.0 * R)
            .then(|| (request.to - f64::max(8.0, 2.0 / self.unit_texels)) as f32);
        let mut new = Vec::new();
        for (face, rect) in self.rects(request, BLEND).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            let dense = self.dense(face, rect, 2 * reach);
            new.extend(blend_face(n, &dense, reach, crease, edge, mean));
        }
        for ((key, at), base, rise) in new {
            let block = &mut self.blocks[self.index[&key]];
            block.base[at] = base;
            block.rise[at] = rise;
            block.grows = true;
            block.stale = true;
        }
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
            block.lifted.clear();
            block.grows &= head < block.last + GROW;
            let Some((rect, levels, lifted)) = found else {
                continue;
            };
            self.ground.store_rect(block.key.0, rect, &levels);
            self.ground.mark_dirty(block.key.0, rect);
            for (risen, &up) in block.risen.iter_mut().zip(&lifted) {
                *risen += (f64::from(up) * span) as f32;
            }
            block.lifted = lifted;
            block.stale = true;
        }
    }

    /// Writes the rock of the blocks that changed. A texel with more of the
    /// layers from before the stroke keeps them.
    fn store_rock(&mut self) {
        let old = self.before.rock();
        let stale: Vec<&Block> = self.blocks.iter().filter(|block| block.stale).collect();
        let tiles = par::tasks(stale.len(), |k| {
            let block = stale[k];
            let old = old.tile(&block.key);
            let mut tile = old.map_or_else(RockTile::plain, |tile| RockTile::clone(tile));
            for at in 0..BLOCK * BLOCK {
                if block.u[at].is_nan() {
                    continue;
                }
                let part = (block.part[at] * 255.0).round() as u8;
                let top = if part >= tile.part[at] {
                    tile.part[at] = part;
                    tile.crack[at] = (block.crack[at] * 255.0).round() as u8;
                    block.base[at]
                } else {
                    f32::from(tile.top[at])
                };
                tile.top[at] = (top + block.risen[at]).round() as i16;
            }
            (block.key, tile)
        });
        self.rock.set_tiles(self.ground.face_size(), tiles);
        self.ground.set_rock(self.rock.clone());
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
            (self.axis.points_in(count, step, from, to).into_iter())
                .map(|center| ErodeBrush {
                    center,
                    radius: radius * self.unit,
                    hardness: 0.4,
                    flow: 1.0,
                })
                .collect()
        };
        let lifted = brushes(8, 1.75 * R, head - GROW - R, head + R);
        let last = request.end.map_or(f64::MAX, |end| end - 0.4 * R);
        let (from, to) = (head - CUT_LAG - ZONE, head - CUT_LAG);
        let cut = brushes(2, EROSION_RADIUS, from.max(0.4 * R), to.min(last));
        let Some(center) = lifted.last().or(cut.last()).map(|brush| brush.center) else {
            return;
        };
        let n = self.ground.face_size();
        let outer = (self.outer.take()).unwrap_or_else(|| OuterFlow::global(&self.coarse, n));
        let limits = self.spec.limits;
        let (mut erosion, window) = match self.erosion.take() {
            None => {
                let window = self.window(center);
                let heights = WindowHeights::new(&self.ground, window);
                let mut erosion = Erosion::window_in(&heights, &outer);
                erosion.set_limits(limits);
                erosion.set_rain(self.spec.rain);
                erosion.set_branching(self.spec.seed, BRANCHING);
                (erosion, window)
            }
            Some((mut erosion, window)) => {
                erosion.lift(&lifted, |dir, level| {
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
                    (erosion.moved(&heights, Some(&outer)), next)
                } else {
                    (erosion, window)
                }
            }
        };
        self.outer = Some(outer);
        if !cut.is_empty() {
            erosion.set_channel(self.spec.channel);
            erosion.set_rock(Some(self.rock.clone()));
            // A place is under the brushes of this number of steps.
            let visits = (ZONE + 1.5 * R) / REQUEST;
            // With little height, there is little to erode.
            let high = self.spec.height_m + self.spec.fold_m;
            let rate = 2.0 * self.spec.erosion * EROSION / visits * smoothstep(0.0, 500.0, high);
            let step = erosion.steps(&cut, rate, EROSION_STEPS);
            self.ground.erode(&step);
        }
        self.erosion = Some((erosion, window));
    }
}

/// The new base and the new rise of the texels of one face near a crease. A
/// texel gets the mean of a square that ends at the edge of the blend.
fn blend_face(
    n: usize,
    dense: &Dense,
    reach: usize,
    crease: f32,
    edge: Option<f32>,
    mean: &MeanGround,
) -> Vec<((BlockKey, usize), f32, f32)> {
    let width = dense.width;
    let height = dense.texels.len() / width;
    let texels = &dense.texels;
    let is_crease = par::cells(texels.len(), |i| {
        let (x, y) = (i % width, i / width);
        let t = texels[i];
        let (Some(u), true) = (t.u, t.fresh) else {
            return false;
        };
        if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
            return false;
        }
        [i - 1, i + 1, i - width, i + width].into_iter().any(|j| {
            texels[j].u.map_or_else(
                || edge.is_some_and(|edge| u < edge && t.rise > 15.0),
                |other| (other - u).abs() > crease,
            )
        })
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
    // The sums of the base, of the rise, and of the count above and to the
    // left of each texel.
    let flat = |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
    let old_ground: Vec<f32> = if edge.is_some() {
        par::cells(texels.len(), |i| {
            if texels[i].u.is_some() {
                return 0.0;
            }
            let (x, y) = (dense.x0 + (i % width) as i64, dense.y0 + (i / width) as i64);
            mean.at(face_dir(dense.face, flat(x), flat(y))) as f32
        })
    } else {
        Vec::new()
    };
    let wide = width + 1;
    let mut sums = vec![[0.0f64; 3]; wide * (height + 1)];
    for y in 0..height {
        let mut row = [0.0; 3];
        for x in 0..width {
            let i = y * width + x;
            let t = texels[i];
            let add = match (t.u, old_ground.get(i)) {
                (Some(_), _) => [f64::from(t.base), f64::from(t.rise), 1.0],
                (None, Some(&ground)) => [f64::from(ground), 0.0, 1.0],
                (None, None) => [0.0; 3],
            };
            for c in 0..3 {
                row[c] += add[c];
                sums[(y + 1) * wide + x + 1][c] = sums[y * wide + x + 1][c] + row[c];
            }
        }
    }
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
            let at = |x: usize, y: usize| sums[y * wide + x];
            let (a, b) = (at(x - half, y - half), at(x + half + 1, y - half));
            let (c, d) = (at(x - half, y + half + 1), at(x + half + 1, y + half + 1));
            let sum = [0, 1, 2].map(|k| d[k] - b[k] - c[k] + a[k]);
            let (px, py) = (dense.x0 + x as i64, dense.y0 + y as i64);
            let texel = block_of(dense.face, px as usize, py as usize);
            out.push((texel, (sum[0] / sum[2]) as f32, (sum[1] / sum[2]) as f32));
        }
        out
    });
    rows.concat()
}

#[cfg(test)]
mod tests;
