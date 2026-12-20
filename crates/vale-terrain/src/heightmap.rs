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

/// The height above sea level, in meters, where the noise mode has its full
/// effect at each relief setting.
pub const NOISE_RELIEF_M: f64 = 2000.0;

/// The level of 0 m in `elevation`, and the levels of `NOISE_RELIEF_M`, for
/// the relief of the noise mode. The level of 0 m can be out of the range.
pub(crate) fn noise_relief(elevation: Elevation) -> (f64, f64) {
    let per_level = elevation.meters_per_level();
    (-elevation.min / per_level, NOISE_RELIEF_M / per_level)
}

/// The most octaves of the noise mode.
pub const NOISE_OCTAVES: u32 = 8;

/// The offset of the warp mode and of the push mode is zero at this number of
/// texel steps from the brush edge. Each texel that a warp stamp or a push
/// stamp reads is then in the brush.
const WARP_MARGIN: f64 = 3.0;

/// The slope of an angle on a world, in 16-bit steps for each texel step.
/// The texel step is the one at the center of a face.
pub fn talus_levels(
    angle_deg: f64,
    face_size: usize,
    world_radius_m: f64,
    elevation: Elevation,
) -> f64 {
    let texel_m = world_radius_m * FRAC_PI_2 / face_size as f64;
    angle_deg.to_radians().tan() * texel_m / elevation.meters_per_level()
}

/// The brush effect at a texel is the mean of the falloff over the area of
/// the texel. Where the falloff band of a brush is narrower than this number
/// of texels, the brush takes a grid of samples in each texel that the band
/// crosses. A wider band takes the sample at the texel center, because the
/// mean is then within about 0.4 percent of that sample. The band is the part
/// of the radius between the hard core and the edge. The texel size is the
/// one at the center of a face.
const COVERAGE_BAND: f64 = 8.0;

/// The number of samples along each side of a texel. The samples are at the
/// centers of a grid of equal cells in the texel.
const COVERAGE_SAMPLES: usize = 4;

/// The number of samples along each side of a texel for a brush with a
/// radius of less than `SMALL_BRUSH` texels. With 4 by 4 samples, the effect
/// of a thin stroke changes by up to 4 percent from texel to texel.
const SMALL_BRUSH_SAMPLES: usize = 8;

/// The radius of a small brush, in texels.
const SMALL_BRUSH: f64 = 2.0;

/// The distance from a texel center to its farthest sample is less than this
/// part of the texel size. A texel is no larger than one at a face center.
const COVERAGE_REACH: f64 = 0.75;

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
    /// Makes a heightmap with `n` by `n` texels on each face, all at `level`.
    /// It starts with all faces dirty.
    pub fn new(n: usize, level: u16) -> Heightmap {
        Heightmap::with_tile_size(n, TILE_SIZE, level)
    }

    /// Makes a heightmap with tiles of `tile` by `tile` texels.
    pub fn with_tile_size(n: usize, tile: usize, level: u16) -> Heightmap {
        assert!(n > 0 && tile > 0, "the sizes must not be zero");
        let per_side = n.div_ceil(tile);
        let mut map = Heightmap {
            n,
            tile,
            per_side,
            base: level,
            tiles: (0..FACES * per_side * per_side).map(|_| None).collect(),
            flat: (0..n)
                .map(|i| unwarp((i as f64 + 0.5) / n as f64 * 2.0 - 1.0))
                .collect(),
            dirty: [None; FACES],
            dirty_parts: no_parts(),
            reset: true,
            stroke: None,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_limit: UNDO_MEMORY_LIMIT,
            keep_steps: true,
            changed: BTreeSet::new(),
            changed_all: false,
            channels: None,
            window: None,
            stroke_rivers: None,
            inlet_near: InletNear::default(),
            bands: Bands::default(),
        };
        map.mark_all_dirty();
        map
    }

    /// A copy that shares the tiles. It has no undo steps and no dirty
    /// state. A later change to one of the two copies a tile at its first
    /// write, and the other keeps its levels.
    pub fn snapshot(&self) -> Heightmap {
        Heightmap {
            n: self.n,
            tile: self.tile,
            per_side: self.per_side,
            base: self.base,
            tiles: self.tiles.clone(),
            flat: self.flat.clone(),
            dirty: [None; FACES],
            dirty_parts: no_parts(),
            reset: false,
            stroke: None,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_limit: self.undo_limit,
            keep_steps: self.keep_steps,
            changed: BTreeSet::new(),
            changed_all: false,
            channels: self.channels.clone(),
            window: self.window.clone(),
            stroke_rivers: None,
            inlet_near: InletNear::default(),
            bands: self.bands.clone(),
        }
    }

    /// True if the two maps share each tile, as a map and its snapshot do
    /// until one of them changes.
    pub fn same_tiles(&self, other: &Heightmap) -> bool {
        let same = |a: &Option<Tile>, b: &Option<Tile>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.n == other.n
            && self.base == other.base
            && self.tiles.len() == other.tiles.len()
            && self.tiles.iter().zip(&other.tiles).all(|(a, b)| same(a, b))
    }

    pub fn face_size(&self) -> usize {
        self.n
    }

    /// The level of each texel in a tile that has no memory.
    pub fn base(&self) -> u16 {
        self.base
    }

    /// The elevation range. The bands hold it.
    pub fn elevation(&self) -> Elevation {
        Elevation {
            min: self.bands.min(),
            max: self.bands.max(),
        }
    }

    /// Sets the rivers that the carve mode and the ridge mode follow, and the
    /// fill levels of the deposit mode. With `None`, no river is near each
    /// place, and the deposit mode changes nothing.
    pub fn set_channels(&mut self, channels: Option<Arc<ChannelMap>>) {
        self.channels = channels;
    }

    pub fn channels(&self) -> Option<&Arc<ChannelMap>> {
        self.channels.as_ref()
    }

    /// Sets the window of small rivers. The carve mode, the ridge mode, and
    /// the deposit mode follow it on the ground that `Window::covers`, and the channel map on
    /// the other ground.
    pub fn set_window(&mut self, window: Option<Arc<ChannelWindow>>) {
        self.window = window;
    }

    pub fn window(&self) -> Option<&Arc<ChannelWindow>> {
        self.window.as_ref()
    }

    /// The face and the texels of each tile that holds memory.
    pub fn allocated_rects(&self) -> impl Iterator<Item = (usize, TexelRect)> + '_ {
        self.tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| tile.is_some())
            .map(|(index, _)| self.tile_rect(index))
    }

    /// The index of each tile that holds memory.
    pub fn allocated(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.tiles.len()).filter(|&index| self.tiles[index].is_some())
    }

    /// The side of a tile, in texels.
    pub fn tile_size(&self) -> usize {
        self.tile
    }

    /// The face, the column, and the row of a tile.
    pub fn tile_key(&self, index: usize) -> (usize, usize, usize) {
        let side = self.per_side;
        (index / (side * side), index % side, index / side % side)
    }

    /// The texels of a tile, row by row. A tile at the far side of a face
    /// can go past the face, and those texels have the base level. `None`: the
    /// tile holds no memory.
    pub fn tile(&self, index: usize) -> Option<&[u16]> {
        self.tiles[index].as_deref()
    }

    /// The texels of a tile as `tile` gives them, in memory that the
    /// heightmap shares. A later change copies the tile first.
    pub fn shared_tile(&self, index: usize) -> Option<Arc<[u16]>> {
        self.tiles[index].clone()
    }

    /// Sets the texels of one tile from a saved copy. The call makes no undo
    /// step, and it does not mark the tile for a save.
    pub fn load_tile(&mut self, face: usize, column: usize, row: usize, data: &[u16]) {
        assert!(
            face < FACES && column < self.per_side && row < self.per_side,
            "the tile key"
        );
        assert_eq!(data.len(), self.tile * self.tile, "the data size");
        let index = (face * self.per_side + row) * self.per_side + column;
        self.tiles[index] = Some(data.into());
        let (face, rect) = self.tile_rect(index);
        self.mark_dirty(face, rect);
    }

    /// Frees one tile, so that its texels have the base level. As with
    /// `load_tile`, the call makes no undo step and no mark for a save.
    pub fn clear_tile(&mut self, face: usize, column: usize, row: usize) {
        assert!(
            face < FACES && column < self.per_side && row < self.per_side,
            "the tile key"
        );
        let index = (face * self.per_side + row) * self.per_side + column;
        if self.tiles[index].take().is_some() {
            let (face, rect) = self.tile_rect(index);
            self.mark_dirty(face, rect);
        }
    }

    /// Sets the base level from a saved copy. The call makes no undo step,
    /// and it does not mark the heightmap for a save.
    pub fn load_base(&mut self, level: u16) {
        if self.base != level {
            self.base = level;
            self.mark_all_dirty();
            self.reset = true;
        }
    }

    /// True if the texels changed after the last `clear_changes`.
    pub fn has_changes(&self) -> bool {
        self.changed_all || !self.changed.is_empty()
    }

    /// True if the base level changed after the last `clear_changes`. A saved
    /// copy then needs each tile again.
    pub fn changed_all(&self) -> bool {
        self.changed_all
    }

    /// The index of each tile that changed after the last `clear_changes`. A
    /// tile that lost its memory is one of them.
    pub fn changed(&self) -> impl Iterator<Item = usize> + '_ {
        self.changed.iter().copied()
    }

    /// Call this after a save of the changed tiles.
    pub fn clear_changes(&mut self) {
        self.changed.clear();
        self.changed_all = false;
    }

    /// The number of tiles that hold memory.
    pub fn allocated_tiles(&self) -> usize {
        self.tiles.iter().flatten().count()
    }

    /// The memory of the texels, in bytes. The undo and redo steps are not
    /// included.
    pub fn memory_bytes(&self) -> usize {
        self.allocated_tiles() * self.tile * self.tile * size_of::<u16>()
    }

    fn tile_index(&self, face: usize, x: usize, y: usize) -> usize {
        (face * self.per_side + y / self.tile) * self.per_side + x / self.tile
    }

    fn offset(&self, x: usize, y: usize) -> usize {
        (y % self.tile) * self.tile + x % self.tile
    }

    /// The texels of one tile, clipped to the face.
    fn tile_rect(&self, index: usize) -> (usize, TexelRect) {
        let (tx, ty) = (index % self.per_side, index / self.per_side % self.per_side);
        let rect = TexelRect {
            x0: tx * self.tile,
            y0: ty * self.tile,
            x1: ((tx + 1) * self.tile).min(self.n),
            y1: ((ty + 1) * self.tile).min(self.n),
        };
        (index / (self.per_side * self.per_side), rect)
    }

    fn mark_dirty(&mut self, face: usize, rect: TexelRect) {
        self.dirty[face] = Some(match self.dirty[face] {
            Some(d) => d.union(rect),
            None => rect,
        });
        let Some(parts) = &mut self.dirty_parts[face] else {
            return;
        };
        // A rectangle that goes on from the last one in its row joins it.
        let len = parts.len();
        match parts.last_mut() {
            Some(last) if (last.y0, last.y1, last.x1) == (rect.y0, rect.y1, rect.x0) => {
                last.x1 = rect.x1;
            }
            _ if len < MAX_DIRTY_PARTS => parts.push(rect),
            _ => self.dirty_parts[face] = None,
        }
    }

    fn mark_all_dirty(&mut self) {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: self.n,
            y1: self.n,
        };
        self.dirty = [Some(all); FACES];
        self.dirty_parts = [const { None }; FACES];
    }

    /// Marks each texel for a new upload, so the next `take_reset` is `true`.
    pub fn mark_reset(&mut self) {
        self.mark_all_dirty();
        self.reset = true;
    }

    /// Takes the rectangle of changed texels of each face.
    pub fn take_dirty(&mut self) -> [Option<TexelRect>; FACES] {
        self.dirty_parts = no_parts();
        std::mem::take(&mut self.dirty)
    }

    /// Takes the changed texels as rectangles with their faces. A face with
    /// a few changed rectangles, for example the tiles of an undo, gives
    /// each of them. A face with many gives the rectangle around them.
    pub fn take_dirty_parts(&mut self) -> Vec<(usize, TexelRect)> {
        let parts = std::mem::replace(&mut self.dirty_parts, no_parts());
        let dirty = std::mem::take(&mut self.dirty).into_iter().zip(parts);
        let faces = dirty.enumerate().filter_map(|(face, (rect, parts))| {
            let rects = match parts.filter(|parts| !parts.is_empty()) {
                Some(parts) => parts,
                None => vec![rect?],
            };
            Some(rects.into_iter().map(move |rect| (face, rect)))
        });
        faces.flatten().collect()
    }

    /// Returns `true` one time after the base level or the full set of tiles
    /// changed. A new heightmap, `fill`, the undo or the redo of a `fill`, and
    /// `mark_reset` do this. A reader then needs the base level and each tile
    /// again, so the call also clears the changed rectangles.
    pub fn take_reset(&mut self) -> bool {
        if self.reset {
            self.dirty = [None; FACES];
            self.dirty_parts = no_parts();
        }
        std::mem::take(&mut self.reset)
    }

    /// Sets all texels to `level` and frees all tiles.
    pub fn fill(&mut self, level: u16) {
        let mut saved = Saved {
            base: self.base,
            tiles: HashMap::new(),
        };
        for (index, tile) in self.tiles.iter_mut().enumerate() {
            if tile.is_some() {
                saved.tiles.insert(index, tile.take());
                self.changed.insert(index);
            }
        }
        self.stroke = None;
        if saved.base != level || !saved.tiles.is_empty() {
            self.changed_all |= saved.base != level;
            self.base = level;
            self.push_undo(saved);
            self.mark_all_dirty();
            self.reset = true;
        }
    }

    /// Sets the elevation range, and the color stops follow it. Each tile
    /// with memory and the base level take their new levels from the mode,
    /// and the changed tiles are marked as changed and dirty. A tile with no
    /// memory stays so.
    ///
    /// Call it on the full heightmap and not during a stroke. The undo and
    /// redo steps go, because their levels are in the old range. A snapshot
    /// keeps the old levels.
    ///
    /// Returns `None` and changes nothing if the range is not valid. Else
    /// returns whether the levels changed.
    pub fn set_range(&mut self, elevation: Elevation, mode: RangeMode) -> Option<bool> {
        if !elevation.is_valid() {
            return None;
        }
        let old = self.elevation();
        let bands = match mode {
            RangeMode::Keep => self.bands.with_range_kept(elevation.min, elevation.max),
            RangeMode::Stretch => self
                .bands
                .with_range_stretched(elevation.min, elevation.max),
        }?;
        self.bands = bands;
        self.stroke = None;
        self.undo.clear();
        self.redo.clear();
        if old == elevation {
            return Some(false);
        }
        // If the new range has sea and land, each texel stays on its side of
        // the coast.
        let (old_sea, new_sea) = (old.sea_level(), elevation.sea_level());
        let sides = elevation.has_sea() && elevation.has_land();
        let table: Vec<u16> = (0..=u16::MAX)
            .map(|level| {
                let m = old.meters(level);
                let new = elevation.level(match mode {
                    RangeMode::Keep => m,
                    RangeMode::Stretch => stretch(old, elevation, m),
                });
                match (sides, u32::from(level) < old_sea) {
                    (false, _) => new,
                    (true, true) => new.min((new_sea - 1) as u16),
                    (true, false) => new.max(new_sea as u16),
                }
            })
            .collect();
        let mut changed = false;
        let base = table[usize::from(self.base)];
        if base != self.base {
            self.base = base;
            self.changed_all = true;
            changed = true;
        }
        for index in 0..self.tiles.len() {
            let Some(tile) = &mut self.tiles[index] else {
                continue;
            };
            let mut tile_changed = false;
            for level in Arc::make_mut(tile).iter_mut() {
                let new = table[usize::from(*level)];
                tile_changed |= new != *level;
                *level = new;
            }
            if tile_changed {
                self.changed.insert(index);
                changed = true;
            }
        }
        if changed {
            self.mark_all_dirty();
            self.reset = true;
        }
        Some(changed)
    }

    /// Gives each level the level at its index in `table`, which has 65,536
    /// entries. The base level and each tile with memory change. Inside a
    /// stroke, the stroke saves the old tiles. Returns whether a level
    /// changed.
    pub fn map_levels(&mut self, table: &[u16]) -> bool {
        assert_eq!(table.len(), 1 << 16, "a level table has 65,536 entries");
        let mut changed = false;
        let base = table[usize::from(self.base)];
        if base != self.base {
            self.base = base;
            self.changed_all = true;
            changed = true;
        }
        for index in 0..self.tiles.len() {
            let tile = &self.tiles[index];
            let Some(levels) = tile else {
                continue;
            };
            if levels.iter().all(|&l| table[usize::from(l)] == l) {
                continue;
            }
            save_tile(&mut self.stroke, &mut self.changed, index, tile);
            let tile = self.tiles[index].as_mut().expect("the tile has memory");
            for level in Arc::make_mut(tile).iter_mut() {
                *level = table[usize::from(*level)];
            }
            changed = true;
        }
        if changed {
            self.mark_all_dirty();
            self.reset = true;
        }
        changed
    }

    /// The texel index for an equal-angle coordinate.
    fn index(&self, s: f64) -> usize {
        texel_index(self.n, s)
    }

    pub(crate) fn texel(&self, face: usize, x: usize, y: usize) -> u16 {
        match &self.tiles[self.tile_index(face, x, y)] {
            Some(tile) => tile[self.offset(x, y)],
            None => self.base,
        }
    }

    /// The face and the texel that hold a direction.
    pub fn texel_of(&self, d: V3) -> (usize, usize, usize) {
        let (face, a, b) = face_of(d);
        (face, self.index(warp(a)), self.index(warp(b)))
    }

    /// The level at a direction, from the nearest texel.
    pub fn sample(&self, d: V3) -> u16 {
        let (face, x, y) = self.texel_of(d);
        self.texel(face, x, y)
    }

    /// The level of a texel. `x` and `y` can be outside the face by less than
    /// half the face size. The texel grid then continues past the face edge,
    /// and the read gets the nearest texel of the face that is there.
    pub fn get(&self, face: usize, x: i64, y: i64) -> u16 {
        let n = self.n as i64;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            return self.texel(face, x as usize, y as usize);
        }
        let flat =
            |i: i64| unwarp(((i as f64 + 0.5) / self.n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
        self.sample(face_dir(face, flat(x), flat(y)))
    }

    /// Sets the level of one texel.
    pub fn set(&mut self, face: usize, x: usize, y: usize, level: u16) {
        if self.texel(face, x, y) == level {
            return;
        }
        let (index, offset) = (self.tile_index(face, x, y), self.offset(x, y));
        let (len, base) = (self.tile * self.tile, self.base);
        let tile = &mut self.tiles[index];
        save_tile(&mut self.stroke, &mut self.changed, index, tile);
        Arc::make_mut(tile.get_or_insert_with(|| vec![base; len].into()))[offset] = level;
        self.mark_dirty(
            face,
            TexelRect {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            },
        );
    }

    /// Adds the texels of a rectangle to `out`, row by row.
    pub fn read_rect(&self, face: usize, rect: TexelRect, out: &mut Vec<u16>) {
        for y in rect.y0..rect.y1 {
            let mut x = rect.x0;
            while x < rect.x1 {
                let end = ((x / self.tile + 1) * self.tile).min(rect.x1);
                match &self.tiles[self.tile_index(face, x, y)] {
                    Some(tile) => {
                        let offset = self.offset(x, y);
                        out.extend_from_slice(&tile[offset..offset + end - x]);
                    }
                    None => out.resize(out.len() + end - x, self.base),
                }
                x = end;
            }
        }
    }

    /// The texels of the face under a rectangle of reduced texels.
    fn reduced_source(&self, rect: TexelRect, factor: usize) -> TexelRect {
        assert!(factor.is_power_of_two(), "the factor is a power of two");
        let size = self.n.div_ceil(factor);
        assert!(rect.x1 <= size && rect.y1 <= size, "the rectangle");
        TexelRect {
            x0: rect.x0 * factor,
            y0: rect.y0 * factor,
            x1: (rect.x1 * factor).min(self.n),
            y1: (rect.y1 * factor).min(self.n),
        }
    }

    /// True if no tile under a rectangle of reduced texels holds memory. Each
    /// reduced texel then has the base level. `rect` is in reduced texels, as
    /// in `read_reduced`.
    pub fn reduced_is_base(&self, face: usize, rect: TexelRect, factor: usize) -> bool {
        let source = self.reduced_source(rect, factor);
        let t = self.tile;
        (source.y0 / t..source.y1.div_ceil(t)).all(|ty| {
            (source.x0 / t..source.x1.div_ceil(t))
                .all(|tx| self.tiles[(face * self.per_side + ty) * self.per_side + tx].is_none())
        })
    }

    /// Adds the reduced texels of a rectangle to `out`, row by row. A reduced
    /// texel is the rounded mean of `factor` by `factor` texels, and a face
    /// has `face_size().div_ceil(factor)` of them along one side. `rect` is
    /// in reduced texels. `factor` is a power of two, and 1 gives the texels
    /// of `read_rect`.
    ///
    /// A reduced texel at the far side of a face can go past the face. It is
    /// the mean of its texels on the face.
    pub fn read_reduced(&self, face: usize, rect: TexelRect, factor: usize, out: &mut Vec<u16>) {
        if factor == 1 {
            return self.read_rect(face, rect, out);
        }
        let source = self.reduced_source(rect, factor);
        let (width, t) = (rect.x1 - rect.x0, self.tile);
        let start = out.len();
        out.resize(start + width * (rect.y1 - rect.y0), self.base);
        // The mean of the texels of the face in one block.
        let mean = |x: usize, y: usize, level: &dyn Fn(usize, usize) -> u16| {
            let (x0, x1) = (x * factor, ((x + 1) * factor).min(self.n));
            let (y0, y1) = (y * factor, ((y + 1) * factor).min(self.n));
            let mut sum = 0u64;
            for sy in y0..y1 {
                sum += (x0..x1).map(|sx| u64::from(level(sx, sy))).sum::<u64>();
            }
            let count = ((x1 - x0) * (y1 - y0)) as u64;
            ((sum + count / 2) / count) as u16
        };
        if !t.is_multiple_of(factor) {
            // A block can have texels in more than one tile.
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    out[start + (y - rect.y0) * width + x - rect.x0] =
                        mean(x, y, &|sx, sy| self.texel(face, sx, sy));
                }
            }
            return;
        }
        // Each block is in one tile. A tile with no memory keeps the base
        // level in `out`.
        let per_tile = t / factor;
        for ty in source.y0 / t..source.y1.div_ceil(t) {
            for tx in source.x0 / t..source.x1.div_ceil(t) {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                let Some(tile) = &self.tiles[index] else {
                    continue;
                };
                let level = |sx: usize, sy: usize| tile[(sy - ty * t) * t + sx - tx * t];
                for y in rect.y0.max(ty * per_tile)..rect.y1.min((ty + 1) * per_tile) {
                    for x in rect.x0.max(tx * per_tile)..rect.x1.min((tx + 1) * per_tile) {
                        out[start + (y - rect.y0) * width + x - rect.x0] = mean(x, y, &level);
                    }
                }
            }
        }
    }

    /// Writes the texels of a rectangle, row by row. The texels come from a
    /// copy of the heightmap that is already up to date, so the call marks
    /// nothing as changed. A tile with no changed texel takes no memory.
    pub fn store_rect(&mut self, face: usize, rect: TexelRect, data: &[u16]) {
        self.store_rect_in(face, rect, data, None);
    }

    /// `store_rect`, and returns the parts of `rect` in the tiles that
    /// changed.
    pub fn store_rect_changed(
        &mut self,
        face: usize,
        rect: TexelRect,
        data: &[u16],
    ) -> Vec<TexelRect> {
        let mut changed = Vec::new();
        self.store_rect_in(face, rect, data, Some(&mut changed));
        changed
    }

    fn store_rect_in(
        &mut self,
        face: usize,
        rect: TexelRect,
        data: &[u16],
        mut changed: Option<&mut Vec<TexelRect>>,
    ) {
        let (t, base) = (self.tile, self.base);
        let width = rect.x1 - rect.x0;
        assert_eq!(data.len(), width * (rect.y1 - rect.y0), "the data size");
        if data.is_empty() {
            return;
        }
        for ty in rect.y0 / t..=(rect.y1 - 1) / t {
            for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                let (x0, x1) = (rect.x0.max(tx * t), rect.x1.min((tx + 1) * t));
                let (y0, y1) = (rect.y0.max(ty * t), rect.y1.min((ty + 1) * t));
                // The row of `data` and the row of the tile, for each `y`.
                let rows = (y0..y1).map(|y| {
                    let from = (y - rect.y0) * width + (x0 - rect.x0);
                    let to = (y - ty * t) * t + (x0 - tx * t);
                    (&data[from..from + x1 - x0], to..to + x1 - x0)
                });
                let tile = &mut self.tiles[index];
                let same = rows.clone().all(|(new, to)| match tile.as_deref() {
                    Some(tile) => tile[to] == *new,
                    None => new.iter().all(|&level| level == base),
                });
                if same {
                    continue;
                }
                save_tile(&mut self.stroke, &mut self.changed, index, tile);
                let tile = Arc::make_mut(tile.get_or_insert_with(|| vec![base; t * t].into()));
                for (new, to) in rows {
                    tile[to].copy_from_slice(new);
                }
                if let Some(changed) = changed.as_deref_mut() {
                    // A part that goes on from the last one in its row
                    // joins it.
                    match changed.last_mut() {
                        Some(last) if (last.y0, last.y1, last.x1) == (y0, y1, x0) => last.x1 = x1,
                        _ => changed.push(TexelRect { x0, y0, x1, y1 }),
                    }
                }
            }
        }
    }

    /// Replaces one whole face, row by row, and marks it as changed. In a
    /// stroke, the old tiles go into the undo entry.
    pub fn store_face(&mut self, face: usize, levels: &[u16]) {
        self.store_rows(face, 0, levels);
    }

    /// Replaces whole rows of one face from row `y0`, and marks them as
    /// changed. `levels` holds the rows, one after the other. In a stroke,
    /// the old tiles go into the undo entry.
    pub fn store_rows(&mut self, face: usize, y0: usize, levels: &[u16]) {
        if levels.is_empty() {
            return;
        }
        let rect = TexelRect {
            x0: 0,
            y0,
            x1: self.n,
            y1: y0 + levels.len() / self.n,
        };
        self.store_rect(face, rect, levels);
        self.mark_dirty(face, rect);
    }

    /// The texels of a rectangle that can go past the face edges, row by row.
    fn read_past_edges(&self, face: usize, x0: i64, y0: i64, w: usize, h: usize) -> Vec<u16> {
        let n = self.n as i64;
        let (x1, y1) = (x0 + w as i64, y0 + h as i64);
        // The part of each row that is on the face.
        let (xa, xb) = (x0.clamp(0, n), x1.clamp(0, n));
        let mut out = Vec::with_capacity(w * h);
        for y in y0..y1 {
            if !(0..n).contains(&y) || xa >= xb {
                out.extend((x0..x1).map(|x| self.get(face, x, y)));
                continue;
            }
            out.extend((x0..xa).map(|x| self.get(face, x, y)));
            let row = TexelRect {
                x0: xa as usize,
                y0: y as usize,
                x1: xb as usize,
                y1: y as usize + 1,
            };
            self.read_rect(face, row, &mut out);
            out.extend((xb..x1).map(|x| self.get(face, x, y)));
        }
        out
    }

    /// The direction of a texel center.
    pub fn texel_dir(&self, face: usize, x: usize, y: usize) -> V3 {
        face_dir(face, self.flat[x], self.flat[y])
    }

    /// The solid angle of one texel, in steradians.
    pub fn texel_solid_angle(&self, x: usize, y: usize) -> f64 {
        // d(flat)/d(index) at the texel center, then the flat-face area factor.
        let n = self.n as f64;
        let (fu, fv) = (self.flat[x], self.flat[y]);
        let step = |f: f64| (1.0 + f * f) * FRAC_PI_4 * 2.0 / n;
        step(fu) * step(fv) / (1.0 + fu * fu + fv * fv).powf(1.5)
    }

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

/// A hash of a lattice point. The shader has the same steps on 32-bit whole
/// numbers, so it gives the same bits.
pub(crate) fn hash(ix: u32, iy: u32, iz: u32, seed: u32) -> u32 {
    let mut h = seed
        ^ 0x9e37_79b9
        ^ ix.wrapping_mul(0x8da6_b343)
        ^ iy.wrapping_mul(0xd816_3841)
        ^ iz.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

/// A noise vector at a point, with each part from -1 to 1. Each lattice
/// point with whole coordinates has a vector from `hash`, and the noise
/// changes smoothly between the 8 lattice points around the point.
pub(crate) fn noise3(p: V3, seed: u32) -> V3 {
    let cell = p.map(f64::floor);
    let [ix, iy, iz] = cell.map(|c| c as i32 as u32);
    let [tx, ty, tz] = [0, 1, 2].map(|k| {
        let t = p[k] - cell[k];
        t * t * (3.0 - 2.0 * t)
    });
    let corner = |dx: u32, dy: u32, dz: u32| {
        let h = hash(
            ix.wrapping_add(dx),
            iy.wrapping_add(dy),
            iz.wrapping_add(dz),
            seed,
        );
        // Three numbers of 10 bits each.
        [h, h >> 10, h >> 20].map(|k| (f64::from(k & 1023) - 511.5) / 511.5)
    };
    let between = |a: V3, b: V3, t: f64| add(a, scale(add(b, scale(a, -1.0)), t));
    let along_x = |dy: u32, dz: u32| between(corner(0, dy, dz), corner(1, dy, dz), tx);
    let along_y = |dz: u32| between(along_x(0, dz), along_x(1, dz), ty);
    between(along_y(0), along_y(1), tz)
}

/// The bend of the shape mode at a shape of -1 or 1.
pub const SHAPE_BEND: f64 = 4.0;

/// The target of the shape mode for a texel at `old`, with `low` and `high`
/// the lowest level and the highest level near it. The curve goes from `low`
/// to `high`. A bend below 1 raises its middle, and a bend above 1 lowers it.
/// The slope of the curve is the inverse of the bend at `low` and the bend at
/// `high`. The target is on the side of sea level of `old`.
pub(crate) fn shape_level(old: f64, low: f64, high: f64, bend: f64, sea: f64) -> f64 {
    let span = high - low;
    if span <= 0.0 {
        return old;
    }
    let t = (old - low) / span;
    let target = low + span * t / (t + bend * (1.0 - t));
    if old < sea {
        target.min(sea - 1.0)
    } else {
        target.max(sea)
    }
}

/// The step level of the terrace mode that is nearest to `old`. The step
/// levels are `sea` and each multiple of `step` above and below it. A tie
/// goes to the higher step, as on the GPU. Sea level is land, so the target
/// of a texel below sea level is one level below it at most.
pub(crate) fn terrace_level(old: f64, sea: f64, step: u16) -> f64 {
    let step = f64::from(step.max(1));
    let level = sea + ((old - sea) / step + 0.5).floor() * step;
    if old < sea {
        level.min(sea - 1.0)
    } else {
        level
    }
}

/// The width of the change of the coastline mode on the side of the new
/// shore toward the old shore, as a multiple of the shift of the shore. The
/// target then rises with the start level, so the ground does not fold.
pub const COAST_SPREAD: f64 = 2.0;

/// The width of the change of the coastline mode on the far side of the new
/// shore, as a multiple of the shift of the shore. Land above a new bay and
/// the sea floor below a new cape change only in this narrow strip.
pub const COAST_EDGE: f64 = 1.0;

/// The weight of each octave of the noise of the coastline mode, as a part
/// of the weight of the octave before it. A coast is rougher than the
/// noise of the noise mode.
pub const COAST_GAIN: f64 = 0.65;

/// The least and the largest weight of each octave of the coastline mode, as
/// a part of the weight of the octave before it. `Stamp::relief` sets it.
pub const COAST_DETAIL: [f64; 2] = [0.5, 0.85];

/// The most octaves of the coastline mode. Its smallest octave has features
/// of 2 texel steps at any scale.
pub const COAST_OCTAVES: u32 = 16;

/// The weight of each octave of a coastline stamp, as a part of the weight
/// of the octave before it. A relief of 0 gives `COAST_GAIN`.
pub(crate) fn coast_gain(stamp: &Stamp) -> f64 {
    if stamp.relief > 0.0 {
        stamp.relief.clamp(COAST_DETAIL[0], COAST_DETAIL[1])
    } else {
        COAST_GAIN
    }
}

/// The target level of a coastline stamp for a texel at `start` at the start
/// of the stroke, with the fractal noise `value` from -1 to 1.
pub(crate) fn coast_level(start: f64, sea: f64, value: f64, stamp: &Stamp) -> f64 {
    start + coast_change(start, sea, coast_shift(value, stamp))
}

/// The shift of the shore of a coastline stamp, in levels, for the fractal
/// noise `value`. The new shore is where the start level is `sea - shift`.
fn coast_shift(value: f64, stamp: &Stamp) -> f64 {
    let size = if value > 0.0 {
        stamp.strength
    } else {
        stamp.lower
    };
    size * value
}

/// The change of a texel at `level` that moves the shore by `shift`. The
/// level at the new shore goes to sea level, and the change fades to 0 at
/// `COAST_SPREAD` times the shift toward the old shore and at `COAST_EDGE`
/// times the shift away from it.
fn coast_change(level: f64, sea: f64, shift: f64) -> f64 {
    let from = level - (sea - shift);
    let spread = if from * shift > 0.0 {
        COAST_SPREAD
    } else {
        COAST_EDGE
    };
    let t = (from.abs() / (spread * shift.abs()).max(1.0)).min(1.0);
    shift * (1.0 - t * t) * (1.0 - t * t)
}

/// The curves of `lines` that can have an inlet at a texel in `bin`: those
/// near the bins of the `inlet_ring` around it. `texel` is the angle of one
/// texel step.
pub(crate) fn inlet_curves(
    stamp: &Stamp,
    lines: &ChannelLines,
    bin: usize,
    texel: f64,
) -> Vec<u32> {
    let ring = inlet_ring(stamp, lines.largest_area(), lines.bin_angle(), texel);
    let mut near = lines.ring_curves(bin, ring);
    // A texel of the bin is less than one bin angle from its center. A curve
    // farther from the center than that and its widest inlet has no inlet
    // in the bin.
    let center = lines.bin_center(bin);
    let reference = inlet_reference(stamp);
    near.retain(|&k| {
        let curve = &lines.curves()[k as usize];
        let widest = curve.areas.into_iter().fold(0.0, f64::max);
        let reach = inlet_width(&stamp.inlet, widest, reference, texel) * inlet_reach(stamp);
        curve.nearest(center).0 <= reach + lines.bin_angle()
    });
    near
}

/// The target level of a coastline stamp with the inlets of the curves
/// `near` of `lines` at the texel at `p`. Each curve gives a floor and a
/// weight. The lowest floor is the new start level, and the largest weight
/// fades the noise. With no lines, it is `coast_level`. `texel` is the
/// angle of one texel step.
pub(crate) fn coast_target(
    start: f64,
    sea: f64,
    value: f64,
    stamp: &Stamp,
    lines: Option<(&ChannelLines, &[u32])>,
    p: V3,
    texel: f64,
) -> f64 {
    let Some((lines, near)) = lines else {
        return coast_level(start, sea, value, stamp);
    };
    let inlet = &stamp.inlet;
    let fjord = inlet.kind == InletKind::Fjord;
    let reference = inlet_reference(stamp);
    let (mut floor, mut most, mut halo) = (start, 0.0f64, 0.0f64);
    // The noise of the walls, only where a fjord reaches.
    let mut wall = None;
    for curve in near.iter().map(|&k| &lines.curves()[k as usize]) {
        let (d, [level, area, _]) = curve.nearest(p);
        let size = channel_size(area);
        let width = inlet_width(inlet, area, reference, texel);
        // 1 at the mouth and 0 where the river is `reach` above the sea.
        let k = 1.0 - smoothstep(level - sea, 0.0, (inlet.reach * size).max(1.0));
        let (bottom, weight) = if fjord {
            if k <= 0.0 {
                continue;
            }
            // The fjord narrows to its head.
            let width = width * (FJORD_HEAD + (1.0 - FJORD_HEAD) * k.sqrt());
            halo = halo.max(k * (1.0 - smoothstep(d, 0.0, FJORD_HALO * width)));
            if d >= (1.0 + FJORD_WALL) * width {
                continue;
            }
            let wall = *wall.get_or_insert_with(|| fjord_wall(p, stamp));
            let d = d + FJORD_WALL * width * wall;
            let across = 1.0 - smoothstep(d, 0.6 * width, width);
            let bottom = level - (level - sea + inlet.depth * size) * k;
            (bottom, across * (2.0 * k).min(1.0))
        } else {
            let t = (d / width).min(1.0);
            let across = (1.0 - t * t) * (1.0 - t * t);
            (sea - inlet.depth * size, across * k)
        };
        floor = floor.min(start - (start - bottom).max(0.0) * weight);
        most = most.max(weight);
    }
    // The coast noise is larger near the mouth of a fjord.
    let islands = 1.0 + (FJORD_ISLANDS - 1.0) * halo;
    floor
        + coast_change(
            floor,
            sea,
            coast_shift(value, stamp) * islands * (1.0 - most),
        )
}

/// The drained area where the inlets of a stamp have their width, in
/// steradians.
fn inlet_reference(stamp: &Stamp) -> f64 {
    stamp.channel.reference * INLET_REFERENCE_KM2 / REFERENCE_AREA_KM2
}

/// The width of the inlet of a river that drains `area` steradians, in
/// radians. It is one texel step `texel` at least.
fn inlet_width(inlet: &Inlet, area: f64, reference: f64, texel: f64) -> f64 {
    let grow = (area.max(0.0) / reference)
        .powf(0.25)
        .max(INLET_LEAST_WIDTH);
    (inlet.width * grow).max(texel)
}

/// The number of bins around the bin of a texel that hold each curve whose
/// inlet reaches the texel. `largest` is the largest drained area of the
/// lines, and `bin` is the angle of one bin.
pub(crate) fn inlet_ring(stamp: &Stamp, largest: f64, bin: f64, texel: f64) -> usize {
    if bin <= 0.0 {
        return 0;
    }
    let widest = inlet_width(&stamp.inlet, largest, inlet_reference(stamp), texel);
    (widest * inlet_reach(stamp) / (bin * SMALLEST_STEP)).ceil() as usize + 1
}

/// The distance from a curve where its inlet has an effect, as a multiple
/// of the width. A fjord has a halo of islands around it.
fn inlet_reach(stamp: &Stamp) -> f64 {
    if stamp.inlet.kind == InletKind::Fjord {
        FJORD_HALO
    } else {
        1.0
    }
}

/// The width of a fjord at its head, as a part of its width at the mouth.
pub const FJORD_HEAD: f64 = 0.15;

/// The largest move of the walls of a fjord by their noise, as a part of
/// the width.
pub const FJORD_WALL: f64 = 0.45;

/// The number of octaves of the noise of the walls of a fjord.
pub const FJORD_WALL_OCTAVES: u32 = 4;

/// The size of the largest features of the noise of the walls of a fjord,
/// as a multiple of `Inlet::width`.
pub const FJORD_WALL_SCALE: f64 = 2.0;

/// The salt of the seed of the noise of the walls of a fjord.
const FJORD_WALL_SALT: u32 = 0x5f3a_c71d;

/// The distance of the edge of the halo of islands around a fjord, as a
/// multiple of its width.
pub const FJORD_HALO: f64 = 3.0;

/// The largest factor of the size of the coast noise in the halo of a
/// fjord at its mouth.
pub const FJORD_ISLANDS: f64 = 3.0;

/// The noise of the walls of the fjords of a stamp at `p`, from -1 to 1.
pub(crate) fn fjord_wall(p: V3, stamp: &Stamp) -> f64 {
    let wall = Stamp {
        scale: FJORD_WALL_SCALE * stamp.inlet.width,
        seed: stamp.seed ^ FJORD_WALL_SALT,
        ridged: false,
        invert: false,
        grain: 0.0,
        ..*stamp
    };
    fractal_with(p, &wall, FJORD_WALL_OCTAVES, COAST_GAIN)
}

/// The channel lines and the bin of texel `x`, `y` of a face with
/// `face_size` texels along one side, at direction `p`. The window comes
/// first where it covers the texel. With `straight`, the lines are the
/// straightened lines.
fn lines_at<'a>(
    channels: Option<&'a ChannelMap>,
    window: Option<&'a ChannelWindow>,
    (face, x, y, face_size): (usize, usize, usize, usize),
    p: V3,
    straight: bool,
) -> Option<(&'a ChannelLines, usize)> {
    let in_window = window.and_then(|channels| {
        let window = channels.window();
        let (u, v) = if window.face == face {
            window.channel_of_texel(x as i64, y as i64)
        } else {
            window.channel_of_dir(p)?
        };
        if !window.covers(u, v) {
            return None;
        }
        let lines = if straight {
            channels.straight_lines()
        } else {
            channels.lines()
        };
        Some((lines, lines.window_bin(0.5 * (u + 0.5), 0.5 * (v + 0.5))?))
    });
    in_window.or_else(|| {
        let channels = channels?;
        let lines = if straight {
            channels.straight_lines()
        } else {
            channels.lines()
        };
        Some((lines, lines.texel_bin(face, x, y, face_size)?))
    })
}

/// The number of octaves of the noise mode on a face with `n` texels along
/// one side. The smallest octave has features of 2 texel steps or more.
pub(crate) fn noise_octaves(scale: f64, n: usize) -> u32 {
    octaves_to(scale, n, NOISE_OCTAVES)
}

/// The number of octaves of a stamp of `mode`, as `noise_octaves` gives
/// them. The coastline mode has up to `COAST_OCTAVES`.
pub(crate) fn mode_octaves(mode: Mode, scale: f64, n: usize) -> u32 {
    match mode {
        Mode::Coastline => octaves_to(scale, n, COAST_OCTAVES),
        _ => noise_octaves(scale, n),
    }
}

fn octaves_to(scale: f64, n: usize, most: u32) -> u32 {
    let step = FRAC_PI_2 / n as f64;
    let count = (scale / (2.0 * step)).log2().floor() as i64 + 1;
    count.clamp(1, i64::from(most)) as u32
}

/// The fractal noise of a noise stamp at a unit direction, from -1 to 1. It
/// is a sum of `octaves` noises. Each octave has features of half the size
/// and half the weight of the one before it. In the ridged variant, each
/// octave is folded at zero, so its value is high where the noise is near
/// zero. The inverted ridged noise is the ridged noise times -1.
pub(crate) fn fractal(p: V3, stamp: &Stamp, octaves: u32) -> f64 {
    fractal_with(p, stamp, octaves, 0.5)
}

/// The fractal noise of `fractal`, where the weight of each octave is `gain`
/// times the weight of the one before it.
pub(crate) fn fractal_with(p: V3, stamp: &Stamp, octaves: u32, gain: f64) -> f64 {
    let p = match grain_axis(stamp) {
        Some(axis) => {
            // The part of `p` in the plane of the great circle shrinks, and
            // the part across it stays.
            let g = 1.0 + stamp.grain;
            add(
                scale(p, 1.0 / g),
                scale(axis, (1.0 - 1.0 / g) * dot(p, axis)),
            )
        }
        None => p,
    };
    let (mut sum, mut total) = (0.0, 0.0);
    let (mut size, mut weight) = (stamp.scale, 1.0);
    for octave in 0..octaves {
        let seed = stamp.seed ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
        let v = noise3(p.map(|c| c / size), seed)[0];
        let v = if stamp.ridged { 1.0 - 2.0 * v.abs() } else { v };
        sum += weight * v;
        total += weight;
        size *= 0.5;
        weight *= gain;
    }
    if stamp.ridged && stamp.invert {
        -sum / total
    } else {
        sum / total
    }
}

/// The axis of the great circle of the move of a noise stamp, a unit vector,
/// or `None` if the stamp has no grain. The axis does not change along a
/// great circle, so the stamps of a straight stroke share one noise.
pub(crate) fn grain_axis(stamp: &Stamp) -> Option<V3> {
    if stamp.grain <= 0.0 {
        return None;
    }
    let axis = cross(stamp.center, stamp.motion);
    let len = length(axis);
    (len > 1e-12).then(|| scale(axis, 1.0 / len))
}

/// The offset of a warp stamp at a unit direction, on a face with `n` texels
/// along one side. The offset is square to the direction. Its length is the
/// angle in radians, and it is no more than the strength times the effect of
/// the brush. The offset is zero outside the brush and near the brush edge,
/// so the offset place is in the brush.
fn warp_offset(stamp: &Stamp, n: usize, p: V3) -> V3 {
    let cos_angle = dot(stamp.center, p);
    if cos_angle <= stamp.radius.cos() {
        return [0.0; 3];
    }
    let angle = cos_angle.min(1.0).acos();
    let hard = stamp.hardness.clamp(0.0, 0.999);
    let amount = falloff(angle / stamp.radius, hard) * stamp.flow;
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    let len = (stamp.strength * amount).min(stamp.radius - angle - margin);
    if len <= 0.0 {
        return [0.0; 3];
    }
    let v = noise3(p.map(|c| c / stamp.scale), stamp.seed);
    // The part of the noise vector along the ground.
    let t = add(v, scale(p, -dot(v, p)));
    scale(t, len / length(t).max(1.0))
}

/// The offset of a push stamp at a unit direction, on a face with `n` texels
/// along one side. The offset is square to the direction and points back
/// along the motion. Its length is the angle in radians: the length of the
/// motion times the effect of the brush. The offset is zero outside the
/// brush and near the brush edge, so the offset place is in the brush.
fn push_offset(stamp: &Stamp, n: usize, p: V3) -> V3 {
    let cos_angle = dot(stamp.center, p);
    if cos_angle <= stamp.radius.cos() {
        return [0.0; 3];
    }
    let angle = cos_angle.min(1.0).acos();
    let hard = stamp.hardness.clamp(0.0, 0.999);
    let amount = falloff(angle / stamp.radius, hard) * stamp.flow;
    // The part of the motion along the ground at `p`.
    let t = add(stamp.motion, scale(p, -dot(stamp.motion, p)));
    let full = length(t);
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    let len = (length(stamp.motion) * amount).min(stamp.radius - angle - margin);
    if len <= 0.0 || full == 0.0 {
        return [0.0; 3];
    }
    scale(t, -len / full)
}

/// The texel index for an equal-angle coordinate, on a face with `n` texels
/// along one side.
fn texel_index(n: usize, s: f64) -> usize {
    (((s + 1.0) * 0.5 * n as f64).floor().max(0.0) as usize).min(n - 1)
}

/// The effect of a brush at `k` radii from its center, from 0 to 1. `hard`
/// is the part of the radius with full effect.
pub(crate) fn falloff(k: f64, hard: f64) -> f64 {
    if k <= hard {
        return 1.0;
    }
    let k = (k - hard) / (1.0 - hard);
    1.0 - k * k * (3.0 - 2.0 * k)
}

/// The texels of one face that a brush circle can touch. The face has `n`
/// texels along one side.
pub(crate) fn brush_rect(n: usize, face: usize, center: V3, radius: f64) -> Option<TexelRect> {
    let axis = face / 2;
    let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
    // A face point is at most 54.74 degrees from the face center.
    if center[axis] * sign < (0.9554 + radius).cos() {
        return None;
    }
    // Two vectors that are square to the center and to each other.
    let other = if center[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let e1 = normalize(cross(center, other));
    let e2 = cross(center, e1);
    let (sr, cr) = radius.sin_cos();
    let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    const SAMPLES: usize = 32;
    for i in 0..=SAMPLES {
        // The last sample is the center.
        let p = if i == SAMPLES {
            center
        } else {
            let (s, c) = (i as f64 / SAMPLES as f64 * TAU).sin_cos();
            [
                center[0] * cr + (e1[0] * c + e2[0] * s) * sr,
                center[1] * cr + (e1[1] * c + e2[1] * s) * sr,
                center[2] * cr + (e1[2] * c + e2[2] * s) * sr,
            ]
        };
        let depth = (p[axis] * sign).max(0.02);
        let (a, b) = (p[ua] / depth, p[va] / depth);
        a0 = a0.min(a);
        a1 = a1.max(a);
        b0 = b0.min(b);
        b1 = b1.max(b);
    }
    // The samples cut the corners of the true outline, so add a margin.
    let margin = 0.02 * (a1 - a0).max(b1 - b0);
    let (a0, a1, b0, b1) = (a0 - margin, a1 + margin, b0 - margin, b1 + margin);
    if a0 > 1.0 || a1 < -1.0 || b0 > 1.0 || b1 < -1.0 {
        return None;
    }
    let lo = |a: f64| texel_index(n, warp(a.clamp(-1.0, 1.0))).saturating_sub(1);
    let hi = |a: f64| (texel_index(n, warp(a.clamp(-1.0, 1.0))) + 2).min(n);
    Some(TexelRect {
        x0: lo(a0),
        y0: lo(b0),
        x1: hi(a1),
        y1: hi(b1),
    })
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
