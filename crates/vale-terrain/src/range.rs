//! The range brush.
//!
//! The brush raises a mountain range along the line of a stroke. The range
//! has a high core and lower sides. On it are ridges along the line, in
//! pieces. Each piece ends beside the start of the next piece, en echelon,
//! and the low ground between two pieces is a gap for the rivers. Noise
//! bends the ridges and changes the width and the height of the range along
//! the line. Erode steps after the stroke cut the valleys.

use std::f64::consts::FRAC_PI_2;
use std::ops::{Deref, Range};

use crate::erode::{ErodeBrush, ErodeGrid, ErodeStep, Erosion, Uneven};
use crate::heightmap::{Limits, MAX_BRUSH_RADIUS, hash, noise3};
use crate::line::{
    LinePlace, LinePlan, LinePoint, REACH, StrokeLine, TAPER, bump, smoothstep, unit,
};
use crate::math::{V3, scale};
use crate::ridge::TAPER_WIDTH;

/// The number of erode steps of one request of `erode_range`.
pub const RANGE_STEPS: usize = 4;

/// The rate of the erode steps of one request of `erode_range`, for an
/// erosion setting of 1 and a brush radius of 16 cells. A cell is under
/// the brushes of one or two requests, so the rate does not grow with the
/// length of line of a request.
pub const RANGE_ERODE_RATE: f64 = 1.0;

/// The particles stay this number of brush radii behind the open end of the
/// range.
const PARTICLES_BEHIND: f64 = 1.5;

/// The length of the line whose brushes the particles erode at one time, in
/// brush radii.
const PARTICLES_BAND: f64 = 1.4;

// A pair `[varied, even]` has the number of a range at a uniformity of 0 and
// the number at 1.

/// The length of a piece of a ridge, in ridge spacings.
const PIECE: [f64; 2] = [6.0, 8.0];

/// The largest shift of the end of a piece along the line, as a part of
/// the piece length.
const BREAK_JITTER: [f64; 2] = [0.35, 0.2];

/// Half of the length over which a piece fades in or out, as a part of the
/// piece length.
const OVERLAP: f64 = 0.15;

/// The largest shift of a piece across the line, in ridge spacings.
const SHIFT: [f64; 2] = [0.25, 0.15];

/// The shift across the line from one end of a piece to the other end, in
/// ridge spacings. The pieces of all ridges turn to one side.
const ECHELON: f64 = 0.5;

/// The least and the largest half width of a ridge, in ridge spacings.
const HALF_LEAST: [f64; 2] = [0.45, 0.6];
const HALF_MOST: [f64; 2] = [0.7, 0.6];

/// The height of the lowest piece, as a part of the highest one.
const LOW_PIECE: [f64; 2] = [0.45, 0.75];

/// The size of the wide bends of the ridges and that of the small ones, in
/// ridge spacings.
const BEND_SIZE: [f64; 2] = [2.8, 1.1];

/// The largest move of a ridge across the line by each bend, in ridge
/// spacings. An even range has no bends, no saddles, no knobs, and one
/// outline, so the numbers from here to `LOW` are 0 for it.
const BEND: [f64; 2] = [0.9, 0.25];

/// The part of its height that a crest loses in its lowest saddles.
const SADDLE: f64 = 0.45;

/// The size of the changes of the outline and of the height along the range,
/// in brush radii.
const FORM_SIZE: f64 = 0.9;

/// The largest move of the core across the line, in brush radii.
const CORE_MOVE: f64 = 0.25;

/// The change of the width of the core, as a part of it.
const CORE_CHANGE: f64 = 0.4;

/// The part of the brush radius that the narrowest places do not reach.
const NARROW: f64 = 0.28;

/// The part of the height that the lowest places of the range lose.
const LOW: f64 = 0.35;

/// The core of the range is flat out to `CORE_FLAT` of the radius, and it
/// ends at `CORE`.
const CORE_FLAT: f64 = 0.15;
const CORE: f64 = 0.55;

/// The part of the height that the core gives. The foot gives the rest.
const CORE_SHARE: f64 = 0.55;

/// The least and the largest part of the height that the ground between the
/// ridges has.
const BASE_LEAST: [f64; 2] = [0.12, 0.2];
const BASE_MOST: [f64; 2] = [0.45, 0.2];

/// The size of the knobs and dents of the ground in ridge spacings, and their
/// largest height as a part of the height there. The erosion starts its side
/// valleys in the dents.
const KNOB_SIZE: f64 = 0.42;
const KNOB: f64 = 0.3;

/// The knobs fade out if they have less than this size, in texels.
const KNOB_TEXELS: [f64; 2] = [3.0, 7.0];

/// The smallest ridge spacing, in texel steps.
const MIN_SPACING: f64 = 3.0;

/// The largest ridge spacing, as a part of the brush radius.
const MAX_SPACING: f64 = 0.5;

const SALT_RANGE: u32 = 0x63a1_d84f;

/// The channels of the hash of a piece.
const BREAK: u32 = 0;
const SHIFT_CHANNEL: u32 = 1;
const HEIGHT: u32 = 2;
const SIDE: u32 = 3;
const PHASE: u32 = 4;
const WIDTH: u32 = 5;

/// The noises of the bends and of the outline.
const SALT_BEND: [u32; 2] = [0x3b47_0c19, 0x71d2_9e65];
const SALT_KNOB: u32 = 0x2e64_f10d;
const SALT_FORM: [u32; 2] = [0x1f83_a6d1, 0x5ac0_7b2f];

/// The settings of a range stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeSpec {
    /// The brush radius as an angle, in radians. It is half of the width
    /// of the range.
    pub radius: f64,
    /// The height of the range at full flow, in 16-bit steps.
    pub height: f64,
    /// The mean distance between two ridges as an angle, in radians.
    pub spacing: f64,
    /// How even the range is, from 0 to 1. At 1, the ridges are straight and
    /// alike, and the width and the height do not change along the line.
    pub uniformity: f64,
    /// The seed of the pattern.
    pub seed: u32,
    pub limits: Limits,
}

/// The line of one range stroke.
#[derive(Clone, Debug)]
pub struct RangeLine {
    spec: RangeSpec,
    line: StrokeLine,
    texel: f64,
}

/// The shape of the range at one place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RangeForm {
    /// The place in the pattern of the ridges: the distance along the line
    /// and the distance across it, with the bends.
    pub u: f64,
    pub across: f64,
    /// The distance across the line from the middle of the core.
    pub side: f64,
    /// The distance from the middle of the core. The core ends at about
    /// `CORE`.
    pub core: f64,
    /// The height with no ridges, from 0 at the outline to 1.
    pub envelope: f64,
    /// The part of the height that the ground between the ridges has.
    base: f64,
    /// The height of the crests, as a part of the full height.
    crest: f64,
    /// The change of the height by the knobs, as a part of it.
    knob: f64,
}

/// The part of the heightmap that changes after new points of a line, and
/// the segments that give the levels there.
#[derive(Clone, Debug)]
pub struct RangePlan {
    /// The settings, inside their limits.
    pub range: RangeSpec,
    pub line: LinePlan,
    /// A texel step at the middle of a face, in radians.
    pub(crate) texel: f64,
}

impl Deref for RangePlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

/// The smallest ridge spacing on a heightmap with `face_size` texels along
/// one side of a face, as an angle in radians.
pub fn min_range_spacing(face_size: usize) -> f64 {
    MIN_SPACING * FRAC_PI_2 / face_size as f64
}

impl RangeLine {
    /// Starts a line with no points on a heightmap with `face_size` texels
    /// along one side of a face. The settings go inside their limits.
    pub fn new(spec: RangeSpec, face_size: usize) -> RangeLine {
        let step = FRAC_PI_2 / face_size as f64;
        let radius = spec.radius.max(4.0 * step).min(MAX_BRUSH_RADIUS / REACH);
        let spacing = spec
            .spacing
            .min(MAX_SPACING * radius)
            .max(min_range_spacing(face_size));
        let spec = RangeSpec {
            radius,
            height: spec.height.clamp(0.0, 65535.0),
            spacing,
            uniformity: spec.uniformity.clamp(0.0, 1.0),
            ..spec
        };
        RangeLine {
            spec,
            line: StrokeLine::new(radius, face_size),
            texel: step,
        }
    }

    /// The settings, inside their limits.
    pub fn spec(&self) -> RangeSpec {
        self.spec
    }

    /// Adds a point with a flow from 0 to 1. A point closer to the last
    /// point than a quarter of a texel step is not added.
    pub fn push(&mut self, dir: V3, flow: f64) {
        self.line.push(dir, flow);
    }

    /// The number of points.
    pub fn len(&self) -> usize {
        self.line.len()
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    /// The length of the line, in radians.
    pub fn length(&self) -> f64 {
        self.line.length()
    }

    /// The distance along the line before which a new point does not
    /// change the levels, in radians.
    pub fn settled(&self) -> f64 {
        (self.length() - TAPER * self.spec.radius).max(0.0)
    }

    /// The plan for the points from `from` on, as `StrokeLine::plan`.
    pub fn plan(&self, from: usize) -> RangePlan {
        self.wrap(self.line.plan(from))
    }

    /// The plan for the distances `u` along the line, as
    /// `StrokeLine::plan_between`.
    pub fn plan_between(&self, u: Range<f64>) -> RangePlan {
        self.wrap(self.line.plan_between(u))
    }

    /// As `StrokeLine::margin`.
    #[doc(hidden)]
    pub fn margin(&self, p: V3) -> f64 {
        self.line.margin(p)
    }

    /// The brushes that cover the distances `u` along the line: one at each
    /// point from one brush radius before `u` to its end.
    pub fn brushes(&self, u: Range<f64>) -> Vec<ErodeBrush> {
        self.brushes_at(u.start - self.spec.radius, u.end)
    }

    /// The brushes of the erode steps after the range grew by the distances
    /// `u` along the line. Past `u`, the ground is still low. The brushes
    /// stop one radius before it, so no river cuts a trench along that step.
    /// The next request erodes the rest.
    fn erode_brushes(&self, u: Range<f64>) -> Vec<ErodeBrush> {
        let r = self.spec.radius;
        let end = if u.end >= self.length() {
            u.end
        } else {
            (u.end - r).max(0.0)
        };
        self.brushes_at(u.start - 2.0 * r, end)
    }

    /// The brushes of the particles after the range grew by the distances `u`
    /// along the line. They stay farther behind the open end than those of
    /// `erode_brushes`. The last part has the brushes of the end.
    pub(crate) fn particle_brushes(&self, u: Range<f64>) -> Vec<ErodeBrush> {
        let r = self.spec.radius;
        if u.end >= self.length() {
            return self.brushes_at(u.end - 2.0 * r, u.end);
        }
        // At the start of the line, the ground around a brush is still low.
        let end = u.end - PARTICLES_BEHIND * r;
        if end < 0.0 {
            return Vec::new();
        }
        self.brushes_at(end - PARTICLES_BAND * r, end)
    }

    /// As `StrokeLine::at`.
    pub(crate) fn at(&self, u: f64) -> V3 {
        self.line.at(u)
    }

    /// The line up to the first point that the levels before the distance `u`
    /// need. Each longer line gives this same line.
    pub(crate) fn until(&self, u: f64) -> RangeLine {
        let end = u + TAPER * self.spec.radius;
        RangeLine {
            line: self.line.until(end),
            ..self.clone()
        }
    }

    fn brushes_at(&self, from: f64, to: f64) -> Vec<ErodeBrush> {
        let r = self.spec.radius;
        let points = self.line.points_in(from..=to);
        let brushes = points.into_iter().map(|(center, _)| ErodeBrush {
            center,
            radius: r,
            hardness: 0.5,
            flow: 1.0,
        });
        brushes.collect()
    }

    fn wrap(&self, line: LinePlan) -> RangePlan {
        RangePlan {
            range: self.spec,
            line,
            texel: self.texel,
        }
    }
}

impl RangePlan {
    /// The length of a piece of a ridge, in radians.
    pub(crate) fn piece(&self) -> f64 {
        self.mix(PIECE) * self.range.spacing
    }

    /// The number of a pair `[varied, even]` for the uniformity.
    fn mix(&self, [varied, even]: [f64; 2]) -> f64 {
        varied + (even - varied) * self.range.uniformity
    }

    /// The seed of the hashes of the pieces.
    pub(crate) fn seed(&self) -> u32 {
        self.range.seed ^ SALT_RANGE
    }

    /// The shift of a crest across the line for each radian along it.
    pub(crate) fn tilt(&self) -> f64 {
        let side = if self.hash(0, 0, SIDE) & 1 == 0 {
            1.0
        } else {
            -1.0
        };
        side * ECHELON * self.range.spacing / self.piece()
    }

    fn hash(&self, k: i32, j: i32, channel: u32) -> u32 {
        hash(k as u32, j as u32, channel, self.seed())
    }

    /// The shape of the range at a unit direction with a place on the line.
    pub(crate) fn form(&self, at: LinePoint, dir: V3) -> RangeForm {
        let (r, spacing) = (self.range.radius, self.range.spacing);
        let noise = |size: f64, salt: u32| noise3(scale(dir, 1.0 / size), self.seed() ^ salt);
        let between = |[low, high]: [f64; 2], v: f64| low + (high - low) * (0.5 + 0.5 * v);
        let varied = 1.0 - self.range.uniformity;
        let bend = BEND.map(|size| varied * size);
        let (narrow, saddle) = (varied * NARROW, varied * SADDLE);
        let wide = noise(BEND_SIZE[0] * spacing, SALT_BEND[0]);
        let fine = noise(BEND_SIZE[1] * spacing, SALT_BEND[1]);
        let [middle, width, high] = noise(FORM_SIZE * r, SALT_FORM[0]);
        let [outline, low, _] = noise(0.45 * FORM_SIZE * r, SALT_FORM[1]);

        // The range is narrower near an end of the line.
        let end = r * (TAPER_WIDTH + (1.0 - TAPER_WIDTH) * self.taper(at));
        let side = at.across - varied * CORE_MOVE * end * middle;
        let core = side.hypot(at.past) / (end * (1.0 + varied * CORE_CHANGE * width));
        let foot = at.across.hypot(at.past) / (end * between([1.0 - narrow, 1.0], outline));
        let inside = 1.0 - smoothstep(0.7, 1.0, foot);
        let core_part = inside * (1.0 - smoothstep(CORE_FLAT, CORE, core));
        let foot_part = 1.0 - smoothstep(0.0, 1.0, foot);
        let size = KNOB_SIZE * spacing;
        let coarse = smoothstep(KNOB_TEXELS[0], KNOB_TEXELS[1], size / self.texel);
        let knob = varied * KNOB * coarse * noise(size, SALT_KNOB)[0];
        let height = between([1.0 - varied * LOW, 1.0], (1.6 * high).clamp(-1.0, 1.0));
        RangeForm {
            u: at.u + spacing * (bend[0] * wide[1] + bend[1] * fine[1]),
            across: at.across + spacing * (bend[0] * wide[0] + bend[1] * fine[0]),
            side,
            core,
            envelope: height * (CORE_SHARE * core_part + (1.0 - CORE_SHARE) * foot_part),
            base: between([self.mix(BASE_LEAST), self.mix(BASE_MOST)], low),
            knob,
            crest: between(
                [1.0 - saddle, 1.0],
                (wide[2] + 0.6 * fine[2]).clamp(-1.0, 1.0),
            ),
        }
    }

    /// The start of piece `j` of ridge `k`, in radians along the line.
    fn start(&self, k: i32, j: i32) -> f64 {
        let phase = unit(self.hash(k, 0, PHASE));
        let jitter = self.mix(BREAK_JITTER) * (2.0 * unit(self.hash(k, j, BREAK)) - 1.0);
        (f64::from(j) + phase + jitter) * self.piece()
    }

    /// The center of piece `j` of ridge `k` across the line at `u`, and
    /// the effect of the piece along the line there, from 0 to 1.
    fn crest(&self, k: i32, j: i32, u: f64) -> (f64, f64) {
        let (spacing, piece) = (self.range.spacing, self.piece());
        let (b0, b1) = (self.start(k, j), self.start(k, j + 1));
        let o = OVERLAP * piece;
        let along = smoothstep(b0 - o, b0 + o, u) * (1.0 - smoothstep(b1 - o, b1 + o, u));
        let tilt = self.tilt();
        let shift = self.mix(SHIFT) * (2.0 * unit(self.hash(k, j, SHIFT_CHANNEL)) - 1.0);
        let center = spacing * (f64::from(k) + shift) + tilt * (u - 0.5 * (b0 + b1));
        (center, along)
    }

    /// The pieces near a place: ridge `k` and piece `j`. Each other piece
    /// has no effect there.
    fn pieces(&self, u: f64, across: f64) -> impl Iterator<Item = (i32, i32)> + '_ {
        let k0 = (across / self.range.spacing).round() as i32;
        (k0 - 2..=k0 + 2).flat_map(move |k| {
            let phase = unit(self.hash(k, 0, PHASE));
            let j0 = (u / self.piece() - phase).floor() as i32;
            (j0 - 1..=j0 + 1).map(move |j| (k, j))
        })
    }

    /// The ridges at a place on the line, from 0 between the ridges to 1 on
    /// the highest crests.
    #[doc(hidden)]
    pub fn ridge_part(&self, u: f64, across: f64) -> f64 {
        let low = self.mix(LOW_PIECE);
        let half = [self.mix(HALF_LEAST), self.mix(HALF_MOST)];
        let parts = self.pieces(u, across).map(|(k, j)| {
            let (center, along) = self.crest(k, j, u);
            let height = low + (1.0 - low) * unit(self.hash(k, j, HEIGHT));
            let half = half[0] + (half[1] - half[0]) * unit(self.hash(k, j, WIDTH));
            let half = half * self.range.spacing;
            height * along * bump((across - center).abs() / half)
        });
        parts.fold(0.0, f64::max)
    }

    /// The nearest ridge at a place on the line: the distance from its crest
    /// in ridge spacings, and the effect of its piece along the line, from 0
    /// to 1.
    pub(crate) fn sheet(&self, u: f64, across: f64) -> (f64, f64) {
        let pieces = self.pieces(u, across).map(|(k, j)| {
            let (center, along) = self.crest(k, j, u);
            ((across - center) / self.range.spacing, along)
        });
        let near = |(v, along): (f64, f64)| v.abs() + 0.8 * (1.0 - along);
        (pieces.min_by(|&a, &b| near(a).total_cmp(&near(b)))).unwrap_or((0.0, 0.0))
    }

    /// The part of the height near an end of the line, from 0 at the end to 1.
    pub(crate) fn taper(&self, at: LinePoint) -> f64 {
        smoothstep(0.0, TAPER * self.range.radius, at.end)
    }

    /// The new level of a texel with the level `start` from before the
    /// stroke, at a unit direction with a place on the line.
    pub(crate) fn level(&self, start: u16, at: LinePoint, dir: V3) -> u16 {
        let spec = &self.range;
        let form = self.form(at, dir);
        if form.envelope <= 0.0 {
            return start;
        }
        let part = form.crest * self.ridge_part(form.u, form.across);
        let ridges = form.base + (1.0 - form.base) * part;
        let change = spec.height * at.flow * self.taper(at) * form.envelope * ridges;
        let change = change * (1.0 + form.knob);
        let old = f64::from(start);
        let new = (old + (change + 0.5).floor()).clamp(0.0, 65535.0);
        spec.limits.apply(old, new) as u16
    }

    /// The level of the range at a unit direction, for a cell with the
    /// level `start` from before the stroke. Only a place on the line with
    /// a distance along it in `u` has a level.
    pub fn settled_level(&self, dir: V3, start: u16, u: Range<f64>) -> Option<u16> {
        match self.place(dir) {
            LinePlace::On(at) if u.contains(&at.u) => Some(self.level(start, at, dir)),
            _ => None,
        }
    }
}

/// One request of the erode steps of a range. The cells under the line of
/// the distances `u` take the levels of the range, and then
/// `RANGE_STEPS` erode steps lower them. `amount` is the erosion setting.
/// The result has the sum of the drops of the steps.
///
/// Call it for each part of the line that the plans cover, in the order of
/// the line, with cells that hold the ground from before the stroke.
pub fn erode_range(
    erosion: &mut Erosion,
    line: &RangeLine,
    u: Range<f64>,
    amount: f64,
) -> ErodeStep {
    let spec = line.spec();
    let plan = line.plan_between(u.clone());
    erosion.set_limits(spec.limits);
    erosion.lift(&line.brushes(u.clone()), |dir, start| {
        plan.settled_level(dir, start, u.clone())
    });
    let cell = match erosion.grid() {
        ErodeGrid::Global { size } => FRAC_PI_2 / size as f64,
        ErodeGrid::Window(window) => FRAC_PI_2 * window.cell as f64 / window.face_size as f64,
    };
    let cells = spec.radius / cell;
    // A slope with no valley erodes less with smaller cells, so the rate
    // grows with the number of cells in the radius.
    let rate = amount * RANGE_ERODE_RATE * (cells / 16.0).sqrt();
    erosion.steps_without_deposits(&line.erode_brushes(u), rate, RANGE_STEPS)
}

/// Raises the cells under the line of the distances `u` to the levels of the
/// range, as `erode_range` does, for the steps with particles after it. The
/// results are those of `Erosion::rise`.
pub(crate) fn raise_range(
    erosion: &mut Erosion,
    line: &RangeLine,
    u: Range<f64>,
    uneven: &Uneven,
) -> [ErodeStep; 2] {
    let plan = line.plan_between(u.clone());
    let mut steps = erosion.rise(uneven, |erosion| {
        erosion.lift(&line.brushes(u.clone()), |dir, start| {
            plan.settled_level(dir, start, u.clone())
        });
    });
    for step in &mut steps {
        step.set_rects(plan.rects);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::Heightmap;
    use crate::line::LINE_SPACING;
    use crate::math::lonlat_to_dir;

    const START: u16 = 10000;

    fn spec(radius: f64, spacing: f64) -> RangeSpec {
        RangeSpec {
            radius,
            height: 20000.0,
            spacing,
            uniformity: 0.0,
            seed: 7,
            limits: Limits::default(),
        }
    }

    /// A line along the equator from `from` to `to` degrees of longitude,
    /// with the point spacing of the app.
    fn straight(spec: RangeSpec, n: usize, from: f64, to: f64, flow: f64) -> RangeLine {
        let mut line = RangeLine::new(spec, n);
        for point in straight_points(line.spec().radius, from, to) {
            line.push(point, flow);
        }
        line
    }

    /// The points of a line along the equator with the point spacing of the
    /// app for a brush radius.
    fn straight_points(radius: f64, from: f64, to: f64) -> Vec<V3> {
        let step = (LINE_SPACING * radius).to_degrees();
        let count = ((to - from) / step).ceil() as usize;
        let lon = |i: usize| from + (to - from) * i as f64 / count as f64;
        (0..=count).map(|i| lonlat_to_dir(lon(i), 0.0)).collect()
    }

    /// A plan with no line, for the pattern of the ridges.
    fn pattern(spacing: f64, seed: u32) -> RangePlan {
        let spec = RangeSpec {
            seed,
            ..spec(0.4, spacing)
        };
        RangeLine::new(spec, 4096).plan(0)
    }

    /// Lays the whole line in one plan on flat ground. Returns the map and
    /// the plan.
    fn laid(line: &RangeLine, n: usize) -> (Heightmap, RangePlan) {
        let mut map = Heightmap::new(n, START);
        let plan = line.plan_between(0.0..line.length());
        map.begin_stroke();
        map.range(&plan);
        map.end_stroke();
        (map, plan)
    }

    /// The change of each texel of face 0 with a place on the line.
    fn changes(map: &Heightmap, plan: &RangePlan) -> Vec<(LinePoint, f64)> {
        let n = map.face_size();
        let mut out = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let level = map.get(0, x as i64, y as i64);
                let change = f64::from(level) - f64::from(START);
                match plan.place(map.texel_dir(0, x, y)) {
                    LinePlace::On(at) => out.push((at, change)),
                    _ => assert_eq!(change, 0.0, "{x} {y}"),
                }
            }
        }
        out
    }

    fn mean(values: impl Iterator<Item = f64>) -> f64 {
        let (sum, count) = values.fold((0.0, 0), |(s, c), v| (s + v, c + 1));
        assert!(count > 0);
        sum / f64::from(count)
    }

    /// The parts of the ridges on a grid of `rows` rows across the line and
    /// `columns` columns along it, with steps `du` and `da`. Row 0 is at
    /// `across0`.
    fn grid(
        plan: &RangePlan,
        (columns, du): (usize, f64),
        (rows, da, across0): (usize, f64, f64),
    ) -> Vec<Vec<f64>> {
        let row = |i: usize| {
            let across = across0 + i as f64 * da;
            (0..columns)
                .map(|j| plan.ridge_part(j as f64 * du, across))
                .collect()
        };
        (0..rows).map(row).collect()
    }

    /// The mean distance between two crests on lines across the stroke.
    fn crest_distance(plan: &RangePlan) -> f64 {
        let spacing = plan.range.spacing;
        let da = spacing / 32.0;
        let mut distances = Vec::new();
        for i in 0..200 {
            let u = i as f64 * 0.37 * spacing;
            let parts: Vec<f64> = (0..1280)
                .map(|j| plan.ridge_part(u, (j as f64 - 640.0) * da))
                .collect();
            let peaks: Vec<usize> = (1..parts.len() - 1)
                .filter(|&j| parts[j] > 0.3 && parts[j] > parts[j - 1] && parts[j] >= parts[j + 1])
                .collect();
            distances.extend(peaks.windows(2).map(|w| (w[1] - w[0]) as f64 * da));
        }
        mean(distances.into_iter())
    }

    #[test]
    fn the_spacing_sets_the_mean_distance_between_ridges() {
        for spacing in [0.03, 0.06] {
            let distance = crest_distance(&pattern(spacing, 7));
            assert!(
                (distance / spacing - 1.0).abs() < 0.25,
                "{spacing} {distance}"
            );
        }
    }

    #[test]
    fn the_lowest_spacing_keeps_ridges_apart() {
        let n = 4096;
        let lowest = min_range_spacing(n);
        assert_eq!(lowest, MIN_SPACING * FRAC_PI_2 / n as f64);
        let kept = |spacing| RangeLine::new(spec(0.4, spacing), n).spec().spacing;
        assert_eq!(kept(lowest), lowest);
        assert_eq!(kept(0.5 * lowest), lowest);
        let distance = crest_distance(&pattern(lowest, 7));
        assert!((distance / lowest - 1.0).abs() < 0.25, "{distance}");
    }

    #[test]
    fn another_seed_gives_another_pattern() {
        let spacing = 0.04;
        let size = ((400, spacing / 4.0), (40, spacing / 4.0, -5.0 * spacing));
        let a = grid(&pattern(spacing, 7), size.0, size.1);
        assert!(a == grid(&pattern(spacing, 7), size.0, size.1));
        let b = grid(&pattern(spacing, 8), size.0, size.1);
        let pairs = a.iter().flatten().zip(b.iter().flatten());
        let total = pairs.clone().count();
        let changed = pairs.filter(|(a, b)| (*a - *b).abs() > 0.05).count();
        assert!(changed * 10 > total * 3, "{changed} of {total}");
    }

    #[test]
    fn an_even_range_has_one_outline_and_straight_ridges() {
        let spec = RangeSpec {
            uniformity: 1.0,
            ..spec(0.12, 0.04)
        };
        let line = straight(spec, 256, -20.0, 20.0, 1.0);
        let plan = line.plan_between(0.0..line.length());
        for (lon, lat) in [(-5.0, 2.0), (0.0, 2.0), (4.0, 2.0)] {
            let dir = lonlat_to_dir(lon, lat);
            let LinePlace::On(at) = plan.place(dir) else {
                panic!("{lon} is not on the line");
            };
            let form = plan.form(at, dir);
            assert_eq!((form.u, form.across), (at.u, at.across));
            let d = at.across.abs() / plan.range.radius;
            let core = 1.0 - smoothstep(CORE_FLAT, CORE, d);
            let foot = 1.0 - smoothstep(0.0, 1.0, d);
            let envelope = CORE_SHARE * core + (1.0 - CORE_SHARE) * foot;
            assert!((form.envelope - envelope).abs() < 1e-9, "{lon}");
        }
    }

    #[test]
    fn the_radius_sets_the_width_and_the_strength_and_flow_set_the_height() {
        let n = 256;
        let step = FRAC_PI_2 / n as f64;
        // The largest distance of a changed texel from the line, and the
        // largest change.
        let run = |radius: f64, height: f64, flow: f64| {
            let spec = RangeSpec {
                height,
                ..spec(radius, 0.04)
            };
            let line = straight(spec, n, -25.0, 25.0, flow);
            let (map, plan) = laid(&line, n);
            let mut width: f64 = 0.0;
            let mut top: f64 = 0.0;
            for (at, change) in changes(&map, &plan) {
                let distance = at.across.hypot(at.past);
                if change != 0.0 {
                    assert!(distance <= radius + step, "{radius} {distance}");
                    width = width.max(distance);
                }
                top = top.max(change);
            }
            (width, top)
        };
        let (narrow, high) = run(0.08, 20000.0, 1.0);
        let (wide, _) = run(0.16, 20000.0, 1.0);
        assert!(wide > 1.5 * narrow, "{narrow} {wide}");
        let (_, half_flow) = run(0.08, 20000.0, 0.5);
        let (_, half_height) = run(0.08, 10000.0, 1.0);
        for half in [half_flow, half_height] {
            assert!((half / high - 0.5).abs() < 0.01, "{high} {half}");
        }
    }
}
