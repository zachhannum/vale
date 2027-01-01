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
    ChannelCurve, ChannelCut, ChannelLines, ChannelShape, REFERENCE_AREA_KM2, SMALLEST_STEP,
    smoothstep,
};
use crate::cube::{Elevation, FACES, face_dir, face_of, unwarp, warp};
use crate::erode::ErodeStep;
use crate::flow::{ChannelMap, ChannelWindow};
use crate::folds::TaperCurve;
use crate::line::{LinePlace, LinePlan, LinePoint};
use crate::margin::MarginPlan;
use crate::math::{V3, add, angle, cross, dot, length, normalize, scale};
use crate::range::RangePlan;
use crate::ridge::RidgePlan;
use crate::rock::{RockMap, RockRule, cell_ground, same_rock, step_bytes};
use crate::scarp::ScarpPlan;
use crate::seamount::SeamountPlan;
use crate::trench::TrenchPlan;

mod blur;
mod features;
mod history;
mod noise;
mod shore;
mod stamp;
mod storage;

#[cfg(feature = "gpu")]
pub(crate) use blur::Blur;
pub use noise::{
    COAST_DETAIL, COAST_GAIN, COAST_OCTAVES, NOISE_OCTAVES, NOISE_RELIEF_M, SHAPE_BEND,
    stamp_shape, talus_levels,
};
use noise::{
    COVERAGE_BAND, COVERAGE_REACH, COVERAGE_SAMPLES, SMALL_BRUSH, SMALL_BRUSH_SAMPLES, lines_at,
    outline_of, push_offset, texel_index, warp_offset,
};
pub(crate) use noise::{
    UPLIFT_OCTAVES, UpliftRate, brush_rect, coast_gain, coast_noise, coast_step, coast_target,
    falloff, floor, fractal, hash, inlet_curves, mode_octaves, noise_relief, noise3, noise3x,
    outline_bend, outline_weight, shape_level, stamp_octaves, terrace_level,
};
#[cfg(test)]
use noise::{WARP_MARGIN, noise_octaves};
#[cfg(feature = "gpu")]
pub(crate) use noise::{grain_axis, inlet_ring};
#[cfg(feature = "gpu")]
pub(crate) use shore::ShoreTile;
pub(crate) use shore::{Shore, ShoreField};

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
    /// The mode of the folds brush. A stamp of this mode changes nothing.
    /// A `FoldsStroke` makes the change.
    Folds,
    /// The mode of the tilt brush. A stamp of this mode changes nothing.
    /// `Heightmap::tilt` makes the change.
    Tilt,
    /// The mode of the mountains brush. A stamp of this mode changes
    /// nothing. `Heightmap::mountain_changes_over` makes the change.
    Mountains,
    /// The mode of the island brush. A stamp of this mode changes nothing.
    /// `Heightmap::island` makes the change.
    Island,
    /// The mode of the compress brush. A stamp of this mode changes
    /// nothing. `Heightmap::compress` makes the change.
    Compress,
    /// The mode of the land brush. A stamp of this mode changes nothing.
    /// `Heightmap::land` makes the change.
    Land,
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

impl Mode {
    /// Whether a stamp of the mode can have an irregular outline.
    pub fn has_outline(self) -> bool {
        matches!(
            self,
            Mode::Raise | Mode::Lower | Mode::Flatten | Mode::Paint | Mode::Terrace | Mode::Uplift
        )
    }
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

/// How the outline of a stroke differs from the outline of the brush circle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Irregularity {
    /// The size of the spurs and the bays, from 0 to 1. At 0, the outline is
    /// the circle.
    pub amount: f64,
    /// The seed of the noise. Each stroke has its own.
    pub seed: u32,
}

impl Irregularity {
    /// The amount in its limits.
    pub(crate) fn amount(self) -> f64 {
        self.amount.clamp(0.0, 1.0)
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
    /// the noise mode, the largest rise. In the coastline mode, the largest
    /// move of the shore toward the sea, in radians. In the warp mode, the largest offset
    /// as an angle, in radians. In the shape mode, the shape from -1 to 1.
    /// `stamp_plan` changes it to the bend of the curve, `SHAPE_BEND` to the
    /// power of the shape. In the paint mode, the opacity from 0 to 1.
    pub strength: f64,
    /// The largest drop of the noise mode, in 16-bit steps. In the coastline
    /// mode, the largest move of the shore toward the land, in radians.
    pub lower: f64,
    /// The steepest slope that the weather mode leaves, in 16-bit steps for
    /// each texel step. `talus_levels` gives it for an angle.
    pub talus: f64,
    /// The size of the features of the noise of the warp mode, or of the
    /// largest features of the noise mode, as an angle in radians.
    pub scale: f64,
    /// The seed of the noise of the warp mode, the noise mode, and the uplift
    /// mode.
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
    /// `COAST_DETAIL`, or 0 for `COAST_GAIN`. In the uplift mode, the largest
    /// change of the rate of the uplift, as a part of the rate.
    pub relief: f64,
    /// The outline of a mode that `Mode::has_outline`.
    pub irregularity: Irregularity,
    /// The grain of the noise mode. The features of the noise are `1 + grain`
    /// times longer along the great circle of `motion` than across it. With
    /// zero grain or zero motion, the noise has no direction.
    pub grain: f64,
    /// The width and the floodplain of the channels of the carve mode.
    pub channel: ChannelShape,
    /// The inlets of the coastline mode.
    pub inlet: Inlet,
    /// The profile of the ground of the coastline mode, if it has one.
    pub profile: Option<CoastProfile>,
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

/// The profile of one side of a coast: the height of the ground, or the depth
/// of the sea floor, against the distance to the shore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoastSide {
    /// The distance from the shore to the end of the profile, in radians.
    pub width: f64,
    /// The height above sea level or the depth below it where the curve is 1,
    /// in 16-bit steps.
    pub height: f64,
    /// From the shore to the end of the profile.
    pub curve: TaperCurve,
}

/// The profile that the coastline mode gives the ground. A side with none
/// keeps its ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CoastProfile {
    pub land: Option<CoastSide>,
    pub sea: Option<CoastSide>,
}

/// A kind of coast that a profile can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoastPreset {
    /// Low land that rises gently, and a shallow sea floor.
    Beach,
    /// A cliff at the shore, and a sea floor that drops fast.
    Cliffs,
    /// A coastal plain, and a wide shelf with a slope to the deep floor.
    Shelf,
}

/// The width in kilometers, the height in meters, and the curve of one side
/// of a preset.
pub type PresetSide = (f64, f64, TaperCurve);

impl CoastPreset {
    /// The land and the sea of the preset.
    pub fn sides(self) -> [PresetSide; 2] {
        let side =
            |width: f64, height: f64, points: &[[f64; 2]]| (width, height, TaperCurve::new(points));
        match self {
            CoastPreset::Beach => [
                side(40.0, 80.0, &[[0.0, 0.0], [0.4, 0.15], [0.75, 0.5]]),
                side(60.0, 120.0, &[[0.0, 0.0], [0.3, 0.2], [0.7, 0.6]]),
            ],
            CoastPreset::Cliffs => [
                side(15.0, 250.0, &[[0.0, 0.6], [0.3, 0.85]]),
                side(20.0, 150.0, &[[0.0, 0.25], [0.4, 0.7]]),
            ],
            CoastPreset::Shelf => [
                side(60.0, 100.0, &[[0.0, 0.0], [0.5, 0.3]]),
                side(
                    160.0,
                    2500.0,
                    &[[0.0, 0.0], [0.5, 0.04], [0.65, 0.08], [0.8, 0.45]],
                ),
            ],
        }
    }
}

impl CoastSide {
    /// A side on a world with a radius of `world_km`.
    pub fn new(
        width_km: f64,
        height_m: f64,
        curve: TaperCurve,
        world_km: f64,
        elevation: Elevation,
    ) -> CoastSide {
        CoastSide {
            width: width_km / world_km,
            height: height_m / elevation.meters_per_level(),
            curve,
        }
    }
}

/// The drained area where an inlet has the width of `Inlet::width`, in
/// square kilometers.
pub const INLET_REFERENCE_KM2: f64 = 1.0e5;

/// The width of the inlet of the smallest river, as a part of
/// `Inlet::width`.
pub const INLET_LEAST_WIDTH: f64 = 0.3;

/// The default width of a ria, in kilometers.
pub const RIA_WIDTH_KM: f64 = 16.0;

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
    /// The smallest rectangle around both.
    /// The part that is in both rectangles, or `None`.
    pub(crate) fn common(self, o: TexelRect) -> Option<TexelRect> {
        let rect = TexelRect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        };
        (rect.x0 < rect.x1 && rect.y0 < rect.y1).then_some(rect)
    }

    pub fn union(self, o: TexelRect) -> TexelRect {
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
#[derive(Clone, Debug)]
pub struct StampPlan {
    /// The stamp, with the radius inside the limits of the brush.
    pub stamp: Stamp,
    /// The rectangle of each face that the brush circle can touch.
    pub rects: [Option<TexelRect>; FACES],
    /// The distance from a texel to the farthest neighbors that the shape mode
    /// reads, in texels. In the smooth mode, it sets the width of the `Blur`.
    pub reach: usize,
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
    /// The shore of a coastline stamp.
    pub(crate) shore: Option<Arc<ShoreField>>,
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

/// The level that each level gets when the range `old` becomes the range `new`.
/// If the new range has sea and land, each level stays on its side of the
/// coast.
pub fn range_levels(old: Elevation, new: Elevation, mode: RangeMode) -> Vec<u16> {
    let (old_sea, new_sea) = (old.sea_level(), new.sea_level());
    let sides = new.has_sea() && new.has_land();
    (0..=u16::MAX)
        .map(|level| {
            let m = old.meters(level);
            let next = new.level(match mode {
                RangeMode::Keep => m,
                RangeMode::Stretch => stretch(old, new, m),
            });
            match (sides, u32::from(level) < old_sea) {
                (false, _) => next,
                (true, true) => next.min((new_sea - 1) as u16),
                (true, false) => next.max(new_sea as u16),
            }
        })
        .collect()
}

/// One undo or redo step: the base level, the tiles, and the rock that one
/// stroke changed. An undo step holds them from before the stroke, and a redo step
/// holds them from after it. A tile that had no memory is `None`.
struct Saved {
    base: u16,
    tiles: HashMap<usize, Option<Tile>>,
    /// `None`: the stroke did not change the rock. `Some(None)`: the rock
    /// layers are off.
    rock: Option<Option<RockMap>>,
    /// The memory of the rock that the stroke changed, in bytes.
    rock_bytes: usize,
}

impl Saved {
    /// The memory of the tiles and of the rock, in bytes.
    fn bytes(&self) -> usize {
        let texels: usize = self.tiles.values().flatten().map(|tile| tile.len()).sum();
        texels * size_of::<u16>() + self.rock_bytes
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
    /// How the open stroke changes the rock.
    rock_rule: RockRule,
    /// The seed of the new rock of the open stroke.
    rock_seed: (u64, f64),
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
    /// The shore at the start of the stroke, for its coastline stamps.
    shore: shore::ShoreCache,
    /// The rock layers under the ground. `None`: they are off.
    rock: Option<RockMap>,
    /// The rock at the last `clear_changes`.
    saved_rock: Option<RockMap>,
    /// The color stops of the preview.
    pub bands: Bands,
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
