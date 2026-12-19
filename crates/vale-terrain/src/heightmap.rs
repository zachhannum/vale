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
mod tests {
    use super::*;
    use crate::bands::{MIN_BAND, SEA_LEVEL};
    use crate::channel::{ChannelLines, channel_size};
    use crate::flow::tests::equator_valley;
    use crate::flow::{
        CoarseHeights, FlowMap, NONE, OUT, Window, WindowHeights, channel_map, drain, sea,
        window_channels,
    };
    use crate::math::{angle, arc_motion, dir_to_lonlat, lonlat_to_dir};
    use crate::range::{RangeLine, RangeSpec};
    use crate::ridge::{Ridge, RidgeLine};

    fn raise(center: V3, radius: f64) -> Stamp {
        Stamp {
            center,
            radius,
            hardness: 1.0,
            flow: 1.0,
            mode: Mode::Raise,
            level: 0,
            strength: 1000.0,
            lower: 1000.0,
            talus: 0.0,
            scale: 0.1,
            seed: 1,
            motion: [0.0; 3],
            ridged: false,
            relief: 0.0,
            grain: 0.0,
            channel: ChannelShape::default(),
            invert: false,
            inlet: Inlet::default(),
            limits: Limits::default(),
        }
    }

    #[test]
    fn a_paint_after_a_snapshot_leaves_the_snapshot_and_copies_only_its_tiles() {
        fn shared<T: Send + Sync>() {}
        shared::<Heightmap>();

        let n = 256;
        let mut map = Heightmap::with_tile_size(n, 32, 100);
        let (a, b) = (lonlat_to_dir(0.0, 0.0), lonlat_to_dir(180.0, 0.0));
        map.begin_stroke();
        map.stamp(&raise(a, 0.05));
        map.stamp(&raise(b, 0.05));
        map.end_stroke();
        map.take_reset();
        map.take_dirty();
        map.clear_changes();

        let snapshot = map.snapshot();
        assert!(!snapshot.can_undo() && !snapshot.has_changes());
        assert_eq!(snapshot.dirty, [None; FACES]);
        assert!(!snapshot.reset);
        let same = |x: &Option<Tile>, y: &Option<Tile>| match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            (None, None) => true,
            _ => false,
        };
        assert!(map.allocated_tiles() > 0);
        assert!(
            map.tiles
                .iter()
                .zip(&snapshot.tiles)
                .all(|(x, y)| same(x, y))
        );
        let before: Vec<Option<Vec<u16>>> = (0..map.tiles.len())
            .map(|index| map.tile(index).map(<[u16]>::to_vec))
            .collect();

        // A stroke, a stamp with no stroke, and one texel.
        map.begin_stroke();
        map.stamp(&raise(a, 0.05));
        map.end_stroke();
        map.stamp(&raise(lonlat_to_dir(90.0, 0.0), 0.05));
        map.set(5, 0, 0, 7);
        let painted: Vec<usize> = map.changed().collect();
        assert!(painted.len() > 2);
        for (index, before) in before.iter().enumerate() {
            assert_eq!(snapshot.tile(index), before.as_deref(), "tile {index}");
            let kept = same(&map.tiles[index], &snapshot.tiles[index]);
            assert_eq!(kept, !painted.contains(&index), "tile {index}");
        }
        assert_eq!(snapshot.sample(a), map.sample(b));
        assert!(map.sample(a) > snapshot.sample(a));

        // A paint on the snapshot leaves the first heightmap.
        let mut snapshot = snapshot;
        let level = map.sample(b);
        snapshot.stamp(&raise(b, 0.05));
        assert_eq!(map.sample(b), level);
        assert!(snapshot.sample(b) > level);
    }

    #[test]
    fn solid_angles_sum_to_the_sphere() {
        let map = Heightmap::new(64, 0);
        let mut sum = 0.0;
        for y in 0..64 {
            for x in 0..64 {
                sum += map.texel_solid_angle(x, y);
            }
        }
        let sphere = 4.0 * std::f64::consts::PI;
        assert!((sum * 6.0 - sphere).abs() / sphere < 1e-3, "{}", sum * 6.0);
    }

    /// The ground area that one stamp changes, in steradians. A texel that
    /// the brush covers in part counts by the part of the full rise. The
    /// tiles are small, so the stamp crosses many tile edges.
    fn painted_area(center: V3, radius: f64) -> f64 {
        let n = 256;
        let mut map = Heightmap::with_tile_size(n, 32, 0);
        map.stamp(&raise(center, radius));
        let mut area = 0.0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let rise = f64::from(map.get(face, x as i64, y as i64)) / 1000.0;
                    area += rise * map.texel_solid_angle(x, y);
                }
            }
        }
        area
    }

    /// The design goal: the brush is the same circle at every place on the
    /// sphere, with no stretch at a pole, a face edge, or a cube corner.
    #[test]
    fn brush_covers_the_same_ground_everywhere() {
        let radius: f64 = 0.12;
        let cap = TAU * (1.0 - radius.cos());
        let places = [
            ("equator", lonlat_to_dir(0.0, 0.0)),
            ("north pole", lonlat_to_dir(0.0, 90.0)),
            ("face edge", lonlat_to_dir(45.0, 0.0)),
            ("cube corner", lonlat_to_dir(45.0, 35.264)),
            ("mid latitude", lonlat_to_dir(-73.0, 61.0)),
            ("south", lonlat_to_dir(160.0, -80.0)),
        ];
        for (name, center) in places {
            let area = painted_area(center, radius);
            assert!(
                (area - cap).abs() / cap < 0.02,
                "{name}: painted {area}, cap {cap}"
            );
        }
    }

    /// The texel rectangle must not cut the brush. Compare with a stamp that
    /// tests every texel of every face.
    #[test]
    fn stamp_rect_holds_the_full_brush() {
        let n = 128;
        let map = Heightmap::new(n, 0);
        let radii = [0.01, 0.08, MAX_BRUSH_RADIUS];
        for lat in (-90..=90).step_by(15) {
            for lon in (-180..180).step_by(15) {
                let center = lonlat_to_dir(f64::from(lon) + 3.0, f64::from(lat));
                for radius in radii {
                    for face in 0..FACES {
                        let rect = brush_rect(map.face_size(), face, center, radius);
                        for y in 0..n {
                            for x in 0..n {
                                if angle(map.texel_dir(face, x, y), center) >= radius {
                                    continue;
                                }
                                let inside = rect.is_some_and(|r| {
                                    x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1
                                });
                                assert!(inside, "lon {lon} lat {lat} r {radius} face {face}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn large_heightmap_uses_memory_only_for_painted_tiles() {
        let n = 8192;
        let mut map = Heightmap::new(n, 100);
        assert_eq!(map.allocated_tiles(), 0);
        assert_eq!(map.memory_bytes(), 0);
        assert_eq!(map.sample(lonlat_to_dir(20.0, 10.0)), 100);

        // The brush is about 100 texels wide, so it touches 4 tiles at most.
        let center = lonlat_to_dir(20.0, 10.0);
        map.begin_stroke();
        map.stamp(&raise(center, 0.01));
        map.end_stroke();
        assert!(map.sample(center) > 100);
        assert!((1..=4).contains(&map.allocated_tiles()));
        assert!(map.memory_bytes() <= 4 * TILE_SIZE * TILE_SIZE * 2);
        assert!(map.memory_bytes() * 1000 < FACES * n * n * 2);

        // A stamp that changes no texel takes no memory.
        let flat = lonlat_to_dir(-100.0, -40.0);
        let tiles = map.allocated_tiles();
        map.stamp(&Stamp {
            mode: Mode::Smooth,
            ..raise(flat, 0.01)
        });
        assert_eq!(map.allocated_tiles(), tiles);

        assert!(map.undo());
        assert_eq!(map.allocated_tiles(), 0);
    }

    /// A code that is different for each texel of a map with faces of 64.
    fn code(face: usize, x: usize, y: usize) -> u16 {
        (face * 4096 + y * 64 + x) as u16
    }

    /// Each row is one face. The four numbers are the faces past the +u, -u,
    /// +v, and -v edges. This follows from the layout in `cube.rs`.
    const NEXT_FACE: [[usize; 4]; FACES] = [
        [2, 3, 4, 5],
        [2, 3, 4, 5],
        [4, 5, 0, 1],
        [4, 5, 0, 1],
        [0, 1, 2, 3],
        [0, 1, 2, 3],
    ];

    /// The test reads along the middle row or column of each face, where the
    /// texel grids of two faces line up.
    #[test]
    fn read_past_a_face_edge_gets_the_next_face() {
        let n = 64;
        let mut map = Heightmap::with_tile_size(n, 16, 0);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    map.set(face, x, y, code(face, x, y));
                }
            }
        }
        let (n, mid) = (n as i64, n / 2);
        for (face, &[pu, nu, pv, nv]) in NEXT_FACE.iter().enumerate() {
            for k in 0..16 {
                // The texel `k` steps past the shared edge, on the next face.
                // A positive face meets its neighbors at their far edges.
                let depth = if face % 2 == 0 { 63 - k } else { k };
                let k = k as i64;
                let m = mid as i64;
                // Past a u edge, the depth runs along v of the next face.
                assert_eq!(map.get(face, n + k, m), code(pu, mid, depth));
                assert_eq!(map.get(face, -1 - k, m), code(nu, mid, depth));
                // Past a v edge, the depth runs along u of the next face.
                assert_eq!(map.get(face, m, n + k), code(pv, depth, mid));
                assert_eq!(map.get(face, m, -1 - k), code(nv, depth, mid));
            }
        }
    }

    #[test]
    fn read_rect_joins_tiles() {
        let n = 64;
        let mut map = Heightmap::with_tile_size(n, 16, 7);
        map.set(1, 20, 30, 500);
        let rect = TexelRect {
            x0: 10,
            y0: 28,
            x1: 40,
            y1: 34,
        };
        let mut out = Vec::new();
        map.read_rect(1, rect, &mut out);
        assert_eq!(out.len(), 30 * 6);
        for (i, &level) in out.iter().enumerate() {
            let (x, y) = (10 + i % 30, 28 + i / 30);
            assert_eq!(level, if (x, y) == (20, 30) { 500 } else { 7 });
        }
    }

    /// The mean of the texels of the face in one block, from single reads.
    fn block_mean(map: &Heightmap, face: usize, x: usize, y: usize, factor: usize) -> u16 {
        let n = map.face_size();
        let (mut sum, mut count) = (0u64, 0u64);
        for sy in y * factor..((y + 1) * factor).min(n) {
            for sx in x * factor..((x + 1) * factor).min(n) {
                sum += u64::from(map.get(face, sx as i64, sy as i64));
                count += 1;
            }
        }
        ((sum + count / 2) / count) as u16
    }

    fn reduced(map: &Heightmap, face: usize, rect: TexelRect, factor: usize) -> Vec<u16> {
        let mut out = Vec::new();
        map.read_reduced(face, rect, factor, &mut out);
        out
    }

    #[test]
    fn a_reduced_texel_is_the_mean_of_its_texels() {
        let mut map = Heightmap::with_tile_size(64, 16, 10);
        // The block of the reduced texel at 5, 2 with a factor of 4.
        for (i, level) in [3u16, 1000, 65535, 22].into_iter().enumerate() {
            map.set(2, 20 + i, 9, level);
        }
        let rect = TexelRect {
            x0: 4,
            y0: 2,
            x1: 7,
            y1: 3,
        };
        // The sum is 66,560 plus 12 texels at 10, and 66,680 / 16 is 4167.5.
        assert_eq!(reduced(&map, 2, rect, 4), [10, 4168, 10]);
        // With a factor of 2, a block has 2 of those texels and 2 at 10.
        let rect = TexelRect {
            x0: 10,
            y0: 4,
            x1: 12,
            y1: 5,
        };
        assert_eq!(reduced(&map, 2, rect, 2), [256, 16394]);
    }

    #[test]
    fn a_tile_with_no_memory_reads_as_the_base() {
        let mut map = Heightmap::with_tile_size(64, 16, 777);
        map.set(1, 40, 40, 900);
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: 16,
            y1: 16,
        };
        assert_eq!(reduced(&map, 0, all, 4), [777; 256]);
        assert!(map.reduced_is_base(0, all, 4));
        assert!(!map.reduced_is_base(1, all, 4));
        // The tile with memory is at the reduced texels from 8 to 12.
        let near = TexelRect {
            x0: 4,
            y0: 8,
            x1: 8,
            y1: 12,
        };
        assert!(map.reduced_is_base(1, near, 4));
        assert_eq!(reduced(&map, 1, near, 4), [777; 16]);
        let at = TexelRect {
            x0: 7,
            y0: 11,
            x1: 9,
            y1: 12,
        };
        assert!(!map.reduced_is_base(1, at, 4));
        assert_eq!(map.allocated_tiles(), 1);
    }

    #[test]
    fn a_factor_of_1_reads_the_texels() {
        let mut map = Heightmap::with_tile_size(64, 16, 7);
        for i in 0..40 {
            map.set(3, 10 + i, 5 + i, 100 + i as u16);
        }
        let rect = TexelRect {
            x0: 3,
            y0: 2,
            x1: 60,
            y1: 50,
        };
        let mut plain = Vec::new();
        map.read_rect(3, rect, &mut plain);
        assert_eq!(reduced(&map, 3, rect, 1), plain);
        assert_eq!(rect.reduced(1), rect);
    }

    /// A face of 70 has 18 reduced texels along one side with a factor of 4,
    /// and the last one has 2 texels along that side. With a factor of 32, a
    /// block has texels in four tiles.
    #[test]
    fn a_reduced_rect_crosses_tiles_and_the_face_edge() {
        let n = 70;
        let mut map = Heightmap::with_tile_size(n, 16, 50);
        for y in 0..n {
            for x in (y % 3..n).step_by(3) {
                // The tiles of one row and one column keep no memory.
                if x / 16 != 2 && y / 16 != 1 {
                    map.set(4, x, y, (x * 331 + y * 7919) as u16);
                }
            }
        }
        for factor in [2, 4, 16, 32] {
            let size = n.div_ceil(factor);
            let rects = [
                TexelRect {
                    x0: 0,
                    y0: 0,
                    x1: size,
                    y1: size,
                },
                TexelRect {
                    x0: size / 3,
                    y0: size / 2,
                    x1: size,
                    y1: size,
                },
            ];
            for rect in rects {
                let out = reduced(&map, 4, rect, factor);
                let width = rect.x1 - rect.x0;
                assert_eq!(out.len(), width * (rect.y1 - rect.y0));
                for (i, &level) in out.iter().enumerate() {
                    let (x, y) = (rect.x0 + i % width, rect.y0 + i / width);
                    assert_eq!(level, block_mean(&map, 4, x, y, factor), "{factor} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn a_dirty_rect_maps_to_the_reduced_texels_that_cover_it() {
        let rect = TexelRect {
            x0: 9,
            y0: 16,
            x1: 17,
            y1: 24,
        };
        let covering = TexelRect {
            x0: 1,
            y0: 2,
            x1: 3,
            y1: 3,
        };
        assert_eq!(rect.reduced(8), covering);
    }

    /// Face 2 is high and face 0 is low. A smooth stamp on face 0, at the
    /// shared edge, must raise face 0.
    #[test]
    fn smooth_reads_the_next_face() {
        let n = 64;
        let mut map = Heightmap::with_tile_size(n, 16, 0);
        for y in 0..n {
            for x in 0..n {
                map.set(2, x, y, 10000);
            }
        }
        map.stamp(&Stamp {
            mode: Mode::Smooth,
            ..raise(lonlat_to_dir(43.0, 0.0), 0.1)
        });
        assert!(map.get(0, n as i64 - 1, n as i64 / 2) > 0);
    }

    #[test]
    fn undo_puts_back_the_stroke() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        let center = lonlat_to_dir(45.0, 0.0);
        map.begin_stroke();
        map.stamp(&Stamp {
            hardness: 0.5,
            strength: 500.0,
            ..raise(center, 0.2)
        });
        assert!(map.end_stroke());
        assert!(map.sample(center) > 100);
        assert!(map.undo());
        assert_eq!(map.allocated_tiles(), 0);
        assert_eq!(map.sample(center), 100);
    }

    fn rect(x0: usize, y0: usize, x1: usize, y1: usize) -> TexelRect {
        TexelRect { x0, y0, x1, y1 }
    }

    #[test]
    fn the_dirty_parts_of_loaded_tiles_are_the_tiles() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        map.take_dirty_parts();
        let tile = vec![7; 16 * 16];
        // Two tiles side by side in one row, and one far from them.
        map.load_tile(1, 0, 0, &tile);
        map.load_tile(1, 1, 0, &tile);
        map.load_tile(1, 3, 3, &tile);
        map.clear_tile(2, 2, 1);
        assert_eq!(
            map.take_dirty_parts(),
            [(1, rect(0, 0, 32, 16)), (1, rect(48, 48, 64, 64))]
        );
        assert!(map.take_dirty_parts().is_empty());
        map.mark_reset();
        assert_eq!(map.take_dirty_parts().len(), FACES);
    }

    #[test]
    fn many_dirty_parts_become_the_rectangle_around_them() {
        let n = 2 * MAX_DIRTY_PARTS;
        let mut map = Heightmap::with_tile_size(n, 1, 100);
        map.take_dirty_parts();
        for i in 0..=MAX_DIRTY_PARTS {
            map.load_tile(0, i, i, &[7]);
        }
        let all = rect(0, 0, MAX_DIRTY_PARTS + 1, MAX_DIRTY_PARTS + 1);
        assert_eq!(map.take_dirty_parts(), [(0, all)]);
    }

    #[test]
    fn store_rect_changed_gives_the_parts_in_the_changed_tiles() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        let whole = rect(4, 4, 60, 60);
        let mut data = vec![100; 56 * 56];
        // Texels in the tiles of columns 1 and 2 of row 1, and of row 3.
        data[(20 - 4) * 56 + (20 - 4)] = 5;
        data[(20 - 4) * 56 + (40 - 4)] = 5;
        data[(50 - 4) * 56 + (10 - 4)] = 5;
        let changed = map.store_rect_changed(0, whole, &data);
        assert_eq!(changed, [rect(16, 16, 48, 32), rect(4, 48, 16, 60)]);
        assert_eq!(map.get(0, 20, 20), 5);
        assert!(map.store_rect_changed(0, whole, &data).is_empty());
    }

    #[test]
    fn a_shared_tile_keeps_its_texels_after_a_change() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        assert!(map.shared_tile(0).is_none());
        map.set(0, 1, 1, 5);
        let shared = map.shared_tile(0).unwrap();
        map.set(0, 1, 1, 9);
        assert_eq!(shared[16 + 1], 5);
        assert_eq!(map.tile(0).unwrap()[16 + 1], 9);
    }

    #[test]
    fn stamp_plan_lists_the_texels_that_stamp_marks() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        let stamp = raise(lonlat_to_dir(45.0, 35.264), 5.0);
        let plan = map.stamp_plan(&stamp);
        assert_eq!(plan.stamp.radius, MAX_BRUSH_RADIUS);
        // A quarter of the radius, in texels of 90 / 64 degrees.
        assert_eq!(plan.reach, 3);
        assert_eq!(plan.rects.iter().flatten().count(), 3);
        map.take_dirty();
        map.stamp(&stamp);
        assert_eq!(map.take_dirty(), plan.rects);
        assert_eq!(map.stamp_plan(&raise(stamp.center, 0.001)).reach, 1);
    }

    #[test]
    fn base_is_the_level_of_a_fill() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        assert_eq!(map.base(), 100);
        map.set(0, 1, 1, 5);
        assert_eq!(map.base(), 100);
        map.fill(300);
        assert_eq!(map.base(), 300);
        map.undo();
        assert_eq!(map.base(), 100);
    }

    #[test]
    fn take_reset_is_true_one_time_after_a_new_base() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        assert!(map.take_reset());
        assert_eq!(map.take_dirty(), [None; FACES]);
        assert!(!map.take_reset());

        // A stamp and its undo keep the base level.
        map.begin_stroke();
        map.stamp(&raise(lonlat_to_dir(0.0, 0.0), 0.1));
        map.end_stroke();
        map.undo();
        assert!(!map.take_reset());
        assert!(map.take_dirty()[0].is_some());

        map.fill(300);
        assert!(map.take_reset());
        assert!(!map.take_reset());
        // A fill to the same level changes nothing.
        map.fill(300);
        assert!(!map.take_reset());

        map.undo();
        assert!(map.take_reset());
        assert_eq!(map.take_dirty(), [None; FACES]);

        // `take_dirty` does not clear the reset.
        map.fill(500);
        map.take_dirty();
        assert!(map.take_reset());

        map.mark_reset();
        assert!(map.take_reset());
        assert!(!map.take_reset());
    }

    #[test]
    fn allocated_rects_lists_the_tiles_with_memory() {
        let mut map = Heightmap::with_tile_size(40, 16, 0);
        assert_eq!(map.allocated_rects().count(), 0);
        map.set(1, 3, 20, 9);
        map.set(4, 39, 39, 9);
        let rect = |x0, y0, x1, y1| TexelRect { x0, y0, x1, y1 };
        // The last tile of a face stops at the face edge.
        let expected = vec![(1, rect(0, 16, 16, 32)), (4, rect(32, 32, 40, 40))];
        assert_eq!(map.allocated_rects().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn store_rect_writes_texels_and_undo_puts_them_back() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        map.set(2, 20, 20, 7);
        map.take_dirty();
        // The rectangle covers parts of 9 tiles. Only one new texel is not
        // equal to the texel in the map.
        let rect = TexelRect {
            x0: 10,
            y0: 12,
            x1: 40,
            y1: 36,
        };
        let mut data = Vec::new();
        map.read_rect(2, rect, &mut data);
        data[(33 - 12) * 30 + (35 - 10)] = 900;
        map.begin_stroke();
        map.store_rect(2, rect, &data);
        assert!(map.end_stroke());
        assert_eq!(map.take_dirty(), [None; FACES]);
        assert_eq!(map.allocated_tiles(), 2);
        assert_eq!(map.get(2, 35, 33), 900);
        assert_eq!(map.get(2, 20, 20), 7);
        let mut back = Vec::new();
        map.read_rect(2, rect, &mut back);
        assert_eq!(back, data);

        assert!(map.undo());
        assert_eq!(map.allocated_tiles(), 1);
        assert_eq!(map.get(2, 35, 33), 100);
        assert_eq!(map.get(2, 20, 20), 7);

        // Equal texels are not a change of the stroke.
        map.begin_stroke();
        map.store_rect(2, rect, &vec![100; 30 * 24][..]);
        assert!(map.end_stroke());
        map.begin_stroke();
        map.store_rect(2, rect, &vec![100; 30 * 24][..]);
        assert!(!map.end_stroke());
    }

    /// A stroke with each mode across a cube corner gives a fixed result. The
    /// sum is a hash of the levels of all texels.
    #[test]
    fn stamp_results_do_not_change() {
        let mut map = Heightmap::with_tile_size(64, 16, 30000);
        for (i, mode) in [Mode::Raise, Mode::Lower, Mode::Flatten, Mode::Smooth]
            .into_iter()
            .enumerate()
        {
            for step in 0..6 {
                map.stamp(&Stamp {
                    hardness: 0.4,
                    flow: 0.7,
                    mode,
                    level: 41000,
                    strength: 900.0,
                    ..raise(
                        lonlat_to_dir(40.0 + 2.0 * step as f64, 30.0 + i as f64),
                        0.5,
                    )
                });
            }
        }
        let mut sum = 0u64;
        for face in 0..FACES {
            for y in 0..64 {
                for x in 0..64 {
                    let level = u64::from(map.get(face, x, y));
                    sum = sum.wrapping_mul(31).wrapping_add(level);
                }
            }
        }
        assert_eq!(sum, 18151904666013036291);
    }

    /// The rise of each texel column of face 0 after a raise stroke of
    /// `radius` texels at 20 degrees to the rows. Only the columns away from
    /// the ends of the stroke are in the list.
    fn column_rises(radius: f64, hardness: f64) -> Vec<f64> {
        let n = 256;
        let texel = FRAC_PI_2 / n as f64;
        let mut map = Heightmap::with_tile_size(n, 64, 30000);
        // The stroke is a straight line in the equal-angle coordinates, so
        // the stamps are at equal steps of texels.
        let (start, end) = (-0.15, 0.15);
        let slope = 20f64.to_radians().tan();
        let spacing = 0.12 * radius * 20f64.to_radians().cos() * 2.0 / n as f64;
        let mut su = start;
        while su <= end {
            let (fu, fv) = (unwarp(su), unwarp(0.01 + slope * su));
            map.stamp(&Stamp {
                hardness,
                strength: 200.0,
                ..raise(face_dir(0, fu, fv), radius * texel)
            });
            su += spacing;
        }
        let margin = 0.02;
        (0..n)
            .filter(|&x| {
                let s = (x as f64 + 0.5) / n as f64 * 2.0 - 1.0;
                s > start + margin && s < end - margin
            })
            .map(|x| {
                (0..n)
                    .map(|y| f64::from(map.get(0, x as i64, y as i64)) - 30000.0)
                    .sum()
            })
            .collect()
    }

    /// A thin stroke puts the same amount of ground in each texel column
    /// that it crosses. With one sample at each texel center, a brush that
    /// is not much larger than a texel misses some texels and hits others.
    #[test]
    fn a_thin_stroke_is_even_from_texel_to_texel() {
        for radius in [0.6, 1.5] {
            for hardness in [0.0, 0.9] {
                let rises = column_rises(radius, hardness);
                assert!(rises.len() > 20);
                let low = rises.iter().copied().fold(f64::MAX, f64::min);
                let high = rises.iter().copied().fold(f64::MIN, f64::max);
                assert!(
                    high / low < 1.02,
                    "radius {radius}, hardness {hardness}: {low} to {high}"
                );
            }
        }
    }

    /// A brush with a wide falloff band takes one sample at each texel
    /// center.
    #[test]
    fn a_large_soft_brush_samples_the_texel_centers() {
        let n = 256;
        let texel = FRAC_PI_2 / n as f64;
        let mut map = Heightmap::with_tile_size(n, 64, 30000);
        let stamp = Stamp {
            hardness: 0.0,
            strength: 900.0,
            ..raise(face_dir(0, 0.031, -0.017), 8.5 * texel)
        };
        let falloff = Falloff::new(0, &stamp, n);
        assert!(!falloff.fine);
        map.stamp(&stamp);
        let mut changed = 0;
        for y in 0..n {
            for x in 0..n {
                let amount = falloff.amount(map.flat[x], map.flat[y]);
                assert_eq!(falloff.texel(x, y, &map.flat), amount);
                let expected = (30000.0 + amount.unwrap_or(0.0) * 900.0).round();
                assert_eq!(f64::from(map.get(0, x as i64, y as i64)), expected);
                changed += usize::from(amount.is_some());
            }
        }
        assert!(changed > 200, "{changed}");
    }

    /// The effect at a texel that a hard brush covers in part is the part
    /// that it covers.
    #[test]
    fn a_hard_brush_has_a_smooth_edge() {
        let n = 256;
        let texel = FRAC_PI_2 / n as f64;
        let stamp = raise(face_dir(0, 0.031, -0.017), 10.3 * texel);
        let falloff = Falloff::new(0, &stamp, n);
        assert!(falloff.fine);
        let flat = Heightmap::new(n, 0).flat;
        let amounts: Vec<f64> = (0..n * n)
            .filter_map(|i| falloff.texel(i % n, i / n, &flat))
            .collect();
        let part = amounts.iter().filter(|&&a| a < 0.9).count();
        assert!(part > 30, "{part}");
        // The sum of the effects is the area of the circle in texels.
        let area = amounts.iter().sum::<f64>();
        let circle = std::f64::consts::PI * 10.3 * 10.3;
        assert!((area - circle).abs() / circle < 0.01, "{area} {circle}");
    }

    /// The latitude of the river in `valley`.
    const RIVER_LAT: f64 = 0.18;

    /// Land on face 0 with a valley along the equator. The river in the
    /// valley goes west to the sea at longitude -30. The map has the channel
    /// map of its rivers.
    fn valley() -> Heightmap {
        let mut map = valley_land(256);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        assert!(channels.has_rivers());
        map.set_channels(Some(Arc::new(channels)));
        map
    }

    /// The land of `valley` with `n` texels along one side of a face, and
    /// with no channel map.
    fn valley_land(n: usize) -> Heightmap {
        let mut map = Heightmap::new(n, Elevation::default().level(-1000.0));
        let data: Vec<u16> = (0..n * n)
            .map(|i| {
                let (lon, lat) = dir_to_lonlat(map.texel_dir(0, i % n, i / n));
                let across = (lat - RIVER_LAT).abs();
                Elevation::default().level(if lon.abs() < 30.0 && across < 20.0 {
                    200.0 + 20.0 * (lon + 30.0) + 60.0 * across
                } else {
                    -1000.0
                })
            })
            .collect();
        map.store_rect(0, face_rect(n), &data);
        map
    }

    fn face_rect(n: usize) -> TexelRect {
        TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        }
    }

    /// The levels of face 0, row by row.
    fn face_levels(map: &Heightmap) -> Vec<u16> {
        let mut levels = Vec::new();
        map.read_rect(0, face_rect(map.face_size()), &mut levels);
        levels
    }

    fn carve(lon: f64, lat: f64, radius: f64) -> Stamp {
        Stamp {
            mode: Mode::Carve,
            ..raise(lonlat_to_dir(lon, lat), radius)
        }
    }

    /// The place of the texel at a direction in the result of `face_levels`.
    fn place(map: &Heightmap, lon: f64, lat: f64) -> usize {
        let (face, a, b) = face_of(lonlat_to_dir(lon, lat));
        assert_eq!(face, 0);
        map.index(warp(b)) * map.face_size() + map.index(warp(a))
    }

    #[test]
    fn carve_lowers_the_ground_along_a_river() {
        let mut map = valley();
        let before = face_levels(&map);
        map.stamp(&carve(0.0, RIVER_LAT, 0.05));
        let after = face_levels(&map);
        assert!(after.iter().zip(&before).all(|(new, old)| new <= old));
        let lowered = |lat: f64| {
            let at = place(&map, 0.0, lat);
            before[at] - after[at]
        };
        // The stamp lowers the ground by 1000 steps at most. The ground
        // 2 degrees from the large river is in the brush, on a small river.
        let (river, side) = (lowered(RIVER_LAT), lowered(RIVER_LAT + 2.0));
        assert!(river > 600 && river <= 1000, "{river}");
        assert!(side > 0 && side + 200 < river, "{side} {river}");
    }

    #[test]
    fn carve_does_not_lower_land_below_sea_level() {
        let mut map = valley();
        let sea = Elevation::default().sea_level() as u16;
        let before = face_levels(&map);
        // The river is about 1300 steps above the sea at this place. The
        // bed of the smallest channel is a quarter of the strength deep.
        for _ in 0..5 {
            map.stamp(&Stamp {
                strength: 8000.0,
                ..carve(-28.0, RIVER_LAT, 0.05)
            });
        }
        let after = face_levels(&map);
        for (new, old) in after.iter().zip(&before) {
            assert_eq!(*new >= sea, *old >= sea);
        }
        let at = place(&map, -28.0, RIVER_LAT);
        assert!(before[at] > sea + 1000);
        assert_eq!(after[at], sea);
    }

    #[test]
    fn carve_leaves_the_sea_and_ground_far_from_a_river() {
        let mut map = valley();
        let sea = Elevation::default().sea_level() as u16;
        let before = face_levels(&map);
        // The brush covers the mouth of the river and the sea next to it.
        map.stamp(&carve(-30.0, RIVER_LAT, 0.05));
        let after = face_levels(&map);
        assert!(after != before);
        for (new, old) in after.iter().zip(&before) {
            assert!(*old >= sea || new == old);
        }

        // At the top of the slope, too little land drains for a river.
        let far = carve(28.0, 19.0, 0.01);
        let channels = map.channels().expect("the map has channels").clone();
        assert_eq!(channels.at(far.center).1, 0);
        assert!(map.stamp(&far) > 0);
        assert!(face_levels(&map) == after);
    }

    /// `valley` with a channel map of cells that are 4 texels wide, and a
    /// window of `cells` cells of one texel around the river at longitude 0.
    fn valley_with_window(cells: usize) -> Heightmap {
        let mut map = valley();
        let flow = FlowMap::new(&CoarseHeights::from_fn(64, |d| map.sample(d)));
        map.set_channels(Some(Arc::new(flow.channels(6371.0))));
        let window = Window::centered(lonlat_to_dir(0.0, RIVER_LAT), 256, 1, cells);
        let channels = window_channels(&WindowHeights::new(&map, window), &flow, 6371.0);
        assert!(channels.has_rivers());
        map.set_window(Some(Arc::new(channels)));
        map
    }

    /// The distance from a direction to the nearest curve of `lines` that
    /// drains `min_area` or more, and the level and the area of that curve
    /// there.
    fn nearest_curve(lines: &ChannelLines, p: V3, min_area: f64) -> (f64, f64, f64) {
        let large = lines.curves().iter().filter(|c| c.areas[1] >= min_area);
        let (d, [level, area, _]) = large
            .map(|curve| curve.nearest(p))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .expect("the lines have curves");
        (d, level, area)
    }

    /// Half of the largest drained area of the curves near `p`. The curves
    /// that drain this area or more are the main river there.
    fn main_river(lines: &ChannelLines, p: V3) -> f64 {
        let near = lines.curves().iter().filter(|c| c.nearest(p).0 < 0.01);
        0.5 * near.map(|c| c.areas[1]).fold(0.0, f64::max)
    }

    /// A carve stroke along the river of `valley`, from `from` to `to`
    /// degrees of longitude.
    fn carve_along(map: &mut Heightmap, from: f64, to: f64, shape: ChannelShape, strength: f64) {
        let steps = ((to - from) / 0.5).round() as i32;
        for step in 0..=steps {
            map.stamp(&Stamp {
                channel: shape,
                strength,
                ..carve(from + 0.5 * f64::from(step), RIVER_LAT, 0.05)
            });
        }
    }

    /// A shape with no floodplain whose channel is `width` radians wide at
    /// the area of the river at `p`.
    fn shape_at(lines: &ChannelLines, p: V3, width: f64) -> ChannelShape {
        ChannelShape {
            width,
            reference: nearest_curve(lines, p, main_river(lines, p)).2,
            floodplain: 0.0,
        }
    }

    /// The width of the bed of the channel across the river at longitude 0,
    /// in radians, and the drained area there. The bed is the ground below
    /// the floodplain level by more than half of the depth of the channel.
    /// `lines` are the lines that cut the channel there.
    fn bed_width(
        map: &Heightmap,
        before: &[u16],
        lines: &ChannelLines,
        strength: f64,
    ) -> (f64, f64) {
        let n = map.face_size();
        let after = face_levels(map);
        let column = place(map, 0.0, RIVER_LAT) % n;
        let main = main_river(lines, lonlat_to_dir(0.0, RIVER_LAT));
        let near = |y: usize| nearest_curve(lines, map.texel_dir(0, column, y), main);
        let middle = place(map, 0.0, RIVER_LAT) / n;
        let middle = (middle - 20..middle + 20)
            .min_by(|&a, &b| near(a).0.total_cmp(&near(b).0))
            .unwrap();
        let in_bed = |y: usize| {
            let (_, level, area) = near(y);
            let at = y * n + column;
            let half = level - 0.5 * strength * channel_size(area);
            after[at] < before[at] && f64::from(after[at]) <= half
        };
        let up = (middle..n).take_while(|&y| in_bed(y)).count();
        let down = (0..middle).rev().take_while(|&y| in_bed(y)).count();
        assert!(up + down > 2, "{up} {down}");
        ((up + down) as f64 * FRAC_PI_2 / n as f64, near(middle).2)
    }

    #[test]
    fn the_channel_has_one_width_in_km_at_each_cell_size() {
        let strength = 3000.0;
        let width = 0.012;
        let mut results = Vec::new();
        // A global map with cells of 2 texels.
        let mut map = valley_land(1024);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        let river = lonlat_to_dir(0.0, RIVER_LAT);
        let shape = shape_at(channels.lines(), river, width);
        map.set_channels(Some(Arc::new(channels)));
        let before = face_levels(&map);
        carve_along(&mut map, -3.0, 3.0, shape, strength);
        let lines = map.channels().unwrap().lines().clone();
        results.push((bed_width(&map, &before, &lines, strength), 1024));

        // A global map with cells of 16 texels, and a window with cells of
        // one texel.
        let mut map = valley_land(2048);
        let flow = FlowMap::new(&CoarseHeights::from_fn(128, |d| map.sample(d)));
        map.set_channels(Some(Arc::new(flow.channels(6371.0))));
        let before = face_levels(&map);
        carve_along(&mut map, -3.0, 3.0, shape, strength);
        let lines = map.channels().unwrap().lines().clone();
        results.push((bed_width(&map, &before, &lines, strength), 2048));
        map.store_rect(0, face_rect(2048), &before);
        let window = Window::centered(river, 2048, 1, 512);
        let channels = window_channels(&WindowHeights::new(&map, window), &flow, 6371.0);
        let lines = channels.lines().clone();
        map.set_window(Some(Arc::new(channels)));
        carve_along(&mut map, -3.0, 3.0, shape, strength);
        results.push((bed_width(&map, &before, &lines, strength), 2048));

        for &((measured, area), n) in &results {
            // The bed reaches half a texel past its edge, on each side.
            let texel = FRAC_PI_2 / n as f64;
            let expected = shape.width_at(area) + texel;
            assert!((measured - expected).abs() <= texel, "{results:?}");
            let first = results[0].0.1;
            assert!(area / first > 0.7 && area / first < 1.4, "{results:?}");
        }
    }

    #[test]
    fn the_cut_width_follows_the_channel_width_setting() {
        let strength = 3000.0;
        let mut widths = Vec::new();
        for width in [0.006, 0.012, 0.024] {
            let mut map = valley_land(1024);
            let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
            let shape = shape_at(channels.lines(), lonlat_to_dir(0.0, RIVER_LAT), width);
            map.set_channels(Some(Arc::new(channels)));
            let before = face_levels(&map);
            carve_along(&mut map, -3.0, 3.0, shape, strength);
            let lines = map.channels().unwrap().lines().clone();
            let (measured, area) = bed_width(&map, &before, &lines, strength);
            widths.push((measured, shape.width_at(area)));
        }
        let texel = FRAC_PI_2 / 1024.0;
        for &(measured, expected) in &widths {
            assert!((measured - expected - texel).abs() <= texel, "{widths:?}");
        }
        assert!(widths[2].0 > 3.0 * widths[0].0, "{widths:?}");
    }

    #[test]
    fn carve_with_a_floodplain_flattens_the_ground_beside_a_large_river() {
        let n = 1024;
        let texel = FRAC_PI_2 / n as f64;
        let land = valley_land(n);
        let channels = Arc::new(channel_map(&CoarseHeights::new(&land), 6371.0));
        let river = lonlat_to_dir(0.0, RIVER_LAT);
        let plain = channels.lines().curves().iter().map(|c| c.nearest(river));
        let (_, [_, _, part]) = plain.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        assert!(part > 0.9, "{part}");
        let floodplain = 30.0 * texel;
        let result = |floodplain: f64| {
            let mut map = land.snapshot();
            map.set_channels(Some(channels.clone()));
            let shape = ChannelShape {
                floodplain,
                ..shape_at(channels.lines(), river, 4.0 * texel)
            };
            carve_along(&mut map, -3.0, 3.0, shape, 2000.0);
            (face_levels(&map), shape)
        };
        let before = face_levels(&land);
        let (flat, shape) = result(floodplain);
        let (none, _) = result(0.0);
        let main = main_river(channels.lines(), river);
        let cut = ChannelCut {
            shape,
            depth: 2000.0,
            texel,
        };
        let (mut plain, mut beyond) = (0, 0);
        let places = (0..n * n).filter(|at| {
            let p = land.texel_dir(0, at % n, at / n);
            angle(p, river) < 2f64.to_radians() && dir_to_lonlat(p).0.abs() < 1.0
        });
        for at in places {
            let (column, y) = (at % n, at / n);
            let p = land.texel_dir(0, column, y);
            let (d, level, area) = nearest_curve(channels.lines(), p, main);
            // The texels that the cut of a stream reaches.
            let streams = channels
                .lines()
                .curves()
                .iter()
                .filter(|c| c.areas[1] < main);
            let stream = streams.into_iter().any(|c| cut.past_edge(c, p) <= texel);
            if stream {
                continue;
            }
            let h = 0.5 * shape.width_at(area);
            if d > h + 2.0 * texel && d < h + 0.5 * floodplain - texel {
                // The ground of the floodplain is at its level, and the
                // ground with no floodplain stays.
                assert!(before[at] > flat[at], "{column} {y}");
                assert!(
                    (f64::from(flat[at]) - level).abs() <= 2.0,
                    "{column} {y} {}",
                    flat[at]
                );
                assert_eq!(none[at], before[at], "{column} {y}");
                plain += 1;
            } else if d > h + 0.5 * floodplain + texel {
                assert_eq!(flat[at], before[at], "{column} {y}");
                beyond += 1;
            }
        }
        assert!(plain > 200 && beyond > 100, "{plain} {beyond}");
    }

    #[test]
    fn carve_on_the_coarse_copy_leaves_the_ground_past_the_floodplain() {
        let n = 2048;
        let mut map = valley_land(n);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        map.set_channels(Some(Arc::new(channels)));
        let before = face_levels(&map);
        let shape = ChannelShape::default();
        carve_along(&mut map, -10.0, 10.0, shape, 1000.0);
        let after = face_levels(&map);
        let lines = map.channels().unwrap().lines().clone();
        let texel = FRAC_PI_2 / n as f64;
        let cut = ChannelCut {
            shape,
            depth: 1000.0,
            texel,
        };
        let (mut changed, mut kept) = (0, 0);
        for (at, (new, old)) in after.iter().zip(&before).enumerate() {
            let (x, y) = (at % n, at / n);
            let p = map.texel_dir(0, x, y);
            let in_brush =
                (-10..=10).any(|lon| angle(p, lonlat_to_dir(f64::from(lon), RIVER_LAT)) < 0.04);
            if new == old {
                kept += usize::from(in_brush && *old > Elevation::default().level(SEA_LEVEL));
                continue;
            }
            changed += 1;
            let bin = lines.texel_bin(0, x, y, n).unwrap();
            let past = lines
                .near(bin)
                .map(|curve| cut.past_edge(curve, p))
                .fold(f64::INFINITY, f64::min);
            assert!(past <= texel * 1.001, "{x} {y}: {past} {texel}");
        }
        assert!(changed > 500 && kept > changed, "{changed} {kept}");
    }

    #[test]
    fn after_a_carve_the_flow_follows_the_channels() {
        let n = 1024;
        let texel = FRAC_PI_2 / n as f64;
        let mut map = valley_land(n);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        let river = lonlat_to_dir(0.0, RIVER_LAT);
        let shape = shape_at(channels.lines(), river, 4.0 * texel);
        map.set_channels(Some(Arc::new(channels)));
        carve_along(&mut map, -8.0, 8.0, shape, 2000.0);
        let lines = map.channels().unwrap().lines().clone();
        let cut = ChannelCut {
            shape,
            depth: 2000.0,
            texel,
        };
        let window = Window::centered(river, n, 1, 256);
        let heights = WindowHeights::new(&map, window);
        let flow = drain(&window, &heights.levels, &[], sea().into());
        let main = main_river(&lines, river);
        let (mut starts, mut steps) = (0, 0);
        for i in 0..window.cells * window.cells {
            let (cx, cy) = (i % window.cells, i / window.cells);
            let p = window.cell_dir(cx, cy);
            let (d, _, area) = nearest_curve(&lines, p, main);
            if d > 0.25 * shape.width_at(area) {
                continue;
            }
            if dir_to_lonlat(p).0.abs() > 6.0 {
                continue;
            }
            starts += 1;
            let mut at = i;
            loop {
                let p = window.cell_dir(at % window.cells, at / window.cells);
                if dir_to_lonlat(p).0 < -6.0 || heights.levels[at] < sea() {
                    break;
                }
                let past = lines
                    .curves()
                    .iter()
                    .map(|c| cut.past_edge(c, p))
                    .fold(f64::INFINITY, f64::min);
                assert!(past <= texel, "{starts} {steps}: {past} {texel}");
                let to = flow.receiver[at];
                if to == OUT || to == NONE {
                    break;
                }
                at = to as usize;
                steps += 1;
            }
        }
        assert!(starts > 50 && steps > 2000, "{starts} {steps}");
    }

    #[test]
    fn a_channel_across_a_face_edge_has_no_seam() {
        let n = 1024;
        let texel = FRAC_PI_2 / n as f64;
        let mut map = Heightmap::new(n, Elevation::default().level(-1000.0));
        for face in [0, 2] {
            let data: Vec<u16> = (0..n * n)
                .map(|i| equator_valley(map.texel_dir(face, i % n, i / n)))
                .collect();
            map.store_rect(face, face_rect(n), &data);
        }
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        let edge = lonlat_to_dir(45.0, 0.4);
        let shape = shape_at(channels.lines(), edge, 6.0 * texel);
        map.set_channels(Some(Arc::new(channels)));
        for step in 0..=20 {
            map.stamp(&Stamp {
                channel: shape,
                strength: 2000.0,
                ..carve(40.0 + 0.5 * f64::from(step), 0.4, 0.05)
            });
        }
        // The bed and the middle of the cut at each place along the river.
        // The bed of the river is far below the beds of the streams.
        let profile = |lon: f64| {
            let lats = (0..400).map(|i| -1.6 + 0.01 * f64::from(i));
            let levels: Vec<(f64, u16)> = lats
                .map(|lat| (lat, map.sample(lonlat_to_dir(lon, lat))))
                .collect();
            let bed = levels.iter().map(|&(_, level)| level).min().unwrap();
            let in_bed = levels.iter().filter(|&&(_, level)| level <= bed + 200);
            let (sum, count) = in_bed.fold((0.0, 0.0), |(sum, count), &(lat, _)| {
                (sum + lat, count + 1.0)
            });
            (f64::from(bed), sum / count)
        };
        let mut last = profile(43.0);
        for i in 1..=200 {
            let lon = 43.0 + 0.02 * f64::from(i);
            let next = profile(lon);
            assert!((next.0 - last.0).abs() <= 25.0, "{lon}: {last:?} {next:?}");
            assert!((next.1 - last.1).abs() <= 0.05, "{lon}: {last:?} {next:?}");
            last = next;
        }
    }

    #[test]
    fn carve_outside_the_window_uses_the_global_rivers() {
        let mut with = valley_with_window(48);
        let mut without = valley_with_window(48);
        without.set_window(None);
        // The first stamp is far from the window. The second stamp covers
        // the window and the ground around it.
        for stamp in [carve(-15.0, RIVER_LAT, 0.1), carve(0.0, RIVER_LAT, 0.3)] {
            let before = face_levels(&with);
            assert!(before == face_levels(&without));
            with.stamp(&stamp);
            without.stamp(&stamp);
            let (a, b) = (face_levels(&with), face_levels(&without));
            assert!(b != before);
            let window = with.window().expect("the map has a window").window();
            let mut inside = 0;
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
                if window.covers(u, v) {
                    inside += usize::from(a != b);
                } else {
                    assert_eq!(a, b, "texel {i}");
                }
            }
            assert_eq!(inside > 100, stamp.radius > 0.2, "{inside}");
            with.store_rect(0, face_rect(256), &before);
            without.store_rect(0, face_rect(256), &before);
        }
    }

    #[test]
    fn carve_without_channels_changes_nothing() {
        let mut map = valley();
        map.set_channels(None);
        let before = face_levels(&map);
        assert!(map.stamp(&carve(0.0, RIVER_LAT, 0.05)) > 0);
        assert!(face_levels(&map) == before);
    }

    fn ridge(lon: f64, lat: f64, radius: f64) -> Stamp {
        Stamp {
            mode: Mode::Ridge,
            ..carve(lon, lat, radius)
        }
    }

    #[test]
    fn ridge_raises_the_ground_by_more_at_a_larger_distance_from_a_river() {
        let mut map = valley();
        let before = face_levels(&map);
        let stamp = ridge(0.0, RIVER_LAT, 0.05);
        map.stamp(&stamp);
        let after = face_levels(&map);
        // The pairs are the ridge height and the change of each texel with
        // the full effect of the brush.
        let channels = map.channels().expect("the map has channels").clone();
        let falloff = Falloff::new(0, &stamp, 256);
        let mut pairs = Vec::new();
        for (i, (new, old)) in after.iter().zip(&before).enumerate() {
            let (x, y) = (i % 256, i / 256);
            let amount = falloff.texel(x, y, &map.flat);
            if amount.is_none() {
                assert_eq!(new, old);
            }
            if amount != Some(1.0) {
                continue;
            }
            let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / 256.0 - 0.5;
            pairs.push((channels.ridge(0, at(x), at(y)), new - old));
        }
        pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!(pairs.is_sorted_by_key(|&(_, change)| change));
        // The stamp raises the ground by 1000 steps at most.
        let (near, far) = (pairs[0], pairs[pairs.len() - 1]);
        assert!(near.0 < 0.1 && near.1 < 100, "{near:?}");
        assert!(far.0 > 0.4 && far.1 > 400 && far.1 <= 1000, "{far:?}");
        let on_river = after[place(&map, 0.0, RIVER_LAT)] - before[place(&map, 0.0, RIVER_LAT)];
        assert!(on_river < 150, "{on_river}");
    }

    #[test]
    fn ridge_does_not_change_the_sea_floor() {
        let mut map = valley();
        let sea = Elevation::default().sea_level() as u16;
        let before = face_levels(&map);
        // The brush covers the mouth of the river and the sea next to it.
        map.stamp(&ridge(-30.0, RIVER_LAT, 0.05));
        let after = face_levels(&map);
        assert!(after != before);
        for (new, old) in after.iter().zip(&before) {
            assert!(new >= old);
            assert!(*old >= sea || new == old);
        }
    }

    #[test]
    fn ridge_reads_the_window_where_the_window_covers_the_ground() {
        let mut with = valley_with_window(48);
        let mut without = valley_with_window(48);
        without.set_window(None);
        // The first stamp is far from the window. The second stamp covers
        // the window and the ground around it.
        for stamp in [ridge(-15.0, RIVER_LAT, 0.1), ridge(0.0, RIVER_LAT, 0.3)] {
            let before = face_levels(&with);
            with.stamp(&stamp);
            without.stamp(&stamp);
            let (a, b) = (face_levels(&with), face_levels(&without));
            assert!(b != before);
            let window = with.window().expect("the map has a window").window();
            let mut inside = 0;
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
                if window.covers(u, v) {
                    inside += usize::from(a != b);
                } else {
                    assert_eq!(a, b, "texel {i}");
                }
            }
            assert_eq!(inside > 100, stamp.radius > 0.2, "{inside}");
            with.store_rect(0, face_rect(256), &before);
            without.store_rect(0, face_rect(256), &before);
        }
    }

    #[test]
    fn ridge_without_channels_raises_the_land_as_raise_does() {
        let mut map = valley();
        map.set_channels(None);
        let sea = Elevation::default().sea_level() as u16;
        let before = face_levels(&map);
        let stamp = ridge(-30.0, RIVER_LAT, 0.05);
        map.stamp(&stamp);
        let after = face_levels(&map);
        let mut raised = valley();
        raised.stamp(&Stamp {
            mode: Mode::Raise,
            ..stamp
        });
        let raised = face_levels(&raised);
        assert!(after != before);
        for ((new, old), raised) in after.iter().zip(&before).zip(&raised) {
            assert_eq!(new, if *old >= sea { raised } else { old });
        }
    }

    fn deposit(lon: f64, lat: f64, radius: f64) -> Stamp {
        Stamp {
            mode: Mode::Deposit,
            ..carve(lon, lat, radius)
        }
    }

    /// The radius of the pit of `basin`, in degrees.
    const PIT_RADIUS: f64 = 4.0;

    /// The slope of `valley` with no valley, and a round pit at longitude 0
    /// and latitude 0. The map has the channel map of its rivers.
    fn basin() -> Heightmap {
        let n = 256;
        let mut map = Heightmap::new(n, Elevation::default().level(-1000.0));
        let data: Vec<u16> = (0..n * n)
            .map(|i| {
                let (lon, lat) = dir_to_lonlat(map.texel_dir(0, i % n, i / n));
                let from_pit = lon.hypot(lat) / PIT_RADIUS;
                Elevation::default().level(if lon.abs() < 30.0 && lat.abs() < 20.0 {
                    let pit = 400.0 * (1.0 - from_pit * from_pit).max(0.0);
                    200.0 + 20.0 * (lon + 30.0) - pit
                } else {
                    -1000.0
                })
            })
            .collect();
        map.store_rect(0, face_rect(n), &data);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        map.set_channels(Some(Arc::new(channels)));
        map
    }

    #[test]
    fn deposit_raises_a_pit_toward_its_rim() {
        let mut map = basin();
        let before = face_levels(&map);
        let center = place(&map, 0.0, 0.0);
        // Water leaves the pit at its west side.
        let rim = before[place(&map, -PIT_RADIUS, 0.0)];
        let level = |meters: f64| i32::from(Elevation::default().level(meters));
        assert!((i32::from(rim) - level(720.0)).abs() < level(20.0) - level(0.0));
        assert!(before[center] < rim - 1000);
        let stamp = Stamp {
            flow: 0.5,
            ..deposit(0.0, 0.0, 0.12)
        };
        map.stamp(&stamp);
        let once = face_levels(&map);
        let half = (i32::from(before[center]) + i32::from(rim)) / 2;
        assert!(
            (i32::from(once[center]) - half).abs() < 20,
            "{}",
            once[center]
        );
        for _ in 0..20 {
            map.stamp(&stamp);
        }
        let after = face_levels(&map);
        for (i, (new, old)) in after.iter().zip(&before).enumerate() {
            assert!(new >= old, "texel {i}");
            let (lon, lat) = dir_to_lonlat(map.texel_dir(0, i % 256, i / 256));
            if lon.hypot(lat) < PIT_RADIUS - 1.0 {
                // The floor of the pit is flat at the level of the rim.
                assert!(
                    *new <= rim && *new >= rim - 20,
                    "texel {i}: {new}, rim {rim}"
                );
            } else if lon.hypot(lat) > PIT_RADIUS + 1.0 {
                assert_eq!(new, old, "texel {i}");
            }
        }
    }

    #[test]
    fn deposit_raises_a_valley_floor_by_more_near_the_river() {
        let mut map = valley();
        let before = face_levels(&map);
        map.stamp(&deposit(0.0, RIVER_LAT, 0.05));
        let after = face_levels(&map);
        let river = place(&map, 0.0, RIVER_LAT);
        let rise = |i: usize| i32::from(after[i]) - i32::from(before[i]);
        // A step of 256 places goes one texel across the valley.
        for side in [river + 256, river - 256] {
            assert!(rise(river) > 100, "{}", rise(river));
            assert!(rise(side) > 0 && rise(side) < rise(river), "{}", rise(side));
            // The floor is flat from the river to the texel next to it. It
            // keeps the fall of one texel along the river.
            assert!(before[side] > before[river] + 100);
            assert!(after[side].abs_diff(after[river]) <= 40, "{}", after[side]);
        }
        for far in [river + 4 * 256, river - 4 * 256] {
            assert_eq!(rise(far), 0);
        }
        // The floor still goes down along the river.
        let along: Vec<u16> = (0..8).map(|k| after[river - k]).collect();
        assert!(along.is_sorted_by(|a, b| a > b), "{along:?}");
    }

    #[test]
    fn deposit_does_not_raise_ground_above_the_level_where_water_leaves() {
        let mut map = valley();
        let before = face_levels(&map);
        let stamp = deposit(0.0, RIVER_LAT, 0.05);
        for _ in 0..4 {
            map.stamp(&stamp);
        }
        let after = face_levels(&map);
        let channels = map.channels().expect("the map has channels").clone();
        let mut raised = 0;
        for (i, (new, old)) in after.iter().zip(&before).enumerate() {
            if new == old {
                continue;
            }
            raised += 1;
            let (x, y) = (i % 256, i / 256);
            let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / 256.0 - 0.5;
            assert!(f64::from(*new) <= channels.fill_level(0, at(x), at(y)));
            // The banks are 3 texels from the texel, one at each side of the
            // river.
            assert!(
                *new < before[i - 3 * 256].min(before[i + 3 * 256]),
                "texel {i}"
            );
        }
        assert!(raised > 20, "{raised}");
    }

    #[test]
    fn deposit_does_not_lower_ground_and_does_not_change_the_sea_floor() {
        let sea = Elevation::default().sea_level() as u16;
        // The brush covers the mouth of the river and the sea next to it.
        for (mut map, lat) in [(valley(), RIVER_LAT), (basin(), 0.0)] {
            let before = face_levels(&map);
            map.stamp(&deposit(-30.0, lat, 0.05));
            map.stamp(&deposit(0.0, lat, 0.2));
            let after = face_levels(&map);
            assert!(after != before);
            for (new, old) in after.iter().zip(&before) {
                assert!(new >= old);
                assert!(*old >= sea || new == old);
            }
        }
    }

    #[test]
    fn deposit_reads_the_window_where_the_window_covers_the_ground() {
        let mut with = valley_with_window(48);
        let mut without = valley_with_window(48);
        without.set_window(None);
        // The first stamp is far from the window. The second stamp covers
        // the window and the ground around it.
        for stamp in [deposit(-15.0, RIVER_LAT, 0.1), deposit(0.0, RIVER_LAT, 0.3)] {
            let before = face_levels(&with);
            with.stamp(&stamp);
            without.stamp(&stamp);
            let (a, b) = (face_levels(&with), face_levels(&without));
            assert!(b != before);
            let window = with.window().expect("the map has a window").window();
            let mut inside = 0;
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
                if window.covers(u, v) {
                    inside += usize::from(a != b);
                } else {
                    assert_eq!(a, b, "texel {i}");
                }
            }
            assert_eq!(inside > 10, stamp.radius > 0.2, "{inside}");
            with.store_rect(0, face_rect(256), &before);
            without.store_rect(0, face_rect(256), &before);
        }
    }

    #[test]
    fn deposit_without_channels_changes_nothing() {
        let mut map = basin();
        map.set_channels(None);
        let before = face_levels(&map);
        assert!(map.stamp(&deposit(0.0, 0.0, 0.12)) > 0);
        assert!(face_levels(&map) == before);
    }

    #[test]
    fn a_ceiling_stops_deposit_below_the_rim() {
        let mut map = basin();
        let center = place(&map, 0.0, 0.0);
        let ceiling = face_levels(&map)[center] + 300;
        let limits = Limits {
            ceiling,
            ..Limits::default()
        };
        map.stamp(&Stamp {
            limits,
            ..deposit(0.0, 0.0, 0.12)
        });
        assert_eq!(face_levels(&map)[center], ceiling);
    }

    #[test]
    fn undo_puts_back_a_fill() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        map.set(3, 5, 6, 900);
        map.fill(300);
        assert_eq!(map.allocated_tiles(), 0);
        assert_eq!(map.get(3, 5, 6), 300);
        assert!(map.undo());
        assert_eq!(map.get(3, 5, 6), 900);
        assert_eq!(map.get(3, 6, 6), 100);
    }

    #[test]
    fn redo_puts_back_a_fill() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        map.set(3, 5, 6, 900);
        map.fill(300);
        map.undo();
        map.take_reset();
        assert!(map.redo());
        assert!(map.take_reset());
        assert_eq!(map.allocated_tiles(), 0);
        assert_eq!(map.get(3, 5, 6), 300);
        assert!(map.undo());
        assert_eq!(map.get(3, 5, 6), 900);
    }

    /// All texels of a heightmap with 64 texels on a face side.
    fn texels(map: &Heightmap) -> Vec<u16> {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: 64,
            y1: 64,
        };
        let mut out = Vec::new();
        for face in 0..FACES {
            map.read_rect(face, all, &mut out);
        }
        out
    }

    /// One stroke of one stamp.
    fn stroke(map: &mut Heightmap, stamp: Stamp) -> bool {
        map.begin_stroke();
        map.stamp(&stamp);
        map.end_stroke()
    }

    #[test]
    fn an_uplift_stamp_gives_the_levels_of_a_raise_stamp() {
        let center = lonlat_to_dir(44.0, 34.0);
        let mut raised = Heightmap::new(64, 20_000);
        let mut lifted = Heightmap::new(64, 20_000);
        for flow in [1.0, 0.3] {
            let stamp = Stamp {
                flow,
                hardness: 0.3,
                ..raise(center, 0.2)
            };
            assert!(stroke(&mut raised, stamp));
            let stamp = Stamp {
                mode: Mode::Uplift,
                ..stamp
            };
            assert!(stroke(&mut lifted, stamp));
        }
        assert!(texels(&raised) == texels(&lifted));
    }

    #[test]
    fn undo_and_redo_work_for_each_mode() {
        // The place is near a cube corner, so a stroke changes three faces.
        let center = lonlat_to_dir(44.0, 34.0);
        let modes = [
            Mode::Raise,
            Mode::Lower,
            Mode::Smooth,
            Mode::Flatten,
            Mode::Paint,
            Mode::Weather,
            Mode::Uplift,
            Mode::Warp,
            Mode::Push,
            Mode::Noise,
            Mode::Coastline,
        ];
        for mode in modes {
            // The coastline mode changes only ground near sea level.
            let base = match mode {
                Mode::Coastline => Elevation::default().level(0.0),
                _ => 20_000,
            };
            let mut map = Heightmap::with_tile_size(64, 16, base);
            // A hill gives the smooth mode a slope.
            assert!(stroke(&mut map, raise(center, 0.1)));
            let before = texels(&map);
            let stamp = Stamp {
                mode,
                level: 30_000,
                motion: arc_motion(lonlat_to_dir(40.0, 34.0), center),
                ..raise(center, 0.25)
            };
            assert!(stroke(&mut map, stamp), "{mode:?}");
            let after = texels(&map);
            assert_ne!(before, after, "{mode:?}");
            map.take_dirty();

            assert!(map.undo() && map.can_redo(), "{mode:?}");
            assert!(texels(&map) == before, "{mode:?}: undo");
            assert!(map.take_dirty().iter().flatten().count() >= 3, "{mode:?}");
            assert!(map.redo() && !map.can_redo(), "{mode:?}");
            assert!(texels(&map) == after, "{mode:?}: redo");
            assert!(map.take_dirty().iter().flatten().count() >= 3, "{mode:?}");
            // Two steps go back to the empty heightmap.
            assert!(map.undo() && map.undo() && !map.can_undo(), "{mode:?}");
            assert_eq!(map.allocated_tiles(), 0, "{mode:?}");
            assert!(map.redo() && map.redo() && !map.redo(), "{mode:?}");
            assert!(texels(&map) == after, "{mode:?}: two redo steps");
        }
    }

    /// A paint stamp at the center of face 0 to `level`, with `flow` and
    /// `opacity`.
    fn value(map: &Heightmap, level: u16, flow: f64, opacity: f64) -> Stamp {
        Stamp {
            mode: Mode::Paint,
            level,
            flow,
            strength: opacity,
            ..raise(map.texel_dir(0, 32, 32), 0.1)
        }
    }

    #[test]
    fn a_hard_paint_stamp_sets_the_exact_level() {
        let mut map = Heightmap::with_tile_size(64, 16, 30_000);
        let stamp = value(&map, 41_234, 1.0, 1.0);
        assert!(stroke(&mut map, stamp));
        assert_eq!(map.texel(0, 32, 32), 41_234);
        assert_eq!(map.texel(0, 30, 33), 41_234);
        // Ground above the level goes down to it.
        let stamp = value(&map, 12_345, 1.0, 1.0);
        assert!(stroke(&mut map, stamp));
        assert_eq!(map.texel(0, 32, 32), 12_345);
    }

    #[test]
    fn opacity_caps_a_paint_stroke() {
        let mut map = Heightmap::with_tile_size(64, 16, 30_000);
        let stamp = value(&map, 40_000, 0.5, 0.5);
        map.begin_stroke();
        for _ in 0..30 {
            map.stamp(&stamp);
            assert!(map.texel(0, 32, 32) <= 35_000);
        }
        assert!(map.end_stroke());
        assert!(map.texel(0, 32, 32).abs_diff(35_000) <= 1);
    }

    #[test]
    fn a_new_paint_stroke_starts_again() {
        let mut map = Heightmap::with_tile_size(64, 16, 30_000);
        let stamp = value(&map, 40_000, 0.5, 0.5);
        for _ in 0..2 {
            map.begin_stroke();
            for _ in 0..30 {
                map.stamp(&stamp);
            }
            assert!(map.end_stroke());
        }
        // The second stroke goes half the way from 35000 to the level.
        assert!(map.texel(0, 32, 32).abs_diff(37_500) <= 1);
        // One stroke is one undo step.
        assert!(map.undo());
        assert!(map.texel(0, 32, 32).abs_diff(35_000) <= 1);
        assert!(map.undo() && !map.can_undo());
        assert_eq!(map.texel(0, 32, 32), 30_000);
    }

    #[test]
    fn a_new_stroke_removes_the_redo_steps() {
        let mut map = Heightmap::with_tile_size(64, 16, 0);
        let center = lonlat_to_dir(10.0, 5.0);
        stroke(&mut map, raise(center, 0.1));
        stroke(&mut map, raise(center, 0.1));
        map.undo();
        // A stroke that changes nothing keeps the redo step.
        map.begin_stroke();
        assert!(!map.end_stroke());
        assert!(map.can_redo());
        stroke(&mut map, raise(center, 0.05));
        assert!(!map.can_redo() && !map.redo());
        assert_eq!(
            map.undo_memory_bytes(),
            map.undo.iter().map(Saved::bytes).sum()
        );
    }

    #[test]
    fn the_undo_steps_stay_inside_the_memory_limit() {
        let tile = 16 * 16 * size_of::<u16>();
        let mut map = Heightmap::with_tile_size(64, 16, 0);
        assert_eq!(map.undo_memory_limit(), UNDO_MEMORY_LIMIT);
        let center = lonlat_to_dir(10.0, 5.0);
        // The first stroke gives memory to the tiles of the place.
        stroke(&mut map, raise(center, 0.2));
        let tiles = map.allocated_tiles();
        assert!(tiles >= 2);
        assert_eq!(map.undo_memory_bytes(), 0);
        // The limit holds three steps of this stroke, and not four.
        let limit = 3 * tiles * tile + tile;
        map.set_undo_memory_limit(limit);
        let strokes = 10;
        for i in 0..strokes {
            stroke(&mut map, raise(center, 0.2));
            let bytes = map.undo_memory_bytes();
            assert_eq!(bytes, (i + 1).min(3) * tiles * tile);
            assert!(bytes <= limit);
        }
        let top = texels(&map);

        // The newest steps are the ones that stay.
        let mut undone = 0;
        while map.undo() {
            undone += 1;
            assert!(map.undo_memory_bytes() <= limit);
        }
        assert_eq!(undone, 3);
        assert!(texels(&map) != top);
        let mut redone = 0;
        while map.redo() {
            redone += 1;
            assert!(map.undo_memory_bytes() <= limit);
        }
        assert_eq!(redone, 3);
        assert!(texels(&map) == top);

        // A smaller limit removes steps at once.
        map.set_undo_memory_limit(tiles * tile);
        assert_eq!(map.undo_memory_bytes(), tiles * tile);
        assert!(map.undo() && !map.undo());
    }

    #[test]
    fn a_step_that_is_larger_than_the_limit_is_not_kept() {
        let mut map = Heightmap::with_tile_size(64, 16, 0);
        let center = lonlat_to_dir(10.0, 5.0);
        stroke(&mut map, raise(center, 0.2));
        map.set_undo_memory_limit(16 * 16 * size_of::<u16>());
        // The undo step of the first stroke holds no tile. Its redo step
        // holds all tiles of the stroke.
        assert!(map.can_undo());
        assert!(map.undo());
        assert!(!map.can_redo());
        assert_eq!(map.undo_memory_bytes(), 0);
        stroke(&mut map, raise(center, 0.2));
        assert!(stroke(&mut map, raise(center, 0.2)));
        assert!(!map.can_undo());
        assert_eq!(map.undo_memory_bytes(), 0);
    }

    fn changed(map: &Heightmap) -> Vec<usize> {
        map.changed().collect()
    }

    #[test]
    fn a_stroke_marks_only_its_tiles_for_a_save() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        assert!(!map.has_changes());
        map.begin_stroke();
        map.set(0, 3, 20, 7);
        map.set(0, 4, 20, 7);
        map.set(5, 63, 63, 7);
        map.end_stroke();
        // 4 tiles on a side: row 1 of face 0, and the last tile of face 5.
        assert_eq!(changed(&map), [4, 95]);
        assert_eq!(map.tile_key(4), (0, 0, 1));
        assert_eq!(map.tile_key(95), (5, 3, 3));
        assert!(!map.changed_all());
        map.clear_changes();
        assert!(!map.has_changes());

        // A readback of texels that are the same marks nothing.
        let rect = TexelRect {
            x0: 0,
            y0: 0,
            x1: 64,
            y1: 64,
        };
        let mut data = Vec::new();
        map.read_rect(0, rect, &mut data);
        map.store_rect(0, rect, &data);
        assert!(!map.has_changes());
        data[40 * 64 + 40] = 9;
        map.begin_stroke();
        map.store_rect(0, rect, &data);
        assert_eq!(changed(&map), [10]);
        map.clear_changes();

        // A canceled stroke puts the old texels back, so its tile is saved again.
        map.cancel_stroke();
        assert_eq!(changed(&map), [10]);
        assert_eq!(map.tile(10), None);
        map.clear_changes();

        // Undo takes the memory of a tile away, and redo gives it back.
        assert!(map.undo());
        assert_eq!(changed(&map), [4, 95]);
        assert_eq!(map.tile(95), None);
        map.clear_changes();
        assert!(map.redo());
        assert_eq!(changed(&map), [4, 95]);
        assert_eq!(map.tile(95).unwrap()[255], 7);
        assert_eq!(map.allocated().collect::<Vec<_>>(), [4, 95]);
    }

    #[test]
    fn mapped_levels_in_a_stroke_are_one_undo_step_and_a_cancel_puts_them_back() {
        let mut map = Heightmap::new(64, 100);
        map.set(0, 5, 5, 200);
        map.clear_changes();
        let table: Vec<u16> = (0..=u16::MAX).map(|l| l.saturating_mul(2)).collect();

        map.begin_stroke();
        assert!(map.map_levels(&table));
        assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (400, 200));
        map.cancel_stroke();
        assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (200, 100));
        assert!(!map.can_undo());

        map.begin_stroke();
        map.map_levels(&table);
        assert!(map.end_stroke());
        assert!(map.undo());
        assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (200, 100));
        assert!(!map.can_undo());
        assert!(map.redo());
        assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (400, 200));
    }

    #[test]
    fn a_stamp_marks_the_tiles_that_it_changes() {
        let mut map = Heightmap::new(1024, 1000);
        let center = face_dir(2, 0.0, 0.0);
        assert!(stroke(&mut map, raise(center, 0.01)));
        let marked = changed(&map);
        assert!(!marked.is_empty() && marked.len() <= 4, "{marked:?}");
        assert_eq!(marked, map.allocated().collect::<Vec<_>>());
    }

    #[test]
    fn a_new_base_level_marks_all_for_a_save() {
        let mut map = Heightmap::with_tile_size(64, 16, 100);
        map.set(1, 0, 0, 7);
        map.clear_changes();
        map.fill(100);
        assert_eq!(changed(&map), [16]);
        assert!(!map.changed_all());
        map.fill(300);
        assert!(map.changed_all());
        map.clear_changes();
        assert!(map.undo());
        assert!(map.changed_all());
    }

    #[test]
    fn a_loaded_tile_has_no_undo_step_and_no_mark() {
        let mut map = Heightmap::with_tile_size(40, 16, 100);
        map.take_reset();
        let data: Vec<u16> = (0..256).collect();
        map.load_tile(3, 2, 1, &data);
        assert!(!map.has_changes() && !map.can_undo());
        assert_eq!(map.tile(map.allocated().next().unwrap()), Some(&data[..]));
        assert_eq!(map.tile_size(), 16);
        assert_eq!(map.get(3, 33, 17), 17);
        // The texels of the tile go to the GPU copy.
        let rect = |x0, y0, x1, y1| TexelRect { x0, y0, x1, y1 };
        assert_eq!(map.take_dirty()[3], Some(rect(32, 16, 40, 32)));
    }

    #[test]
    fn a_heightmap_can_keep_no_undo_steps() {
        let mut map = Heightmap::with_tile_size(40, 16, 100);
        let data: Vec<u16> = (0..256).collect();
        let rect = TexelRect {
            x0: 0,
            y0: 0,
            x1: 16,
            y1: 16,
        };
        map.begin_stroke();
        map.store_rect(0, rect, &data);
        assert!(map.end_stroke() && map.can_undo());
        map.set_undo_steps(false);
        assert!(!map.can_undo());

        // A stroke still ends as a change, and a cancel still works.
        map.clear_changes();
        map.begin_stroke();
        map.store_rect(1, rect, &data);
        assert!(map.end_stroke());
        assert!(map.has_changes() && !map.can_undo() && map.undo_memory_bytes() == 0);
        map.begin_stroke();
        map.store_rect(2, rect, &data);
        map.cancel_stroke();
        assert_eq!(map.get(2, 5, 0), 100);
    }

    #[test]
    fn a_cleared_tile_and_a_loaded_base_have_no_undo_step_and_no_mark() {
        let mut map = Heightmap::with_tile_size(40, 16, 100);
        let data: Vec<u16> = (0..256).collect();
        map.load_tile(3, 2, 1, &data);
        map.take_reset();
        map.take_dirty();
        map.clear_tile(3, 2, 1);
        assert_eq!(map.get(3, 33, 17), 100);
        assert_eq!(map.allocated().count(), 0);
        assert!(map.take_dirty()[3].is_some());
        map.load_base(7);
        assert_eq!((map.base(), map.get(0, 0, 0)), (7, 7));
        assert!(map.take_reset());
        assert!(!map.has_changes() && !map.can_undo());
    }

    fn weather(center: V3, radius: f64, talus: f64) -> Stamp {
        Stamp {
            mode: Mode::Weather,
            talus,
            ..raise(center, radius)
        }
    }

    /// The levels of all faces.
    fn all_levels(map: &Heightmap) -> Vec<u16> {
        let mut levels = Vec::new();
        for face in 0..FACES {
            map.read_rect(face, face_rect(map.face_size()), &mut levels);
        }
        levels
    }

    fn sum(levels: &[u16]) -> u64 {
        levels.iter().map(|&level| u64::from(level)).sum()
    }

    #[test]
    fn weather_moves_ground_to_the_lower_neighbors() {
        let mut map = Heightmap::with_tile_size(64, 16, 1000);
        map.set(0, 32, 32, 9000);
        map.stamp(&weather(map.texel_dir(0, 32, 32), 0.2, 10.0));
        // The drop is 8000 levels, and 10 levels of it stay. Each pair moves
        // one eighth of the rest.
        let moved = (8000 - 10) / 8;
        assert_eq!(map.get(0, 32, 32), 9000 - 4 * moved);
        for (x, y) in [(31, 32), (33, 32), (32, 31), (32, 33)] {
            assert_eq!(map.get(0, x, y), 1000 + moved, "{x} {y}");
        }
        assert_eq!(map.get(0, 33, 33), 1000);
    }

    #[test]
    fn weather_keeps_the_sum_of_the_levels() {
        let mut map = Heightmap::with_tile_size(64, 16, 20_000);
        // Four tiles meet at this texel.
        map.stamp(&Stamp {
            hardness: 0.2,
            strength: 6000.0,
            ..raise(map.texel_dir(0, 32, 32), 0.2)
        });
        let before = all_levels(&map);
        for step in 0..5 {
            map.stamp(&Stamp {
                hardness: 0.3,
                flow: 0.7,
                ..weather(map.texel_dir(0, 30 + step, 33), 0.25, 20.0)
            });
        }
        let after = all_levels(&map);
        assert_eq!(sum(&after), sum(&before));
        // The stamps change texels on each side of the tile edge.
        let changed = |x: usize| (0..64).any(|y| after[y * 64 + x] != before[y * 64 + x]);
        assert!(changed(31) && changed(32));
    }

    #[test]
    fn weather_leaves_a_gentle_slope() {
        let n = 64;
        let mut map = Heightmap::with_tile_size(n, 16, 20_000);
        // Face 0 is a ramp of 30 levels for each texel step.
        let ramp: Vec<u16> = (0..n * n).map(|i| 20_000 + 30 * (i % n) as u16).collect();
        map.store_rect(0, face_rect(n), &ramp);
        let tiles = map.allocated_tiles();
        map.begin_stroke();
        for face in 0..2 {
            let stamp = weather(face_dir(face, 0.0, 0.0), 0.25, 40.0);
            assert!(map.stamp(&stamp) > 0);
        }
        assert!(!map.end_stroke());
        assert!(face_levels(&map) == ramp);
        assert_eq!(map.allocated_tiles(), tiles);
    }

    #[test]
    fn one_angle_gives_one_slope_at_each_face_size() {
        let world = 4000.0;
        for n in [64, 128, 8192] {
            let slope = talus_levels(15.0, n, world, Elevation::default());
            assert_eq!(
                talus_levels(15.0, 2 * n, world, Elevation::default()) * 2.0,
                slope
            );
        }
        // A world with a slope of 20 degrees to the north on face 0. Returns
        // `true` if a weather stamp with the angle changes it.
        let changes = |n: usize, angle: f64| {
            let mut map = Heightmap::new(n, 0);
            let ramp: Vec<u16> = (0..n * n)
                .map(|i| {
                    let (_, lat) = dir_to_lonlat(map.texel_dir(0, i % n, i / n));
                    Elevation::default().level(20f64.to_radians().tan() * world * lat.to_radians())
                })
                .collect();
            map.store_rect(0, face_rect(n), &ramp);
            map.stamp(&Stamp {
                hardness: 0.5,
                ..weather(
                    lonlat_to_dir(0.0, 0.0),
                    0.1,
                    talus_levels(angle, n, world, Elevation::default()),
                )
            });
            face_levels(&map) != ramp
        };
        for n in [64, 128] {
            assert!(changes(n, 15.0), "{n}");
            assert!(!changes(n, 25.0), "{n}");
        }
    }

    /// Face 2 is high and face 0 is low, with a spike on face 0 at the
    /// shared edge.
    #[test]
    fn weather_moves_no_ground_across_a_face_edge() {
        let n = 64;
        let mut map = Heightmap::with_tile_size(n, 16, 0);
        map.store_rect(2, face_rect(n), &vec![10_000; n * n]);
        map.set(0, n - 1, n / 2, 5000);
        let before = all_levels(&map);
        let stamp = weather(lonlat_to_dir(45.0, 0.0), 0.2, 1.0);
        let plan = map.stamp_plan(&stamp);
        assert!(plan.rects[0].is_some() && plan.rects[2].is_some());
        map.stamp(&stamp);
        let after = all_levels(&map);
        let face = |levels: &[u16], face: usize| levels[face * n * n..(face + 1) * n * n].to_vec();
        assert!(map.get(0, n as i64 - 1, n as i64 / 2) < 5000);
        assert_eq!(sum(&face(&after, 0)), sum(&face(&before, 0)));
        assert!(face(&after, 2) == face(&before, 2));
    }

    fn warp_stamp(center: V3, radius: f64) -> Stamp {
        Stamp {
            mode: Mode::Warp,
            hardness: 0.5,
            strength: 0.5 * radius,
            scale: 0.5 * radius,
            seed: 7,
            ..raise(center, radius)
        }
    }

    /// A level that is a smooth function of the direction.
    fn smooth_level(d: V3) -> f64 {
        let hill = 9000.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
        30000.0 + hill + 6000.0 * (4.0 * d[2] + d[0]).sin()
    }

    /// Ground with the levels of `level` on each face.
    fn ground(n: usize, level: impl Fn(usize, usize, usize, V3) -> u16) -> Heightmap {
        let mut map = Heightmap::new(n, 0);
        for face in 0..FACES {
            let levels: Vec<u16> = (0..n * n)
                .map(|i| level(face, i % n, i / n, map.texel_dir(face, i % n, i / n)))
                .collect();
            map.store_rect(face, face_rect(n), &levels);
        }
        map
    }

    /// Ground with no step at a face edge.
    fn smooth_ground(n: usize) -> Heightmap {
        ground(n, |_, _, _, d| smooth_level(d).round() as u16)
    }

    /// Ground with a level for each texel that has no relation to the levels
    /// of the texels around it.
    fn rough_ground(n: usize) -> Heightmap {
        ground(n, |face, x, y, _| {
            (hash(face as u32, x as u32, y as u32, 3) >> 16) as u16
        })
    }

    /// A face center, a face edge, a cube corner, and a pole.
    fn warp_places() -> [(&'static str, V3); 4] {
        [
            ("face center", lonlat_to_dir(1.3, 0.7)),
            ("face edge", lonlat_to_dir(45.0, 0.0)),
            ("cube corner", lonlat_to_dir(45.0, 35.264)),
            ("pole", lonlat_to_dir(0.0, 90.0)),
        ]
    }

    /// The texels of the rectangles of a stamp.
    fn plan_texels(plan: &StampPlan) -> Vec<(usize, usize, usize)> {
        let mut texels = Vec::new();
        for (face, rect) in plan.rects.iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                texels.extend((rect.x0..rect.x1).map(|x| (face, x, y)));
            }
        }
        texels
    }

    fn difference(a: V3, b: V3) -> f64 {
        length(add(a, scale(b, -1.0)))
    }

    #[test]
    fn hash_and_noise_results_do_not_change() {
        assert_eq!(hash(0, 0, 0, 0), 0x1fce552);
        assert_eq!(hash(1, 2, 3, 4), 0x752b3909);
        assert_eq!(hash(-5i32 as u32, 7, -1i32 as u32, 99), 0xd66cffde);
        let noise = noise3([0.3, -1.6, 2.25], 7);
        let expected = [0.320083100684262, 0.03464712805474082, -0.02267717693059611];
        assert!(difference(noise, expected) < 1e-12, "{noise:?}");
        // At a lattice point, the noise is the vector of that point.
        let h = hash(-2i32 as u32, 5, -7i32 as u32, 7);
        let corner = [h, h >> 10, h >> 20].map(|k| (f64::from(k & 1023) - 511.5) / 511.5);
        assert!(difference(noise3([-2.0, 5.0, -7.0], 7), corner) < 1e-12);
        // The noise has no step at a lattice plane, also at zero.
        for k in 0..3 {
            for plane in [0.0, -3.0, 5.0] {
                let mut p = [0.4, -3.7, 12.1];
                p[k] = plane - 1e-9;
                let below = noise3(p, 7);
                p[k] = plane + 1e-9;
                assert!(difference(noise3(p, 7), below) < 1e-6, "{k} {plane}");
            }
        }
    }

    #[test]
    fn a_warped_level_is_the_ground_at_the_offset_place() {
        let n = 256;
        let step = FRAC_PI_2 / n as f64;
        for (place, center) in warp_places() {
            let mut map = smooth_ground(n);
            let stamp = warp_stamp(center, 0.2);
            let plan = map.stamp_plan(&stamp);
            map.stamp(&stamp);
            let mut moved = 0;
            for (face, x, y) in plan_texels(&plan) {
                let p = map.texel_dir(face, x, y);
                let offset = warp_offset(&plan.stamp, n, p);
                let expected = smooth_level(normalize(add(p, offset)));
                let level = f64::from(map.get(face, x as i64, y as i64));
                // The ground has whole levels, and it bends between the
                // texel centers. The largest error on this ground is 1.3.
                assert!(
                    (level - expected).abs() < 2.0,
                    "{place}: {level} at {face} {x} {y}, and not {expected}"
                );
                moved += usize::from(length(offset) > 2.0 * step);
            }
            assert!(moved > 1000, "{place}: {moved}");
        }
    }

    #[test]
    fn the_warp_offset_follows_the_strength_and_the_scale() {
        let n = 256;
        let map = Heightmap::new(n, 0);
        let center = lonlat_to_dir(44.0, 30.0);
        let stamp = Stamp {
            hardness: 1.0,
            strength: 0.02,
            ..warp_stamp(center, 0.2)
        };
        let plan = map.stamp_plan(&stamp);
        let twice = map.stamp_plan(&Stamp {
            strength: 0.04,
            ..stamp
        });
        let mut largest = 0.0f64;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let offset = warp_offset(&plan.stamp, n, p);
            assert!(dot(offset, p).abs() < 1e-12);
            largest = largest.max(length(offset));
            // The limit near the brush edge does not act here.
            if angle(p, center) < 0.1 {
                let double = warp_offset(&twice.stamp, n, p);
                assert!(difference(double, scale(offset, 2.0)) < 1e-12);
            }
        }
        assert!(largest <= 0.02 + 1e-12 && largest > 0.9 * 0.02, "{largest}");

        // Places on all parts of the sphere.
        let places = (0..20_000).map(|i| (0.37 * f64::from(i), 0.009 * f64::from(i) - 90.0));
        let at = |p: V3| noise3(p.map(|c| c / stamp.scale), stamp.seed);
        // With the full effect of the brush, the mean offset is 0.47 of the
        // strength.
        let along = |p: V3| length(add(at(p), scale(p, -dot(at(p), p)))).min(1.0);
        let offsets = places
            .clone()
            .map(|(lon, lat)| along(lonlat_to_dir(lon, lat)));
        let mean = offsets.sum::<f64>() / 20_000.0;
        assert!((0.42..0.52).contains(&mean), "{mean}");
        // The mean change of the noise between two places that are `apart`
        // radians from each other.
        let change = |apart: f64| {
            let pairs = places.clone().map(|(lon, lat)| {
                let (p, q) = (
                    lonlat_to_dir(lon, lat),
                    lonlat_to_dir(lon, lat + apart.to_degrees()),
                );
                difference(at(p), at(q))
            });
            pairs.sum::<f64>() / 20_000.0
        };
        let (near, far) = (change(stamp.scale / 8.0), change(4.0 * stamp.scale));
        assert!(near < 0.25 * far, "{near} {far}");
    }

    #[test]
    fn the_warp_plan_limits_the_strength_and_the_scale() {
        let map = Heightmap::new(256, 0);
        let stamp = Stamp {
            strength: 5.0,
            scale: 0.0,
            ..warp_stamp(lonlat_to_dir(10.0, 5.0), 0.1)
        };
        let plan = map.stamp_plan(&stamp).stamp;
        assert_eq!(plan.strength, 0.1);
        let texel_steps = plan.scale / (FRAC_PI_2 / 256.0);
        assert!((texel_steps - 2.0).abs() < 1e-6, "{texel_steps}");
        // The other modes keep the strength.
        let raise = Stamp {
            mode: Mode::Raise,
            ..stamp
        };
        assert_eq!(map.stamp_plan(&raise).stamp.strength, 5.0);
    }

    #[test]
    fn the_warp_offset_is_zero_at_the_brush_edge() {
        let n = 256;
        let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
        for (place, center) in warp_places() {
            let mut map = smooth_ground(n);
            let before = all_levels(&map);
            // The strength is more than the limit near the brush edge.
            let stamp = Stamp {
                strength: 0.2,
                hardness: 0.95,
                ..warp_stamp(center, 0.2)
            };
            let plan = map.stamp_plan(&stamp);
            map.stamp(&stamp);
            let after = all_levels(&map);
            let mut near_edge = 0;
            for (face, x, y) in plan_texels(&plan) {
                let p = map.texel_dir(face, x, y);
                let limit = (0.2 - angle(p, center) - margin).max(0.0);
                let offset = length(warp_offset(&plan.stamp, n, p));
                assert!(offset <= limit + 1e-9, "{place}: {offset} {limit}");
                near_edge += usize::from(limit < 0.02 && offset > 0.0);
                if limit == 0.0 {
                    let i = (face * n + y) * n + x;
                    assert_eq!(after[i], before[i], "{place}: {face} {x} {y}");
                }
            }
            assert!(near_edge > 100, "{place}: {near_edge}");
            assert!(after != before, "{place}");
        }
    }

    #[test]
    fn warp_leaves_flat_ground_flat() {
        let mut map = Heightmap::new(256, 30000);
        map.begin_stroke();
        for (_, center) in warp_places() {
            for radius in [0.06, 0.3] {
                let stamp = Stamp {
                    strength: radius,
                    ..warp_stamp(center, radius)
                };
                assert!(map.stamp(&stamp) > 0);
            }
        }
        assert!(!map.end_stroke());
        assert_eq!(map.allocated_tiles(), 0);
        assert!(!map.has_changes());
    }

    #[test]
    fn a_warped_level_is_between_the_levels_under_the_brush() {
        let n = 128;
        for (place, center) in warp_places() {
            for radius in [0.01, 0.06, 0.3] {
                for hardness in [0.0, 0.5, 0.95] {
                    let name = format!("{place}, radius {radius}, hardness {hardness}");
                    let mut map = rough_ground(n);
                    let before = all_levels(&map);
                    let stamp = Stamp {
                        strength: radius,
                        hardness,
                        ..warp_stamp(center, radius)
                    };
                    let plan = map.stamp_plan(&stamp);
                    // The texels under the brush.
                    let mut under = vec![false; before.len()];
                    for (face, x, y) in plan_texels(&plan) {
                        let falloff = Falloff::new(face, &plan.stamp, n);
                        let amount = falloff.amount(map.flat[x], map.flat[y]);
                        under[(face * n + y) * n + x] = amount.is_some();
                    }
                    let old = || before.iter().zip(&under).filter(|(_, under)| **under);
                    let lo = old().map(|(level, _)| *level).min();
                    let hi = old().map(|(level, _)| *level).max();
                    map.stamp(&stamp);
                    let after = all_levels(&map);
                    for (i, &level) in after.iter().enumerate() {
                        if under[i] {
                            assert!(lo <= Some(level) && Some(level) <= hi, "{name}");
                        } else {
                            assert_eq!(level, before[i], "{name}");
                        }
                    }
                    // A brush of 3 texel steps has no offset.
                    assert_eq!(after != before, radius > 0.05, "{name}");
                }
            }
        }
    }

    #[test]
    fn the_seed_sets_the_warp() {
        let warped = |seed: u32| {
            let mut map = smooth_ground(64);
            map.stamp(&Stamp {
                seed,
                ..warp_stamp(lonlat_to_dir(44.0, 34.0), 0.25)
            });
            all_levels(&map)
        };
        assert!(warped(7) == warped(7));
        assert!(warped(7) != warped(8));
    }

    /// Each face reads the levels from before the stamp, so the stamp on a
    /// copy of the ground gives the same levels.
    #[test]
    fn a_warp_stamp_reads_no_level_that_it_wrote() {
        let n = 64;
        let mut map = smooth_ground(n);
        let old = smooth_ground(n);
        let stamp = Stamp {
            strength: 0.3,
            ..warp_stamp(lonlat_to_dir(45.0, 35.264), 0.3)
        };
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let mut faces = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            let mut new = Vec::new();
            map.read_rect(face, rect, &mut new);
            assert!(new == old.offset_face(face, rect, &plan.stamp), "{face}");
            faces += 1;
        }
        assert_eq!(faces, 3);
    }

    /// Checks the levels along lines of texels that cross the +u edge of an
    /// even face at a right angle, `m` texels along the edge. The jump at
    /// the edge is not much larger than the jumps on each side.
    fn assert_no_seam(map: &Heightmap, face: usize, m: usize) {
        let (at_edge, inside) = seam_jumps(map, face, m);
        assert!(
            2 * at_edge <= 3 * inside + 4,
            "face {face}, line {m}: the jump at the edge is {at_edge}, and the largest jump \
             inside is {inside}"
        );
    }

    /// The jump at the +u edge of an even face on the line of
    /// `assert_no_seam`, and the largest jump on each side of it.
    fn seam_jumps(map: &Heightmap, face: usize, m: usize) -> (i32, i32) {
        let (n, k) = (map.face_size(), 12);
        let next = 2 * ((face / 2 + 1) % 3);
        let near = (n - k..n).map(|x| (face, x, m));
        let far = (0..k).map(|i| (next, m, n - 1 - i));
        let levels: Vec<i32> = near
            .chain(far)
            .map(|(face, x, y)| i32::from(map.get(face, x as i64, y as i64)))
            .collect();
        let jumps: Vec<i32> = levels.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        let at_edge = jumps[k - 1];
        let inside = jumps.iter().enumerate().filter(|(i, _)| *i != k - 1);
        let inside = inside.map(|(_, jump)| *jump).max().unwrap();
        (at_edge, inside)
    }

    #[test]
    fn warp_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // Face 0 and face 2 meet at longitude 45.
        for i in 0..16 {
            map.stamp(&Stamp {
                seed: i,
                ..warp_stamp(lonlat_to_dir(41.0 + 0.5 * f64::from(i), 2.0), 0.15)
            });
        }
        let after = all_levels(&map);
        for m in (118..150).step_by(4) {
            // The texels at the edge, on each face.
            let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
            assert!(changed[0] && changed[1], "{m}");
            assert_no_seam(&map, 0, m);
        }
    }

    #[test]
    fn warp_leaves_no_seam_at_a_cube_corner() {
        let n = 256;
        let mut map = smooth_ground(n);
        // Faces 0, 2, and 4 meet at this corner.
        let corner = lonlat_to_dir(45.0, 35.264);
        for seed in 0..4 {
            map.stamp(&Stamp {
                seed,
                ..warp_stamp(corner, 0.2)
            });
        }
        for face in [0, 2, 4] {
            for m in [236, 243, 249] {
                assert_no_seam(&map, face, m);
            }
        }
    }

    /// A push stamp at `center` with a motion of a quarter of the radius. The
    /// motion goes east, or along +Y at a pole.
    fn push_stamp(center: V3, radius: f64) -> Stamp {
        let axis = if center[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        Stamp {
            mode: Mode::Push,
            hardness: 0.5,
            motion: scale(normalize(cross(axis, center)), 0.25 * radius),
            ..raise(center, radius)
        }
    }

    /// The stamps of a push stroke from `from` to `to`, a quarter of the
    /// radius apart. The first stamp has no motion.
    fn push_stroke(map: &mut Heightmap, from: V3, to: V3, stamp: Stamp) {
        let parts = (angle(from, to) / (0.25 * stamp.radius)).ceil() as usize;
        let at = |i: usize| {
            let t = i as f64 / parts as f64;
            normalize(add(scale(from, 1.0 - t), scale(to, t)))
        };
        map.begin_stroke();
        for i in 0..=parts {
            let motion = if i == 0 {
                [0.0; 3]
            } else {
                arc_motion(at(i - 1), at(i))
            };
            map.stamp(&Stamp {
                center: at(i),
                motion,
                ..stamp
            });
        }
        map.end_stroke();
    }

    /// Ground at level 20000 with a round hill at a place.
    fn hill_ground(n: usize, top: V3) -> Heightmap {
        ground(n, |_, _, _, d| {
            let k = angle(d, top) / 0.04;
            (20000.0 + 20000.0 * (-k * k).exp()).round() as u16
        })
    }

    /// The middle of the part of the ground above level 20000, as longitude
    /// and latitude.
    fn hill_middle(map: &Heightmap) -> (f64, f64) {
        let n = map.face_size();
        let mut sum = [0.0; 3];
        for (i, level) in all_levels(map).into_iter().enumerate() {
            let (face, x, y) = (i / (n * n), i % n, i / n % n);
            let w = f64::from(level.saturating_sub(20000));
            sum = add(sum, scale(map.texel_dir(face, x, y), w));
        }
        dir_to_lonlat(normalize(sum))
    }

    #[test]
    fn a_pushed_level_is_the_ground_behind_it() {
        let n = 256;
        let step = FRAC_PI_2 / n as f64;
        for (place, center) in warp_places() {
            let mut map = smooth_ground(n);
            let stamp = push_stamp(center, 0.2);
            let plan = map.stamp_plan(&stamp);
            map.stamp(&stamp);
            let mut moved = 0;
            for (face, x, y) in plan_texels(&plan) {
                let p = map.texel_dir(face, x, y);
                let offset = push_offset(&plan.stamp, n, p);
                // The offset points back along the motion.
                assert!(dot(offset, stamp.motion) <= 0.0, "{place}");
                let expected = smooth_level(normalize(add(p, offset)));
                let level = f64::from(map.get(face, x as i64, y as i64));
                assert!(
                    (level - expected).abs() < 2.0,
                    "{place}: {level} at {face} {x} {y}, and not {expected}"
                );
                moved += usize::from(length(offset) > 2.0 * step);
            }
            assert!(moved > 1000, "{place}: {moved}");
        }
    }

    #[test]
    fn the_push_offset_follows_the_motion_and_the_flow() {
        let n = 256;
        let center = lonlat_to_dir(10.0, 5.0);
        let stamp = push_stamp(center, 0.2);
        let len = length(stamp.motion);
        // The hardness is 0.5, so a texel near the center gets the full
        // effect.
        let near = lonlat_to_dir(11.0, 5.0);
        let at = |stamp: &Stamp| length(push_offset(stamp, n, near));
        assert!((at(&stamp) - len).abs() < 1e-3 * len);
        let half = Stamp { flow: 0.5, ..stamp };
        assert!((at(&half) - 0.5 * len).abs() < 1e-3 * len);
        let twice = Stamp {
            motion: scale(stamp.motion, 2.0),
            ..stamp
        };
        assert!((at(&twice) - 2.0 * len).abs() < 2e-3 * len);
        let still = Stamp {
            motion: [0.0; 3],
            ..stamp
        };
        assert_eq!(at(&still), 0.0);
    }

    #[test]
    fn a_push_stroke_moves_a_hill_with_the_pen() {
        let n = 256;
        let middle = |from: f64, to: f64, flow: f64| {
            let mut map = hill_ground(n, lonlat_to_dir(10.0, 5.0));
            let stamp = Stamp {
                flow,
                ..push_stamp(lonlat_to_dir(0.0, 5.0), 0.15)
            };
            push_stroke(
                &mut map,
                lonlat_to_dir(from, 5.0),
                lonlat_to_dir(to, 5.0),
                stamp,
            );
            hill_middle(&map)
        };
        let (east, lat) = middle(6.0, 16.0, 1.0);
        assert!(east > 14.0, "{east}");
        assert!((lat - 5.0).abs() < 0.3, "{lat}");
        // Less flow moves the hill less.
        let (slow, _) = middle(6.0, 16.0, 0.3);
        assert!(slow > 10.5 && slow < east - 1.0, "{slow}");
        // A stroke to the west moves the hill west.
        let (west, _) = middle(14.0, 4.0, 1.0);
        assert!(west < 6.0, "{west}");
    }

    #[test]
    fn the_push_offset_is_zero_at_the_brush_edge() {
        let n = 256;
        let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
        for (place, center) in warp_places() {
            let mut map = smooth_ground(n);
            let before = all_levels(&map);
            // The motion is more than the limit near the brush edge.
            let stamp = Stamp {
                motion: scale(push_stamp(center, 0.2).motion, 4.0),
                hardness: 0.95,
                ..push_stamp(center, 0.2)
            };
            let plan = map.stamp_plan(&stamp);
            map.stamp(&stamp);
            let after = all_levels(&map);
            let mut near_edge = 0;
            for (face, x, y) in plan_texels(&plan) {
                let p = map.texel_dir(face, x, y);
                let limit = (0.2 - angle(p, center) - margin).max(0.0);
                let offset = length(push_offset(&plan.stamp, n, p));
                assert!(offset <= limit + 1e-9, "{place}: {offset} {limit}");
                near_edge += usize::from(limit < 0.02 && offset > 0.0);
                if limit == 0.0 {
                    let i = (face * n + y) * n + x;
                    assert_eq!(after[i], before[i], "{place}: {face} {x} {y}");
                }
            }
            assert!(near_edge > 100, "{place}: {near_edge}");
            assert!(after != before, "{place}");
        }
    }

    #[test]
    fn push_leaves_flat_ground_flat() {
        let mut map = Heightmap::new(256, 30000);
        map.begin_stroke();
        for (_, center) in warp_places() {
            for radius in [0.06, 0.3] {
                assert!(map.stamp(&push_stamp(center, radius)) > 0);
            }
        }
        assert!(!map.end_stroke());
        assert_eq!(map.allocated_tiles(), 0);
        assert!(!map.has_changes());
    }

    #[test]
    fn a_pushed_level_is_between_the_levels_under_the_brush() {
        let n = 128;
        for (place, center) in warp_places() {
            let mut map = rough_ground(n);
            let before = all_levels(&map);
            let stamp = push_stamp(center, 0.2);
            let plan = map.stamp_plan(&stamp);
            let mut under = vec![false; before.len()];
            for (face, x, y) in plan_texels(&plan) {
                let falloff = Falloff::new(face, &plan.stamp, n);
                let amount = falloff.amount(map.flat[x], map.flat[y]);
                under[(face * n + y) * n + x] = amount.is_some();
            }
            let old = || before.iter().zip(&under).filter(|(_, under)| **under);
            let lo = old().map(|(level, _)| *level).min();
            let hi = old().map(|(level, _)| *level).max();
            map.stamp(&stamp);
            let after = all_levels(&map);
            for (i, &level) in after.iter().enumerate() {
                if under[i] {
                    assert!(lo <= Some(level) && Some(level) <= hi, "{place}");
                } else {
                    assert_eq!(level, before[i], "{place}");
                }
            }
            assert!(after != before, "{place}");
        }
    }

    #[test]
    fn push_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // Face 0 and face 2 meet at longitude 45.
        let stamp = push_stamp(lonlat_to_dir(0.0, 2.0), 0.15);
        push_stroke(
            &mut map,
            lonlat_to_dir(38.0, 2.0),
            lonlat_to_dir(52.0, 2.0),
            stamp,
        );
        let after = all_levels(&map);
        for m in (118..150).step_by(4) {
            // The texels at the edge, on each face.
            let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
            assert!(changed[0] && changed[1], "{m}");
            assert_no_seam(&map, 0, m);
        }
    }

    #[test]
    fn push_leaves_no_seam_at_a_cube_corner() {
        let n = 256;
        let mut map = smooth_ground(n);
        // Faces 0, 2, and 4 meet at this corner.
        let stamp = push_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
        push_stroke(
            &mut map,
            lonlat_to_dir(38.0, 30.0),
            lonlat_to_dir(52.0, 40.0),
            stamp,
        );
        for face in [0, 2, 4] {
            for m in [236, 243, 249] {
                assert_no_seam(&map, face, m);
            }
        }
    }

    #[test]
    fn one_undo_step_puts_back_a_push_stroke() {
        let n = 128;
        let mut map = hill_ground(n, lonlat_to_dir(10.0, 5.0));
        let before = all_levels(&map);
        let stamp = push_stamp(lonlat_to_dir(0.0, 5.0), 0.15);
        push_stroke(
            &mut map,
            lonlat_to_dir(6.0, 5.0),
            lonlat_to_dir(16.0, 5.0),
            stamp,
        );
        assert!(all_levels(&map) != before);
        assert!(map.undo());
        assert!(all_levels(&map) == before);
    }

    /// A noise stamp of 8000 levels with a scale of 0.1.
    fn noise_stamp(center: V3, radius: f64) -> Stamp {
        Stamp {
            mode: Mode::Noise,
            hardness: 0.5,
            strength: 8000.0,
            lower: 8000.0,
            seed: 7,
            ..raise(center, radius)
        }
    }

    /// Ground at a level of `meters` above sea level.
    fn ground_at(n: usize, meters: f64) -> Heightmap {
        Heightmap::new(n, Elevation::default().level(SEA_LEVEL + meters))
    }

    #[test]
    fn a_noise_stamp_adds_the_noise_times_the_weight_and_the_strength() {
        let n = 256;
        for (place, center) in warp_places() {
            for ridged in [false, true] {
                let mut map = ground_at(n, 1000.0);
                let old = f64::from(map.get(0, 0, 0));
                let stamp = Stamp {
                    ridged,
                    ..noise_stamp(center, 0.2)
                };
                let plan = map.stamp_plan(&stamp);
                let octaves = noise_octaves(plan.stamp.scale, n);
                assert_eq!(octaves, 4);
                map.stamp(&stamp);
                let mut changed = 0;
                for (face, x, y) in plan_texels(&plan) {
                    let falloff = Falloff::new(face, &plan.stamp, n);
                    let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
                    let p = map.texel_dir(face, x, y);
                    let value = fractal(p, &plan.stamp, octaves);
                    assert!((-1.0..=1.0).contains(&value));
                    let expected = (old + amount * 8000.0 * value).round();
                    let level = f64::from(map.get(face, x as i64, y as i64));
                    assert_eq!(level, expected, "{place}: {face} {x} {y}");
                    changed += usize::from(level != old);
                }
                assert!(changed > 1000, "{place}: {changed}");
            }
        }
    }

    /// A coastline stamp with a band of 300 meters, on a face with `n` texels
    /// along one side.
    fn coast_stamp(n: usize, center: V3) -> Stamp {
        let band = 300.0 / Elevation::default().meters_per_level();
        Stamp {
            mode: Mode::Coastline,
            strength: band,
            lower: band,
            seed: 7,
            ..raise(center, 0.2)
        }
        .with_scale_for(n)
    }

    impl Stamp {
        /// The stamp with features of 16 texel steps on a face with `n`
        /// texels along one side.
        fn with_scale_for(self, n: usize) -> Stamp {
            Stamp {
                scale: 16.0 * FRAC_PI_2 / n as f64,
                ..self
            }
        }
    }

    #[test]
    fn a_coastline_stamp_moves_each_texel_to_its_target() {
        let n = 256;
        for (place, center) in warp_places() {
            let mut map = ground_at(n, 20.0);
            let old = f64::from(map.get(0, 0, 0));
            let sea = f64::from(Elevation::default().sea_level());
            let stamp = coast_stamp(n, center);
            let plan = map.stamp_plan(&stamp);
            let octaves = noise_octaves(plan.stamp.scale, n);
            map.stamp(&stamp);
            let (mut land, mut water) = (0, 0);
            for (face, x, y) in plan_texels(&plan) {
                let falloff = Falloff::new(face, &plan.stamp, n);
                let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
                let p = map.texel_dir(face, x, y);
                let target = coast_level(
                    old,
                    sea,
                    fractal_with(p, &plan.stamp, octaves, plan.stamp.relief),
                    &plan.stamp,
                );
                let expected = (old + (target - old) * amount.min(1.0)).round();
                let level = f64::from(map.get(face, x as i64, y as i64));
                assert_eq!(level, expected, "{place}: {face} {x} {y}");
                if amount >= 1.0 {
                    land += usize::from(level >= sea);
                    water += usize::from(level < sea);
                }
            }
            // The coast gets new land and new sea.
            assert!(land > 100 && water > 100, "{place}: {land} {water}");
        }
    }

    #[test]
    fn a_coastline_stamp_leaves_high_land_and_the_deep_floor() {
        let n = 128;
        let center = lonlat_to_dir(10.0, 10.0);
        for meters in [601.0, 2000.0, -601.0, -4000.0] {
            let mut map = ground_at(n, meters);
            let before = all_levels(&map);
            assert!(!stroke(&mut map, coast_stamp(n, center)), "{meters}");
            assert!(all_levels(&map) == before, "{meters}");
        }
    }

    /// The stamp of `coast_stamp` moves the shore by 300 m at most. Land
    /// higher than that does not rise, and sea floor deeper than that does
    /// not drop.
    #[test]
    fn a_coastline_stamp_does_not_raise_the_land_behind_the_coast() {
        let n = 128;
        let center = lonlat_to_dir(10.0, 10.0);
        for meters in [301.0, 450.0, 599.0, -301.0, -450.0, -599.0] {
            let mut map = ground_at(n, meters);
            let old = map.get(0, 0, 0);
            map.stamp(&coast_stamp(n, center));
            let levels = all_levels(&map);
            if meters > 0.0 {
                assert!(levels.iter().all(|&l| l <= old), "{meters}");
            } else {
                assert!(levels.iter().all(|&l| l >= old), "{meters}");
            }
        }
    }

    #[test]
    fn a_held_coastline_stroke_does_not_add_up() {
        let n = 128;
        let stamp = Stamp {
            flow: 0.3,
            ..coast_stamp(n, lonlat_to_dir(10.0, 10.0))
        };
        let mut map = ground_at(n, 20.0);
        let start = f64::from(map.get(0, 0, 0));
        let sea = f64::from(Elevation::default().sea_level());
        let plan = map.stamp_plan(&stamp);
        let octaves = noise_octaves(plan.stamp.scale, n);
        map.begin_stroke();
        for _ in 0..100 {
            map.stamp(&stamp);
        }
        assert!(map.end_stroke());
        // Each texel is between its start and its target.
        let mut reached = 0;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let target = coast_level(
                start,
                sea,
                fractal_with(p, &plan.stamp, octaves, plan.stamp.relief),
                &plan.stamp,
            );
            let level = f64::from(map.get(face, x as i64, y as i64));
            let (low, high) = (start.min(target), start.max(target));
            assert!((low - 1.0..=high + 1.0).contains(&level), "{face} {x} {y}");
            reached += usize::from((level - target).abs() <= 1.0 && level != start);
        }
        assert!(reached > 100, "{reached}");
    }

    /// Inlets that reach far up the valley of `valley`, about two texels
    /// wide.
    fn test_inlet(kind: InletKind) -> Inlet {
        let level = Elevation::default().meters_per_level();
        Inlet {
            kind,
            width: 0.008,
            depth: 200.0 / level,
            reach: 3000.0 / level,
        }
    }

    /// A coastline stamp with inlets on `valley`, centered on the river at
    /// longitude `lon`.
    fn inlet_stamp(kind: InletKind, lon: f64, radius: f64) -> Stamp {
        Stamp {
            inlet: test_inlet(kind),
            radius,
            ..coast_stamp(256, lonlat_to_dir(lon, RIVER_LAT))
        }
    }

    /// The target of each texel of a coastline stamp on `map`, from the
    /// levels in `start` and the rivers of `map`.
    fn coast_targets(map: &Heightmap, stamp: &Stamp, start: &[u16]) -> Vec<(usize, f64)> {
        let n = map.face_size();
        let plan = map.stamp_plan(stamp);
        let octaves = noise_octaves(plan.stamp.scale, n);
        let sea = f64::from(Elevation::default().sea_level());
        let channels = map.channels().map(|c| &**c);
        let window = map.window().map(|w| &**w);
        let mut targets = Vec::new();
        for (face, x, y) in plan_texels(&plan) {
            assert_eq!(face, 0, "the stamp is on face 0");
            let p = map.texel_dir(face, x, y);
            let value = fractal_with(p, &plan.stamp, octaves, plan.stamp.relief);
            let texel = FRAC_PI_2 / n as f64;
            let fjord = stamp.inlet.kind == InletKind::Fjord;
            let lines = lines_at(channels, window, (face, x, y, n), p, fjord);
            let near = lines.map(|(l, bin)| (l, inlet_curves(&plan.stamp, l, bin, texel)));
            let lines = near.as_ref().map(|(l, near)| (*l, &near[..]));
            let start = f64::from(start[y * n + x]);
            let target = coast_target(start, sea, value, &plan.stamp, lines, p, texel);
            targets.push((y * n + x, target));
        }
        targets
    }

    #[test]
    fn a_coastline_stamp_with_no_inlets_or_no_rivers_keeps_its_result() {
        let stamp = inlet_stamp(InletKind::None, -28.0, 0.2);
        let mut plain = valley_land(256);
        plain.stamp(&stamp);
        let mut none = valley();
        none.stamp(&stamp);
        assert!(face_levels(&none) == face_levels(&plain));
        for kind in [InletKind::Ria, InletKind::Fjord] {
            let mut map = valley();
            map.set_channels(None);
            map.stamp(&Stamp {
                inlet: test_inlet(kind),
                ..stamp
            });
            assert!(face_levels(&map) == face_levels(&plain), "{kind:?}");
        }
    }

    #[test]
    fn a_coastline_stamp_with_inlets_moves_each_texel_to_its_target() {
        let n = 256;
        for kind in [InletKind::Ria, InletKind::Fjord] {
            let mut map = valley();
            let before = face_levels(&map);
            let stamp = inlet_stamp(kind, -25.0, 0.2);
            let targets = coast_targets(&map, &stamp, &before);
            let plan = map.stamp_plan(&stamp);
            let falloff = Falloff::new(0, &plan.stamp, n);
            map.stamp(&stamp);
            let after = face_levels(&map);
            let sea = f64::from(Elevation::default().sea_level());
            let mut cut = 0;
            for (i, target) in targets {
                let amount = falloff.texel(i % n, i / n, &map.flat).unwrap_or(0.0);
                let old = f64::from(before[i]);
                let expected = (old + (target - old) * amount.min(1.0)).round();
                assert_eq!(f64::from(after[i]), expected, "{kind:?} {i}");
                cut += usize::from(old > sea && f64::from(after[i]) < sea);
            }
            assert!(cut > 3, "{kind:?}: {cut}");
        }
    }

    #[test]
    fn a_held_coastline_stroke_with_inlets_does_not_pass_its_target() {
        for kind in [InletKind::Ria, InletKind::Fjord] {
            let mut map = valley();
            let start = face_levels(&map);
            let stamp = Stamp {
                flow: 0.3,
                ..inlet_stamp(kind, -25.0, 0.2)
            };
            let targets = coast_targets(&map, &stamp, &start);
            map.begin_stroke();
            for _ in 0..100 {
                map.stamp(&stamp);
            }
            assert!(map.end_stroke());
            let after = face_levels(&map);
            let mut reached = 0;
            for (i, target) in targets {
                let (old, level) = (f64::from(start[i]), f64::from(after[i]));
                let (low, high) = (old.min(target), old.max(target));
                assert!((low - 1.0..=high + 1.0).contains(&level), "{kind:?} {i}");
                reached += usize::from((level - target).abs() <= 1.0 && level != old);
            }
            assert!(reached > 100, "{kind:?}: {reached}");
        }
    }

    #[test]
    fn new_rivers_in_a_coastline_stroke_change_nothing() {
        let stamp = Stamp {
            flow: 0.3,
            ..inlet_stamp(InletKind::Fjord, -25.0, 0.2)
        };
        let mut kept = valley();
        let mut changed = valley();
        let mut plain = valley();
        plain.set_channels(None);
        for map in [&mut kept, &mut changed, &mut plain] {
            map.begin_stroke();
            map.stamp(&stamp);
        }
        changed.set_channels(None);
        for map in [&mut kept, &mut changed, &mut plain] {
            for _ in 0..5 {
                map.stamp(&stamp);
            }
            map.end_stroke();
        }
        assert!(face_levels(&kept) != face_levels(&valley()));
        assert!(face_levels(&changed) == face_levels(&kept));
        assert!(face_levels(&changed) != face_levels(&plain));
    }

    #[test]
    fn fjords_follow_the_straightened_lines_and_rias_do_not() {
        let land = valley_land(256);
        let lines = || channel_map(&CoarseHeights::new(&land), 6371.0);
        let full = Arc::new(lines());
        let bare = Arc::new(lines().without_straight_lines());
        for kind in [InletKind::Ria, InletKind::Fjord] {
            let stamp = inlet_stamp(kind, -25.0, 0.2);
            let after = |channels: Option<Arc<ChannelMap>>| {
                let mut map = valley_land(256);
                map.set_channels(channels);
                map.stamp(&stamp);
                face_levels(&map)
            };
            let (with, without) = (after(Some(full.clone())), after(Some(bare.clone())));
            match kind {
                InletKind::Fjord => {
                    assert!(with != without);
                    assert!(without == after(None));
                }
                _ => assert!(with == without),
            }
        }
    }

    #[test]
    fn inlets_read_the_window_where_it_covers_the_texel() {
        for kind in [InletKind::Ria, InletKind::Fjord] {
            inlets_read_the_window(kind);
        }
    }

    fn inlets_read_the_window(kind: InletKind) {
        let mut with = valley_with_window(48);
        let mut without = valley_with_window(48);
        without.set_window(None);
        let before = face_levels(&with);
        let stamp = inlet_stamp(kind, 0.0, 0.3);
        let targets = coast_targets(&with, &stamp, &before);
        with.stamp(&stamp);
        without.stamp(&stamp);
        let (a, b) = (face_levels(&with), face_levels(&without));
        let window = with.window().expect("the map has a window").window();
        let mut inside = 0;
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
            if window.covers(u, v) {
                inside += usize::from(a != b);
            } else {
                assert_eq!(a, b, "texel {i}");
            }
        }
        assert!(inside > 20, "{inside}");
        // Each texel in the full part of the brush is at its target.
        let plan = with.stamp_plan(&stamp);
        let falloff = Falloff::new(0, &plan.stamp, 256);
        for (i, target) in targets {
            if falloff.texel(i % 256, i / 256, &with.flat) >= Some(1.0) {
                assert_eq!(f64::from(a[i]), target.round(), "texel {i}");
            }
        }
    }

    #[test]
    fn one_undo_step_takes_back_a_coastline_stroke_with_inlets() {
        let mut map = valley();
        let before = face_levels(&map);
        map.begin_stroke();
        for lon in [-28.0, -26.0, -24.0] {
            map.stamp(&inlet_stamp(InletKind::Ria, lon, 0.1));
        }
        assert!(map.end_stroke());
        assert!(face_levels(&map) != before);
        assert!(map.undo());
        assert!(face_levels(&map) == before);
    }

    /// The texels of face 0 that a coastline stamp with a change of one
    /// level takes from land to the sea, and those that it lowers from more
    /// than 300 meters above sea level.
    fn inlet_cuts(kind: InletKind, lon: f64) -> (usize, usize) {
        let mut map = valley();
        let before = face_levels(&map);
        map.stamp(&Stamp {
            strength: 1.0,
            lower: 1.0,
            ..inlet_stamp(kind, lon, 0.2)
        });
        let sea = Elevation::default().sea_level() as u16;
        let high = Elevation::default().level(300.0);
        let pairs = before.iter().zip(face_levels(&map));
        let (mut flooded, mut cut) = (0, 0);
        for (&old, new) in pairs {
            flooded += usize::from(old >= sea && new < sea);
            cut += usize::from(old > high && new < old);
        }
        (flooded, cut)
    }

    #[test]
    fn inlets_take_the_ground_at_a_river_mouth_below_sea_level() {
        assert_eq!(inlet_cuts(InletKind::None, -28.0), (0, 0));
        for kind in [InletKind::Ria, InletKind::Fjord] {
            let (flooded, _) = inlet_cuts(kind, -28.0);
            assert!(flooded > 3, "{kind:?}: {flooded}");
        }
    }

    #[test]
    fn a_fjord_cuts_ground_above_the_band() {
        assert_eq!(inlet_cuts(InletKind::None, -15.0), (0, 0));
        let (_, cut) = inlet_cuts(InletKind::Fjord, -15.0);
        assert!(cut > 10, "{cut}");
    }

    /// Land 20 m above sea level on faces of 128 texels in tiles of 32, with
    /// sea on the texels of face 0 with `x` below 16.
    fn coast_ground() -> Heightmap {
        let e = Elevation::default();
        let mut map = Heightmap::with_tile_size(128, 32, e.level(20.0));
        for y in 0..128 {
            for x in 0..16 {
                map.set(0, x, y, e.level(-100.0));
            }
        }
        map
    }

    /// Sets the texels of a rectangle of a face to `meters`.
    fn set_block(map: &mut Heightmap, face: usize, rect: TexelRect, meters: f64) {
        let level = Elevation::default().level(meters);
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                map.set(face, x, y, level);
            }
        }
    }

    fn block(x0: usize, y0: usize, x1: usize, y1: usize) -> TexelRect {
        TexelRect { x0, y0, x1, y1 }
    }

    #[test]
    fn a_hole_inland_goes_back_to_sea_level_and_new_water_at_the_sea_stays() {
        let mut map = coast_ground();
        let e = Elevation::default();
        map.begin_stroke();
        // A hole far from the sea, and a bay that joins the sea.
        set_block(&mut map, 0, block(60, 60, 66, 64), -10.0);
        set_block(&mut map, 0, block(16, 30, 24, 34), -10.0);
        let rects = map.fill_coast_holes();
        assert!(!rects.is_empty());
        assert_eq!(map.get(0, 62, 62), e.sea_level() as u16);
        assert_eq!(map.get(0, 20, 32), e.level(-10.0));
        // One undo step takes back the stroke and the fill.
        assert!(map.end_stroke());
        assert!(map.undo());
        assert!(all_levels(&map) == all_levels(&coast_ground()));
    }

    #[test]
    fn a_lake_from_before_the_stroke_stays() {
        let mut map = coast_ground();
        let e = Elevation::default();
        set_block(&mut map, 0, block(80, 80, 90, 90), -30.0);
        map.begin_stroke();
        // New water at the edge of the lake.
        set_block(&mut map, 0, block(90, 84, 94, 86), -5.0);
        map.fill_coast_holes();
        assert_eq!(map.get(0, 85, 85), e.level(-30.0));
        assert_eq!(map.get(0, 92, 85), e.level(-5.0));
        map.end_stroke();
    }

    #[test]
    fn the_fill_crosses_a_face_edge() {
        let mut map = coast_ground();
        let e = Elevation::default();
        // The texel of the next face beside texel 127, 40 of face 0.
        let (face, x, y) = map.neighbor(0, 128, 40);
        assert_ne!(face, 0);
        map.begin_stroke();
        map.set(0, 127, 40, e.level(-10.0));
        map.set(face, x, y, e.level(-10.0));
        map.fill_coast_holes();
        assert_eq!(map.get(0, 127, 40), e.sea_level() as u16);
        assert_eq!(map.texel(face, x, y), e.sea_level() as u16);
        map.end_stroke();

        // New water beside water of the next face stays.
        let mut map = coast_ground();
        let next = |map: &Heightmap| map.neighbor(0, 128, 70);
        let (face, x, y) = next(&map);
        map.set(face, x, y, e.level(-100.0));
        map.begin_stroke();
        map.set(0, 127, 70, e.level(-10.0));
        map.fill_coast_holes();
        assert_eq!(map.get(0, 127, 70), e.level(-10.0));
        map.end_stroke();
    }

    #[test]
    fn a_stroke_with_no_holes_has_no_fill() {
        let mut map = coast_ground();
        map.begin_stroke();
        set_block(&mut map, 0, block(16, 30, 24, 34), -10.0);
        set_block(&mut map, 0, block(60, 60, 66, 64), 50.0);
        let before = all_levels(&map);
        assert!(map.fill_coast_holes().is_empty());
        assert!(all_levels(&map) == before);
        map.end_stroke();
        // Outside a stroke, nothing changes.
        set_block(&mut map, 0, block(60, 60, 66, 64), -10.0);
        assert!(map.fill_coast_holes().is_empty());
    }

    /// The number of texels that a stamp raises and the number that it
    /// lowers, on ground 1000 meters above sea level.
    fn rises_and_drops(stamp: Stamp) -> (usize, usize) {
        let mut map = ground_at(256, 1000.0);
        let old = map.get(0, 0, 0);
        map.stamp(&stamp);
        let levels = all_levels(&map);
        let rises = levels.iter().filter(|&&l| l > old).count();
        let drops = levels.iter().filter(|&&l| l < old).count();
        (rises, drops)
    }

    #[test]
    fn noise_with_no_drop_only_raises() {
        let stamp = Stamp {
            lower: 0.0,
            ..noise_stamp(lonlat_to_dir(10.0, 5.0), 0.2)
        };
        let (rises, drops) = rises_and_drops(stamp);
        assert!(rises > 500, "{rises}");
        assert_eq!(drops, 0);
    }

    #[test]
    fn noise_with_no_rise_only_lowers() {
        let stamp = Stamp {
            strength: 0.0,
            lower: 8000.0,
            ..noise_stamp(lonlat_to_dir(10.0, 5.0), 0.2)
        };
        let (rises, drops) = rises_and_drops(stamp);
        assert_eq!(rises, 0);
        assert!(drops > 500, "{drops}");
    }

    #[test]
    fn noise_scales_the_rise_and_the_drop_apart() {
        let n = 256;
        let center = lonlat_to_dir(10.0, 5.0);
        let mut map = ground_at(n, 1000.0);
        let old = f64::from(map.get(0, 0, 0));
        let stamp = Stamp {
            lower: 2000.0,
            ..noise_stamp(center, 0.2)
        };
        let plan = map.stamp_plan(&stamp);
        let octaves = noise_octaves(plan.stamp.scale, n);
        map.stamp(&stamp);
        for (face, x, y) in plan_texels(&plan) {
            let falloff = Falloff::new(face, &plan.stamp, n);
            let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
            let value = fractal(map.texel_dir(face, x, y), &plan.stamp, octaves);
            let size = if value > 0.0 { 8000.0 } else { 2000.0 };
            let expected = (old + amount * size * value).round();
            let level = f64::from(map.get(face, x as i64, y as i64));
            assert_eq!(level, expected, "{face} {x} {y}");
        }
    }

    #[test]
    fn noise_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        // Face 0 and face 2 meet at longitude 45.
        let mut map = smooth_ground(n);
        stroke(&mut map, noise_stamp(lonlat_to_dir(45.0, 2.0), 0.2));
        for m in (110..150).step_by(4) {
            assert_no_seam(&map, 0, m);
        }
        // Faces 0, 2, and 4 meet at this corner.
        let mut map = smooth_ground(n);
        stroke(&mut map, noise_stamp(lonlat_to_dir(45.0, 35.264), 0.2));
        for face in [0, 2, 4] {
            for m in [236, 243, 249] {
                assert_no_seam(&map, face, m);
            }
        }
    }

    /// The mean change of the noise of `stamp` between places on all parts
    /// of the sphere and places `apart` radians to the east of them, in a
    /// band of latitudes.
    fn noise_change(stamp: &Stamp, octaves: u32, lat: (f64, f64), apart: f64) -> f64 {
        let count = 4000;
        let places = (0..count).map(|i| {
            let t = f64::from(i) / f64::from(count);
            (0.37 * f64::from(i), lat.0 + (lat.1 - lat.0) * t)
        });
        let sum: f64 = places
            .map(|(lon, lat)| {
                let p = lonlat_to_dir(lon, lat);
                let q = lonlat_to_dir(lon + apart.to_degrees() / lat.to_radians().cos(), lat);
                (fractal(p, stamp, octaves) - fractal(q, stamp, octaves)).abs()
            })
            .sum();
        sum / f64::from(count)
    }

    #[test]
    fn a_noise_feature_has_the_same_size_at_each_place() {
        let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
        for octaves in [1, 4] {
            let at = |lat| noise_change(&stamp, octaves, lat, 0.02);
            let (equator, middle, pole) = (at((-20.0, 20.0)), at((30.0, 50.0)), at((65.0, 85.0)));
            for other in [middle, pole] {
                assert!((other / equator - 1.0).abs() < 0.15, "{equator} {other}");
            }
        }
    }

    #[test]
    fn the_scale_sets_the_size_of_the_largest_noise_feature() {
        let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
        let wide = Stamp {
            scale: 0.2,
            ..stamp
        };
        let band = (-60.0, 60.0);
        // Features twice as large change as much over twice the distance.
        let narrow = noise_change(&stamp, 1, band, 0.02);
        let large = noise_change(&wide, 1, band, 0.04);
        assert!((large / narrow - 1.0).abs() < 0.15, "{narrow} {large}");
        assert!(noise_change(&wide, 1, band, 0.02) < 0.7 * narrow);
        // A smaller octave is at least 2 texel steps, and an octave is at most
        // the scale.
        let step = FRAC_PI_2 / 1024.0;
        assert_eq!(noise_octaves(4.0 * step, 1024), 2);
        assert_eq!(noise_octaves(4.0 * step - 1e-9, 1024), 1);
        assert_eq!(noise_octaves(step, 1024), 1);
        assert_eq!(noise_octaves(1.0, 1024), NOISE_OCTAVES);
    }

    #[test]
    fn the_ridged_noise_folds_the_soft_noise_at_zero() {
        let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
        let ridged = Stamp {
            ridged: true,
            ..stamp
        };
        let mut crest = 0.0f64;
        for i in 0..2000 {
            let p = lonlat_to_dir(0.37 * f64::from(i), 0.08 * f64::from(i) - 80.0);
            let soft = fractal(p, &stamp, 1);
            assert!((fractal(p, &ridged, 1) - (1.0 - 2.0 * soft.abs())).abs() < 1e-12);
            crest = crest.max(fractal(p, &ridged, 3));
            // The inverted ridged noise is upside down, and the inverted soft
            // noise does not change.
            let inverted = Stamp {
                invert: true,
                ..ridged
            };
            assert_eq!(fractal(p, &inverted, 3), -fractal(p, &ridged, 3));
            let soft = Stamp {
                invert: true,
                ..stamp
            };
            assert_eq!(fractal(p, &soft, 3), fractal(p, &stamp, 3));
        }
        assert!(crest > 0.9, "{crest}");
    }

    #[test]
    fn the_relief_setting_keeps_low_ground_calm() {
        let n = 128;
        let center = lonlat_to_dir(10.0, 5.0);
        // The largest change of a stamp on ground at a height.
        let change = |meters: f64, relief: f64| {
            let mut map = ground_at(n, meters);
            let before = all_levels(&map);
            map.stamp(&Stamp {
                relief,
                ..noise_stamp(center, 0.2)
            });
            let after = all_levels(&map);
            let pairs = before.iter().zip(&after);
            pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
        };
        let full = change(NOISE_RELIEF_M, 0.0);
        assert!(full > 3000, "{full}");
        // With no relief setting, the height does not matter.
        assert_eq!(change(0.0, 0.0), full);
        assert_eq!(change(-3000.0, 0.0), full);
        // With the full setting, the noise grows with the height above sea
        // level.
        assert_eq!(change(NOISE_RELIEF_M, 1.0), full);
        assert_eq!(change(0.0, 1.0), 0);
        assert_eq!(change(-3000.0, 1.0), 0);
        let half = change(0.5 * NOISE_RELIEF_M, 1.0);
        assert!(half.abs_diff(full / 2) < full / 20, "{half} {full}");
        let some = change(0.0, 0.25);
        assert!(some.abs_diff(3 * full / 4) < full / 20, "{some} {full}");
    }

    #[test]
    fn the_seed_sets_the_noise() {
        let noised = |seed: u32| {
            let mut map = smooth_ground(128);
            map.begin_stroke();
            for lon in [0.0, 3.0, 6.0] {
                map.stamp(&Stamp {
                    seed,
                    ..noise_stamp(lonlat_to_dir(lon, 5.0), 0.15)
                });
            }
            map.end_stroke();
            all_levels(&map)
        };
        assert!(noised(3) == noised(3));
        assert!(noised(3) != noised(4));
    }

    /// A noise stamp with grain that moves toward `to`.
    fn grain_stamp(center: V3, to: V3, grain: f64) -> Stamp {
        Stamp {
            motion: scale(arc_motion(center, to), 1e-3),
            grain,
            ..noise_stamp(center, 0.2)
        }
    }

    #[test]
    fn noise_with_no_grain_or_no_motion_has_no_direction() {
        let center = lonlat_to_dir(10.0, 5.0);
        let levels = |stamp: Stamp| {
            let mut map = ground_at(128, 1000.0);
            map.stamp(&stamp);
            all_levels(&map)
        };
        let plain = levels(noise_stamp(center, 0.2));
        let east = lonlat_to_dir(11.0, 5.0);
        assert!(levels(grain_stamp(center, east, 0.0)) == plain);
        let still = Stamp {
            motion: [0.0; 3],
            ..grain_stamp(center, east, 4.0)
        };
        assert!(levels(still) == plain);
        assert!(levels(grain_stamp(center, east, 4.0)) != plain);
    }

    /// The root mean square change of the noise of `stamp` for a move of
    /// `step` radians along its great circle and across it, at places
    /// within 0.2 radians of the great circle, with 8 seeds.
    fn grain_change(stamp: &Stamp, octaves: u32, step: f64) -> (f64, f64) {
        let axis = normalize(cross(stamp.center, stamp.motion));
        let dir = cross(axis, stamp.center);
        let count = 20_000;
        let (mut along, mut across) = (0.0, 0.0);
        for (i, seed) in (0..count).flat_map(|i| (1..=8).map(move |seed| (i, seed))) {
            let stamp = &Stamp { seed, ..*stamp };
            let t = TAU * f64::from(i) / f64::from(count);
            let u = 0.2 * (f64::from(i) * 0.618_034).fract() * 2.0 - 0.2;
            let circle = add(scale(stamp.center, t.cos()), scale(dir, t.sin()));
            let p = normalize(add(scale(circle, u.cos()), scale(axis, u.sin())));
            let forward = normalize(cross(axis, p));
            let side = cross(p, forward);
            let value = fractal(p, stamp, octaves);
            let change = |d: V3| fractal(normalize(add(p, scale(d, step))), stamp, octaves) - value;
            along += change(forward).powi(2);
            across += change(side).powi(2);
        }
        (along.sqrt(), across.sqrt())
    }

    #[test]
    fn grain_makes_features_longer_along_the_stroke_by_its_ratio() {
        let places = [(10.0, 5.0, 0.0), (-70.0, 40.0, 1.0), (130.0, -60.0, 2.5)];
        for (lon, lat, turn) in places {
            let center = lonlat_to_dir(lon, lat);
            let to = lonlat_to_dir(lon + f64::cos(turn), lat + f64::sin(turn));
            for grain in [1.0, 3.0, 7.0] {
                let stamp = grain_stamp(center, to, grain);
                let (along, across) = grain_change(&stamp, 1, 1e-4);
                let ratio = across / along;
                let expected = 1.0 + grain;
                assert!(
                    (ratio / expected - 1.0).abs() < 0.15,
                    "{lon} {lat}: {grain} {ratio}"
                );
            }
        }
    }

    #[test]
    fn the_stamps_of_a_straight_stroke_share_one_grain() {
        // Two stamps on the equator, which is a great circle, with each
        // direction.
        let (a, b) = (lonlat_to_dir(0.0, 0.0), lonlat_to_dir(4.0, 0.0));
        let first = grain_stamp(a, b, 3.0);
        let second = grain_stamp(b, lonlat_to_dir(8.0, 0.0), 3.0);
        let back = grain_stamp(b, a, 3.0);
        for i in 0..200 {
            let p = lonlat_to_dir(0.02 * f64::from(i), 0.013 * f64::from(i) - 1.3);
            let value = fractal(p, &first, 4);
            assert!((fractal(p, &second, 4) - value).abs() < 1e-9);
            assert!((fractal(p, &back, 4) - value).abs() < 1e-9);
        }
    }

    #[test]
    fn the_grain_follows_a_curved_stroke() {
        // A stroke on a small circle around `pole`, of 4 brush radii.
        let pole = lonlat_to_dir(20.0, 30.0);
        let e1 = normalize(cross(pole, [0.0, 0.0, 1.0]));
        let e2 = cross(pole, e1);
        let (curve, radius) = (0.4, 0.1);
        let at = |t: f64| {
            let side = add(scale(e1, t.cos()), scale(e2, t.sin()));
            add(scale(pole, f64::cos(curve)), scale(side, f64::sin(curve)))
        };
        let step = 0.12 * radius / curve;
        let centers: Vec<V3> = (0..(std::f64::consts::PI / step) as usize)
            .map(|i| at(i as f64 * step))
            .collect();
        let stamps: Vec<Stamp> = centers
            .windows(2)
            .map(|w| Stamp {
                motion: arc_motion(w[0], w[1]),
                grain: 3.0,
                scale: 0.05,
                ..noise_stamp(w[1], radius)
            })
            .collect();
        // The sum of the noise of the stamps, each with a smooth weight.
        let height = |p: V3, seed: u32| -> f64 {
            stamps
                .iter()
                .filter_map(|s| {
                    let t = angle(p, s.center) / radius;
                    let s = Stamp { seed, ..*s };
                    (t < 1.0).then(|| (1.0 - t * t).powi(2) * fractal(p, &s, 3))
                })
                .sum()
        };
        // On the middle of the stroke, the ground changes faster across the
        // stroke than along it, at each part of the curve. The direction of
        // the stroke turns by more than 120 degrees over the parts.
        for part in 0..4 {
            let (mut along, mut across) = (0.0, 0.0);
            for i in 0..50 {
                let p = at(0.3 + (f64::from(part) + f64::from(i) / 50.0) * 0.6);
                let tangent = normalize(cross(pole, p));
                let normal = cross(p, tangent);
                for seed in 1..=6 {
                    let old = height(p, seed);
                    let change = |dir: V3| height(normalize(add(p, scale(dir, 1e-4))), seed) - old;
                    along += change(tangent).powi(2);
                    across += change(normal).powi(2);
                }
            }
            let ratio = (across / along).sqrt();
            assert!(ratio > 2.5, "{part}: {ratio}");
        }
    }

    #[test]
    fn crossed_strokes_with_grain_leave_no_seam() {
        let n = 256;
        let radius = 0.06;
        let mut map = ground_at(n, 1000.0);
        // A stroke along the equator and a stroke along longitude 0.
        let lines: [&dyn Fn(f64) -> V3; 2] =
            [&|t| lonlat_to_dir(t, 0.0), &|t| lonlat_to_dir(0.0, t)];
        for line in lines {
            map.begin_stroke();
            let mut last = line(-12.0);
            for i in 1..100 {
                let center = line(-12.0 + 0.24 * f64::from(i));
                map.stamp(&Stamp {
                    motion: arc_motion(last, center),
                    grain: 4.0,
                    strength: 300.0,
                    lower: 300.0,
                    ..noise_stamp(center, radius)
                });
                last = center;
            }
            map.end_stroke();
        }
        // The largest second difference of the levels on face 0, in the
        // place where the strokes cross and in the other places of the
        // strokes.
        let (mut cross_bend, mut line_bend) = (0, 0);
        let level = |x: usize, y: usize| i32::from(map.get(0, x as i64, y as i64));
        for y in 1..n - 1 {
            for x in 1..n - 1 {
                let (lon, lat) = dir_to_lonlat(map.texel_dir(0, x, y));
                let (lon, lat) = (lon.abs().to_radians(), lat.abs().to_radians());
                let bend = (2 * level(x, y) - level(x - 1, y) - level(x + 1, y))
                    .abs()
                    .max((2 * level(x, y) - level(x, y - 1) - level(x, y + 1)).abs());
                if lon < radius && lat < radius {
                    cross_bend = cross_bend.max(bend);
                } else if (lon < 0.5 * radius || lat < 0.5 * radius)
                    && lon.max(lat) > 2.0 * radius
                    && lon.max(lat) < 0.15
                {
                    line_bend = line_bend.max(bend);
                }
            }
        }
        assert!(line_bend > 20, "{line_bend}");
        assert!(
            f64::from(cross_bend) <= 1.5 * f64::from(line_bend),
            "{cross_bend} {line_bend}"
        );
    }

    #[test]
    fn an_ocean_ridge_stamp_changes_nothing() {
        let mut map = smooth_ground(64);
        let before = all_levels(&map);
        map.begin_stroke();
        let stamp = Stamp {
            mode: Mode::OceanRidge,
            ..raise(lonlat_to_dir(10.0, 10.0), 0.2)
        };
        assert_eq!(map.stamp(&stamp), 0);
        assert!(!map.end_stroke());
        assert!(all_levels(&map) == before);
    }

    /// Lays a ridge with no crack near the stroke between two places, each
    /// in degrees of longitude and latitude.
    fn lay_ridge(map: &mut Heightmap, from: (f64, f64), to: (f64, f64)) {
        let spec = Ridge {
            radius: 0.1,
            crest: 50000,
            segment: 50.0,
            offset: 0.03,
            spread: 12.5 / 6371.0,
            magma: 0.0,
            world_km: 6371.0,
            seed: 7,
            limits: Limits::default(),
            hills: 1.0,
            fit: false,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
        };
        let mut line = RidgeLine::new(spec, map.face_size(), map.elevation());
        map.begin_stroke();
        for i in 0..=20 {
            let k = f64::from(i) / 20.0;
            let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            let before = line.len();
            line.push(lonlat_to_dir(lon, lat), 1.0);
            map.ridge(&line.plan(before));
        }
        map.end_stroke();
    }

    #[test]
    fn a_ridge_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // Face 0 and face 2 meet at longitude 45.
        lay_ridge(&mut map, (37.0, -6.0), (53.0, 10.0));
        let after = all_levels(&map);
        // A texel is wider than a trough, so a trace on the edge can make a
        // large jump at one line. The sum of the jumps over many lines shows
        // a seam.
        let (mut edge, mut inside) = (0, 0);
        for m in (118..150).step_by(4) {
            // The texels at the edge, on each face.
            let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
            assert!(changed[0] && changed[1], "{m}");
            let (e, i) = seam_jumps(&map, 0, m);
            (edge, inside) = (edge + e, inside + i);
        }
        assert!(2 * edge <= 3 * inside, "{edge} {inside}");
    }

    #[test]
    fn a_ridge_leaves_no_seam_at_a_cube_corner() {
        let n = 256;
        let mut map = smooth_ground(n);
        // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264. A
        // texel is wider than a trough, so a trace that crosses the edge
        // can make a large jump at one line. The mean of the jumps over
        // many lines shows a seam.
        lay_ridge(&mut map, (38.0, 29.0), (52.0, 41.0));
        for face in [0, 2, 4] {
            let (mut edge, mut inside) = (0, 0);
            for m in 232..252 {
                let (e, i) = seam_jumps(&map, face, m);
                (edge, inside) = (edge + e, inside + i);
            }
            assert!(2 * edge <= 3 * inside, "face {face}: {edge} {inside}");
        }
    }

    #[test]
    fn a_range_stamp_changes_nothing() {
        let mut map = smooth_ground(64);
        let before = all_levels(&map);
        map.begin_stroke();
        let stamp = Stamp {
            mode: Mode::Range,
            ..raise(lonlat_to_dir(10.0, 10.0), 0.2)
        };
        assert_eq!(map.stamp(&stamp), 0);
        assert!(!map.end_stroke());
        assert!(all_levels(&map) == before);
    }

    /// The line of a range between two places, each in degrees of
    /// longitude and latitude.
    fn range_line(n: usize, from: (f64, f64), to: (f64, f64)) -> RangeLine {
        let spec = RangeSpec {
            radius: 0.1,
            height: 20000.0,
            spacing: 0.04,
            seed: 7,
            limits: Limits::default(),
        };
        let mut line = RangeLine::new(spec, n);
        for i in 0..=20 {
            let k = f64::from(i) / 20.0;
            let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            line.push(lonlat_to_dir(lon, lat), 1.0);
        }
        line
    }

    /// Lays a range near the stroke between two places, one plan for each
    /// point.
    fn lay_range(map: &mut Heightmap, from: (f64, f64), to: (f64, f64)) {
        let spec = range_line(map.face_size(), from, to).spec();
        let mut line = RangeLine::new(spec, map.face_size());
        map.begin_stroke();
        for i in 0..=20 {
            let k = f64::from(i) / 20.0;
            let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            let before = line.len();
            line.push(lonlat_to_dir(lon, lat), 1.0);
            map.range(&line.plan(before));
        }
        map.end_stroke();
    }

    #[test]
    fn a_range_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // Face 0 and face 2 meet at longitude 45.
        lay_range(&mut map, (37.0, -6.0), (53.0, 10.0));
        let after = all_levels(&map);
        for m in (118..150).step_by(4) {
            // The texels at the edge, on each face.
            let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
            assert!(changed[0] && changed[1], "{m}");
            assert_no_seam(&map, 0, m);
        }
    }

    #[test]
    fn a_range_leaves_no_seam_at_a_cube_corner() {
        let n = 256;
        let mut map = smooth_ground(n);
        // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264.
        lay_range(&mut map, (38.0, 29.0), (52.0, 41.0));
        for face in [0, 2, 4] {
            for m in [236, 243, 249] {
                assert_no_seam(&map, face, m);
            }
        }
    }

    #[test]
    fn a_range_plan_twice_changes_nothing() {
        let n = 128;
        let mut map = smooth_ground(n);
        let line = range_line(n, (-10.0, 0.0), (10.0, 5.0));
        map.begin_stroke();
        let plan = line.plan(0);
        assert!(map.range(&plan) > 100);
        let once = all_levels(&map);
        assert_eq!(map.range(&plan), 0);
        assert!(all_levels(&map) == once);
        map.end_stroke();
    }

    /// Smooth ground with a different bump on each texel, so each mode moves
    /// each texel under the brush.
    fn bumpy_ground(n: usize) -> Heightmap {
        ground(n, |face, x, y, d| {
            let bump = hash(face as u32, x as u32, y as u32, 3) >> 20;
            (smooth_level(d) + f64::from(bump)).round() as u16
        })
    }

    /// The levels of bumpy ground before and after 3 stamps of a mode at a
    /// cube corner. `limits` gets the level at the brush center and gives
    /// the limits of the stamps.
    fn limited_run(
        mode: Mode,
        level: u16,
        limits: impl Fn(u16) -> Limits,
    ) -> (Limits, Vec<u16>, Vec<u16>) {
        let mut map = bumpy_ground(64);
        let center = lonlat_to_dir(44.0, 34.0);
        let limits = limits(map.sample(center));
        let stamp = match mode {
            Mode::Weather => weather(center, 0.25, 20.0),
            Mode::Warp => warp_stamp(center, 0.25),
            Mode::Push => push_stamp(center, 0.25),
            _ => raise(center, 0.25),
        };
        let stamp = Stamp {
            mode,
            level,
            limits,
            ..stamp
        };
        let before = all_levels(&map);
        for _ in 0..3 {
            map.stamp(&stamp);
        }
        (limits, before, all_levels(&map))
    }

    /// Asserts that each texel outside the limits kept its level, and that
    /// each other texel is still inside them.
    fn assert_inside(limits: Limits, before: &[u16], after: &[u16], name: &str) {
        for (new, old) in after.iter().zip(before) {
            if (limits.floor..=limits.ceiling).contains(old) {
                assert!(*new >= limits.floor, "{name}: {old} {new}");
                assert!(*new <= limits.ceiling, "{name}: {old} {new}");
            } else {
                assert_eq!(new, old, "{name}");
            }
        }
    }

    /// Asserts that the limits of a run of `limited_run` hold and that they
    /// change its result.
    fn assert_limits_bind(mode: Mode, level: u16, limits: impl Fn(u16) -> Limits) {
        let name = format!("{mode:?}");
        let (limits, before, after) = limited_run(mode, level, limits);
        assert_inside(limits, &before, &after, &name);
        assert_ne!(after, before, "{name}");
        let (_, _, free) = limited_run(mode, level, |_| Limits::default());
        assert_ne!(after, free, "{name}");
    }

    #[test]
    fn a_floor_stops_each_mode_that_lowers() {
        let modes = [
            Mode::Lower,
            Mode::Smooth,
            Mode::Flatten,
            Mode::Paint,
            Mode::Weather,
            Mode::Warp,
            Mode::Push,
            Mode::Noise,
        ];
        for mode in modes {
            // The flatten mode and the paint mode go down to level 0.
            assert_limits_bind(mode, 0, |floor| Limits {
                floor,
                ..Limits::default()
            });
        }

        let limits = Limits {
            floor: Elevation::default().level(SEA_LEVEL) + 500,
            ..Limits::default()
        };
        let mut map = valley();
        let before = face_levels(&map);
        // The river is about 1300 steps above the sea at this place.
        for _ in 0..5 {
            map.stamp(&Stamp {
                limits,
                ..carve(-28.0, RIVER_LAT, 0.05)
            });
        }
        let after = face_levels(&map);
        assert_inside(limits, &before, &after, "Carve");
        let at = place(&map, -28.0, RIVER_LAT);
        assert!(before[at] > limits.floor + 500);
        assert_eq!(after[at], limits.floor);
    }

    #[test]
    fn a_ceiling_stops_each_mode_that_raises() {
        let modes = [
            Mode::Raise,
            Mode::Uplift,
            Mode::Ridge,
            Mode::Smooth,
            Mode::Flatten,
            Mode::Paint,
            Mode::Weather,
            Mode::Warp,
            Mode::Push,
            Mode::Noise,
        ];
        for mode in modes {
            // The flatten mode and the paint mode go up to the highest level.
            assert_limits_bind(mode, 65535, |ceiling| Limits {
                ceiling,
                ..Limits::default()
            });
        }
    }

    #[test]
    fn ground_outside_the_limits_does_not_change() {
        let center = lonlat_to_dir(10.0, 5.0);
        let moved = |mode: Mode, limits: Limits| {
            let mut map = Heightmap::new(64, 20_000);
            map.stamp(&Stamp {
                mode,
                limits,
                ..raise(center, 0.1)
            });
            map.sample(center)
        };
        let floor = Limits {
            floor: 30_000,
            ..Limits::default()
        };
        assert_eq!(moved(Mode::Raise, floor), 20_000);
        assert_eq!(moved(Mode::Lower, floor), 20_000);
        let ceiling = Limits {
            ceiling: 10_000,
            ..Limits::default()
        };
        assert_eq!(moved(Mode::Lower, ceiling), 20_000);
        assert_eq!(moved(Mode::Raise, ceiling), 20_000);

        // A band around the level at the brush center leaves bumps above it
        // and below it.
        let modes = [
            Mode::Raise,
            Mode::Lower,
            Mode::Uplift,
            Mode::Smooth,
            Mode::Flatten,
            Mode::Paint,
            Mode::Weather,
            Mode::Warp,
            Mode::Push,
            Mode::Noise,
        ];
        for mode in modes {
            let band = |level: u16| Limits {
                floor: level - 1000,
                ceiling: level + 1000,
            };
            let name = format!("{mode:?}");
            let (limits, before, after) = limited_run(mode, 0, band);
            assert_inside(limits, &before, &after, &name);
            let outside = |l: &u16| !(limits.floor..=limits.ceiling).contains(l);
            assert!(before.iter().filter(|l| outside(l)).count() > 100, "{name}");
            assert_ne!(after, before, "{name}");
        }
    }

    #[test]
    fn weather_with_limits_keeps_the_sum_of_the_levels() {
        // The hill goes from level 20000 up to level 26000.
        let limits = Limits {
            floor: 21_000,
            ceiling: 24_000,
        };
        let run = |limits: Limits| {
            let mut map = Heightmap::with_tile_size(64, 16, 20_000);
            map.stamp(&Stamp {
                hardness: 0.2,
                strength: 6000.0,
                ..raise(map.texel_dir(0, 32, 32), 0.2)
            });
            let before = all_levels(&map);
            for step in 0..5 {
                map.stamp(&Stamp {
                    hardness: 0.3,
                    flow: 0.7,
                    limits,
                    ..weather(map.texel_dir(0, 30 + step, 33), 0.25, 20.0)
                });
            }
            (before, all_levels(&map))
        };
        let (before, after) = run(limits);
        assert_eq!(sum(&after), sum(&before));
        assert_inside(limits, &before, &after, "Weather");
        assert_ne!(after, before);
        assert_ne!(after, run(Limits::default()).1);
    }

    #[test]
    fn limits_at_the_extreme_levels_change_nothing() {
        let limits = Limits {
            floor: 0,
            ceiling: 65535,
        };
        assert_eq!(limits, Limits::default());
        let levels = [0.0, 1.0, 7.0, 20_000.0, 65_528.0, 65_534.0, 65_535.0];
        for old in levels {
            for new in levels {
                assert_eq!(limits.apply(old, new), new, "{old} {new}");
                // A weather pair moves one eighth of the drop at most.
                let (high, low) = (f64::max(old, new), f64::min(old, new));
                let most = ((high - low) * 0.125).floor();
                assert!(limits.pair_room(high, low) >= most, "{old} {new}");
            }
        }
    }

    /// A face of 64 texels with a ramp along x: `sea + (x - 32) * 30` on
    /// each row. The ramp crosses sea level at the face center.
    fn terrace_ramp() -> (Heightmap, f64) {
        let sea = f64::from(Elevation::default().sea_level());
        let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
        let rect = TexelRect {
            x0: 0,
            y0: 0,
            x1: 64,
            y1: 64,
        };
        let row: Vec<u16> = (0..64)
            .map(|x| (sea + (x as f64 - 32.0) * 30.0) as u16)
            .collect();
        map.store_rect(0, rect, &row.repeat(64));
        (map, sea)
    }

    fn terrace(flow: f64, hardness: f64) -> Stamp {
        Stamp {
            mode: Mode::Terrace,
            level: 200,
            flow,
            hardness,
            ..raise([1.0, 0.0, 0.0], 0.3)
        }
    }

    #[test]
    fn terrace_moves_each_texel_toward_the_nearest_step_level() {
        let (mut map, sea) = terrace_ramp();
        let before: Vec<u16> = (0..64).map(|x| map.get(0, x, 32)).collect();
        map.stamp(&terrace(0.5, 1.0));
        let mut moved = 0;
        for x in 26..38 {
            let old = f64::from(before[x as usize]);
            let target = terrace_level(old, sea, 200);
            let new = f64::from(map.get(0, x, 32));
            assert_eq!(new, (old + (target - old) * 0.5).round(), "texel {x}");
            moved += usize::from(new != old);
        }
        assert!(moved > 6);
        // The brush weight scales the move: the edge moves less than the core.
        let (mut soft, _) = terrace_ramp();
        soft.stamp(&terrace(1.0, 0.0));
        let (mut hard, _) = terrace_ramp();
        hard.stamp(&terrace(1.0, 1.0));
        let step =
            |map: &Heightmap, x| f64::from(map.get(0, x, 32)) - f64::from(before[x as usize]);
        assert!(step(&soft, 40).abs() < step(&hard, 40).abs());
    }

    #[test]
    fn many_terrace_stamps_give_flat_steps_with_steep_sides() {
        let (mut map, sea) = terrace_ramp();
        for _ in 0..40 {
            map.stamp(&Stamp {
                flow: 0.3,
                ..terrace(0.3, 0.6)
            });
        }
        let row: Vec<f64> = (0..64).map(|x| f64::from(map.get(0, x, 32))).collect();
        // Each texel of the core is on a step level, to within one level.
        let mut steps = BTreeSet::new();
        for (x, &old) in row.iter().enumerate().take(38).skip(27) {
            let level = terrace_level(old, sea, 200);
            assert!((old - level).abs() <= 1.0, "texel {x}: {old}");
            steps.insert(level as i64);
        }
        assert!(steps.len() >= 2, "{steps:?}");
        // Neighbors on one step are flat, and the side between two steps is
        // one full step high. The step below sea level is one level lower.
        for x in 27..37 {
            let rise = row[x + 1] - row[x];
            assert!(
                rise.abs() <= 2.0 || (rise - 200.0).abs() <= 3.0,
                "{x}: {rise}"
            );
        }
    }

    #[test]
    fn terrace_does_not_move_a_texel_across_sea_level() {
        let sea = f64::from(Elevation::default().sea_level());
        for old in [
            sea - 900.0,
            sea - 300.0,
            sea - 1.0,
            sea,
            sea + 1.0,
            sea + 450.0,
        ] {
            let mut map = Heightmap::with_tile_size(64, 16, old as u16);
            for _ in 0..10 {
                map.stamp(&Stamp {
                    level: 1000,
                    ..terrace(1.0, 1.0)
                });
            }
            let new = f64::from(map.get(0, 32, 32));
            assert_eq!(new < sea, old < sea, "{old} went to {new}");
        }
        assert_eq!(terrace_level(sea - 1.0, sea, 1000), sea - 1.0);
        assert_eq!(terrace_level(sea + 400.0, sea, 1000), sea);
        assert_eq!(terrace_level(sea - 600.0, sea, 1000), sea - 1000.0);
    }

    /// A face of 64 texels with ridges along y. Each row has sharp crests
    /// at each multiple of 16 and valleys between them, with straight slopes.
    fn shape_ridges() -> (Heightmap, f64) {
        let sea = f64::from(Elevation::default().sea_level());
        let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
        let row: Vec<u16> = (0..64)
            .map(|x: i64| (sea + 1000.0 + 125.0 * ((x % 16) - 8).abs() as f64) as u16)
            .collect();
        map.store_rect(0, face_rect(64), &row.repeat(64));
        (map, sea)
    }

    fn shape(shape: f64) -> Stamp {
        Stamp {
            mode: Mode::Shape,
            strength: shape,
            ..raise([1.0, 0.0, 0.0], 0.3)
        }
    }

    /// A stroke at full strength: stamps that apply the curve about once.
    fn shape_stroke(map: &mut Heightmap, stamp: &Stamp) {
        for _ in 0..8 {
            map.stamp(&Stamp {
                flow: 0.12,
                ..*stamp
            });
        }
    }

    /// The height of the middle of the slope from the crest at x = 32 to
    /// the valley at x = 40, above the straight line between them.
    fn bulge(map: &Heightmap) -> f64 {
        let at = |x| f64::from(map.get(0, x, 32));
        at(36) - 0.5 * (at(32) + at(40))
    }

    #[test]
    fn shape_toward_old_makes_a_slope_convex_and_toward_young_concave() {
        let (flat, _) = shape_ridges();
        assert_eq!(bulge(&flat), 0.0);
        for (value, sign) in [(-1.0, 1.0), (-0.5, 1.0), (0.5, -1.0), (1.0, -1.0)] {
            let (mut map, _) = shape_ridges();
            shape_stroke(&mut map, &shape(value));
            let bulge = bulge(&map);
            assert!(bulge * sign > 100.0, "shape {value}: {bulge}");
            // Each texel of the slope is on the same side of the line.
            let at = |x| f64::from(map.get(0, x, 32));
            for x in 33..40 {
                let line = at(32) + (at(40) - at(32)) * (x - 32) as f64 / 8.0;
                let above = at(x) - line;
                assert!(above * sign > 0.0, "shape {value}, texel {x}: {above}");
            }
        }
        // A shape of zero keeps the straight slopes.
        let (mut map, _) = shape_ridges();
        map.stamp(&shape(0.0));
        assert!(all_levels(&map) == all_levels(&flat));
    }

    #[test]
    fn shape_keeps_the_crests_and_the_valley_floors() {
        for value in [-1.0, 1.0] {
            let (mut map, _) = shape_ridges();
            let before = all_levels(&map);
            shape_stroke(&mut map, &shape(value));
            let after = all_levels(&map);
            let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
            assert!(changed > 300, "{changed}");
            for x in [16, 24, 32, 40, 48] {
                for y in 24..40 {
                    assert_eq!(
                        map.get(0, x, y),
                        before[y as usize * 64 + x as usize],
                        "{x}, {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn shape_does_not_move_a_texel_across_sea_level() {
        let sea = f64::from(Elevation::default().sea_level());
        // Ridges that cross sea level, so that the curve of a texel crosses it.
        // The texels at 0 m are sea.
        for value in [-1.0, 1.0] {
            let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
            let row: Vec<u16> = (0..64)
                .map(|x: i64| (sea - 501.0 + 125.0 * ((x % 16) - 8).abs() as f64) as u16)
                .collect();
            let zero = Elevation::default().level(SEA_LEVEL);
            assert!(row.contains(&zero));
            map.store_rect(0, face_rect(64), &row.repeat(64));
            let before = all_levels(&map);
            shape_stroke(&mut map, &shape(value));
            let after = all_levels(&map);
            let mut moved = 0;
            for (&old, &new) in before.iter().zip(&after) {
                let (old, new) = (f64::from(old), f64::from(new));
                assert_eq!(new < sea, old < sea, "shape {value}: {old} went to {new}");
                moved += usize::from(old != new);
            }
            assert!(moved > 300, "{moved}");
        }
        assert_eq!(
            shape_level(sea - 10.0, sea - 100.0, sea + 100.0, 0.25, sea),
            sea - 1.0
        );
        assert_eq!(
            shape_level(sea + 10.0, sea - 100.0, sea + 100.0, 4.0, sea),
            sea
        );
    }

    #[test]
    fn shape_leaves_the_receivers_of_the_rivers() {
        // Ridges along the columns of face 0, with a valley on each 12th
        // column. The valleys fall to the sea in the south, so the rivers run
        // along them, and each slope falls along the rows.
        let n = 256;
        let sea = f64::from(Elevation::default().sea_level());
        let map = ground(n, |face, x, y, p| {
            if face != 0 || p[0] < 0.5 {
                return (sea - 1000.0) as u16;
            }
            let ridges = 500.0 * ((x as i64 % 12) - 6).abs() as f64;
            (sea + 200.0 + ridges + 10.0 * y as f64) as u16
        });
        let before = FlowMap::new(&CoarseHeights::new(&map));
        let before_levels = all_levels(&map);
        let m = CoarseHeights::size_for(n);
        for value in [-1.0, 1.0] {
            let mut map = map.snapshot();
            shape_stroke(
                &mut map,
                &Stamp {
                    radius: 0.25,
                    ..shape(value)
                },
            );
            let after_levels = all_levels(&map);
            let changed = before_levels.iter().zip(&after_levels);
            let changed = changed.filter(|(a, b)| a != b).count();
            assert!(changed > 5000, "{changed}");
            let after = FlowMap::new(&CoarseHeights::new(&map));
            // The cells near the brush center.
            let near = |x: usize| (x as f64 + 0.5 - 0.5 * m as f64).abs() < 0.08 * m as f64;
            let mut rivers = 0;
            for y in (0..m).filter(|&y| near(y)) {
                for x in (0..m).filter(|&x| near(x) && before.is_river(0, x, y)) {
                    let receiver = before.receiver(0, x, y);
                    assert_eq!(after.receiver(0, x, y), receiver, "shape {value}, {x}, {y}");
                    rivers += 1;
                }
            }
            assert!(rivers > 20, "{rivers}");
        }
    }

    #[test]
    fn shape_leaves_no_seam_at_a_face_edge() {
        let n = 256;
        for value in [-1.0, 1.0] {
            let mut map = smooth_ground(n);
            let before = all_levels(&map);
            // Face 0 and face 2 meet at longitude 45.
            for i in 0..16 {
                map.stamp(&Stamp {
                    center: lonlat_to_dir(41.0 + 0.5 * f64::from(i), 2.0),
                    radius: 0.15,
                    ..shape(value)
                });
            }
            let after = all_levels(&map);
            for m in (118..150).step_by(4) {
                let changed =
                    [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
                assert!(changed[0] && changed[1], "{m}");
                assert_no_seam(&map, 0, m);
            }
        }
    }

    #[test]
    fn one_undo_step_takes_back_a_shape_stroke() {
        let (mut map, _) = shape_ridges();
        let before = all_levels(&map);
        map.begin_stroke();
        for i in 0..8 {
            map.stamp(&Stamp {
                center: lonlat_to_dir(-4.0 + f64::from(i), 0.0),
                ..shape(-1.0)
            });
        }
        assert!(map.end_stroke());
        assert!(all_levels(&map) != before);
        assert!(map.undo());
        assert!(all_levels(&map) == before);
    }

    /// The range from -3,000 m to 3,000 m.
    fn narrow() -> Elevation {
        Elevation::new(-3000.0, 3000.0).unwrap()
    }

    #[test]
    fn a_raise_of_1000_m_on_a_narrow_range_raises_1000_m() {
        let mut map = Heightmap::new(64, Elevation::default().level(0.0));
        assert!(map.set_range(narrow(), RangeMode::Keep).is_some());
        let range = map.elevation();
        assert_eq!(range, narrow());
        let half = 0.5 * range.meters_per_level();
        assert!(range.meters(map.base()).abs() <= half);
        let center = lonlat_to_dir(0.0, 0.0);
        map.stamp(&Stamp {
            strength: 1000.0 / range.meters_per_level(),
            ..raise(center, 0.2)
        });
        let raised = range.meters(map.sample(center)) - range.meters(map.base());
        assert!((raised - 1000.0).abs() <= half + 1e-9, "{raised}");
    }

    #[test]
    fn keep_keeps_the_meters_and_clamps_to_the_ends() {
        let old = Elevation::default();
        let mut map = Heightmap::with_tile_size(64, 32, old.level(0.0));
        let meters = [-5000.0, -2999.0, -1234.5, 0.3, 2500.0, 5900.0];
        for (x, &m) in meters.iter().enumerate() {
            map.set(0, 3 * x, 5, old.level(m));
        }
        let stored: Vec<f64> = (0..meters.len())
            .map(|x| old.meters(map.get(0, 3 * x as i64, 5)))
            .collect();
        assert_eq!(map.set_range(narrow(), RangeMode::Keep), Some(true));
        let range = map.elevation();
        let half = 0.5 * range.meters_per_level();
        for (x, &was) in stored.iter().enumerate() {
            let now = range.meters(map.get(0, 3 * x as i64, 5));
            let want = was.clamp(range.min, range.max);
            assert!((now - want).abs() <= half + 1e-9, "{was}: {now}");
        }
        assert!(map.changed().count() > 0);
        assert!(map.take_reset());
    }

    #[test]
    fn keep_moves_the_base_level_and_leaves_empty_tiles_empty() {
        let old = Elevation::default();
        let mut map = Heightmap::with_tile_size(64, 32, old.level(-1000.0));
        map.set(0, 1, 1, old.level(500.0));
        assert_eq!(map.allocated_tiles(), 1);
        let wide = Elevation::new(-11000.0, 9000.0).unwrap();
        assert_eq!(map.set_range(wide, RangeMode::Keep), Some(true));
        let half = 0.5 * wide.meters_per_level();
        assert!((wide.meters(map.base()) - old.meters(old.level(-1000.0))).abs() <= half);
        assert!((wide.meters(map.get(0, 1, 1)) - old.meters(old.level(500.0))).abs() <= half);
        assert_eq!(map.allocated_tiles(), 1);
        assert!(map.changed_all());
        assert_eq!(map.bands.min(), wide.min);
        assert_eq!(map.bands.max(), wide.max);
    }

    #[test]
    fn stretch_scales_the_depths_and_the_heights_and_keeps_the_coast() {
        let old = Elevation::default();
        let mut map = Heightmap::with_tile_size(64, 32, old.level(-1000.0));
        map.set(0, 1, 1, old.level(500.0));
        map.set(3, 40, 7, old.level(5900.0));
        map.set(4, 9, 9, old.level(0.0));
        map.set(5, 2, 3, old.level(-5000.0));
        map.clear_changes();
        let new = Elevation {
            min: -11000.0,
            max: 3000.0,
        };
        assert_eq!(map.set_range(new, RangeMode::Stretch), Some(true));
        assert!(map.has_changes());
        assert_eq!(map.elevation(), new);
        let half = new.meters_per_level() / 2.0 + old.meters_per_level();
        for (face, x, y, m) in [
            (0, 1, 1, 250.0),
            (3, 40, 7, 2950.0),
            (4, 9, 9, 0.0),
            (5, 2, 3, -9166.7),
            (1, 5, 5, -1833.3),
        ] {
            let got = new.meters(map.texel(face, x, y));
            assert!((got - m).abs() < half + 0.1, "{m}: {got}");
        }
        // Land stays land, and sea stays sea.
        for level in [old.level(0.0) - 1, old.level(0.0), old.level(0.0) + 1] {
            let m = old.meters(level);
            let n = stretch(old, new, m);
            assert_eq!(m < 0.0, n < 0.0, "{m}");
        }
        assert_eq!(
            map.set_range(
                Elevation {
                    min: 3000.0,
                    max: 200.0
                },
                RangeMode::Keep
            ),
            None
        );
    }

    #[test]
    fn set_range_keeps_each_texel_on_its_side_of_the_coast() {
        let range = |min, max| Elevation::new(min, max).unwrap();
        for (old, new) in [
            (Elevation::default(), range(-3000.0, 3000.0)),
            (Elevation::default(), range(-11000.0, 9000.0)),
            (range(-3000.0, 3000.0), Elevation::default()),
            (Elevation::default(), range(0.0, 3000.0)),
        ] {
            let sea = old.sea_level() as u16;
            for mode in [RangeMode::Keep, RangeMode::Stretch] {
                let mut map = Heightmap::with_tile_size(64, 32, sea - 1);
                let levels = [sea.saturating_sub(2), sea - 1, sea, sea + 1, sea + 2];
                for (x, &level) in levels.iter().enumerate() {
                    map.set(0, x, 5, level);
                }
                assert!(map.set_range(new, mode).is_some());
                let new_sea = new.sea_level() as u16;
                assert!(map.base() < new_sea, "{old:?} {new:?} {mode:?}");
                for (x, &level) in levels.iter().enumerate() {
                    let now = map.get(0, x as i64, 5);
                    assert_eq!(
                        level < sea,
                        now < new_sea,
                        "{old:?} {new:?} {mode:?} {level}"
                    );
                }
            }
        }
    }

    #[test]
    fn stretch_maps_linearly_when_a_range_has_no_sea() {
        let range = |min, max| Elevation::new(min, max).unwrap();
        let default = Elevation::default();
        for (old, new) in [
            (default, range(0.0, 3000.0)),
            (range(0.0, 3000.0), default),
            (range(-6000.0, 0.0), range(-3000.0, 3000.0)),
            (default, range(200.0, 3000.0)),
            (range(200.0, 3000.0), range(-6000.0, -200.0)),
        ] {
            let at = |m: f64| stretch(old, new, m);
            assert_eq!((at(old.min), at(old.max)), (new.min, new.max));
            let steps: Vec<f64> = (0..=100)
                .map(|i| at(old.min + f64::from(i) / 100.0 * (old.max - old.min)))
                .collect();
            assert!(steps.iter().all(|m| m.is_finite()));
            assert!(steps.is_sorted(), "{old:?} {new:?}");
            // Each stop moves with the terrain, so each place keeps its color.
            let bands = Bands::default().with_range_kept(old.min, old.max).unwrap();
            let moved = bands.with_range_stretched(new.min, new.max).unwrap();
            let values = |b: &Bands| b.stops().iter().map(|s| s.value).collect::<Vec<_>>();
            let expected: Vec<f64> = values(&bands).iter().map(|&m| at(m)).collect();
            let got = values(&moved);
            for m in got {
                let near = expected.iter().any(|e| (e - m).abs() < MIN_BAND);
                assert!(near || m == SEA_LEVEL, "{old:?} {new:?}: {m}");
            }
        }
    }

    #[test]
    fn noise_changes_a_range_with_no_sea_without_jumps() {
        let center = lonlat_to_dir(10.0, 5.0);
        for (min, max) in [(2000.0, 5000.0), (-6000.0, -200.0)] {
            let mut map = Heightmap::new(64, 0);
            let range = Elevation::new(min, max).unwrap();
            assert!(map.set_range(range, RangeMode::Keep).is_some());
            let before = all_levels(&map);
            assert!(before.iter().all(|&level| level == 0));
            map.stamp(&Stamp {
                strength: 300.0,
                lower: 300.0,
                relief: 0.5,
                ..noise_stamp(center, 0.3)
            });
            let after = all_levels(&map);
            assert!(after != before, "{min}..{max}");
            let top = range.level(min + 400.0);
            assert!(after.iter().all(|&level| level <= top), "{min}..{max}");
        }
    }

    #[test]
    fn ridge_raises_land_at_sea_level() {
        let sea = Elevation::default().sea_level() as u16;
        let center = lonlat_to_dir(10.0, 5.0);
        for (level, raised) in [(sea, true), (sea - 1, false)] {
            let mut map = Heightmap::new(64, level);
            map.set_channels(None);
            let before = all_levels(&map);
            map.stamp(&Stamp {
                mode: Mode::Ridge,
                ..raise(center, 0.2)
            });
            assert_eq!(all_levels(&map) != before, raised, "{level}");
        }
    }
}
