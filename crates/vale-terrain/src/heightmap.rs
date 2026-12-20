//! The tile store and the brush.
//!
//! Each face splits into square tiles. A tile takes memory from the first
//! change of one of its texels. Each other tile reads as the base level.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
use std::sync::Arc;

use crate::abyssal::AbyssalPlan;
use crate::bands::Bands;
use crate::basin::BasinCut;
use crate::channel::{
    ChannelCut, ChannelLines, ChannelShape, REFERENCE_AREA_KM2, SMALLEST_STEP, channel_size,
    smoothstep,
};
use crate::cube::{Elevation, FACES, face_dir, face_of, unwarp, warp};
use crate::erode::ErodeStep;
use crate::flow::{ChannelMap, ChannelWindow};
use crate::line::{LinePlace, LinePlan, LinePoint};
use crate::margin::MarginPlan;
use crate::math::{V3, add, angle, cross, dot, length, normalize, scale};
use crate::range::RangePlan;
use crate::ridge::RidgePlan;
use crate::scarp::ScarpPlan;
use crate::seamount::{SeamountPlan, Volcano};
use crate::trench::TrenchPlan;

mod noise;
mod storage;

pub use noise::{
    COAST_DETAIL, COAST_EDGE, COAST_GAIN, COAST_OCTAVES, COAST_SPREAD, FJORD_HALO, FJORD_HEAD,
    FJORD_ISLANDS, FJORD_WALL, FJORD_WALL_OCTAVES, FJORD_WALL_SCALE, NOISE_OCTAVES, NOISE_RELIEF_M,
    SHAPE_BEND, talus_levels,
};
use noise::{
    COVERAGE_BAND, COVERAGE_REACH, COVERAGE_SAMPLES, SMALL_BRUSH, SMALL_BRUSH_SAMPLES, lines_at,
    push_offset, texel_index, warp_offset,
};
#[cfg(test)]
use noise::{WARP_MARGIN, coast_level, noise_octaves};
pub(crate) use noise::{
    brush_rect, coast_gain, coast_target, falloff, fractal, fractal_with, hash, inlet_curves,
    mode_octaves, noise_relief, noise3, shape_level, terrace_level,
};
#[cfg(feature = "gpu")]
pub(crate) use noise::{grain_axis, inlet_ring};

/// The side of a tile, in texels.
pub const TILE_SIZE: usize = 256;

/// The largest brush radius, in radians. The face test in `stamp` needs it.
pub const MAX_BRUSH_RADIUS: f64 = 0.3;

/// The default limit of the memory of the undo and redo steps, in bytes.
pub const UNDO_MEMORY_LIMIT: usize = 256 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Raise,
    Lower,
    Smooth,
    Flatten,
    /// Paints toward `Stamp::level`, as a paint brush does. `Stamp::strength`
    /// is the opacity, from 0 to 1. In one stroke, a texel moves toward its
    /// level at the start of the stroke plus the opacity times the change to
    /// `Stamp::level`, and it does not go past that level. A hard stamp with
    /// full flow and full opacity sets `Stamp::level`. With no open stroke,
    /// each stamp is a stroke.
    Paint,
    /// Pulls each texel toward the nearest step level. The step levels are
    /// sea level and each multiple of `Stamp::level` above and below it. A
    /// texel does not cross sea level, and a texel below sea level stays
    /// below it.
    Terrace,
    /// Moves each texel toward a curve between the lowest level and the
    /// highest level near it. The texels near it are a grid of 9 by 9 that
    /// reaches half the brush radius on each side. `shape_level` gives the
    /// curve. `Stamp::strength` is the shape,
    /// from -1 for old land to 1 for young land. Toward old land, the curve
    /// raises the middle of each slope, and toward young land, it lowers it.
    /// The lowest texel and the highest texel stay. A texel does not cross
    /// sea level.
    Shape,
    /// Cuts a channel along each river of the channel lines, with the width
    /// and the floodplain of `Stamp::channel`. The bed of a channel is
    /// `Stamp::strength` below the floodplain level for the largest rivers,
    /// and a quarter of that for the smallest. The ground beside a large
    /// river on a low slope goes down to the floodplain level. The mode only
    /// lowers the ground, and land does not go below sea level.
    Carve,
    /// Raises the land by an amount that grows with the distance from the
    /// nearest river of the channel map, up to `RIDGE_REACH`. The ground on a
    /// river and the sea floor do not change.
    Ridge,
    /// Raises the ground toward the fill level of the channel map. That
    /// level is the rim of a pit, or a level between the bed and the banks
    /// of a river. Ground at or above the level and the sea floor do not
    /// change.
    Deposit,
    /// The mode of the erode brush. A stamp of this mode changes nothing.
    /// `Heightmap::erode` makes the change.
    Erode,
    /// Moves ground from a texel to each lower neighbor where the slope
    /// between them is more than `Stamp::talus`. The sum of the levels stays.
    Weather,
    /// Raises the ground as `Raise` does. The app also runs erode steps and
    /// weather stamps under the brush.
    Uplift,
    /// Moves the ground sideways. Each texel takes the level of the ground at
    /// an offset place, and a noise of the direction of the texel gives the
    /// offset. Each new level is between the lowest level and the highest
    /// level under the brush.
    Warp,
    /// The mode of the ocean ridge brush. A stamp of this mode changes
    /// nothing. `Heightmap::ridge` makes the change.
    OceanRidge,
    /// The mode of the range brush. A stamp of this mode changes nothing.
    /// `Heightmap::range` makes the change.
    Range,
    /// The mode of the mountains brush. A stamp of this mode changes
    /// nothing. `Heightmap::mountain_changes_over` makes the change.
    Mountains,
    /// The mode of the island brush. A stamp of this mode changes nothing.
    /// `Heightmap::island` makes the change.
    Island,
    /// The mode of the compress brush. A stamp of this mode changes
    /// nothing. `Heightmap::compress` makes the change.
    Compress,
    /// Moves the ground in the direction of `Stamp::motion`. Each texel takes
    /// the level of the ground behind it, at the motion times the effect of
    /// the brush. Each new level is between the lowest level and the highest
    /// level under the brush.
    Push,
    /// Adds fractal noise of the direction of each texel, times the effect
    /// of the brush. The noise rises by `Stamp::strength` at most and drops
    /// by `Stamp::lower` at most. `Stamp::ridged` and `Stamp::relief` set its
    /// shape.
    Noise,
    /// The mode of the basin brush. A stamp of this mode changes nothing.
    /// `Heightmap::basin` makes the change.
    Basin,
    /// The mode of the seamounts brush. A stamp of this mode changes
    /// nothing. `Heightmap::seamounts` makes the change.
    Seamounts,
    /// The mode of the abyssal hills brush. A stamp of this mode changes
    /// nothing. `Heightmap::abyssal` makes the change.
    AbyssalHills,
    /// The mode of the margin brush. A stamp of this mode changes nothing.
    /// `Heightmap::margin` makes the change.
    Margin,
    /// The mode of the hotspot track brush. A stamp of this mode changes
    /// nothing. `Heightmap::hotspot` makes the change.
    Hotspot,
    /// The mode of the island chain brush. A stamp of this mode changes
    /// nothing. `Heightmap::island_chain` makes the change.
    IslandChain,
    /// The mode of the plateau brush. A stamp of this mode changes nothing.
    /// `Heightmap::plateau` makes the change.
    Plateau,
    /// The mode of the trench brush. A stamp of this mode changes nothing.
    /// `Heightmap::trench` makes the change.
    Trench,
    /// The mode of the scarp brush. A stamp of this mode changes nothing.
    /// `Heightmap::scarp` makes the change.
    Scarp,
    /// Moves the shore by fractal noise, so the coast gets bays, capes, and
    /// small islands. The noise is that of the noise mode. The new shore is
    /// on ground up to `Stamp::strength` below sea level, which becomes land,
    /// or up to `Stamp::lower` above it, which becomes sea. Only ground near
    /// the new shore changes, so the land behind
    /// the coast and the deep sea floor stay. In one stroke, a texel moves
    /// toward its target from its level at the start of the stroke, so a held
    /// stroke does not add up. `Stamp::inlet`
    /// can cut inlets along the rivers of the channel map, where the noise
    /// fades. The rivers are those at the start of the stroke.
    Coastline,
}

/// The elevation limits of a stamp, in 16-bit steps. A stamp changes only
/// the texels from the floor to the ceiling, and it does not move them past
/// a limit. A texel below the floor or above the ceiling does not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub floor: u16,
    pub ceiling: u16,
}

impl Default for Limits {
    /// Limits with no effect.
    fn default() -> Limits {
        Limits {
            floor: 0,
            ceiling: 65535,
        }
    }
}

impl Limits {
    /// Whether a texel at `level` can change.
    pub fn holds(self, level: f64) -> bool {
        f64::from(self.floor) <= level && level <= f64::from(self.ceiling)
    }

    /// The level of a texel after a change from `old` to `new`.
    pub fn apply(self, old: f64, new: f64) -> f64 {
        if !self.holds(old) {
            old
        } else if new < old {
            new.max(f64::from(self.floor))
        } else {
            new.min(f64::from(self.ceiling))
        }
    }

    /// The largest number of levels that one pair of a weather stamp moves
    /// from a texel at `high` to a texel at `low`. A texel is in 4 pairs at
    /// most, so the sum of its moves does not cross a limit. A pair with a
    /// texel outside the limits does not move.
    fn pair_room(self, high: f64, low: f64) -> f64 {
        if !self.holds(high) || !self.holds(low) {
            return 0.0;
        }
        let down = high - f64::from(self.floor);
        let up = f64::from(self.ceiling) - low;
        (down.min(up) * 0.25).floor()
    }
}

/// One touch of the brush on the sphere.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    /// The brush center, a unit vector.
    pub center: V3,
    /// The brush radius as an angle, in radians.
    pub radius: f64,
    /// The part of the radius with full effect, from 0 to 1.
    pub hardness: f64,
    /// The effect at the center, from 0 to 1. Pressure sets this value.
    pub flow: f64,
    pub mode: Mode,
    /// The target of the flatten mode and the paint mode. In the terrace
    /// mode, the height between two step levels, in 16-bit steps.
    pub level: u16,
    /// The largest change of the raise and lower modes, in 16-bit steps. In
    /// the noise mode, the largest rise. In the warp mode, the largest offset
    /// as an angle, in radians. In the shape mode, the shape from -1 to 1.
    /// `stamp_plan` changes it to the bend of the curve, `SHAPE_BEND` to the
    /// power of the shape. In the paint mode, the opacity from 0 to 1.
    pub strength: f64,
    /// The largest drop of the noise mode, in 16-bit steps.
    pub lower: f64,
    /// The steepest slope that the weather mode leaves, in 16-bit steps for
    /// each texel step. `talus_levels` gives it for an angle.
    pub talus: f64,
    /// The size of the features of the noise of the warp mode, or of the
    /// largest features of the noise mode, as an angle in radians.
    pub scale: f64,
    /// The seed of the noise of the warp mode and the noise mode.
    pub seed: u32,
    /// The move of the pen to this stamp from the stamp before it, in the
    /// push mode. It is square to the center, and its length is the angle in
    /// radians.
    pub motion: V3,
    /// Whether the noise mode folds each octave of its noise at zero, which
    /// gives sharp crests.
    pub ridged: bool,
    /// Whether the noise mode turns its ridged noise upside down, which gives
    /// sharp valleys. The soft noise does not change.
    pub invert: bool,
    /// How much the noise of the noise mode grows with the height of the
    /// ground above sea level, from 0 to 1. At 1, the noise is zero at sea
    /// level and full at `NOISE_RELIEF_M` above it. In the coastline mode,
    /// the weight of each octave as a part of the octave before it, within
    /// `COAST_DETAIL`, or 0 for `COAST_GAIN`.
    pub relief: f64,
    /// The grain of the noise mode. The features of the noise are `1 + grain`
    /// times longer along the great circle of `motion` than across it. With
    /// zero grain or zero motion, the noise has no direction.
    pub grain: f64,
    /// The width and the floodplain of the channels of the carve mode.
    pub channel: ChannelShape,
    /// The inlets of the coastline mode.
    pub inlet: Inlet,
    pub limits: Limits,
}

/// The kind of the inlets of the coastline mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InletKind {
    #[default]
    None,
    /// The sea floods the lower part of each river valley, with a V-shaped
    /// cross-section.
    Ria,
    /// A deep U-shaped trough goes up each river valley, through high land.
    Fjord,
}

/// The inlets of the coastline mode along the rivers of the channel map.
/// The width of an inlet grows with the fourth root of the drained area,
/// from `INLET_LEAST_WIDTH` times `width`. The depth and the reach grow with
/// `channel_size`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inlet {
    pub kind: InletKind,
    /// The width of the inlet of a river that drains `INLET_REFERENCE_KM2`,
    /// in radians.
    pub width: f64,
    /// The depth below sea level at the mouth of the largest river, in
    /// 16-bit steps.
    pub depth: f64,
    /// The height of the largest river above sea level where its inlet
    /// ends, in 16-bit steps.
    pub reach: f64,
}

/// The drained area where an inlet has the width of `Inlet::width`, in
/// square kilometers.
pub const INLET_REFERENCE_KM2: f64 = 1.0e5;

/// The width of the inlet of the smallest river, as a part of
/// `Inlet::width`.
pub const INLET_LEAST_WIDTH: f64 = 0.3;

/// The default width of a ria, in kilometers.
pub const RIA_WIDTH_KM: f64 = 3.0;

/// The default depth of a ria, in meters.
pub const RIA_DEPTH_M: f64 = 60.0;

/// The default reach of a ria, in meters.
pub const RIA_REACH_M: f64 = 300.0;

/// The default width of a fjord, in kilometers.
pub const FJORD_WIDTH_KM: f64 = 12.0;

/// The default depth of a fjord, in meters.
pub const FJORD_DEPTH_M: f64 = 400.0;

/// The default reach of a fjord, in meters.
pub const FJORD_REACH_M: f64 = 2500.0;

impl Inlet {
    /// Inlets of a kind on a world with a radius of `world_km`.
    pub fn new(
        kind: InletKind,
        width_km: f64,
        depth_m: f64,
        reach_m: f64,
        world_km: f64,
        elevation: Elevation,
    ) -> Inlet {
        let level = elevation.meters_per_level();
        Inlet {
            kind,
            width: width_km / world_km,
            depth: depth_m / level,
            reach: reach_m / level,
        }
    }

    /// The inlets of a kind with the default settings.
    pub fn defaults(kind: InletKind, world_km: f64, elevation: Elevation) -> Inlet {
        let (width, depth, reach) = match kind {
            InletKind::None => return Inlet::default(),
            InletKind::Ria => (RIA_WIDTH_KM, RIA_DEPTH_M, RIA_REACH_M),
            InletKind::Fjord => (FJORD_WIDTH_KM, FJORD_DEPTH_M, FJORD_REACH_M),
        };
        Inlet::new(kind, width, depth, reach, world_km, elevation)
    }
}

/// The effect of one stamp at each place on one face.
struct Falloff {
    /// The brush center along the face axis and along the two face
    /// coordinates.
    center: [f64; 3],
    radius: f64,
    cos_radius: f64,
    hardness: f64,
    flow: f64,
    /// The number of texels along one side of the face.
    n: usize,
    /// The falloff band is narrower than `COVERAGE_BAND` texels.
    fine: bool,
    /// The number of samples along each side of a texel.
    samples: usize,
}

impl Falloff {
    fn new(face: usize, stamp: &Stamp, n: usize) -> Falloff {
        let axis = face / 2;
        let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
        let c = stamp.center;
        let hardness = stamp.hardness.clamp(0.0, 0.999);
        let texel = FRAC_PI_2 / n as f64;
        Falloff {
            center: [c[axis] * sign, c[(axis + 1) % 3], c[(axis + 2) % 3]],
            radius: stamp.radius,
            cos_radius: stamp.radius.cos(),
            hardness,
            flow: stamp.flow,
            n,
            fine: (1.0 - hardness) * stamp.radius < COVERAGE_BAND * texel,
            samples: if stamp.radius < SMALL_BRUSH * texel {
                SMALL_BRUSH_SAMPLES
            } else {
                COVERAGE_SAMPLES
            },
        }
    }

    /// The cosine of the angle from the brush center to a flat face
    /// coordinate.
    fn cos_angle(&self, fu: f64, fv: f64) -> f64 {
        let [cn, cu, cv] = self.center;
        (cn + fu * cu + fv * cv) / (1.0 + fu * fu + fv * fv).sqrt()
    }

    /// The effect at a flat face coordinate, or `None` outside the brush
    /// circle.
    fn amount(&self, fu: f64, fv: f64) -> Option<f64> {
        let cos_angle = self.cos_angle(fu, fv);
        if cos_angle <= self.cos_radius {
            return None;
        }
        let k = cos_angle.min(1.0).acos() / self.radius;
        Some(falloff(k, self.hardness) * self.flow)
    }

    /// The effect at texel `(x, y)`, or `None` where the brush does not
    /// cover the texel. `flat` holds the flat face coordinate of each texel
    /// center.
    fn texel(&self, x: usize, y: usize, flat: &[f64]) -> Option<f64> {
        let (fu, fv) = (flat[x], flat[y]);
        if !self.fine {
            return self.amount(fu, fv);
        }
        let angle = self.cos_angle(fu, fv).clamp(-1.0, 1.0).acos();
        let reach = COVERAGE_REACH * FRAC_PI_2 / self.n as f64;
        if angle + reach <= self.hardness * self.radius {
            return Some(self.flow);
        }
        if angle - reach >= self.radius {
            return None;
        }
        let (n, k) = (self.n as f64, self.samples);
        let at =
            |i: usize, s: usize| unwarp((i as f64 + (s as f64 + 0.5) / k as f64) / n * 2.0 - 1.0);
        let mut us = [0.0; SMALL_BRUSH_SAMPLES];
        let mut vs = [0.0; SMALL_BRUSH_SAMPLES];
        for s in 0..k {
            (us[s], vs[s]) = (at(x, s), at(y, s));
        }
        let mut sum = 0.0;
        for &v in &vs[..k] {
            for &u in &us[..k] {
                let cos_angle = self.cos_angle(u, v);
                if cos_angle > self.cos_radius {
                    sum += falloff(cos_angle.min(1.0).acos() / self.radius, self.hardness);
                }
            }
        }
        (sum > 0.0).then(|| sum / (k * k) as f64 * self.flow)
    }
}

/// A rectangle of texels on one face. `x1` and `y1` are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexelRect {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl TexelRect {
    pub(crate) fn union(self, o: TexelRect) -> TexelRect {
        TexelRect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// The smallest rectangle of reduced texels that covers this rectangle.
    /// A reduced texel covers `factor` by `factor` texels.
    pub fn reduced(self, factor: usize) -> TexelRect {
        TexelRect {
            x0: self.x0 / factor,
            y0: self.y0 / factor,
            x1: self.x1.div_ceil(factor),
            y1: self.y1.div_ceil(factor),
        }
    }
}

/// The texels that one stamp can touch.
#[derive(Clone, Copy, Debug)]
pub struct StampPlan {
    /// The stamp, with the radius inside the limits of the brush.
    pub stamp: Stamp,
    /// The rectangle of each face that the brush circle can touch.
    pub rects: [Option<TexelRect>; FACES],
    /// The distance from a texel to the neighbors that the smooth mode reads,
    /// in texels.
    pub reach: usize,
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
}

/// The texels of one tile. A snapshot shares it, and the first write after
/// that makes a copy.
type Tile = Arc<[u16]>;

/// The `inlet_curves` of each bin, by the address of the lines and the bin,
/// for the inlets and the reference area of `key`.
#[derive(Clone, Debug, Default)]
struct InletNear {
    key: Option<(Inlet, f64)>,
    lists: HashMap<(usize, usize), Vec<u32>>,
}

/// The channel map and the window of small rivers.
type Rivers = (Option<Arc<ChannelMap>>, Option<Arc<ChannelWindow>>);

/// The most rectangles that `Heightmap::take_dirty_parts` gives for one
/// face.
const MAX_DIRTY_PARTS: usize = 256;

fn no_parts() -> [Option<Vec<TexelRect>>; FACES] {
    std::array::from_fn(|_| Some(Vec::new()))
}

/// How `Heightmap::set_range` treats the levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RangeMode {
    /// Each texel keeps its elevation in meters, and the levels change. A
    /// texel out of the new range gets the nearest end.
    #[default]
    Keep,
    /// The depths scale from the old lowest elevation to the new one, and
    /// the heights scale from the old highest elevation to the new one. The
    /// coast stays at 0 m. If a range does not hold sea level, the
    /// elevations move with the whole range.
    Stretch,
}

/// The elevation `m` of the range `old` in the range `new` with
/// `RangeMode::Stretch`.
fn stretch(old: Elevation, new: Elevation, m: f64) -> f64 {
    crate::bands::stretched((old.min, old.max), (new.min, new.max), m)
}

/// One undo or redo step: the base level and the tiles that one stroke
/// changed. An undo step holds them from before the stroke, and a redo step
/// holds them from after it. A tile that had no memory is `None`.
struct Saved {
    base: u16,
    tiles: HashMap<usize, Option<Tile>>,
}

impl Saved {
    /// The memory of the tiles, in bytes.
    fn bytes(&self) -> usize {
        let texels: usize = self.tiles.values().flatten().map(|tile| tile.len()).sum();
        texels * size_of::<u16>()
    }
}

pub struct Heightmap {
    n: usize,
    tile: usize,
    /// The number of tiles along one side of a face.
    per_side: usize,
    /// The level of each texel in a tile that has no memory.
    base: u16,
    /// The tiles of all faces, face by face, in row order.
    tiles: Vec<Option<Tile>>,
    /// The flat face coordinate at each texel center.
    flat: Vec<f64>,
    dirty: [Option<TexelRect>; FACES],
    /// The rectangles that make up `dirty`, while they are few. `None`: the
    /// face has too many, and `dirty` is the change.
    dirty_parts: [Option<Vec<TexelRect>>; FACES],
    /// The base level or the full set of tiles is new.
    reset: bool,
    stroke: Option<Saved>,
    /// The undo steps, from the oldest to the newest.
    undo: VecDeque<Saved>,
    /// The redo steps. The last one is the next redo.
    redo: VecDeque<Saved>,
    undo_limit: usize,
    /// With `false`, no undo and redo steps are kept.
    keep_steps: bool,
    /// The tiles that changed after the last `clear_changes`.
    changed: BTreeSet<usize>,
    /// The base level changed after the last `clear_changes`.
    changed_all: bool,
    /// The rivers that the carve mode and the ridge mode follow.
    channels: Option<Arc<ChannelMap>>,
    /// The rivers of a part of the sphere at a small scale. The carve mode
    /// and the ridge mode follow them where the window has them.
    window: Option<Arc<ChannelWindow>>,
    /// The channel map and the window at the start of the stroke. The
    /// coastline mode reads them.
    stroke_rivers: Option<Rivers>,
    /// The `inlet_curves` of the bins of the stroke, for the inlets and the
    /// reference area of the channels of its coastline stamps.
    inlet_near: InletNear,
    /// The color stops of the preview.
    pub bands: Bands,
}

impl Heightmap {
    pub fn begin_stroke(&mut self) {
        self.stroke = Some(Saved {
            base: self.base,
            tiles: HashMap::new(),
        });
        self.stroke_rivers = Some((self.channels.clone(), self.window.clone()));
        self.inlet_near = InletNear::default();
    }

    /// The face and the texel next to a texel, where `x` and `y` can be one
    /// texel past the face edge.
    fn neighbor(&self, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
        let n = self.n as i64;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            return (face, x as usize, y as usize);
        }
        let flat = |i: i64| unwarp((i as f64 + 0.5) / self.n as f64 * 2.0 - 1.0);
        self.texel_of(face_dir(face, flat(x), flat(y)))
    }

    /// Lifts the land that the open stroke took below sea level, where that
    /// new water does not join water from before the stroke, to sea level.
    /// Water from before the stroke is each texel below sea level at the
    /// start of the stroke that is still below it, and new water joins it
    /// along a chain of texels below sea level, each next to the one before
    /// it along a row or a column. The search runs on the tiles that the
    /// stroke changed and the tiles next to them. A lifted texel ends at or
    /// below its level at the start of the stroke, so it stays inside the
    /// limits of the stroke. Returns the rectangles that changed. Outside a
    /// stroke, nothing changes.
    pub fn fill_coast_holes(&mut self) -> Vec<(usize, TexelRect)> {
        let Some(saved) = &self.stroke else {
            return Vec::new();
        };
        let Ok(sea) = u16::try_from(self.elevation().sea_level()) else {
            return Vec::new();
        };
        let (t, n) = (self.tile, self.n as i64);
        let changed: Vec<usize> = {
            let mut list: Vec<usize> = saved.tiles.keys().copied().collect();
            list.sort_unstable();
            list
        };
        if changed.is_empty() {
            return Vec::new();
        }
        // The tiles of the search: the changed tiles and the tiles next to
        // them, also across a face edge.
        let mut slots: HashMap<usize, usize> = HashMap::new();
        let mut region = Vec::new();
        for &index in &changed {
            let (face, rect) = self.tile_rect(index);
            let middle = |a: usize, b: usize| ((a + b) / 2) as i64;
            let (cx, cy) = (middle(rect.x0, rect.x1), middle(rect.y0, rect.y1));
            for j in -1..=1i64 {
                for i in -1..=1i64 {
                    let (x, y) = (cx + i * t as i64, cy + j * t as i64);
                    let clamp = |c: i64| c.clamp(-1, n);
                    let (f, x, y) = self.neighbor(face, clamp(x), clamp(y));
                    let tile = self.tile_index(f, x, y);
                    slots.entry(tile).or_insert_with(|| {
                        region.push(tile);
                        region.len() - 1
                    });
                }
            }
        }
        // The level of a texel at the start of the stroke.
        let start = |index: usize, offset: usize| match saved.tiles.get(&index) {
            Some(tile) => tile.as_ref().map_or(saved.base, |tile| tile[offset]),
            None => self.tiles[index]
                .as_ref()
                .map_or(self.base, |tile| tile[offset]),
        };
        let now = |index: usize, offset: usize| {
            self.tiles[index]
                .as_ref()
                .map_or(self.base, |tile| tile[offset])
        };
        // The water from before the stroke, then each texel below sea level
        // that it reaches.
        let mut reached = vec![false; region.len() * t * t];
        let mut queue = Vec::new();
        for (slot, &index) in region.iter().enumerate() {
            let (face, rect) = self.tile_rect(index);
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let offset = self.offset(x, y);
                    if start(index, offset) < sea && now(index, offset) < sea {
                        reached[slot * t * t + offset] = true;
                        queue.push((face, x, y));
                    }
                }
            }
        }
        while let Some((face, x, y)) = queue.pop() {
            let (x, y) = (x as i64, y as i64);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (f, nx, ny) = self.neighbor(face, x + dx, y + dy);
                let index = self.tile_index(f, nx, ny);
                let Some(&slot) = slots.get(&index) else {
                    continue;
                };
                let offset = self.offset(nx, ny);
                let at = slot * t * t + offset;
                if !reached[at] && now(index, offset) < sea {
                    reached[at] = true;
                    queue.push((f, nx, ny));
                }
            }
        }
        // Only a changed tile can have land that went below sea level.
        let mut lifts = Vec::new();
        for &index in &changed {
            let slot = slots[&index];
            let (face, rect) = self.tile_rect(index);
            let mut part: Option<TexelRect> = None;
            let mut offsets = Vec::new();
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let offset = self.offset(x, y);
                    let hole = now(index, offset) < sea
                        && start(index, offset) >= sea
                        && !reached[slot * t * t + offset];
                    if hole {
                        offsets.push(offset);
                        let one = TexelRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        };
                        part = Some(part.map_or(one, |p| p.union(one)));
                    }
                }
            }
            if let Some(part) = part {
                lifts.push((index, face, part, offsets));
            }
        }
        let base = self.base;
        let mut rects = Vec::new();
        for (index, face, part, offsets) in lifts {
            let tile = &mut self.tiles[index];
            save_tile(&mut self.stroke, &mut self.changed, index, tile);
            let texels = Arc::make_mut(tile.get_or_insert_with(|| vec![base; t * t].into()));
            for offset in offsets {
                texels[offset] = sea;
            }
            self.mark_dirty(face, part);
            rects.push((face, part));
        }
        rects
    }

    /// Ends the stroke. Returns `true` if the stroke changed the heightmap.
    pub fn end_stroke(&mut self) -> bool {
        self.stroke_rivers = None;
        self.inlet_near = InletNear::default();
        match self.stroke.take() {
            Some(saved) if !saved.tiles.is_empty() => {
                self.push_undo(saved);
                true
            }
            _ => false,
        }
    }

    /// Ends the stroke and puts back the tiles from before it. The undo and
    /// redo steps stay as they are.
    pub fn cancel_stroke(&mut self) {
        self.stroke_rivers = None;
        self.inlet_near = InletNear::default();
        if let Some(mut saved) = self.stroke.take() {
            self.swap(&mut saved);
        }
    }

    /// Adds an undo step. The redo steps are no longer valid.
    fn push_undo(&mut self, saved: Saved) {
        if !self.keep_steps {
            return;
        }
        self.redo.clear();
        self.undo.push_back(saved);
        self.trim();
    }

    /// Removes steps until the memory is inside the limit. The oldest undo
    /// steps go first. The redo steps go after them, and the next redo goes
    /// last.
    fn trim(&mut self) {
        let mut bytes = self.undo_memory_bytes();
        while bytes > self.undo_limit {
            let Some(step) = self.undo.pop_front().or_else(|| self.redo.pop_front()) else {
                break;
            };
            bytes -= step.bytes();
        }
    }

    /// The memory of the undo and redo steps, in bytes.
    pub fn undo_memory_bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(Saved::bytes).sum()
    }

    /// The limit of the memory of the undo and redo steps, in bytes.
    pub fn undo_memory_limit(&self) -> usize {
        self.undo_limit
    }

    /// With `false`, the heightmap keeps no undo and redo steps, and the
    /// steps that it has go. Use this if a project file keeps the steps. A
    /// stroke can still be cancelled.
    pub fn set_undo_steps(&mut self, keep: bool) {
        self.keep_steps = keep;
        if !keep {
            self.undo.clear();
            self.redo.clear();
        }
    }

    /// Sets the limit of the memory of the undo and redo steps. A step that
    /// is larger than the limit is not kept.
    pub fn set_undo_memory_limit(&mut self, bytes: usize) {
        self.undo_limit = bytes;
        self.trim();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Puts back the tiles from before the last stroke.
    pub fn undo(&mut self) -> bool {
        let Some(mut step) = self.undo.pop_back() else {
            return false;
        };
        self.swap(&mut step);
        self.redo.push_back(step);
        self.trim();
        true
    }

    /// Puts back the tiles from after the last stroke that `undo` took away.
    pub fn redo(&mut self) -> bool {
        let Some(mut step) = self.redo.pop_back() else {
            return false;
        };
        self.swap(&mut step);
        self.undo.push_back(step);
        self.trim();
        true
    }

    /// Exchanges the base level and the tiles of a step with the heightmap.
    fn swap(&mut self, step: &mut Saved) {
        if step.base != self.base {
            std::mem::swap(&mut self.base, &mut step.base);
            self.mark_all_dirty();
            self.reset = true;
            self.changed_all = true;
        }
        for (&index, tile) in &mut step.tiles {
            std::mem::swap(&mut self.tiles[index], tile);
            self.changed.insert(index);
            let (face, rect) = self.tile_rect(index);
            self.mark_dirty(face, rect);
        }
    }

    /// The texels that a stamp can touch.
    pub fn stamp_plan(&self, stamp: &Stamp) -> StampPlan {
        let radius = stamp.radius.clamp(1e-6, MAX_BRUSH_RADIUS);
        // The shader works with 32-bit numbers. A slope minus a multiple of
        // 1/16 is exact there. No slope is more than 65535.
        let talus = ((stamp.talus * 16.0).round() / 16.0).clamp(0.0, 65536.0);
        let step = FRAC_PI_2 / self.n as f64;
        let (strength, scale) = if matches!(stamp.mode, Mode::Warp | Mode::Noise | Mode::Coastline)
        {
            // The noise changes too fast for the texels below 2 texel steps.
            // The shader gets the same 32-bit feature size.
            let scale = f64::from(stamp.scale.max(2.0 * step) as f32);
            let strength = match stamp.mode {
                Mode::Warp => stamp.strength.clamp(0.0, radius),
                _ => stamp.strength,
            };
            (strength, scale)
        } else if stamp.mode == Mode::Paint {
            // The shader gets the same 32-bit opacity.
            let opacity = stamp.strength.clamp(0.0, 1.0) as f32;
            (f64::from(opacity), stamp.scale)
        } else if stamp.mode == Mode::Shape {
            // The shader gets the same 32-bit bend.
            let bend = SHAPE_BEND.powf(stamp.strength.clamp(-1.0, 1.0));
            (f64::from(bend as f32), stamp.scale)
        } else {
            (stamp.strength, stamp.scale)
        };
        // The shape mode reads the texels in half the radius.
        let reach = if stamp.mode == Mode::Shape { 0.5 } else { 0.25 };
        // The shader gets the same 32-bit inlets.
        let round = |v: f64| f64::from(v as f32);
        let inlet = Inlet {
            width: round(stamp.inlet.width),
            depth: round(stamp.inlet.depth),
            reach: round(stamp.inlet.reach),
            ..stamp.inlet
        };
        // The relief of a coastline stamp is the weight of each octave.
        let relief = match stamp.mode {
            Mode::Coastline => round(coast_gain(stamp)),
            _ => stamp.relief,
        };
        StampPlan {
            stamp: Stamp {
                radius,
                talus,
                strength,
                scale,
                relief,
                inlet,
                ..*stamp
            },
            rects: std::array::from_fn(|face| brush_rect(self.n, face, stamp.center, radius)),
            reach: ((radius / (FRAC_PI_2 / self.n as f64)) * reach).max(1.0) as usize,
            elevation: self.elevation(),
        }
    }

    /// Applies one stamp. Returns the number of texels that it visited.
    pub fn stamp(&mut self, stamp: &Stamp) -> usize {
        if matches!(
            stamp.mode,
            Mode::Erode
                | Mode::OceanRidge
                | Mode::Range
                | Mode::Mountains
                | Mode::Island
                | Mode::Compress
                | Mode::Basin
                | Mode::Seamounts
                | Mode::AbyssalHills
                | Mode::Margin
                | Mode::Hotspot
                | Mode::IslandChain
                | Mode::Plateau
                | Mode::Trench
                | Mode::Scarp
        ) {
            return 0;
        }
        let plan = self.stamp_plan(stamp);
        if matches!(stamp.mode, Mode::Warp | Mode::Push) {
            return self.offset_stamp(&plan);
        }
        let mut visited = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            if let Some(rect) = rect {
                visited += match plan.stamp.mode {
                    Mode::Weather => self.weather_face(face, rect, &plan.stamp),
                    _ => self.stamp_face(face, rect, &plan.stamp, plan.reach),
                };
                self.mark_dirty(face, rect);
            }
        }
        visited
    }

    fn stamp_face(&mut self, face: usize, rect: TexelRect, stamp: &Stamp, reach: usize) -> usize {
        let (t, base) = (self.tile, self.base);
        let falloff = Falloff::new(face, stamp, self.n);
        // The smooth mode and the shape mode read neighbors, so they need the
        // values from before.
        // Near a face edge, the neighbors are on the next face.
        let (bx, by) = (rect.x0 as i64 - reach as i64, rect.y0 as i64 - reach as i64);
        let (bw, bh) = (rect.x1 - rect.x0 + 2 * reach, rect.y1 - rect.y0 + 2 * reach);
        let before = if matches!(stamp.mode, Mode::Smooth | Mode::Shape) {
            self.read_past_edges(face, bx, by, bw, bh)
        } else {
            Vec::new()
        };
        let old_at = |x: usize, y: usize| f64::from(before[y * bw + x]);
        let (channels, window) = match (&self.stroke_rivers, stamp.mode) {
            (Some(rivers), Mode::Coastline) => rivers.clone(),
            _ => (self.channels.clone(), self.window.clone()),
        };
        let face_size = self.n;
        let elevation = self.elevation();
        let sea = f64::from(elevation.sea_level());
        let channel_size = channels.as_ref().map_or(0.0, |c| c.size() as f64);
        let n = self.n as f64;
        let cut = ChannelCut {
            shape: stamp.channel,
            depth: stamp.strength,
            texel: FRAC_PI_2 / n,
        };
        // The level of a texel after the cut of the channels. The window
        // comes first. With no channel map, no river is near.
        let lines = |x: usize, y: usize, p: V3, straight: bool| {
            lines_at(
                channels.as_deref(),
                window.as_deref(),
                (face, x, y, face_size),
                p,
                straight,
            )
        };
        let carve = |x: usize, y: usize, fu: f64, fv: f64, old: f64, rate: f64| {
            let p = face_dir(face, fu, fv);
            let (lines, bin) = lines(x, y, p, false)?;
            Some(lines.lowered(bin, p, old, rate, &cut))
        };
        let octaves = mode_octaves(stamp.mode, stamp.scale, self.n);
        let (relief_base, relief_span) = noise_relief(elevation);
        // The ridge height at a texel. The window comes first. With no
        // channel map, no river is near, so the ridge has its full height.
        let ridge = |x: usize, y: usize, fu: f64, fv: f64| {
            // The place of the texel in the window. On the face of the
            // window, the place is exact.
            let in_window = window.as_ref().and_then(|channels| {
                let window = channels.window();
                let (u, v) = if window.face == face {
                    window.channel_of_texel(x as i64, y as i64)
                } else {
                    window.channel_of_dir(face_dir(face, fu, fv))?
                };
                channels.ridge(u, v)
            });
            in_window.or_else(|| {
                // The place of the texel in the channel map.
                let at = |x: usize| (x as f64 + 0.5) * channel_size / n - 0.5;
                match &channels {
                    Some(channels) => Some(channels.ridge(face, at(x), at(y))),
                    None => Some(1.0),
                }
            })
        };
        // The fill level at a texel. The window comes first.
        let fill = |x: usize, y: usize, fu: f64, fv: f64| {
            let in_window = window.as_ref().and_then(|channels| {
                let window = channels.window();
                let (u, v) = if window.face == face {
                    window.channel_of_texel(x as i64, y as i64)
                } else {
                    window.channel_of_dir(face_dir(face, fu, fv))?
                };
                channels.fill_level(u, v)
            });
            in_window.or_else(|| {
                let at = |x: usize| (x as f64 + 0.5) * channel_size / n - 0.5;
                Some(channels.as_ref()?.fill_level(face, at(x), at(y)))
            })
        };
        // The lists of a stroke stay for its next stamps, while its rivers
        // and the settings of its inlets stay.
        let key = Some((stamp.inlet, stamp.channel.reference));
        let mut inlet_near = std::mem::take(&mut self.inlet_near);
        if self.stroke.is_none() || inlet_near.key != key {
            inlet_near = InletNear {
                key,
                lists: HashMap::new(),
            };
        }
        for ty in rect.y0 / t..=(rect.y1 - 1) / t {
            for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                // The paint mode and the coastline mode read the tile from
                // the start of the stroke.
                // A tile that the stroke did not change is the same as at its
                // start.
                let start = match (&self.stroke, stamp.mode) {
                    (Some(saved), Mode::Paint | Mode::Coastline) => saved
                        .tiles
                        .get(&index)
                        .map(|tile| (tile.clone(), saved.base)),
                    _ => None,
                };
                let tile = &mut self.tiles[index];
                let start = start.unwrap_or_else(|| (tile.clone(), base));
                let mut texels = Texels::Shared(tile.as_deref());
                for y in rect.y0.max(ty * t)..rect.y1.min((ty + 1) * t) {
                    let fv = self.flat[y];
                    for x in rect.x0.max(tx * t)..rect.x1.min((tx + 1) * t) {
                        let fu = self.flat[x];
                        let Some(amount) = falloff.texel(x, y, &self.flat) else {
                            continue;
                        };
                        let offset = (y - ty * t) * t + (x - tx * t);
                        let old_level = texels.get(offset, base);
                        let old = f64::from(old_level);
                        let new = match stamp.mode {
                            Mode::Raise | Mode::Uplift => old + amount * stamp.strength,
                            Mode::Lower => old - amount * stamp.strength,
                            Mode::Flatten => old + (f64::from(stamp.level) - old) * amount.min(1.0),
                            Mode::Paint => {
                                let start = start.0.as_ref().map_or(start.1, |tile| tile[offset]);
                                let start = f64::from(start);
                                let cap = start + (f64::from(stamp.level) - start) * stamp.strength;
                                old + (cap - old) * amount.min(1.0)
                            }
                            Mode::Terrace => {
                                old + (terrace_level(old, sea, stamp.level) - old) * amount.min(1.0)
                            }
                            Mode::Erode
                            | Mode::OceanRidge
                            | Mode::Range
                            | Mode::Mountains
                            | Mode::Island
                            | Mode::Compress
                            | Mode::Basin
                            | Mode::Seamounts
                            | Mode::AbyssalHills
                            | Mode::Margin
                            | Mode::Hotspot
                            | Mode::IslandChain
                            | Mode::Plateau
                            | Mode::Trench
                            | Mode::Scarp => continue,
                            Mode::Shape => {
                                // The place of the texel in `before`.
                                let (x, y) = (x - rect.x0 + reach, y - rect.y0 + reach);
                                let r = reach as i64;
                                let (mut low, mut high) = (old, old);
                                for j in -4..=4 {
                                    for i in -4..=4 {
                                        let xi = (x as i64 + i * r / 4) as usize;
                                        let yj = (y as i64 + j * r / 4) as usize;
                                        let level = old_at(xi, yj);
                                        low = low.min(level);
                                        high = high.max(level);
                                    }
                                }
                                let target = shape_level(old, low, high, stamp.strength, sea);
                                old + (target - old) * amount.min(1.0)
                            }
                            Mode::Noise => {
                                let p = face_dir(face, fu, fv);
                                let value = fractal(p, stamp, octaves);
                                let height = ((old - relief_base) / relief_span).clamp(0.0, 1.0);
                                let relief = stamp.relief.clamp(0.0, 1.0);
                                let gain = 1.0 - relief + relief * height;
                                let size = if value > 0.0 {
                                    stamp.strength
                                } else {
                                    stamp.lower
                                };
                                old + amount * size * value * gain
                            }
                            Mode::Coastline => {
                                let start = start.0.as_ref().map_or(start.1, |tile| tile[offset]);
                                let start = f64::from(start);
                                let p = face_dir(face, fu, fv);
                                let value = fractal_with(p, stamp, octaves, stamp.relief);
                                let lines = match stamp.inlet.kind {
                                    InletKind::None => None,
                                    // The fjords follow the straightened rivers.
                                    kind => lines(x, y, p, kind == InletKind::Fjord),
                                };
                                // The texels of a bin share its list of curves.
                                let lines = lines.map(|(lines, bin)| {
                                    let key = (std::ptr::from_ref(lines) as usize, bin);
                                    let near = inlet_near.lists.entry(key).or_insert_with(|| {
                                        inlet_curves(stamp, lines, bin, cut.texel)
                                    });
                                    (lines, &near[..])
                                });
                                let target =
                                    coast_target(start, sea, value, stamp, lines, p, cut.texel);
                                old + (target - old) * amount.min(1.0)
                            }
                            Mode::Carve => {
                                let rate = amount * stamp.strength;
                                let Some(new) = carve(x, y, fu, fv, old, rate) else {
                                    continue;
                                };
                                new.round().max(old.min(sea))
                            }
                            Mode::Ridge => {
                                if old < sea {
                                    continue;
                                }
                                let Some(ridge) = ridge(x, y, fu, fv) else {
                                    continue;
                                };
                                old + amount * stamp.strength * ridge
                            }
                            Mode::Deposit => {
                                if old < sea {
                                    continue;
                                }
                                let Some(level) = fill(x, y, fu, fv) else {
                                    continue;
                                };
                                old + (level - old).max(0.0) * amount.min(1.0)
                            }
                            Mode::Weather => unreachable!("`stamp` sends it to `weather_face`"),
                            Mode::Warp | Mode::Push => {
                                unreachable!("`stamp` sends it to `offset_stamp`")
                            }
                            Mode::Smooth => {
                                // The place of the texel in `before`.
                                let (x, y) = (x - rect.x0 + reach, y - rect.y0 + reach);
                                let (xa, xb) = (x - reach, x + reach);
                                let (ya, yb) = (y - reach, y + reach);
                                let mean = (old_at(xa, ya)
                                    + old_at(x, ya)
                                    + old_at(xb, ya)
                                    + old_at(xa, y)
                                    + old_at(xb, y)
                                    + old_at(xa, yb)
                                    + old_at(x, yb)
                                    + old_at(xb, yb)
                                    + old)
                                    / 9.0;
                                old + (mean - old) * amount.min(1.0)
                            }
                        };
                        let new = new.round().clamp(0.0, 65535.0);
                        let new = stamp.limits.apply(old, new) as u16;
                        if new == old_level {
                            continue;
                        }
                        if let Texels::Shared(_) = texels {
                            save_tile(&mut self.stroke, &mut self.changed, index, tile);
                            let tile = tile.get_or_insert_with(|| vec![base; t * t].into());
                            texels = Texels::Owned(Arc::make_mut(tile));
                        }
                        texels.set(offset, new);
                    }
                }
            }
        }
        if self.stroke.is_some() && stamp.mode == Mode::Coastline {
            self.inlet_near = inlet_near;
        }
        (rect.x1 - rect.x0) * (rect.y1 - rect.y0)
    }

    /// Changes the texels by the drops and the rises of one step of the erode
    /// brush, as `ErodeStep::change_at` gives them. The levels stay in 0 to
    /// 65535. A texel does not go below the floor or above the ceiling of the
    /// step, and a texel outside the limits of the step stays. Returns the
    /// number of texels that changed.
    pub fn erode(&mut self, step: &ErodeStep) -> usize {
        let (t, base, n) = (self.tile, self.base, self.n);
        let limits = step.limits();
        let mut changed = 0;
        for (face, rect) in step.rects().into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            assert!(rect.x1 <= n && rect.y1 <= n, "the face size");
            let before = changed;
            for ty in rect.y0 / t..=(rect.y1 - 1) / t {
                for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                    let index = (face * self.per_side + ty) * self.per_side + tx;
                    let tile = &mut self.tiles[index];
                    let mut texels = Texels::Shared(tile.as_deref());
                    for y in rect.y0.max(ty * t)..rect.y1.min((ty + 1) * t) {
                        for x in rect.x0.max(tx * t)..rect.x1.min((tx + 1) * t) {
                            let drop = step.net_at(n, face, x, y);
                            if drop == 0.0 {
                                continue;
                            }
                            let offset = (y - ty * t) * t + (x - tx * t);
                            let old = f64::from(texels.get(offset, base));
                            let new = limits.apply(old, (old - drop).clamp(0.0, 65535.0));
                            let (old, new) = (old as u16, new as u16);
                            if new == old {
                                continue;
                            }
                            if let Texels::Shared(_) = texels {
                                save_tile(&mut self.stroke, &mut self.changed, index, tile);
                                let tile = tile.get_or_insert_with(|| vec![base; t * t].into());
                                texels = Texels::Owned(Arc::make_mut(tile));
                            }
                            texels.set(offset, new);
                            changed += 1;
                        }
                    }
                }
            }
            if changed > before {
                self.mark_dirty(face, rect);
            }
        }
        changed
    }

    /// Applies one weather stamp to one face. Each pair of texels that are
    /// side by side in the rectangle moves a whole number of levels from the
    /// higher texel to the lower one. All pairs read the levels from before
    /// the stamp. No ground moves across a face edge. A pair moves a quarter
    /// at most of the room from the higher texel down to the floor, and of
    /// the room from the lower texel up to the ceiling. A pair with a texel
    /// outside the limits does not move.
    fn weather_face(&mut self, face: usize, rect: TexelRect, stamp: &Stamp) -> usize {
        let falloff = Falloff::new(face, stamp, self.n);
        let (w, h) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
        // The effect at each texel, with a margin of one texel of zeros.
        let row = w + 2;
        let mut amounts = vec![0.0; row * (h + 2)];
        for y in 0..h {
            for x in 0..w {
                let amount = falloff.texel(rect.x0 + x, rect.y0 + y, &self.flat);
                amounts[(y + 1) * row + x + 1] = amount.unwrap_or(0.0);
            }
        }
        let mut old = Vec::with_capacity(w * h);
        self.read_rect(face, rect, &mut old);
        for y in 0..h {
            for x in 0..w {
                let at = (y + 1) * row + x + 1;
                let level = f64::from(old[y * w + x]);
                let mut new = level;
                // The neighbor in `amounts`, and its distance in `old`.
                let across = w as isize;
                let steps = [
                    (at - 1, -1),
                    (at + 1, 1),
                    (at - row, -across),
                    (at + row, across),
                ];
                for (near, step) in steps {
                    // A pair with a texel outside the rectangle has no weight.
                    let weight = amounts[at].min(amounts[near]).min(1.0);
                    if weight <= 0.0 {
                        continue;
                    }
                    let other = f64::from(old[(y * w + x).wrapping_add_signed(step)]);
                    let drop = level - other;
                    let over = drop.abs() - stamp.talus;
                    if over > 0.0 {
                        let room = stamp.limits.pair_room(level.max(other), level.min(other));
                        new -= drop.signum() * (weight * over * 0.125).floor().min(room);
                    }
                }
                // A texel loses at most half of each drop, so the new level
                // is between the old levels of the pair texels.
                self.set(face, rect.x0 + x, rect.y0 + y, new as u16);
            }
        }
        w * h
    }

    /// Applies one warp stamp or push stamp. Each face reads the levels from
    /// before the stamp. Returns the number of texels that it visited.
    fn offset_stamp(&mut self, plan: &StampPlan) -> usize {
        let faces = plan.rects.iter().enumerate();
        let faces = faces.filter_map(|(face, rect)| Some((face, (*rect)?)));
        let new: Vec<_> = faces
            .map(|(face, rect)| (face, rect, self.offset_face(face, rect, &plan.stamp)))
            .collect();
        let mut visited = 0;
        for (face, rect, levels) in new {
            let w = rect.x1 - rect.x0;
            for (i, level) in levels.into_iter().enumerate() {
                self.set(face, rect.x0 + i % w, rect.y0 + i / w, level);
            }
            visited += w * (rect.y1 - rect.y0);
        }
        visited
    }

    /// The levels of a rectangle of one face after one warp stamp or push
    /// stamp, row by row.
    fn offset_face(&self, face: usize, rect: TexelRect, stamp: &Stamp) -> Vec<u16> {
        let mut levels = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0));
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let p = self.texel_dir(face, x, y);
                let offset = match stamp.mode {
                    Mode::Push => push_offset(stamp, self.n, p),
                    _ => warp_offset(stamp, self.n, p),
                };
                let old = self.texel(face, x, y);
                levels.push(if offset == [0.0; 3] {
                    old
                } else {
                    let new = self.level_between(normalize(add(p, offset)), true).round();
                    stamp.limits.apply(f64::from(old), new) as u16
                });
            }
        }
        levels
    }

    /// The level of a texel from before the stroke. With no stroke, it is the
    /// level of the texel.
    pub(crate) fn level_before(&self, face: usize, x: usize, y: usize) -> u16 {
        let saved = self.stroke.as_ref();
        match saved.and_then(|saved| Some((saved, saved.tiles.get(&self.tile_index(face, x, y))?)))
        {
            Some((_, Some(tile))) => tile[self.offset(x, y)],
            Some((saved, None)) => saved.base,
            None => self.texel(face, x, y),
        }
    }

    /// Lays the ocean ridge of a plan on the ground from before the stroke.
    /// A texel near the new part of the line gets the level of the ridge, and
    /// a texel that the ridge does not reach gets its level from before the
    /// stroke. Thus a second call with the same plan changes nothing. Call
    /// this in a stroke. Returns the number of texels that changed.
    pub fn ridge(&mut self, plan: &RidgePlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| {
            plan.level(start, at, plan.noise(p))
        })
    }

    /// Lays the mountain range of a plan on the ground from before the
    /// stroke, as `ridge` lays an ocean ridge. Returns the number of texels
    /// that changed.
    pub fn range(&mut self, plan: &RangePlan) -> usize {
        self.lay(&plan.line, |_, start, at, _| plan.level(start, at))
    }

    /// Lays the trench of a plan on the ground from before the stroke, as
    /// `ridge` lays an ocean ridge. The relief of the ground from before the
    /// stroke on the incoming plate dents the inner wall. Returns the number
    /// of texels that changed.
    pub fn trench(&mut self, plan: &TrenchPlan) -> usize {
        self.lay(&plan.line, |map, start, at, p| {
            let bends = plan.bends(p, at);
            let relief = plan
                .dent_places(start, p, at, bends.axis)
                .map_or(0.0, |places| {
                    plan.relief_m(places.map(|q| map.level_before_between(q)))
                });
            plan.level(start, at, bends, relief)
        })
    }

    /// Grows the volcanoes of a plan on the ground from before the stroke.
    /// Call this in a stroke. Returns the number of texels that changed.
    pub fn seamounts(&mut self, plan: &SeamountPlan) -> usize {
        assert_eq!(plan.face_size, self.n, "the face size of the plan");
        const BLOCK: usize = 32;
        let mut changed = 0;
        let mut near = Vec::new();
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for by in (rect.y0..rect.y1).step_by(BLOCK) {
                for bx in (rect.x0..rect.x1).step_by(BLOCK) {
                    let (x1, y1) = ((bx + BLOCK).min(rect.x1), (by + BLOCK).min(rect.y1));
                    // The volcanoes that reach the block. A texel that no
                    // grown volcano reaches keeps its level.
                    let middle = self.texel_dir(face, (bx + x1) / 2, (by + y1) / 2);
                    let corners = [(bx, by), (x1 - 1, y1 - 1), (bx, y1 - 1), (x1 - 1, by)];
                    let far = corners
                        .map(|(x, y)| angle(middle, self.texel_dir(face, x, y)))
                        .into_iter()
                        .fold(0.0, f64::max)
                        + 2.0 * FRAC_PI_2 / self.n as f64;
                    let reaches = |v: &Volcano| angle(v.center(), middle) < v.reach() + far;
                    if !plan.volcanoes[..plan.grown].iter().any(reaches) {
                        continue;
                    }
                    near.clear();
                    near.extend(plan.volcanoes.iter().filter(|v| reaches(v)));
                    for y in by..y1 {
                        for x in bx..x1 {
                            let p = self.texel_dir(face, x, y);
                            let new = plan.level_of(&near, self.level_before(face, x, y), p);
                            if new != self.texel(face, x, y) {
                                self.set(face, x, y, new);
                                changed += 1;
                            }
                        }
                    }
                }
            }
        }
        changed
    }

    /// Lays the abyssal hills of a plan on the ground from before the
    /// stroke, as `ridge` lays an ocean ridge. Call this in a stroke.
    /// Returns the number of texels that changed.
    pub fn abyssal(&mut self, plan: &AbyssalPlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| plan.level(start, at, p))
    }

    /// Lays the scarp of a plan on the ground from before the stroke, as
    /// `abyssal` lays abyssal hills. Call this in a stroke. Returns the
    /// number of texels that changed.
    pub fn scarp(&mut self, plan: &ScarpPlan) -> usize {
        self.lay(&plan.line, |_, start, at, p| {
            plan.level(start, at, plan.bend(p), plan.drop(p), plan.width_at(p))
        })
    }

    /// Adds a margin stamp: each sea texel under the brush moves toward the
    /// margin profile, by the weight of the brush. The land does not change.
    /// Call this in a stroke. Returns the number of texels that changed.
    pub fn margin(&mut self, plan: &MarginPlan) -> usize {
        assert_eq!(plan.face_size, self.n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let now = self.texel(face, x, y);
                    let new = plan.level(self.level_before(face, x, y), now, p);
                    if new != now {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }

    /// The level at a direction, from the 4 texels around it.
    pub(crate) fn level_at(&self, d: V3) -> f64 {
        self.level_between(d, true)
    }

    /// Writes the texels of a basin. Returns the number of texels that it
    /// wrote.
    pub fn basin(&mut self, cut: &BasinCut) -> usize {
        let mut count = 0;
        for (face, rect, data) in &cut.rects {
            self.store_rect(*face, *rect, data);
            self.mark_dirty(*face, *rect);
            count += data.len();
        }
        count
    }

    /// Lays a line brush on the ground from before the stroke. A texel near
    /// the new part of the line gets `level` of its level from before the
    /// stroke, its place on the line, and its direction. A texel that the
    /// brush does not reach gets its level from before the stroke. Returns
    /// the number of texels that changed.
    fn lay(
        &mut self,
        line: &LinePlan,
        level: impl Fn(&Heightmap, u16, LinePoint, V3) -> u16,
    ) -> usize {
        assert_eq!(line.face_size, self.n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in line.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let place = match line.place(p) {
                        LinePlace::Far => continue,
                        LinePlace::Off => None,
                        LinePlace::On(place) => Some(place),
                    };
                    let start = self.level_before(face, x, y);
                    let new = place.map_or(start, |place| level(self, start, place, p));
                    if new != self.texel(face, x, y) {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }

    /// The level at a direction, from the 4 texels around it on its face in
    /// the ratio of the distances to their centers. If `past` is true, the
    /// texel grid continues past the face edges, and the level of a texel
    /// there comes from this function without `past`. If not, the texels at
    /// the face edge continue.
    pub(crate) fn level_between(&self, d: V3, past: bool) -> f64 {
        let (face, a, b) = face_of(d);
        let at = |a: f64| (warp(a) + 1.0) * 0.5 * self.n as f64 - 0.5;
        self.level_on_face(face, at(a), at(b), past)
    }

    /// The level from before the stroke at a direction, from the 4 texels
    /// around it on its face in the ratio of the distances to their
    /// centers. The texels at the face edge continue.
    pub(crate) fn level_before_between(&self, d: V3) -> f64 {
        let (face, a, b) = face_of(d);
        let n = self.n as i64;
        let at = |a: f64| (warp(a) + 1.0) * 0.5 * self.n as f64 - 0.5;
        let (x, y) = (at(a), at(b));
        let (x0, y0) = (x.floor(), y.floor());
        let level = |i: f64, j: f64| {
            let xi = (x0 as i64 + i as i64).clamp(0, n - 1) as usize;
            let yi = (y0 as i64 + j as i64).clamp(0, n - 1) as usize;
            f64::from(self.level_before(face, xi, yi))
        };
        let (tx, ty) = (x - x0, y - y0);
        let top = level(0.0, 0.0) + (level(1.0, 0.0) - level(0.0, 0.0)) * tx;
        let bottom = level(0.0, 1.0) + (level(1.0, 1.0) - level(0.0, 1.0)) * tx;
        top + (bottom - top) * ty
    }

    /// `level_between` for a place on a face in texels. The center of texel
    /// `i` is at `i`.
    pub(crate) fn level_on_face(&self, face: usize, x: f64, y: f64, past: bool) -> f64 {
        let n = self.n as i64;
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (xi, yi) = (x0 as i64, y0 as i64);
        let mix = |l: [f64; 4]| {
            // With 4 equal levels, each step gives that level.
            let top = l[0] + (l[1] - l[0]) * tx;
            let bottom = l[2] + (l[3] - l[2]) * tx;
            top + (bottom - top) * ty
        };
        if xi >= 0 && yi >= 0 && xi + 1 < n && yi + 1 < n {
            let (x, y, t) = (xi as usize, yi as usize, self.tile);
            let (column, row) = (x / t, y / t);
            if (x + 1) / t == column && (y + 1) / t == row {
                // The 4 texels are in one tile.
                let index = (face * self.per_side + row) * self.per_side + column;
                let Some(tile) = &self.tiles[index] else {
                    return f64::from(self.base);
                };
                let at = (y - row * t) * t + (x - column * t);
                let level = |at: usize| f64::from(tile[at]);
                return mix([level(at), level(at + 1), level(at + t), level(at + t + 1)]);
            }
        }
        let level = |i: i64, j: i64| {
            let (x, y) = (xi + i, yi + j);
            let on_face = (x.clamp(0, n - 1), y.clamp(0, n - 1));
            if past && (x, y) != on_face {
                let flat =
                    |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
                self.level_between(face_dir(face, flat(x), flat(y)), false)
            } else {
                f64::from(self.texel(face, on_face.0 as usize, on_face.1 as usize))
            }
        };
        mix([level(0, 0), level(1, 0), level(0, 1), level(1, 1)])
    }
}

/// The texels of one tile in a loop that writes some of them. The tile is
/// `Shared` until the first write, so a tile with no write gets no copy.
enum Texels<'a> {
    /// `None`: the tile has no memory.
    Shared(Option<&'a [u16]>),
    Owned(&'a mut [u16]),
}

impl Texels<'_> {
    fn get(&self, offset: usize, base: u16) -> u16 {
        match self {
            Texels::Shared(tile) => tile.map_or(base, |tile| tile[offset]),
            Texels::Owned(tile) => tile[offset],
        }
    }

    /// Call this only on `Owned`.
    fn set(&mut self, offset: usize, level: u16) {
        if let Texels::Owned(tile) = self {
            tile[offset] = level;
        }
    }
}

/// Call this before a change to a tile. It marks the tile for a save, and
/// at the first change in a stroke it keeps a copy for undo.
fn save_tile(
    stroke: &mut Option<Saved>,
    changed: &mut BTreeSet<usize>,
    index: usize,
    tile: &Option<Tile>,
) {
    changed.insert(index);
    if let Some(saved) = stroke {
        saved.tiles.entry(index).or_insert_with(|| tile.clone());
    }
}

#[cfg(test)]
mod tests;
