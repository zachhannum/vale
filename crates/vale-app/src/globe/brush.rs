//! The brush: settings, and the stamps that a stroke makes from pen samples.

use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;
use std::time::Instant;

use vale_terrain::{
    AbyssalHills, BASIN_DENSITY_KM, BasinSpec, CHANNEL_WIDTH_KM, CHANNEL_WIDTHS_KM, ChannelShape,
    CoastPreset, CoastProfile, CoastSide, ELEV_LIMIT, Elevation, FLOODPLAIN_KM, FLOODPLAINS_KM,
    FOLDS_ASYMMETRY, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY, FOLDS_LENGTH,
    FOLDS_TAPER_LENGTH, FarSide, FoldsSpec, GROUP_STAMPS, HOTSPOT_CHAIN_AGE_MYR,
    HOTSPOT_CHAIN_AGE_RANGE, HOTSPOT_HEIGHT_M, HOTSPOT_HEIGHT_RANGE, HOTSPOT_RADIUS_KM,
    HOTSPOT_SPACING, HOTSPOT_SPACING_RANGE, HOTSPOT_SPEED_MM, HOTSPOT_SPEED_RANGE, Hotspot,
    ISLAND_FOLLOW, ISLAND_FOLLOW_RANGE, ISLANDS_HEIGHT_M, ISLANDS_HEIGHT_RANGE, ISLANDS_LAND,
    ISLANDS_RADIUS_KM, ISLANDS_RIDGE, Inlet, InletKind, IslandArea, Islands, LAND_ROUGHNESS,
    LAND_ROUGHNESS_RANGE, LAND_SHELF_NOISE, LAND_SHELF_NOISE_RANGE, LEVELS_FEATHER_KM_RANGE,
    LINE_SPACING, Land, LevelsArea, LevelsChange, LevelsGround, LevelsPreset, LevelsSettings,
    LevelsTop, Limits, MAX_BRUSH_RADIUS, MAX_RIDGE_RADIUS, MOUNTAINS_HEIGHT_M,
    MOUNTAINS_HEIGHT_RANGE, Margin, Mode, Momentum, MountainArea, MountainRock, MountainWater,
    PLATEAU_AGE_MYR, PLATEAU_HEIGHT_M, PLATEAU_HEIGHT_RANGE, ParticleSettings, Plateau, Rain,
    RangeSpec, Ridge, SCARP_DROP_M, SCARP_DROP_RANGE, SCARP_STEPS, SCARP_WIDTH_KM,
    SCARP_WIDTH_RANGE, SHELF_DEPTH_RANGE, SWELL_REACH, Scarp, Seamounts, Stamp, StampPlan,
    StrataShape, TILT_ANGLE, TILT_ANGLE_RANGE, TILT_DIRECTION, TILT_EROSION, TILT_HEIGHT_M,
    TILT_HEIGHT_RANGE, TRENCH_DIP_DEG, TRENCH_LINE_RADIUS, Taper, TaperCurve, TiltArea, Trench,
    TrenchMargin, TrenchSide, talus_levels,
};

use super::PARTICLE_STEP_MYR;
use super::math::{V3, add, angle, arc_motion, normalize, scale};

/// The distance between stamps, as a part of the brush radius.
pub const STAMP_SPACING: f64 = 0.12;
/// The flow of a mouse, which has no pressure.
pub const FIXED_FLOW: f64 = 0.5;
/// The multiplier from pen force to flow.
pub const PRESSURE_GAIN: f64 = 2.0;
/// The limits of the brush radius on screen, in points.
/// The limits of the flow setting.
pub const FLOW: std::ops::RangeInclusive<f64> = 0.01..=1.0;
/// The limits of the rate of the flatten mode, the part of the way to the
/// level that one stamp at full flow goes.
pub const FLATTEN_RATE: std::ops::RangeInclusive<f64> = 0.01..=1.0;
/// The limits of the opacity of the paint mode.
pub const OPACITY: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The least strength, in meters. The most strength is the span of the
/// elevation range of the brush.
pub const MIN_STRENGTH_M: f64 = 50.0;
/// The limits of a strength that a saved tool keeps, in meters.
pub const SAVED_STRENGTH_M: std::ops::RangeInclusive<f64> = MIN_STRENGTH_M..=2.0 * ELEV_LIMIT;
/// The limits of the grain of the noise mode. The features are `1 + grain`
/// times longer along the stroke than across it.
pub const NOISE_GRAIN: std::ops::RangeInclusive<f64> = 0.0..=9.0;
/// The limits of the angle of the weather mode, in degrees. Painted land on
/// a world of the size of the Earth has slopes of 3 degrees or less.
pub const TALUS_DEG: std::ops::RangeInclusive<f64> = 0.02..=20.0;
/// The limits of the step of the terrace mode, in meters.
pub const TERRACE_STEP_M: std::ops::RangeInclusive<f64> = 10.0..=3000.0;
/// The limits of the shape of the shape mode, from old land to young land.
pub const SHAPE: std::ops::RangeInclusive<f64> = -1.0..=1.0;
/// The limits of the strength of the warp mode, in kilometers.
pub const WARP_KM: std::ops::RangeInclusive<f64> = 1.0..=500.0;
/// The limits of the scale of the warp mode, in kilometers.
pub const SCALE_KM: std::ops::RangeInclusive<f64> = 5.0..=2000.0;
/// The limits of the seed slider of the warp mode.
pub const SEED: std::ops::RangeInclusive<u32> = 0..=999;
/// The limits of the full spreading rate of the ocean ridge mode, in
/// millimeters per year.
pub const RIDGE_SPREAD_MM: std::ops::RangeInclusive<f64> = 10.0..=150.0;
/// The limits of the magma setting of the ocean ridge mode.
pub const RIDGE_MAGMA: std::ops::RangeInclusive<f64> = -0.25..=0.15;
/// The limits of the hills setting of the ocean ridge mode and of the
/// abyssal hills mode, the part of the height of the hills of the model.
pub const RIDGE_HILLS: std::ops::RangeInclusive<f64> = 0.0..=2.0;
/// The limits of the segment length of the ocean ridge mode, in kilometers.
pub const RIDGE_SEGMENT_KM: std::ops::RangeInclusive<f64> = 100.0..=1500.0;
/// The limits of the offset of the ocean ridge mode, in kilometers.
pub const RIDGE_OFFSET_KM: std::ops::RangeInclusive<f64> = 0.0..=500.0;
/// The largest ridge spacing of the range mode, in kilometers.
pub const RANGE_MAX_SPACING_KM: f64 = 300.0;

/// The limits of the ridge spacing of the range mode, in kilometers, on a
/// layer with `face_size` pixels along one side of a face and a world with
/// a radius of `world_km`.
pub fn range_spacing_limits(face_size: usize, world_km: f64) -> std::ops::RangeInclusive<f64> {
    let min = vale_terrain::min_range_spacing(face_size) * world_km;
    min.min(RANGE_MAX_SPACING_KM)..=RANGE_MAX_SPACING_KM
}
/// The limits of the density of the basin mode, in kilometers.
pub const BASIN_DENSITY: std::ops::RangeInclusive<f64> = BASIN_DENSITY_KM.0..=BASIN_DENSITY_KM.1;
/// The limits of the density of the seamounts mode, in seamounts for each
/// 10,000 km².
pub const SEAMOUNT_DENSITY: std::ops::RangeInclusive<f64> = 1.0..=500.0;
/// The limits of the characteristic height of the seamounts mode, in meters.
pub const SEAMOUNT_HEIGHT_M: std::ops::RangeInclusive<f64> = 50.0..=3000.0;
/// The limits of the age of the floor of the seamounts mode and of the
/// hotspot track mode, of the age of the plateau mode, and of the age of
/// the incoming plate of the trench mode, in millions of years.
pub const FLOOR_AGE_MYR: std::ops::RangeInclusive<f64> = 0.0..=200.0;
/// The limits of the scale of the hills of the ocean ridge mode and of the
/// abyssal hills mode, the factor of the horizontal sizes of the model.
pub const HILL_SCALE: std::ops::RangeInclusive<f64> = 1.0..=10.0;
/// The limits of the length and of the bend of the hills of the ocean ridge
/// mode and of the abyssal hills mode.
pub const HILL_LENGTH: std::ops::RangeInclusive<f64> =
    vale_terrain::HILL_LENGTH_RANGE[0]..=vale_terrain::HILL_LENGTH_RANGE[1];
pub const HILL_BEND: std::ops::RangeInclusive<f64> =
    vale_terrain::HILL_WARP_RANGE[0]..=vale_terrain::HILL_WARP_RANGE[1];
/// The limits of the bend of the axis of the trench mode.
pub const TRENCH_BEND: std::ops::RangeInclusive<f64> = vale_terrain::TRENCH_BEND_RANGE;
/// The limits of the gap between the arc and the back-arc basin of the
/// trench mode, in kilometers.
pub const TRENCH_GAP_KM: std::ops::RangeInclusive<f64> = vale_terrain::TRENCH_GAP_KM_RANGE;
/// The limits of the depth of the shelf break of the margin mode, in
/// meters.
pub const MARGIN_SHELF_M: std::ops::RangeInclusive<f64> = SHELF_DEPTH_RANGE.0..=SHELF_DEPTH_RANGE.1;
/// The limits of the plate speed of the hotspot track mode, in millimeters
/// per year.
pub const HOTSPOT_SPEED: std::ops::RangeInclusive<f64> =
    HOTSPOT_SPEED_RANGE.0..=HOTSPOT_SPEED_RANGE.1;
/// The limits of the spacing of the volcanoes of the hotspot track mode, as
/// a factor on the mean distance between them.
pub const HOTSPOT_SPACING_LIMITS: std::ops::RangeInclusive<f64> =
    HOTSPOT_SPACING_RANGE.0..=HOTSPOT_SPACING_RANGE.1;
/// The limits of the age of a hotspot track with no age progression, in
/// millions of years.
pub const HOTSPOT_CHAIN_AGE: std::ops::RangeInclusive<f64> =
    HOTSPOT_CHAIN_AGE_RANGE.0..=HOTSPOT_CHAIN_AGE_RANGE.1;
/// The limits of the height of the largest volcano of the hotspot track
/// mode, in meters.
pub const HOTSPOT_HEIGHT: std::ops::RangeInclusive<f64> =
    HOTSPOT_HEIGHT_RANGE.0..=HOTSPOT_HEIGHT_RANGE.1;
/// The limits of the height of the highest peak of the island chain mode,
/// in meters.
pub const ISLANDS_HEIGHT: std::ops::RangeInclusive<f64> =
    ISLANDS_HEIGHT_RANGE.0..=ISLANDS_HEIGHT_RANGE.1;
/// The limits of the height of the highest peaks of the Mountains mode, in
/// meters.
pub const MOUNTAINS_HEIGHT: std::ops::RangeInclusive<f64> =
    MOUNTAINS_HEIGHT_RANGE.0..=MOUNTAINS_HEIGHT_RANGE.1;

/// The limits of the uplift of the folds mode, in meters.
pub const FOLDS_HEIGHT: std::ops::RangeInclusive<f64> = 0.0..=3000.0;

/// The limits of the height of a full fold of the folds mode, in meters.
pub const FOLDS_FOLD: std::ops::RangeInclusive<f64> = 0.0..=2000.0;

/// The limits of the turn of the folds of the folds mode.
pub const FOLDS_SKEW: std::ops::RangeInclusive<f64> = -1.0..=1.0;

/// The limits of the asymmetry of the belt of the folds mode.
pub const FOLDS_UNEVEN: std::ops::RangeInclusive<f64> = -1.0..=1.0;

/// The limits of the roughness of the Land mode.
pub const LAND_ROUGHNESS_LIMITS: std::ops::RangeInclusive<f64> =
    LAND_ROUGHNESS_RANGE.0..=LAND_ROUGHNESS_RANGE.1;
/// The limits of the noise of the shelf of the Land mode.
pub const LAND_SHELF_NOISE_LIMITS: std::ops::RangeInclusive<f64> =
    LAND_SHELF_NOISE_RANGE.0..=LAND_SHELF_NOISE_RANGE.1;
/// The limits of the angle of the Tilt mode in degrees, and of its height in
/// meters.
pub const TILT_ANGLES: std::ops::RangeInclusive<f64> = TILT_ANGLE_RANGE.0..=TILT_ANGLE_RANGE.1;
pub const TILT_HEIGHT: std::ops::RangeInclusive<f64> = TILT_HEIGHT_RANGE.0..=TILT_HEIGHT_RANGE.1;
/// The limits of the feather of the Levels mode, in kilometers.
pub const LEVELS_FEATHER_LIMITS: std::ops::RangeInclusive<f64> =
    LEVELS_FEATHER_KM_RANGE.0..=LEVELS_FEATHER_KM_RANGE.1;
/// The limits of the height of the plateau mode, in meters.
pub const PLATEAU_HEIGHT: std::ops::RangeInclusive<f64> = PLATEAU_HEIGHT_RANGE;
/// The limits of the depth of the trench mode, in meters.
pub const TRENCH_DEPTH_M: std::ops::RangeInclusive<f64> = 500.0..=4000.0;
/// The limits of the drop of the scarp mode, in meters.
pub const SCARP_DROP: std::ops::RangeInclusive<f64> = SCARP_DROP_RANGE;
/// The limits of the width of the scarp mode, in kilometers.
pub const SCARP_WIDTH: std::ops::RangeInclusive<f64> = SCARP_WIDTH_RANGE;
/// The limits of the number of faults of the scarp mode.
pub const SCARP_STEP_COUNT: std::ops::RangeInclusive<u32> = SCARP_STEPS;
/// The limits of the full spreading rate of the abyssal hills mode, in
/// millimeters per year.
pub const ABYSSAL_RATE_MM: std::ops::RangeInclusive<f64> = 10.0..=200.0;
/// The limits of the channel width setting, in kilometers.
pub const CHANNEL_KM: std::ops::RangeInclusive<f64> = CHANNEL_WIDTHS_KM.0..=CHANNEL_WIDTHS_KM.1;
/// The limits of the floodplain setting, in kilometers.
pub const FLOODPLAIN_WIDTH_KM: std::ops::RangeInclusive<f64> = FLOODPLAINS_KM.0..=FLOODPLAINS_KM.1;
/// The hover text of the channel width setting.
pub const CHANNEL_HELP: &str = "Width of a river that drains 1,000,000 km².";
/// The part that the erosion setting of 1 adds to the rise of an uplift
/// stamp. With it, the peaks of one uplift stroke have about the height of a
/// raise stroke at each erosion setting.
pub const UPLIFT_GAIN: f64 = 0.3;

/// The largest change of the rate of an uplift from place to place, as a part
/// of the rate. The places that rise faster become the massifs. It fades to 0
/// below an erosion of `UPLIFT_FULL_EROSION`, because an uplift with no
/// erosion is a raise.
const UPLIFT_VARIATION: f64 = 1.0;
const UPLIFT_FULL_EROSION: f64 = 0.5;

/// The size of the massifs of an uplift, in brush radii.
const UPLIFT_MASSIF: f64 = 0.7;
/// The limits of the distance that the shore moves in the coastline mode, in
/// kilometers.
pub const COAST_KM: std::ops::RangeInclusive<f64> = 0.0..=100.0;
/// The limits of the widths of the profile of the coastline mode, in
/// kilometers.
pub const COAST_WIDTH_KM: std::ops::RangeInclusive<f64> = 1.0..=200.0;
/// The limits of the height of the land and of the depth of the sea at the
/// ends of the profile of the coastline mode, in meters.
pub const COAST_HEIGHT_M: std::ops::RangeInclusive<f64> = 10.0..=3000.0;
pub const COAST_DEPTH_M: std::ops::RangeInclusive<f64> = 10.0..=6000.0;
/// The scale of the coastline mode that follows the brush size, in brush
/// radii.
const COAST_SCALE_RADII: f64 = 0.4;
/// The limits of the detail of the coastline mode.
pub const COAST_DETAIL: std::ops::RangeInclusive<f64> =
    vale_terrain::COAST_DETAIL[0]..=vale_terrain::COAST_DETAIL[1];
/// The limits of the width of the inlets of the coastline mode, in
/// kilometers.
pub const INLET_WIDTH_KM: std::ops::RangeInclusive<f64> = 0.5..=50.0;
/// The limits of the depth of the inlets of the coastline mode, in meters.
pub const INLET_DEPTH_M: std::ops::RangeInclusive<f64> = 10.0..=2000.0;
/// The limits of the reach of the inlets of the coastline mode, in meters.
pub const INLET_REACH_M: std::ops::RangeInclusive<f64> = 0.0..=5000.0;
/// The limits of the erosion setting of the uplift mode.
pub const EROSION: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The limits of the irregularity setting of the uplift mode.
pub const IRREGULARITY: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The limits of the branching setting of the erode mode and the uplift mode.
pub const BRANCHING: std::ops::RangeInclusive<f64> = 0.0..=1.0;

/// The limits of the age, the lakes, and the river cut of the basin mode.
pub const BASIN_AGE: std::ops::RangeInclusive<f64> = 0.0..=1.0;
pub const BASIN_LAKES: std::ops::RangeInclusive<f64> = 0.0..=1.0;
pub const BASIN_RIVER_CUT: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The limits of the deposition of the basin mode.
pub const BASIN_DEPOSITION: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The limits of the deposition of the erode mode.
pub const DEPOSITION: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The limits of the rivers of the erode mode with particles.
pub const RIVER_SIZE: std::ops::RangeInclusive<f64> = 0.4..=6.4;
pub const RIVER_BENDS: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// The distance in which a large river turns, for bends of 1, in kilometers.
const RIVER_TURN_KM: f64 = 120.0;
/// The width of the bed of a large river for a river size of 1, in kilometers.
const RIVER_WIDTH_KM: f64 = 2.5;
pub const SIZE_POINTS: std::ops::RangeInclusive<f32> = 4.0..=160.0;
/// The most passes that the stamps of one frame cost. A smooth stamp costs
/// one pass. A stamp of another mode costs one part in `GROUP_STAMPS` of a
/// pass, because the GPU applies a group of them in one pass.
pub const FRAME_PASSES: usize = 48;
/// The most texels that the stamps of one frame cover.
pub const FRAME_TEXELS: u64 = 40_000_000;

/// What the band of a mode that paints an area does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaPaint {
    /// The band joins the area.
    #[default]
    Add,
    /// The band leaves the area.
    Subtract,
    /// The band paints a river. A mode with no rivers treats it as Add.
    River,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    pub mode: Mode,
    /// The radius on screen, in points.
    pub size_points: f32,
    /// The locked radius on the sphere, in radians. `None`: the radius
    /// follows the zoom, and `size_points` sets it. The ocean ridge mode is
    /// always locked, and `None` gives it its largest radius.
    pub lock: Option<f64>,
    pub hardness: f64,
    /// The part of the input flow that the brush applies, from 0 to 1.
    pub flow: f64,
    /// The height that one pass adds at full pressure, in meters, roughly.
    pub strength_m: f64,
    /// The largest rise of one pass of the noise mode at full pressure, in
    /// meters, roughly.
    pub noise_raise_m: f64,
    /// The largest drop of one pass of the noise mode, as `noise_raise_m`.
    pub noise_lower_m: f64,
    /// The target of the flatten mode. `None`: the level under the start of
    /// the stroke.
    pub flatten_level: Option<u16>,
    /// The part of the way to the level that one stamp of the flatten mode
    /// goes at full flow.
    pub flatten_rate: f64,
    /// The level that the paint mode paints.
    pub paint_level: u16,
    /// The most that one stroke of the paint mode moves a texel toward the
    /// level, from 0 to 1.
    pub opacity: f64,
    /// The height between two step levels of the terrace mode, in meters.
    pub terrace_step_m: f64,
    /// The shape of the shape mode, from -1 for old land with convex slopes
    /// to 1 for young land with concave slopes.
    pub shape: f64,
    /// The steepest slope that the weather mode leaves, in degrees.
    pub talus_deg: f64,
    /// The strength of the erosion of the uplift mode, from 0 to 1. At 0,
    /// the mode gives the result of the raise mode.
    pub erosion: f64,
    /// How much the valleys of the erode mode and the uplift mode branch,
    /// from 0 to 1. At 0, the water follows the steepest slope.
    pub branching: f64,
    /// The part of the sediment over the transport capacity that the rivers
    /// of the erode mode drop, from 0 to 1.
    pub deposition: f64,
    /// The erode mode erodes with particles of water.
    pub erode_particles: bool,
    /// The factor on the width of the rivers of the particles.
    pub river_size: f64,
    /// How far the rivers of the particles swing, from 0 to 1. At 0, the water
    /// has no momentum.
    pub river_bends: f64,
    /// The largest distance that one pass of the warp mode moves the ground,
    /// in kilometers.
    pub warp_km: f64,
    /// The size of the features of the noise of the warp mode, or of the
    /// largest features of the noise mode, in kilometers.
    pub scale_km: f64,
    /// The noise mode uses the ridged variant of its noise.
    pub noise_ridged: bool,
    /// The noise mode turns its ridged noise upside down.
    pub noise_inverted: bool,
    /// How much the noise of the noise mode grows with the height above sea
    /// level, from 0 to 1.
    pub noise_relief: f64,
    /// The grain of the noise mode, as `NOISE_GRAIN`. Zero: the noise has no
    /// direction.
    pub noise_grain: f64,
    /// The largest distance that the shore moves toward the sea and toward
    /// the land in the coastline mode, in kilometers.
    pub coast_land_km: f64,
    pub coast_sea_km: f64,
    /// The size of the largest features of the coastline mode, in
    /// kilometers, while `coast_scale_lock` is on. `coast_scale` gives the
    /// size that a stroke uses.
    pub coast_scale_km: f64,
    /// Keeps the scale of the coastline mode while the brush size changes.
    pub coast_scale_lock: bool,
    /// The grain of the coastline mode, as `noise_grain`.
    pub coast_grain: f64,
    /// The weight of each octave of the noise of the coastline mode, as a
    /// part of the weight of the octave before it.
    pub coast_detail: f64,
    /// The coastline mode gives the ground the profile of `coast_land` and
    /// `coast_sea`, on the sides of `coast_sides`.
    pub coast_profile: bool,
    pub coast_sides: CoastSides,
    pub coast_land: CoastGround,
    pub coast_sea: CoastGround,
    /// The inlets of the coastline mode along the rivers. The width of
    /// the inlet of a river that drains `vale_terrain::INLET_REFERENCE_KM2`
    /// is in kilometers, and the depth and the reach are in meters.
    /// `set_inlet_kind` gives a kind its defaults.
    pub inlet_kind: InletKind,
    pub inlet_width_km: f64,
    pub inlet_depth_m: f64,
    pub inlet_reach_m: f64,
    /// The elevation of the crest of the ocean ridge mode, in meters.
    pub ridge_crest_m: f64,
    /// The mean length of a segment of the crest, in kilometers.
    pub ridge_segment_km: f64,
    /// The largest shift of a segment across the line, in kilometers.
    pub ridge_offset_km: f64,
    /// The full spreading rate of the ocean ridge mode, in millimeters per
    /// year.
    pub ridge_spread_mm: f64,
    /// The change of the magma part of the spreading of the ocean ridge
    /// mode.
    pub ridge_magma: f64,
    /// The height of the abyssal hills of the ocean ridge mode, as a part of
    /// the height of the model.
    pub ridge_hills: f64,
    /// The factor of the horizontal sizes of the hills of the ocean ridge
    /// mode, as `HILL_SCALE`.
    pub ridge_scale: f64,
    /// The length of the hills of the ocean ridge mode along the line, as
    /// `Ridge::length`, and their bend, as `Ridge::warp`.
    pub ridge_length: f64,
    pub ridge_bend: f64,
    /// The hills of the ocean ridge mode are at least as large as the map
    /// needs.
    pub ridge_fit: bool,
    /// The mean distance between two ridges of the range mode, in
    /// kilometers.
    pub range_spacing_km: f64,
    /// How even the belt of the range mode is, from 0 to 1.
    pub range_uniformity: f64,
    /// The rise of the ground at the high side of the belt of the folds mode,
    /// in meters.
    pub folds_height_m: f64,
    /// The height of a full fold in the ground, in meters. With this height
    /// and `folds_height_m` at 0, the mode bends only the rock.
    pub folds_fold_m: f64,
    /// The number and the steepness of the folds of the folds mode, and
    /// their length, each from 0 to 1.
    pub folds_intensity: f64,
    pub folds_length: f64,
    /// The turn of the folds against the stroke, from -1 to 1.
    pub folds_skew: f64,
    /// How much higher one side of the belt is, from -1 to 1. Above 0, the high
    /// side is on the right of the stroke.
    pub folds_asymmetry: f64,
    /// The belt of the folds mode has long ends, which get narrow and low.
    /// Else its ends are round.
    pub folds_taper: bool,
    /// The length of a long end in brush radii, and its curves.
    pub folds_taper_length: f64,
    pub folds_taper_width: TaperCurve,
    pub folds_taper_height: TaperCurve,
    /// The strength of the erosion of the folds mode, from 0 to 1.
    pub folds_erosion: f64,
    /// The height of the highest peaks of the Mountains mode, in meters.
    pub mountains_height_m: f64,
    /// How much of a wide area of the Mountains mode becomes a plateau, from 0
    /// to 1.
    pub mountains_plateau: f64,
    /// What the band of the Mountains mode, the Basin mode, and the Island
    /// mode does.
    pub area_paint: AreaPaint,
    /// How many low basins break an area of the Mountains mode into
    /// separate ranges, from 0 to 1.
    pub mountains_basins: f64,
    /// How wide and deep the large valleys of the Mountains mode are, and
    /// how much its river basins differ in size, each from 0 to 1.
    pub mountains_valleys: f64,
    pub mountains_variance: f64,
    /// How much of the main divide of the Mountains mode is closed, from 0 to 1.
    pub mountains_divide: f64,
    /// How much the rock guides the valleys of the Mountains mode, from 0 to 1.
    pub mountains_rock: f64,
    /// The mean distance between two tributaries of the basin mode, in
    /// kilometers.
    pub basin_density_km: f64,
    /// The age of the land of the basin mode, from 0 for young land to 1 for
    /// old land, and the amount of its lakes, from 0 to 1.
    pub basin_age: f64,
    pub basin_lakes: f64,
    /// How far the rivers of the basin mode cut below the old ground, from
    /// 0 to 1.
    pub basin_river_cut: f64,
    /// The part of the sediment over the transport capacity that the rivers
    /// of the basin mode drop, from 0 to 1.
    pub basin_deposition: f64,
    /// How much the valleys of the basin mode branch, from 0 to 1.
    pub basin_branching: f64,
    /// The basin mode erodes with particles of water.
    pub basin_particles: bool,
    /// Particles of water cut the valleys of the mountains mode.
    pub mountains_particles: bool,
    /// Whether the basin mode raises the ground before it erodes it.
    pub basin_uplift: bool,
    /// The number of seamounts of the seamounts mode for each 10,000 km².
    pub seamount_density: f64,
    /// The characteristic height of the seamounts mode, in meters.
    pub seamount_height_m: f64,
    /// The age of the floor of the seamounts mode, in millions of years.
    pub seamount_age_myr: f64,
    /// The full spreading rate of the abyssal hills mode, in millimeters
    /// per year.
    pub abyssal_rate_mm: f64,
    /// The height of the hills of the abyssal hills mode, as a part of the
    /// height of the model.
    pub abyssal_hills: f64,
    /// The scale and the fit of the hills of the abyssal hills mode, as
    /// `ridge_scale` and `ridge_fit`.
    pub abyssal_scale: f64,
    /// The length and the bend of the hills of the abyssal hills mode, as
    /// `ridge_length` and `ridge_bend`.
    pub abyssal_length: f64,
    pub abyssal_bend: f64,
    pub abyssal_fit: bool,
    /// The depth of the shelf break of the margin mode, in meters.
    pub margin_shelf_m: f64,
    /// The plate speed of the hotspot track mode, in millimeters per year.
    pub hotspot_speed_mm: f64,
    /// The height of the largest volcano of the hotspot track mode, in
    /// meters.
    pub hotspot_height_m: f64,
    /// Whether reefs grow on the sinking volcanoes of the hotspot track
    /// mode.
    pub hotspot_reefs: bool,
    /// Whether the volcanoes and the floor of the hotspot track get older
    /// along the track, at the plate speed.
    pub hotspot_age_progression: bool,
    /// The factor on the mean distance between the volcanoes of the
    /// hotspot track mode.
    pub hotspot_spacing: f64,
    /// The age of the whole hotspot track while it has no age progression,
    /// in millions of years.
    pub hotspot_chain_age_myr: f64,
    /// The height of the highest peak of the island chain mode, in meters.
    pub islands_height_m: f64,
    /// The part of the length of the island chain that is land, from 0 to
    /// 1.
    pub islands_land: f64,
    /// The height of the highest peak of the Island mode, in meters, and
    /// how closely its coast follows the paint, from 0 to 1.
    pub island_height_m: f64,
    pub island_follow: f64,
    /// The settings of the Levels mode.
    pub levels: LevelsSettings,
    /// How much the bays and the capes move the shore of the Land mode, from
    /// 0 to 1.
    pub land_roughness: f64,
    /// How uneven the edge and the floor of the shelf of the Land mode are,
    /// from 0 to 1.
    pub land_shelf_noise: f64,
    /// The angle of the layers of the Tilt mode in degrees, and the direction
    /// in which they go down, in degrees clockwise from north.
    pub tilt_angle: f64,
    pub tilt_direction: f64,
    /// The rise of the ground of the Tilt mode in meters, and the strength of
    /// its erosion, from 0 to 1. With both at 0, only the rock changes.
    pub tilt_height_m: f64,
    pub tilt_erosion: f64,
    /// The tilt mode erodes with particles of water.
    pub tilt_particles: bool,
    /// How much the outline of the uplift mode differs from the circle, from
    /// 0 to 1.
    pub uplift_irregularity: f64,
    /// The uplift mode erodes with particles of water.
    pub uplift_particles: bool,
    /// The range mode erodes with particles of water.
    pub range_particles: bool,
    /// The uplift and range modes lay rock layers. If not, they keep the rock.
    pub lay_layers: bool,
    /// The height of the top of the plateau mode above the floor when the
    /// plateau forms, in meters.
    pub plateau_height_m: f64,
    /// The age of the plateau of the plateau mode, in millions of years.
    pub plateau_age_myr: f64,
    /// The depth of the axis of the trench mode below the floor at full
    /// flow, in meters.
    pub trench_depth_m: f64,
    /// The age of the incoming plate of the trench mode, in millions of
    /// years. It sets the width of the bend.
    pub trench_age_myr: f64,
    /// The side of the overriding plate of the trench mode, seen along the
    /// stroke.
    pub trench_side: TrenchSide,
    pub trench_margin: TrenchMargin,
    /// Whether the trench mode makes a volcanic arc.
    pub trench_arc: bool,
    /// The dip of the sinking plate of the trench mode, in degrees.
    pub trench_dip_deg: f64,
    /// The bend of the axis of the trench mode, from 0 to 2.
    pub trench_bend: f64,
    /// The gap between the volcanic front and the back-arc basin of the
    /// trench mode, in kilometers.
    pub trench_gap_km: f64,
    /// Whether the trench mode makes a back-arc basin behind the arc.
    pub trench_back_arc: bool,
    /// The ground on the far side of the back-arc basin of the trench mode.
    pub trench_far_side: FarSide,
    /// The drop of the ground on the right side of a scarp stroke, in
    /// meters.
    pub scarp_drop_m: f64,
    /// The width of the scarp across the fault, in kilometers.
    pub scarp_width_km: f64,
    /// The number of parallel faults of the scarp mode.
    pub scarp_steps: u32,
    /// Whether slide scars cut the face of the scarp.
    pub scarp_scars: bool,
    /// The width of the channel of a river that drains
    /// `vale_terrain::REFERENCE_AREA_KM2`, in kilometers.
    pub channel_km: f64,
    /// The full width of the floodplain of the carve mode, in kilometers.
    pub floodplain_km: f64,
    /// The brush does not move ground across the floor.
    pub floor_on: bool,
    /// The value of the floor, in the unit of the layer. For a height, it
    /// is an elevation in meters.
    pub floor_m: f64,
    /// The brush does not move ground across the ceiling.
    pub ceiling_on: bool,
    /// The value of the ceiling, in the unit of the layer.
    pub ceiling_m: f64,
    /// The values of the lowest and of the highest level of the layer that
    /// the brush paints. `set_layer` sets them.
    pub value_range: (f64, f64),
    /// The radius of the world, in kilometers. The globe sets it.
    pub world_km: f64,
    /// The elevation range of the heights in meters of the settings: the
    /// range of a height layer, or else the default range. `set_layer`
    /// sets it.
    pub elevation: Elevation,
}

impl Default for BrushSettings {
    fn default() -> BrushSettings {
        BrushSettings {
            mode: Mode::Raise,
            size_points: 36.0,
            lock: None,
            hardness: 0.3,
            flow: 1.0,
            strength_m: 1500.0,
            noise_raise_m: 1500.0,
            noise_lower_m: 1500.0,
            flatten_level: None,
            flatten_rate: 0.3,
            paint_level: 32768,
            opacity: 1.0,
            terrace_step_m: 200.0,
            shape: -0.5,
            talus_deg: 0.5,
            erosion: 0.5,
            branching: 0.5,
            deposition: 0.0,
            erode_particles: false,
            river_size: 1.0,
            river_bends: 0.5,
            warp_km: 50.0,
            scale_km: 200.0,
            noise_ridged: false,
            noise_inverted: false,
            noise_relief: 0.5,
            noise_grain: 0.0,
            coast_land_km: 30.0,
            coast_sea_km: 30.0,
            coast_scale_km: 80.0,
            coast_scale_lock: false,
            coast_grain: 0.0,
            coast_detail: vale_terrain::COAST_GAIN,
            coast_profile: false,
            coast_sides: CoastSides::Both,
            coast_land: CoastGround::of(CoastPreset::Shelf)[0],
            coast_sea: CoastGround::of(CoastPreset::Shelf)[1],
            inlet_kind: InletKind::None,
            inlet_width_km: vale_terrain::RIA_WIDTH_KM,
            inlet_depth_m: vale_terrain::RIA_DEPTH_M,
            inlet_reach_m: vale_terrain::RIA_REACH_M,
            ridge_crest_m: -1500.0,
            ridge_segment_km: 400.0,
            ridge_offset_km: 100.0,
            ridge_spread_mm: 25.0,
            ridge_magma: 0.0,
            ridge_hills: 1.0,
            ridge_scale: 1.0,
            ridge_length: 1.0,
            ridge_bend: 0.0,
            ridge_fit: true,
            range_spacing_km: 30.0,
            range_uniformity: 0.0,
            folds_height_m: FOLDS_HEIGHT_M,
            folds_fold_m: FOLDS_FOLD_M,
            folds_intensity: FOLDS_INTENSITY,
            folds_length: FOLDS_LENGTH,
            folds_skew: 0.0,
            folds_asymmetry: FOLDS_ASYMMETRY,
            folds_taper: false,
            folds_taper_length: 4.0,
            folds_taper_width: TaperCurve::new(&[[0.0, 0.0], [0.5, 0.5]]),
            folds_taper_height: TaperCurve::new(&[[0.0, 0.0], [0.5, 0.5]]),
            folds_erosion: FOLDS_EROSION,
            mountains_height_m: MOUNTAINS_HEIGHT_M,
            mountains_plateau: 0.0,
            area_paint: AreaPaint::Add,
            mountains_basins: 0.0,
            mountains_valleys: 0.3,
            mountains_variance: 0.5,
            mountains_divide: 0.5,
            mountains_rock: MountainRock::default().flood,
            basin_density_km: 20.0,
            basin_age: 0.5,
            basin_lakes: 0.0,
            basin_river_cut: 0.8,
            basin_deposition: 1.0,
            basin_branching: 0.0,
            basin_particles: false,
            mountains_particles: false,
            basin_uplift: true,
            seamount_density: 50.0,
            seamount_height_m: 400.0,
            seamount_age_myr: 60.0,
            abyssal_rate_mm: 60.0,
            abyssal_hills: 1.0,
            abyssal_scale: 1.0,
            abyssal_length: 1.0,
            abyssal_bend: 0.0,
            abyssal_fit: true,
            margin_shelf_m: -130.0,
            hotspot_speed_mm: HOTSPOT_SPEED_MM,
            hotspot_height_m: HOTSPOT_HEIGHT_M,
            hotspot_reefs: false,
            hotspot_age_progression: true,
            hotspot_spacing: HOTSPOT_SPACING,
            hotspot_chain_age_myr: HOTSPOT_CHAIN_AGE_MYR,
            islands_height_m: ISLANDS_HEIGHT_M,
            islands_land: ISLANDS_LAND,
            island_height_m: ISLANDS_HEIGHT_M,
            island_follow: ISLAND_FOLLOW,
            levels: LevelsSettings::default(),
            land_roughness: LAND_ROUGHNESS,
            land_shelf_noise: LAND_SHELF_NOISE,
            tilt_angle: TILT_ANGLE,
            tilt_direction: TILT_DIRECTION,
            tilt_height_m: TILT_HEIGHT_M,
            tilt_erosion: TILT_EROSION,
            tilt_particles: false,
            uplift_irregularity: 0.5,
            uplift_particles: false,
            range_particles: false,
            lay_layers: true,
            plateau_height_m: PLATEAU_HEIGHT_M,
            plateau_age_myr: PLATEAU_AGE_MYR,
            trench_depth_m: 2000.0,
            trench_age_myr: 100.0,
            trench_side: TrenchSide::Left,
            trench_margin: TrenchMargin::Accretionary,
            trench_arc: false,
            trench_dip_deg: 30.0,
            trench_bend: 1.0,
            trench_gap_km: 60.0,
            trench_back_arc: false,
            trench_far_side: FarSide::RemnantArc,
            scarp_drop_m: SCARP_DROP_M,
            scarp_width_km: SCARP_WIDTH_KM,
            scarp_steps: 1,
            scarp_scars: false,
            channel_km: CHANNEL_WIDTH_KM,
            floodplain_km: FLOODPLAIN_KM,
            floor_on: false,
            floor_m: 0.0,
            ceiling_on: false,
            ceiling_m: 1000.0,
            value_range: (Elevation::default().min, Elevation::default().max),
            world_km: 6371.0,
            elevation: Elevation::default(),
        }
    }
}

/// The text of a shape setting of the shape mode.
pub fn shape_text(shape: f64) -> String {
    let percent = (shape.abs() * 100.0).round();
    if percent == 0.0 {
        "Straight".to_owned()
    } else if shape < 0.0 {
        format!("Old {percent}%")
    } else {
        format!("Young {percent}%")
    }
}

/// True if a brush mode needs heights in meters: it follows the rivers, the
/// slope of the ground, or sea level. A raster layer of another unit does not have
/// the mode.
pub fn needs_height(mode: Mode) -> bool {
    use Mode::*;
    matches!(
        mode,
        Carve
            | Ridge
            | Deposit
            | Erode
            | Weather
            | Uplift
            | OceanRidge
            | Range
            | Folds
            | Basin
            | Terrace
            | Shape
            | Seamounts
            | AbyssalHills
            | Margin
            | Hotspot
            | IslandChain
            | Plateau
            | Trench
            | Scarp
            | Mountains
            | Island
            | Levels
            | Tilt
            | Land
            | Coastline
    )
}

/// A value inside its limits.
fn clamped(value: f64, limits: std::ops::RangeInclusive<f64>) -> f64 {
    value.clamp(*limits.start(), *limits.end())
}

/// The sides of the shore that get the profile of the coastline mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoastSides {
    #[default]
    Both,
    Land,
    Sea,
}

impl CoastSides {
    pub fn land(self) -> bool {
        self != CoastSides::Sea
    }

    pub fn sea(self) -> bool {
        self != CoastSides::Land
    }
}

/// One side of the profile of the coastline mode. `height_m` is the height of
/// the land or the depth of the sea at `width_km` from the shore, and `curve`
/// goes from the shore to there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoastGround {
    pub width_km: f64,
    pub height_m: f64,
    pub curve: TaperCurve,
}

impl CoastGround {
    /// The land and the sea of a preset.
    fn of(preset: CoastPreset) -> [CoastGround; 2] {
        preset
            .sides()
            .map(|(width_km, height_m, curve)| CoastGround {
                width_km,
                height_m,
                curve,
            })
    }
}

/// The smallest locked radius, in radians.
const MIN_LOCK_RADIUS: f64 = 1e-4;

impl BrushSettings {
    /// The width curve (0) or the height curve (1) of the taper.
    fn taper_curve(&mut self, index: usize) -> &mut TaperCurve {
        match index {
            0 => &mut self.folds_taper_width,
            _ => &mut self.folds_taper_height,
        }
    }

    /// The taper curve is not the default one.
    pub fn taper_changed(&mut self, index: usize) -> bool {
        self.taper_curve(index) != Self::default().taper_curve(index)
    }

    pub fn reset_taper(&mut self, index: usize) {
        *self.taper_curve(index) = *Self::default().taper_curve(index);
    }

    /// Gives the Levels mode the curve and the ends of a preset.
    pub fn set_levels_preset(&mut self, preset: LevelsPreset) {
        self.reset_levels();
        (self.levels.curve, self.levels.top) = preset.shape();
    }

    /// The Levels mode has the curve and the ends of this preset.
    pub fn has_levels_preset(&self, preset: LevelsPreset) -> bool {
        let mut other = *self;
        other.set_levels_preset(preset);
        other.levels == self.levels
    }

    /// Gives the Levels mode the curve and the ends that change no ground.
    pub fn reset_levels(&mut self) {
        self.levels = LevelsSettings {
            lock_sea: self.levels.lock_sea,
            feather_km: self.levels.feather_km,
            ..LevelsSettings::default()
        };
    }

    /// The change of the Levels mode on the ground of an area.
    pub fn levels_change(&self, ground: &LevelsGround) -> LevelsChange {
        LevelsChange::new(&self.levels, ground.range, self.elevation)
    }

    /// The change that the graph of the Levels mode shows with no area: the
    /// curve over a part of the elevation range that leaves room above it for
    /// the scale of a preset.
    pub fn levels_sketch(&self) -> LevelsChange {
        let e = self.elevation;
        let low = if e.has_land() { e.min.max(0.0) } else { e.min };
        let top = match self.levels.top {
            LevelsTop::Meters(_) => LevelsTop::Scale(1.0),
            scale => scale,
        };
        let settings = LevelsSettings {
            curve: self.levels.curve,
            top,
            lock_sea: false,
            ..LevelsSettings::default()
        };
        LevelsChange::new(&settings, [low, (low + e.max) / 2.0], e)
    }

    /// The limits of the new heights of the Levels mode, in meters.
    pub fn levels_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.elevation.min..=self.elevation.max
    }

    /// The new height of the lowest ground of the Levels mode, in meters.
    /// `None`: it has no height of its own, and no area gives one.
    pub fn levels_low(&self, ground: Option<&LevelsGround>) -> Option<f64> {
        match ground {
            Some(ground) => Some(self.levels_change(ground).new[0]),
            None => self.levels.low_m,
        }
    }

    /// The new height of the highest ground, as `levels_low` gives the
    /// lowest.
    pub fn levels_high(&self, ground: Option<&LevelsGround>) -> Option<f64> {
        match (ground, self.levels.top) {
            (Some(ground), _) => Some(self.levels_change(ground).new[1]),
            (None, LevelsTop::Meters(m)) => Some(m),
            (None, LevelsTop::Scale(_)) => None,
        }
    }

    /// Sets the new height of the lowest ground. The old height follows the
    /// area again.
    pub fn set_levels_low(&mut self, m: f64, ground: Option<&LevelsGround>) {
        let old = ground.is_some_and(|ground| ground.range[0] == m);
        self.levels.low_m = (!old).then_some(m);
    }

    /// Sets the new height of the highest ground, as `set_levels_low` sets
    /// the lowest.
    pub fn set_levels_high(&mut self, m: f64, ground: Option<&LevelsGround>) {
        let old = ground.is_some_and(|ground| ground.range[1] == m);
        self.levels.top = match old {
            true => LevelsTop::Scale(1.0),
            false => LevelsTop::Meters(m),
        };
    }

    /// The band of the area leaves the area.
    pub fn area_subtract(&self) -> bool {
        self.area_paint == AreaPaint::Subtract
    }

    /// The stroke paints a band of an area: a stroke of the Mountains,
    /// Island, Levels, or Tilt mode, or of the Basin mode with no river.
    pub fn paints_area(&self) -> bool {
        match self.mode {
            Mode::Mountains | Mode::Island | Mode::Levels | Mode::Tilt => true,
            Mode::Basin => self.area_paint != AreaPaint::River,
            _ => false,
        }
    }

    /// The zoom does not change the size of the mode, because the size sets
    /// the width of the ridge, of the swell, or of the trench.
    pub fn size_is_fixed(&self) -> bool {
        matches!(
            self.mode,
            Mode::OceanRidge | Mode::Hotspot | Mode::IslandChain | Mode::Trench
        )
    }

    /// The radius of a fixed size before you change it, in radians. A
    /// hotspot track and an island chain keep their width in kilometers on
    /// a world of any size.
    pub fn fixed_radius(&self) -> f64 {
        match self.mode {
            Mode::Hotspot => (HOTSPOT_RADIUS_KM / self.world_km).min(self.max_radius()),
            Mode::IslandChain => (ISLANDS_RADIUS_KM / self.world_km).min(self.max_radius()),
            _ => self.max_radius(),
        }
    }

    /// The locked radius, in radians, with the lock that a fixed size
    /// always has.
    fn locked(&self) -> Option<f64> {
        match self.lock {
            // The trench mode has no size setting.
            _ if self.mode == Mode::Trench => Some(self.max_radius()),
            None if self.size_is_fixed() => Some(self.fixed_radius()),
            lock => lock,
        }
    }

    fn clamp_lock(&self, angle: f64) -> f64 {
        angle.clamp(MIN_LOCK_RADIUS, self.max_radius())
    }

    /// Sets the range of the layer that the brush paints. `height`: the
    /// values are heights in meters. The settings in meters, the floor, and
    /// the ceiling move into their new limits.
    pub fn set_layer(&mut self, value_range: (f64, f64), height: bool) {
        self.value_range = value_range;
        let (min, max) = value_range;
        self.elevation = match Elevation::new(min, max) {
            Some(range) if height => range,
            _ => Elevation::default(),
        };
        let clamp = |value: &mut f64, limits: std::ops::RangeInclusive<f64>| {
            *value = value.clamp(*limits.start(), *limits.end());
        };
        let (strength, noise, crest) = (
            self.strength_limits(),
            self.noise_limits(),
            self.crest_limits(),
        );
        clamp(&mut self.strength_m, strength);
        clamp(&mut self.noise_raise_m, noise.clone());
        clamp(&mut self.noise_lower_m, noise);
        clamp(&mut self.ridge_crest_m, crest);
        let (depth, reach) = (self.in_span(INLET_DEPTH_M), self.in_span(INLET_REACH_M));
        clamp(&mut self.inlet_depth_m, depth);
        clamp(&mut self.inlet_reach_m, reach);
        let (seamount, shelf, hotspot, islands, plateau, mountains) = (
            self.seamount_height_limits(),
            self.margin_shelf_limits(),
            self.hotspot_height_limits(),
            self.islands_height_limits(),
            self.plateau_height_limits(),
            self.mountains_height_limits(),
        );
        let (uplift, fold) = (self.folds_height_limits(), self.folds_fold_limits());
        clamp(&mut self.folds_height_m, uplift);
        clamp(&mut self.folds_fold_m, fold);
        let tilt = self.tilt_height_limits();
        clamp(&mut self.tilt_height_m, tilt);
        clamp(&mut self.seamount_height_m, seamount);
        clamp(&mut self.margin_shelf_m, shelf);
        clamp(&mut self.hotspot_height_m, hotspot);
        clamp(&mut self.islands_height_m, islands.clone());
        clamp(&mut self.island_height_m, islands);
        clamp(&mut self.plateau_height_m, plateau);
        clamp(&mut self.mountains_height_m, mountains);
        let (low, high) = (min.min(max), max.max(min));
        clamp(&mut self.floor_m, low..=high);
        clamp(&mut self.ceiling_m, low..=high);
    }

    /// The span of the elevation range, in meters.
    fn span_m(&self) -> f64 {
        self.elevation.max - self.elevation.min
    }

    /// The limits of the strength setting, in meters.
    pub fn strength_limits(&self) -> std::ops::RangeInclusive<f64> {
        MIN_STRENGTH_M.min(self.span_m())..=self.span_m()
    }

    /// The limits of the rise and the drop of the noise mode, in meters.
    pub fn noise_limits(&self) -> std::ops::RangeInclusive<f64> {
        0.0..=self.span_m()
    }

    /// The scale of the coastline mode that follows a brush radius, in
    /// kilometers. The features are not smaller than the move of the shore.
    pub fn follow_coast_scale(&self, radius_km: f64) -> f64 {
        let reach = clamped(self.coast_land_km.max(self.coast_sea_km), COAST_KM);
        clamped((COAST_SCALE_RADII * radius_km).max(reach), SCALE_KM)
    }

    /// The scale of the coastline mode at a brush radius, in kilometers.
    pub fn coast_scale(&self, radius_km: f64) -> f64 {
        if self.coast_scale_lock {
            clamped(self.coast_scale_km, SCALE_KM)
        } else {
            self.follow_coast_scale(radius_km)
        }
    }

    /// Sets the scale of the coastline mode and locks it. The scale that
    /// follows the brush radius opens the lock.
    pub fn set_coast_scale(&mut self, km: f64, radius_km: f64) {
        self.coast_scale_km = km;
        self.coast_scale_lock = km != self.follow_coast_scale(radius_km);
    }

    /// Locks the scale of the coastline mode at its value, or lets it follow
    /// the brush radius again.
    pub fn set_coast_scale_lock(&mut self, lock: bool, radius_km: f64) {
        if lock && !self.coast_scale_lock {
            self.coast_scale_km = self.follow_coast_scale(radius_km);
        }
        self.coast_scale_lock = lock;
    }

    /// Gives the profile of the coastline mode the ground of a preset.
    pub fn set_coast_preset(&mut self, preset: CoastPreset) {
        [self.coast_land, self.coast_sea] = CoastGround::of(preset);
    }

    /// The profile of the coastline mode is the one of this preset.
    pub fn has_coast_preset(&self, preset: CoastPreset) -> bool {
        [self.coast_land, self.coast_sea] == CoastGround::of(preset)
    }

    /// The limits of the height of the land of the profile, in meters.
    pub fn coast_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(COAST_HEIGHT_M)
    }

    /// The limits of the depth of the sea of the profile, in meters.
    pub fn coast_depth_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(COAST_DEPTH_M)
    }

    /// The profile of the coastline mode in its limits. `world_km` is the
    /// radius of the world.
    fn coast_ground(&self, world_km: f64) -> Option<CoastProfile> {
        let side = |on: bool, ground: &CoastGround, limits| {
            on.then(|| {
                let width = clamped(ground.width_km, COAST_WIDTH_KM);
                let height = clamped(ground.height_m, limits);
                CoastSide::new(width, height, ground.curve, world_km, self.elevation)
            })
        };
        self.coast_profile.then(|| CoastProfile {
            land: side(
                self.coast_sides.land(),
                &self.coast_land,
                self.coast_height_limits(),
            ),
            sea: side(
                self.coast_sides.sea(),
                &self.coast_sea,
                self.coast_depth_limits(),
            ),
        })
    }

    /// The limits of the depth of the inlets, in meters.
    pub fn inlet_depth_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(INLET_DEPTH_M)
    }

    /// The limits of the reach of the inlets, in meters.
    pub fn inlet_reach_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(INLET_REACH_M)
    }

    /// Sets the kind of the inlets of the coastline mode. A new kind gets
    /// its default width, depth, and reach. With no inlets, they stay.
    pub fn set_inlet_kind(&mut self, kind: InletKind) {
        if kind == self.inlet_kind {
            return;
        }
        self.inlet_kind = kind;
        let (width, depth, reach) = match kind {
            InletKind::None => return,
            InletKind::Ria => (
                vale_terrain::RIA_WIDTH_KM,
                vale_terrain::RIA_DEPTH_M,
                vale_terrain::RIA_REACH_M,
            ),
            InletKind::Fjord => (
                vale_terrain::FJORD_WIDTH_KM,
                vale_terrain::FJORD_DEPTH_M,
                vale_terrain::FJORD_REACH_M,
            ),
        };
        self.inlet_width_km = width;
        self.inlet_depth_m = depth;
        self.inlet_reach_m = reach;
    }

    /// The inlets of the coastline mode in their limits. `world_km` is the
    /// radius of the world.
    pub fn inlet(&self, world_km: f64) -> Inlet {
        if self.inlet_kind == InletKind::None {
            return Inlet::default();
        }
        Inlet::new(
            self.inlet_kind,
            clamped(self.inlet_width_km, INLET_WIDTH_KM),
            clamped(self.inlet_depth_m, self.inlet_depth_limits()),
            clamped(self.inlet_reach_m, self.inlet_reach_limits()),
            world_km,
            self.elevation,
        )
    }

    /// The limits of the crest of the ocean ridge mode, in meters.
    pub fn crest_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.elevation.min..=self.elevation.max
    }

    /// A fixed range of heights in meters, with its end at most the span
    /// of the elevation range.
    fn in_span(&self, limits: std::ops::RangeInclusive<f64>) -> std::ops::RangeInclusive<f64> {
        let span = self.span_m();
        limits.start().min(span)..=limits.end().min(span)
    }

    /// The limits of the characteristic height of the seamounts mode, in
    /// meters.
    pub fn seamount_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(SEAMOUNT_HEIGHT_M)
    }

    /// The limits of the height of the largest volcano of the hotspot track
    /// mode, in meters.
    pub fn hotspot_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(HOTSPOT_HEIGHT)
    }

    /// The limits of the height of the highest peak of the island chain
    /// mode, in meters.
    pub fn islands_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(ISLANDS_HEIGHT)
    }

    /// The limits of the uplift of the folds mode, in meters.
    pub fn folds_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(FOLDS_HEIGHT)
    }

    /// The limits of the height of a full fold of the folds mode, in meters.
    pub fn folds_fold_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(FOLDS_FOLD)
    }

    /// The limits of the height of the Tilt mode, in meters.
    pub fn tilt_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(TILT_HEIGHT)
    }

    /// The limits of the height of the highest peaks of the Mountains mode, in
    /// meters.
    pub fn mountains_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(MOUNTAINS_HEIGHT)
    }

    /// The limits of the height of the plateau mode, in meters.
    pub fn plateau_height_limits(&self) -> std::ops::RangeInclusive<f64> {
        self.in_span(PLATEAU_HEIGHT)
    }

    /// The limits of the depth of the shelf break of the margin mode, in
    /// meters, inside the elevation range.
    pub fn margin_shelf_limits(&self) -> std::ops::RangeInclusive<f64> {
        let low = MARGIN_SHELF_M.start().max(self.elevation.min);
        low..=MARGIN_SHELF_M.end().max(low)
    }

    /// The strength in meters, in its limits.
    fn strength(&self) -> f64 {
        let limits = self.strength_limits();
        self.strength_m.clamp(*limits.start(), *limits.end())
    }

    /// A height in meters as a number of levels.
    fn levels(&self, meters: f64) -> f64 {
        (meters / self.elevation.meters_per_level()).round()
    }

    /// The level that the mode paints toward. `None`: the level under the
    /// start of the stroke.
    pub fn target_level(&self) -> Option<u16> {
        match self.mode {
            Mode::Paint => Some(self.paint_level),
            _ => self.flatten_level,
        }
    }

    /// The floor and the ceiling in levels. A limit that is off has no
    /// effect.
    pub fn limits(&self) -> Limits {
        let off = Limits::default();
        Limits {
            floor: match self.floor_on {
                true => self.level(self.floor_m),
                false => off.floor,
            },
            ceiling: match self.ceiling_on {
                true => self.level(self.ceiling_m),
                false => off.ceiling,
            },
        }
    }

    /// True if the floor or the ceiling locks the ground at a level: the
    /// ground is below an active floor or above an active ceiling.
    pub fn locks(&self, level: u16) -> bool {
        !self.limits().holds(f64::from(level))
    }

    /// The level of a value of the layer that the brush paints. A value out
    /// of the range gets the nearest end.
    pub fn level(&self, value: f64) -> u16 {
        let (min, max) = self.value_range;
        (((value - min) / (max - min)).clamp(0.0, 1.0) * 65535.0).round() as u16
    }

    /// The value of a level of the layer that the brush paints.
    pub fn value(&self, level: u16) -> f64 {
        let (min, max) = self.value_range;
        min + f64::from(level) / 65535.0 * (max - min)
    }

    /// The strength as a value of the layer that the brush paints. Each
    /// layer gets the same part of its range as a height layer of the
    /// default range, and for a height the value is `strength_m`.
    pub fn strength_value(&self) -> f64 {
        self.meters_value(self.strength_m)
    }

    /// A height in meters as a value of the layer that the brush paints, as
    /// `strength_value` gives the strength.
    pub fn meters_value(&self, meters: f64) -> f64 {
        let (min, max) = self.value_range;
        meters * (max - min) / self.span_m()
    }

    /// The settings of an ocean ridge stroke with this brush radius, in
    /// radians. `world_km` is the radius of the world.
    pub fn ridge_spec(&self, radius: f64, world_km: f64, seed: u32) -> Ridge {
        Ridge {
            radius,
            crest: self.elevation.level(self.ridge_crest_m),
            segment: self.ridge_segment_km / world_km,
            offset: self.ridge_offset_km / world_km,
            spread: 0.5 * self.ridge_spread_mm / world_km,
            magma: self.ridge_magma,
            world_km,
            seed,
            limits: self.limits(),
            hills: self.ridge_hills.clamp(0.0, 2.0),
            fit: self.ridge_fit,
            scale: self.ridge_scale.clamp(1.0, 10.0),
            length: self
                .ridge_length
                .clamp(*HILL_LENGTH.start(), *HILL_LENGTH.end()),
            warp: self.ridge_bend.clamp(*HILL_BEND.start(), *HILL_BEND.end()),
        }
    }

    /// Moves the overriding plate of the trench mode to the other side of
    /// the line.
    pub fn flip_trench_side(&mut self) {
        self.trench_side = match self.trench_side {
            TrenchSide::Left => TrenchSide::Right,
            TrenchSide::Right => TrenchSide::Left,
        };
    }

    /// The settings of a trench stroke. `world_km` is the radius of the
    /// world. The settings set the brush radius.
    pub fn trench_spec(&self, world_km: f64, seed: u32) -> Trench {
        let mut spec = Trench {
            radius: 0.0,
            depth_m: self
                .trench_depth_m
                .clamp(*TRENCH_DEPTH_M.start(), *TRENCH_DEPTH_M.end()),
            age_myr: self
                .trench_age_myr
                .clamp(*FLOOR_AGE_MYR.start(), *FLOOR_AGE_MYR.end()),
            side: self.trench_side,
            margin: self.trench_margin,
            arc: self.trench_arc,
            dip_deg: clamped(self.trench_dip_deg, TRENCH_DIP_DEG),
            back_arc: self.trench_arc && self.trench_back_arc,
            far_side: self.trench_far_side,
            bend: clamped(self.trench_bend, TRENCH_BEND),
            gap_km: clamped(self.trench_gap_km, TRENCH_GAP_KM),
            world_km,
            seed,
            limits: self.limits(),
        };
        spec.radius = spec.fit_radius();
        spec
    }

    /// The settings of a margin stroke. `world_km` is the radius of the
    /// world.
    pub fn margin_spec(&self, world_km: f64, seed: u32) -> Margin {
        Margin {
            shelf_m: clamped(self.margin_shelf_m, self.margin_shelf_limits()),
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of an island chain stroke with this brush radius, in
    /// radians. `world_km` is the radius of the world.
    pub fn islands_spec(&self, radius: f64, world_km: f64, seed: u32) -> Islands {
        Islands {
            radius,
            height_m: clamped(self.islands_height_m, self.islands_height_limits()),
            land: self.islands_land.clamp(0.0, 1.0),
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of a hotspot track stroke with this brush radius, in
    /// radians. `world_km` is the radius of the world.
    pub fn hotspot_spec(&self, radius: f64, world_km: f64, seed: u32) -> Hotspot {
        Hotspot {
            radius,
            height_m: clamped(self.hotspot_height_m, self.hotspot_height_limits()),
            speed_mm: self
                .hotspot_speed_mm
                .clamp(HOTSPOT_SPEED_RANGE.0, HOTSPOT_SPEED_RANGE.1),
            reefs: self.hotspot_reefs,
            age_progression: self.hotspot_age_progression,
            spacing: self
                .hotspot_spacing
                .clamp(HOTSPOT_SPACING_RANGE.0, HOTSPOT_SPACING_RANGE.1),
            chain_age_myr: self
                .hotspot_chain_age_myr
                .clamp(HOTSPOT_CHAIN_AGE_RANGE.0, HOTSPOT_CHAIN_AGE_RANGE.1),
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The age of the track for each 1,000 km along it, in millions of
    /// years.
    pub fn hotspot_age_per_1000_km(&self) -> f64 {
        // A speed in mm/yr is a speed in km/Myr.
        1000.0
            / self
                .hotspot_speed_mm
                .clamp(HOTSPOT_SPEED_RANGE.0, HOTSPOT_SPEED_RANGE.1)
    }

    /// The channels of the carve mode and of the erode mode on a world with
    /// a radius of `world_km`.
    pub fn channel_shape(&self, world_km: f64) -> ChannelShape {
        ChannelShape::new(self.channel_km, self.floodplain_km, world_km)
    }

    /// The shape of the rock layers of the uplift and range modes. `None`: a
    /// stroke of the mode does not set the rock of its uplift.
    pub fn strata_shape(&self) -> Option<StrataShape> {
        match self.mode {
            Mode::Uplift => Some(StrataShape::Dome(self.strength_m)),
            Mode::Range => Some(StrataShape::Belt),
            _ => None,
        }
    }

    /// Whether the mode erodes with particles of water.
    pub fn has_particles(&self) -> bool {
        match self.mode {
            Mode::Erode => self.erode_particles,
            Mode::Tilt => self.tilt_particles,
            Mode::Basin => self.basin_particles,
            Mode::Uplift => self.uplift_particles,
            Mode::Range => self.range_particles,
            Mode::Mountains => self.mountains_particles,
            _ => false,
        }
    }

    /// The switch of the particles of the mode, in a mode that has it.
    pub fn particles_mut(&mut self) -> Option<&mut bool> {
        match self.mode {
            Mode::Erode => Some(&mut self.erode_particles),
            Mode::Tilt => Some(&mut self.tilt_particles),
            Mode::Basin => Some(&mut self.basin_particles),
            Mode::Uplift => Some(&mut self.uplift_particles),
            Mode::Range => Some(&mut self.range_particles),
            Mode::Mountains => Some(&mut self.mountains_particles),
            _ => None,
        }
    }

    /// The particles of an erode step that stands for `time` million years.
    pub fn particle_settings(&self, time: f64) -> ParticleSettings {
        let bends = self.river_bends;
        ParticleSettings {
            momentum: if bends > 0.0 {
                Momentum::Shared
            } else {
                Momentum::None
            },
            width_km: (RIVER_WIDTH_KM * self.river_size) as f32,
            turn_km: (RIVER_TURN_KM * bends) as f32,
            time: time as f32,
            ..ParticleSettings::default()
        }
    }

    /// The settings of a range stroke with this brush radius, in radians.
    /// `world_km` is the radius of the world.
    pub fn range_spec(&self, radius: f64, world_km: f64, seed: u32) -> RangeSpec {
        RangeSpec {
            radius,
            height: self.levels(self.strength()),
            spacing: self.range_spacing_km / world_km,
            uniformity: self.range_uniformity,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of a folds stroke with this brush radius, in radians.
    /// `world_km` is the radius of the world.
    pub fn folds_spec(&self, radius: f64, world_km: f64, seed: u32, rain: Rain) -> FoldsSpec {
        FoldsSpec {
            radius,
            intensity: self.folds_intensity.clamp(0.0, 1.0),
            length: self.folds_length.clamp(0.0, 1.0),
            skew: clamped(self.folds_skew, FOLDS_SKEW),
            asymmetry: clamped(self.folds_asymmetry, FOLDS_UNEVEN),
            height_m: clamped(self.folds_height_m, self.folds_height_limits()),
            fold_m: clamped(self.folds_fold_m, self.folds_fold_limits()),
            erosion: self.folds_erosion.clamp(0.0, 1.0),
            taper: Taper {
                length: if self.folds_taper {
                    clamped(self.folds_taper_length, FOLDS_TAPER_LENGTH)
                } else {
                    0.0
                },
                width: self.folds_taper_width,
                height: self.folds_taper_height,
            },
            seed,
            limits: self.limits(),
            rain,
            channel: self.channel_shape(world_km),
        }
    }

    /// The settings of the area of the Mountains mode. `world_km` is the radius of
    /// the world.
    pub fn mountains_area(
        &self,
        rings: Vec<Vec<V3>>,
        anchor: V3,
        world_km: f64,
        seed: u32,
    ) -> MountainArea {
        MountainArea {
            rings,
            anchor,
            height_m: clamped(self.mountains_height_m, self.mountains_height_limits()),
            world_km,
            seed,
            limits: self.limits(),
            plateau: self.mountains_plateau.clamp(0.0, 1.0),
            basins: self.mountains_basins.clamp(0.0, 1.0),
            valleys: self.mountains_valleys.clamp(0.0, 1.0),
            variance: self.mountains_variance.clamp(0.0, 1.0),
            divide: self.mountains_divide.clamp(0.0, 1.0),
            rock: Some(MountainRock {
                flood: self.mountains_rock.clamp(0.0, 1.0),
                ..MountainRock::default()
            }),
            water: (self.mountains_particles).then(|| MountainWater {
                settings: self.particle_settings(PARTICLE_STEP_MYR),
                draft: false,
            }),
        }
    }

    /// The settings of the area of the Island mode. `world_km` is the
    /// radius of the world. The height has the limits of the island chain.
    pub fn island_area(
        &self,
        rings: Vec<Vec<V3>>,
        anchor: V3,
        world_km: f64,
        seed: u32,
    ) -> IslandArea {
        let (low, high) = ISLAND_FOLLOW_RANGE;
        IslandArea {
            rings,
            anchor,
            height_m: clamped(self.island_height_m, self.islands_height_limits()),
            world_km,
            seed,
            limits: self.limits(),
            follow: self.island_follow.clamp(low, high),
        }
    }

    /// The settings of the area of the Levels mode. `world_km` is the
    /// radius of the world.
    pub fn levels_area(&self, rings: Vec<Vec<V3>>, anchor: V3, world_km: f64) -> LevelsArea {
        LevelsArea {
            rings,
            anchor,
            settings: LevelsSettings {
                feather_km: clamped(self.levels.feather_km, LEVELS_FEATHER_LIMITS),
                ..self.levels
            },
            world_km,
            limits: self.limits(),
        }
    }

    /// The settings of a stroke of the Land mode. The first place of the
    /// stroke gives the radius. `world_km` is the radius of the world.
    pub fn land(&self, world_km: f64, seed: u32) -> Land {
        Land {
            subtract: self.area_subtract(),
            radius: MAX_BRUSH_RADIUS,
            roughness: clamped(self.land_roughness, LAND_ROUGHNESS_LIMITS),
            shelf_noise: clamped(self.land_shelf_noise, LAND_SHELF_NOISE_LIMITS),
            seed,
            world_km,
            limits: self.limits(),
        }
    }

    /// The settings of the area of the Tilt mode. `world_km` is the radius of
    /// the world.
    pub fn tilt_area(&self, rings: Vec<Vec<V3>>, anchor: V3, world_km: f64, seed: u32) -> TiltArea {
        TiltArea {
            rings,
            anchor,
            angle: clamped(self.tilt_angle, TILT_ANGLES),
            direction: self.tilt_direction,
            height_m: clamped(self.tilt_height_m, self.tilt_height_limits()),
            erosion: self.tilt_erosion.clamp(0.0, 1.0),
            particles: (self.tilt_particles).then(|| self.particle_settings(PARTICLE_STEP_MYR)),
            world_km,
            seed,
            limits: self.limits(),
            draft: false,
        }
    }

    /// The settings of a basin. `world_km` is the radius of the world. The
    /// height is the strength. The channels have the default width.
    pub fn basin_spec(&self, world_km: f64, seed: u32, rain: Rain) -> BasinSpec {
        BasinSpec {
            height: self.levels(self.strength()),
            density: self.basin_density_km / world_km,
            seed,
            erosion: self.erosion,
            age: self.basin_age,
            lakes: self.basin_lakes,
            river_cut: self.basin_river_cut,
            deposition: self.basin_deposition,
            branching: self.basin_branching,
            uplift: self.basin_uplift,
            particles: (self.basin_particles).then(|| self.particle_settings(PARTICLE_STEP_MYR)),
            rain,
            channel: ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, world_km),
            world_km,
            limits: self.limits(),
        }
    }

    /// The settings of a seamounts stroke. `world_km` is the radius of the
    /// world.
    pub fn seamount_spec(&self, world_km: f64, seed: u32) -> Seamounts {
        Seamounts {
            density: self.seamount_density,
            height_m: clamped(self.seamount_height_m, self.seamount_height_limits()),
            age_myr: self.seamount_age_myr,
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of a plateau stroke. `world_km` is the radius of the
    /// world.
    pub fn plateau_spec(&self, world_km: f64, seed: u32) -> Plateau {
        Plateau {
            height_m: clamped(self.plateau_height_m, self.plateau_height_limits()),
            age_myr: self.plateau_age_myr,
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of a scarp stroke. `world_km` is the radius of the
    /// world.
    pub fn scarp_spec(&self, world_km: f64, seed: u32) -> Scarp {
        let (low, high) = (*SCARP_DROP.start(), *SCARP_DROP.end());
        let (narrow, wide) = (*SCARP_WIDTH.start(), *SCARP_WIDTH.end());
        let (fewest, most) = (*SCARP_STEP_COUNT.start(), *SCARP_STEP_COUNT.end());
        Scarp {
            drop_m: self.scarp_drop_m.clamp(low, high),
            width_km: self.scarp_width_km.clamp(narrow, wide),
            steps: self.scarp_steps.clamp(fewest, most),
            scars: self.scarp_scars,
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The settings of an abyssal hills stroke. `world_km` is the radius of
    /// the world.
    pub fn abyssal_spec(&self, world_km: f64, seed: u32) -> AbyssalHills {
        AbyssalHills {
            rate: self.abyssal_rate_mm,
            hills: self.abyssal_hills.clamp(0.0, 2.0),
            fit: self.abyssal_fit,
            scale: self.abyssal_scale.clamp(1.0, 10.0),
            length: self
                .abyssal_length
                .clamp(*HILL_LENGTH.start(), *HILL_LENGTH.end()),
            warp: self
                .abyssal_bend
                .clamp(*HILL_BEND.start(), *HILL_BEND.end()),
            world_km,
            seed,
            limits: self.limits(),
        }
    }

    /// The age of the crust at the edge of an ocean ridge stroke, in
    /// millions of years. `radius_km` is the brush radius on the ground.
    pub fn ridge_edge_age(&self, radius_km: f64) -> f64 {
        // A full rate in mm/yr is a full rate in km/Myr.
        radius_km / (0.5 * self.ridge_spread_mm)
    }

    /// The brush radius as an angle on the sphere, in radians. `globe_radius`
    /// is the radius of the globe on screen, in points.
    pub fn radius(&self, globe_radius: f64) -> f64 {
        let radius = match self.locked() {
            Some(angle) => self.clamp_lock(angle),
            None => brush_radius(self.size_points, globe_radius),
        };
        radius.min(self.max_radius())
    }

    /// The largest brush radius of the mode, in radians. The settings of a
    /// trench set its radius.
    fn max_radius(&self) -> f64 {
        match self.mode {
            Mode::Trench => self.trench_spec(self.world_km, 0).radius,
            mode => max_radius(mode, self.world_km),
        }
    }

    /// The brush radius on screen, in points.
    pub fn points(&self, globe_radius: f64) -> f32 {
        match self.locked() {
            Some(_) => (self.radius(globe_radius) * globe_radius) as f32,
            None => self.size_points,
        }
    }

    /// Locks the radius on the sphere, or lets it follow the zoom again. The
    /// brush keeps its size at this zoom.
    pub fn set_lock(&mut self, lock: bool, globe_radius: f64) {
        if self.size_is_fixed() || lock == self.lock.is_some() {
            return;
        }
        if !lock {
            let points = self.points(globe_radius);
            self.size_points = points.clamp(*SIZE_POINTS.start(), *SIZE_POINTS.end());
        }
        self.lock = lock.then(|| self.radius(globe_radius));
    }

    /// The brush radius on the ground, in kilometers. `world_km` is the
    /// radius of the world.
    pub fn radius_km(&self, globe_radius: f64, world_km: f64) -> f64 {
        self.radius(globe_radius) * world_km
    }

    /// The limits of `radius_km` at this zoom.
    pub fn radius_km_range(
        &self,
        globe_radius: f64,
        world_km: f64,
    ) -> std::ops::RangeInclusive<f64> {
        let (min, max) = match self.locked() {
            Some(_) => (MIN_LOCK_RADIUS, self.max_radius()),
            None => (
                brush_radius(*SIZE_POINTS.start(), globe_radius),
                brush_radius(*SIZE_POINTS.end(), globe_radius),
            ),
        };
        let max = max.min(self.max_radius());
        min.min(max) * world_km..=max * world_km
    }

    /// Sets the brush radius on the ground, in kilometers.
    pub fn set_radius_km(&mut self, km: f64, globe_radius: f64, world_km: f64) {
        let angle = km / world_km;
        match self.locked() {
            Some(_) => self.lock = Some(self.clamp_lock(angle)),
            None => {
                let points = (angle * globe_radius) as f32;
                self.size_points = points.clamp(*SIZE_POINTS.start(), *SIZE_POINTS.end());
            }
        }
    }
}

/// The radius of the Earth, in kilometers.
pub const EARTH_KM: f64 = 6371.0;

/// The largest brush radius of a mode on a world of the size of the Earth,
/// in kilometers. The size of the feature of the mode sets it.
pub fn max_radius_km(mode: Mode) -> f64 {
    match mode {
        Mode::Raise
        | Mode::Lower
        | Mode::Smooth
        | Mode::Flatten
        | Mode::Paint
        | Mode::Noise
        | Mode::Warp
        | Mode::Push
        | Mode::Land => MAX_BRUSH_RADIUS * EARTH_KM,
        Mode::Erode => 1000.0,
        Mode::Uplift => 500.0,
        Mode::Weather => 500.0,
        Mode::Terrace | Mode::Shape => 500.0,
        Mode::Carve | Mode::Ridge | Mode::Deposit => 300.0,
        Mode::Coastline => 300.0,
        Mode::Levels => 1000.0,
        Mode::Range | Mode::Folds | Mode::Mountains => 300.0,
        Mode::Island | Mode::Tilt => 500.0,
        Mode::Basin => 400.0,
        Mode::Plateau => 750.0,
        Mode::Seamounts => 300.0,
        Mode::AbyssalHills => 500.0,
        Mode::Margin => 300.0,
        // The ridge has the limit of any brush.
        Mode::OceanRidge => f64::INFINITY,
        Mode::Hotspot => 400.0,
        Mode::IslandChain => 200.0,
        // The arc and the back-arc basin make it larger.
        Mode::Trench => TRENCH_LINE_RADIUS * EARTH_KM,
        Mode::Scarp => 150.0,
    }
}

/// The largest radius in radians that the stroke of a mode can paint.
fn limit_radius(mode: Mode) -> f64 {
    match mode {
        Mode::OceanRidge => MAX_RIDGE_RADIUS,
        // The swell of a hotspot track is wider than the brush.
        Mode::Hotspot => MAX_RIDGE_RADIUS / SWELL_REACH,
        // The ridge under the islands is wider than the brush.
        Mode::IslandChain => MAX_RIDGE_RADIUS / ISLANDS_RIDGE,
        Mode::Trench => TRENCH_LINE_RADIUS,
        _ => MAX_BRUSH_RADIUS,
    }
}

/// The largest brush radius of a mode, in radians. `world_km` is the radius
/// of the world.
pub fn max_radius(mode: Mode, world_km: f64) -> f64 {
    (max_radius_km(mode) / world_km).min(limit_radius(mode))
}

/// The radius of a brush that follows the zoom, as an angle on the sphere in
/// radians. `globe_radius` is the radius of the globe on screen, in points.
pub fn brush_radius(size_points: f32, globe_radius: f64) -> f64 {
    (f64::from(size_points) / globe_radius).clamp(1e-4, MAX_BRUSH_RADIUS)
}

/// The flow of a pen with this force.
pub fn pen_flow(force: f32) -> f64 {
    (f64::from(force) * PRESSURE_GAIN).clamp(0.0, 1.0)
}

/// The point at the part `t` of the short arc from `a` to `b`.
pub fn slerp(a: V3, b: V3, t: f64) -> V3 {
    let w = angle(a, b);
    if w < 1e-9 {
        return a;
    }
    let s = w.sin();
    normalize(add(
        scale(a, ((1.0 - t) * w).sin() / s),
        scale(b, (t * w).sin() / s),
    ))
}

/// One input sample of a stroke.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// The place under the pen, or `None` off the globe.
    pub dir: Option<V3>,
    /// From 0 to 1.
    pub flow: f64,
    /// The brush radius in radians.
    pub radius: f64,
}

/// The most straight parts of one curve of a stroke.
const CURVE_PARTS: f64 = 64.0;

/// A place on the path of a stroke, and the flow there.
type Point = (V3, f64);

/// The state of one stroke between samples.
///
/// The path of the stroke is a curve, so a fast stroke has no corners. The
/// curve goes from the middle of one pair of samples to the middle of the
/// next pair, and the sample between them bends it. The path is half a
/// sample behind the pen. `finish` draws the rest.
#[derive(Default)]
pub struct Stroke {
    /// The last sample.
    last: Option<Point>,
    /// The end of the path.
    end: Option<Point>,
    /// The distance from the end of the path to the next stamp, in radians.
    carry: f64,
    /// The brush radius of the last sample, in radians.
    radius: f64,
    level: Option<u16>,
    /// The center of the last stamp of the line.
    last_center: Option<V3>,
    /// The first stamp of a line of noise with grain. It waits for the
    /// second stamp, which gives its direction.
    held: Option<Stamp>,
}

/// The values that each stamp of one sample gets.
struct Tip<'a> {
    brush: &'a BrushSettings,
    radius: f64,
    spacing: f64,
    level: u16,
}

impl Tip<'_> {
    /// A stamp at `center`. `motion` is the move from the stamp before it.
    fn stamp(&self, center: V3, flow: f64, motion: V3) -> Stamp {
        let input = flow;
        let flow = flow * self.brush.flow;
        let span = self.brush.elevation.meters_per_level();
        let strength = self.brush.strength();
        let noise = self.brush.noise_limits();
        let (raise, lower) = (
            self.brush.noise_raise_m.clamp(*noise.start(), *noise.end()),
            self.brush.noise_lower_m.clamp(*noise.start(), *noise.end()),
        );
        let coastline = self.brush.mode == Mode::Coastline;
        Stamp {
            center,
            radius: self.radius,
            hardness: self.brush.hardness,
            flow: match self.brush.mode {
                Mode::Raise
                | Mode::Lower
                | Mode::Carve
                | Mode::Ridge
                | Mode::Erode
                | Mode::Weather
                | Mode::Uplift
                | Mode::Warp
                | Mode::Push
                | Mode::Noise
                | Mode::Seamounts
                | Mode::AbyssalHills
                | Mode::Margin
                | Mode::Plateau
                | Mode::Scarp => flow,
                // The pressure sets the radius of the band of an area.
                _ if self.brush.paints_area() => (input / FIXED_FLOW).min(1.0),
                // The flow of a mouse gives the full height of the ridge, the
                // full depth of the trench, and the full change of the paint
                // mode.
                Mode::OceanRidge
                | Mode::Range
                | Mode::Folds
                | Mode::Basin
                | Mode::Paint
                | Mode::Hotspot
                | Mode::IslandChain
                | Mode::Trench => (input / FIXED_FLOW).min(1.0) * self.brush.flow,
                Mode::Mountains | Mode::Island | Mode::Levels | Mode::Tilt | Mode::Land => {
                    (input / FIXED_FLOW).min(1.0)
                }
                // These modes move toward a target, so each stamp does less.
                Mode::Flatten => flow * self.brush.flatten_rate,
                Mode::Smooth | Mode::Terrace | Mode::Deposit => flow * 0.3,
                // One pass of a mouse takes the shore almost to its target.
                Mode::Coastline => flow * 0.6,
                // The curve of the shape mode moves with the ground, so the
                // stamps of one stroke apply it about once.
                Mode::Shape => flow * STAMP_SPACING,
            },
            mode: self.brush.mode,
            level: match self.brush.mode {
                Mode::Terrace => (self.brush.terrace_step_m / span)
                    .round()
                    .clamp(1.0, 65535.0) as u16,
                _ => self.level,
            },
            strength: match self.brush.mode {
                Mode::Shape => self.brush.shape.clamp(-1.0, 1.0),
                Mode::Uplift => {
                    STAMP_SPACING / span
                        * strength
                        * (1.0 + UPLIFT_GAIN * self.brush.erosion.clamp(0.0, 1.0))
                }
                Mode::Noise => STAMP_SPACING / span * raise,
                Mode::Paint => self.brush.opacity.clamp(0.0, 1.0),
                _ => STAMP_SPACING / span * strength,
            },
            lower: lower * STAMP_SPACING / span,
            // `set_world` sets the slope, the warp strength, the distances of
            // the coastline mode, the scale, the seed, and the channel, which
            // follow the world.
            talus: 0.0,
            scale: 0.0,
            seed: 0,
            motion,
            ridged: self.brush.noise_ridged && !coastline,
            invert: self.brush.noise_inverted && !coastline,
            // The relief of a coastline stamp is its detail.
            relief: if coastline {
                clamped(self.brush.coast_detail, COAST_DETAIL)
            } else {
                self.brush.noise_relief
            },
            grain: match self.brush.mode {
                Mode::Noise => self.brush.noise_grain,
                Mode::Coastline => clamped(self.brush.coast_grain, NOISE_GRAIN),
                _ => 0.0,
            },
            channel: ChannelShape::default(),
            inlet: vale_terrain::Inlet::default(),
            irregularity: match self.brush.mode {
                Mode::Uplift => clamped(self.brush.uplift_irregularity, IRREGULARITY),
                _ => 0.0,
            },
            profile: None,
            limits: self.brush.limits(),
        }
    }
}

/// Sets the parts of a stamp that follow the world: the slope limit, the
/// size of the noise as an angle, the channel shape, the inlets, and as angles
/// the offset of the warp mode and the distances of the coastline mode.
/// `world_km` is the radius of the world.
pub fn set_world(
    stamp: &mut Stamp,
    brush: &BrushSettings,
    face_size: usize,
    world_km: f64,
    seed: u32,
) {
    stamp.talus = talus_levels(
        brush.talus_deg,
        face_size,
        world_km * 1000.0,
        brush.elevation,
    );
    stamp.scale = brush.scale_km / world_km;
    stamp.seed = seed;
    stamp.channel = brush.channel_shape(world_km);
    if stamp.mode == Mode::Coastline {
        stamp.strength = clamped(brush.coast_land_km, COAST_KM) / world_km;
        stamp.lower = clamped(brush.coast_sea_km, COAST_KM) / world_km;
        stamp.scale = brush.coast_scale(stamp.radius * world_km) / world_km;
        stamp.inlet = brush.inlet(world_km);
        stamp.profile = brush.coast_ground(world_km);
    }
    if stamp.mode == Mode::Warp {
        stamp.strength = brush.warp_km * STAMP_SPACING / world_km;
    }
    if stamp.mode == Mode::Uplift {
        stamp.scale = UPLIFT_MASSIF * stamp.radius;
        stamp.relief = UPLIFT_VARIATION * (brush.erosion / UPLIFT_FULL_EROSION).clamp(0.0, 1.0);
        stamp.ridged = false;
    }
}

/// The distance between the points of the river of a basin stroke, in
/// texels. The rivers keep the small bends of the stroke, and the brush
/// radius has no effect.
pub const BASIN_SPACING_TEXELS: f64 = 1.5;

/// The distance between the stamps of a mode, as a part of the brush radius.
/// The stamps of the ocean ridge, range, folds, hotspot track, and trench modes
/// are the points of the line of the stroke. The points of a hotspot track
/// are as far apart as for a brush as wide as its swell.
fn stamp_spacing(mode: Mode) -> f64 {
    match mode {
        Mode::Hotspot => LINE_SPACING * SWELL_REACH,
        Mode::OceanRidge | Mode::Range | Mode::Folds | Mode::IslandChain | Mode::Trench => {
            LINE_SPACING
        }
        _ => STAMP_SPACING,
    }
}

/// The place at `t` on the curve from `a` to `b` that `control` bends.
fn curve(a: Point, control: Point, b: Point, t: f64) -> Point {
    let (wa, wc, wb) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
    let dir = add(add(scale(a.0, wa), scale(control.0, wc)), scale(b.0, wb));
    (normalize(dir), a.1 * wa + control.1 * wc + b.1 * wb)
}

impl Stroke {
    /// Adds a stamp at `center` to `out`.
    fn put(&mut self, tip: &Tip, center: V3, flow: f64, out: &mut Vec<Stamp>) {
        let last = self.last_center.replace(center);
        let motion = last.map_or([0.0; 3], |last| arc_motion(last, center));
        let stamp = tip.stamp(center, flow, motion);
        if last.is_none() && stamp.grain > 0.0 {
            self.held = Some(stamp);
            return;
        }
        if let Some(mut held) = self.held.take() {
            held.motion = scale(arc_motion(center, held.center), -1.0);
            out.push(held);
        }
        out.push(stamp);
    }

    fn tip<'a>(&self, brush: &'a BrushSettings, face_size: usize, level: u16) -> Tip<'a> {
        let texel = FRAC_PI_2 / face_size as f64;
        let spacing = match brush.mode {
            Mode::Basin if !brush.paints_area() => texel * BASIN_SPACING_TEXELS,
            mode => (self.radius * stamp_spacing(mode)).max(texel * 0.5),
        };
        Tip {
            brush,
            radius: self.radius,
            spacing,
            level,
        }
    }

    /// Adds the stamps of a straight part of the path, from its end to `to`.
    fn line_to(&mut self, tip: &Tip, to: Point, out: &mut Vec<Stamp>) {
        let Some(from) = self.end.replace(to) else {
            return;
        };
        let len = angle(from.0, to.0);
        let mut at = 0.0;
        while len - at >= self.carry {
            at += self.carry;
            let t = at / len;
            self.put(
                tip,
                slerp(from.0, to.0, t),
                from.1 + (to.1 - from.1) * t,
                out,
            );
            self.carry = tip.spacing;
        }
        self.carry -= len - at;
    }

    /// Adds the stamps of one sample to `out`. `level_at` gives the level of
    /// the heightmap at a place.
    pub fn add_sample(
        &mut self,
        brush: &BrushSettings,
        face_size: usize,
        sample: Sample,
        level_at: impl FnOnce(V3) -> u16,
        out: &mut Vec<Stamp>,
    ) {
        let Some(dir) = sample.dir else {
            self.finish(brush, face_size, out);
            (self.last, self.end, self.last_center) = (None, None, None);
            return;
        };
        let level = match (self.level, brush.target_level()) {
            (Some(level), _) | (None, Some(level)) => level,
            (None, None) => level_at(dir),
        };
        self.level = Some(level);
        self.radius = sample.radius;
        let tip = self.tip(brush, face_size, level);
        let point = (dir, sample.flow);
        match (self.last.replace(point), self.end) {
            (Some(last), Some(end)) => {
                let middle = (normalize(add(last.0, dir)), (last.1 + sample.flow) * 0.5);
                let len = angle(end.0, last.0) + angle(last.0, middle.0);
                let parts = (len / tip.spacing).ceil().clamp(1.0, CURVE_PARTS);
                for part in 1..=parts as u32 {
                    let to = curve(end, last, middle, f64::from(part) / parts);
                    self.line_to(&tip, to, out);
                }
            }
            _ => {
                self.put(&tip, dir, sample.flow, out);
                self.carry = tip.spacing;
                self.end = Some(point);
            }
        }
    }

    /// Adds the stamps from the end of the path to the last sample. Call it
    /// when the pen goes up.
    pub fn finish(&mut self, brush: &BrushSettings, face_size: usize, out: &mut Vec<Stamp>) {
        if let (Some(last), Some(level)) = (self.last, self.level) {
            let tip = self.tip(brush, face_size, level);
            self.line_to(&tip, last, out);
            // The line of a ridge, a range, a belt of folds, a hotspot track,
            // a trench, or a river of a basin, and the band of a land
            // stroke end at the last sample.
            let line = match brush.mode {
                Mode::OceanRidge
                | Mode::Range
                | Mode::Folds
                | Mode::Hotspot
                | Mode::IslandChain
                | Mode::Trench
                | Mode::Land => true,
                Mode::Basin => !brush.paints_area(),
                _ => false,
            };
            if line && self.end.is_some() {
                self.put(&tip, last.0, last.1, out);
            }
        }
        // A tap gives one stamp, with no direction.
        out.extend(self.held.take());
    }
}

/// The number of texels in the rectangles of a plan.
pub fn plan_texels(plan: &StampPlan) -> u64 {
    let rects = plan.rects.iter().flatten();
    rects.map(|r| ((r.x1 - r.x0) * (r.y1 - r.y0)) as u64).sum()
}

/// The cost of a stamp, where `GROUP_STAMPS` is the cost of one pass.
fn stamp_cost(plan: &StampPlan) -> usize {
    match plan.stamp.mode {
        Mode::Smooth | Mode::Shape | Mode::Weather | Mode::Warp | Mode::Push => GROUP_STAMPS,
        Mode::Raise
        | Mode::Lower
        | Mode::Flatten
        | Mode::Paint
        | Mode::Terrace
        | Mode::Carve
        | Mode::Ridge
        | Mode::Deposit
        | Mode::Erode
        | Mode::Uplift
        | Mode::OceanRidge
        | Mode::Range
        | Mode::Folds
        | Mode::Basin
        | Mode::Seamounts
        | Mode::AbyssalHills
        | Mode::Margin
        | Mode::Hotspot
        | Mode::IslandChain
        | Mode::Plateau
        | Mode::Trench
        | Mode::Scarp
        | Mode::Noise
        | Mode::Coastline
        | Mode::Mountains
        | Mode::Island
        | Mode::Levels
        | Mode::Tilt
        | Mode::Land => 1,
    }
}

/// The stamps that wait for the GPU, each with the time of its pen sample.
#[derive(Default)]
pub struct Backlog {
    stamps: VecDeque<(StampPlan, Instant)>,
}

impl Backlog {
    pub fn push(&mut self, plan: StampPlan, time: Instant) {
        self.stamps.push_back((plan, time));
    }

    pub fn len(&self) -> usize {
        self.stamps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stamps.is_empty()
    }

    pub fn clear(&mut self) {
        self.stamps.clear();
    }

    /// Takes the stamps of one frame, oldest first: at most `FRAME_PASSES`
    /// passes and `FRAME_TEXELS` texels, and at least one stamp.
    pub fn take_frame(&mut self) -> Vec<(StampPlan, Instant)> {
        let mut out = Vec::new();
        let (mut cost, mut texels) = (0, 0);
        while let Some((plan, _)) = self.stamps.front() {
            let (more_cost, more) = (stamp_cost(plan), plan_texels(plan));
            let full =
                cost + more_cost > FRAME_PASSES * GROUP_STAMPS || texels + more > FRAME_TEXELS;
            if full && !out.is_empty() {
                break;
            }
            cost += more_cost;
            texels += more;
            out.extend(self.stamps.pop_front());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{Elevation, Heightmap};

    use super::*;
    use crate::globe::math::{dot, length, lonlat_to_dir};

    #[test]
    fn the_specs_of_the_hills_carry_their_scale_and_fit() {
        let mut brush = BrushSettings::default();
        let ridge = brush.ridge_spec(0.1, 6371.0, 7);
        let abyssal = brush.abyssal_spec(6371.0, 7);
        assert_eq!((ridge.scale, ridge.fit), (1.0, true));
        assert_eq!((abyssal.scale, abyssal.fit), (1.0, true));
        (brush.ridge_scale, brush.ridge_fit) = (4.0, false);
        let abyssal = brush.abyssal_spec(6371.0, 7);
        assert_eq!((abyssal.scale, abyssal.fit), (1.0, true));
        let ridge = brush.ridge_spec(0.1, 6371.0, 7);
        assert_eq!((ridge.scale, ridge.fit), (4.0, false));
        (brush.abyssal_scale, brush.abyssal_fit) = (20.0, false);
        let abyssal = brush.abyssal_spec(6371.0, 7);
        assert_eq!((abyssal.scale, abyssal.fit), (10.0, false));
    }

    #[test]
    fn the_specs_of_the_hills_carry_their_length_and_bend() {
        let mut brush = BrushSettings::default();
        let ridge = brush.ridge_spec(0.1, 6371.0, 7);
        let abyssal = brush.abyssal_spec(6371.0, 7);
        assert_eq!((ridge.length, ridge.warp), (1.0, 0.0));
        assert_eq!((abyssal.length, abyssal.warp), (1.0, 0.0));
        (brush.ridge_length, brush.ridge_bend) = (0.6, 1.0);
        (brush.abyssal_length, brush.abyssal_bend) = (0.1, 5.0);
        let ridge = brush.ridge_spec(0.1, 6371.0, 7);
        let abyssal = brush.abyssal_spec(6371.0, 7);
        assert_eq!((ridge.length, ridge.warp), (0.6, 1.0));
        assert_eq!((abyssal.length, abyssal.warp), (0.25, 2.0));
    }

    #[test]
    fn the_ridge_spec_carries_the_hills_setting() {
        let mut brush = BrushSettings::default();
        assert_eq!(brush.ridge_hills, 1.0);
        assert_eq!(brush.ridge_spec(0.1, 6371.0, 7).hills, 1.0);
        brush.ridge_hills = 0.4;
        assert_eq!(brush.ridge_spec(0.1, 6371.0, 7).hills, 0.4);
        brush.ridge_hills = 3.0;
        assert_eq!(brush.ridge_spec(0.1, 6371.0, 7).hills, 2.0);
    }

    fn sample(lon: f64, radius: f64) -> Sample {
        Sample {
            dir: Some(lonlat_to_dir(lon, 0.0)),
            flow: 1.0,
            radius,
        }
    }

    #[test]
    fn the_shelf_limits_are_never_empty() {
        for range in [
            (0.0, 3000.0),
            (-10.0, 3000.0),
            (200.0, 3000.0),
            (-6000.0, -200.0),
        ] {
            let mut brush = BrushSettings::default();
            brush.set_layer(range, true);
            let limits = brush.margin_shelf_limits();
            assert!(limits.start() <= limits.end(), "{range:?}");
        }
    }

    #[test]
    fn on_a_narrow_range_a_strength_in_meters_is_the_same_height() {
        let range = Elevation::new(-3000.0, 3000.0).unwrap();
        let mut brush = BrushSettings::default();
        brush.set_layer((range.min, range.max), true);
        brush.strength_m = 1000.0;
        let per_level = range.meters_per_level();
        assert!(range.meters(range.level(0.0)).abs() <= per_level / 2.0);
        // A height in meters is a value of the layer.
        assert_eq!(brush.strength_value(), 1000.0);
        let mut out = Vec::new();
        Stroke::default().add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        let meters = out[0].strength / STAMP_SPACING * per_level;
        assert!((meters - 1000.0).abs() < 1e-6, "{meters}");
        let height = brush.range_spec(0.1, 6371.0, 1).height * per_level;
        assert!((height - 1000.0).abs() <= per_level, "{height}");
        let height = brush.basin_spec(6371.0, 1, Rain::default()).height * per_level;
        assert!((height - 1000.0).abs() <= per_level, "{height}");
        // One stamp of full flow and hardness raises the center by the strength
        // of one stamp.
        let mut map = Heightmap::new(64, range.level(0.0));
        map.bands = vale_terrain::Bands::default()
            .with_range_kept(range.min, range.max)
            .unwrap();
        let mut stamp = out[0];
        stamp.hardness = 1.0;
        map.stamp(&stamp);
        let center = range.meters(map.sample(stamp.center));
        assert!(
            (center - 1000.0 * STAMP_SPACING).abs() <= per_level,
            "{center}"
        );
    }

    #[test]
    fn the_limits_follow_the_range_of_the_layer() {
        let mut brush = BrushSettings {
            strength_m: 9000.0,
            noise_raise_m: 9000.0,
            ridge_crest_m: -5000.0,
            floor_m: -5000.0,
            ceiling_m: 5000.0,
            ..BrushSettings::default()
        };
        brush.set_layer((-3000.0, 2000.0), true);
        assert_eq!(brush.strength_limits(), MIN_STRENGTH_M..=5000.0);
        assert_eq!(brush.noise_limits(), 0.0..=5000.0);
        assert_eq!(brush.crest_limits(), -3000.0..=2000.0);
        assert_eq!(brush.strength_m, 5000.0);
        assert_eq!(brush.noise_raise_m, 5000.0);
        assert_eq!(brush.ridge_crest_m, -3000.0);
        assert_eq!((brush.floor_m, brush.ceiling_m), (-3000.0, 2000.0));
        let ridge = brush.ridge_spec(0.1, 6371.0, 1);
        assert_eq!(ridge.crest, 0);
        // The heights of the sea floor modes stay in the span of the range,
        // and the shelf break stays in the range.
        let mut brush = BrushSettings {
            hotspot_height_m: 10000.0,
            plateau_height_m: 8000.0,
            seamount_height_m: 3000.0,
            margin_shelf_m: -1000.0,
            ..BrushSettings::default()
        };
        brush.set_layer((-500.0, 1500.0), true);
        assert_eq!(brush.hotspot_height_limits(), -4000.0..=2000.0);
        assert_eq!(brush.plateau_height_limits(), 500.0..=2000.0);
        assert_eq!(brush.seamount_height_limits(), 50.0..=2000.0);
        assert_eq!(brush.margin_shelf_limits(), -500.0..=-20.0);
        assert_eq!(brush.hotspot_height_m, 2000.0);
        assert_eq!(brush.plateau_height_m, 2000.0);
        assert_eq!(brush.seamount_height_m, 2000.0);
        assert_eq!(brush.margin_shelf_m, -500.0);
        assert_eq!(brush.hotspot_spec(0.1, 6371.0, 1).height_m, 2000.0);
        assert_eq!(brush.plateau_spec(6371.0, 1).height_m, 2000.0);
        assert_eq!(brush.seamount_spec(6371.0, 1).height_m, 2000.0);
        assert_eq!(brush.margin_spec(6371.0, 1).shelf_m, -500.0);
        // On a wide range, the physical limits stay.
        brush.set_layer((-11000.0, 9000.0), true);
        assert_eq!(brush.hotspot_height_limits(), HOTSPOT_HEIGHT);
        assert_eq!(brush.margin_shelf_limits(), MARGIN_SHELF_M);
        // Another unit keeps the share of the range of a default height.
        brush.set_layer((0.0, 100.0), false);
        assert_eq!(brush.elevation, Elevation::default());
        assert_eq!(brush.strength_limits(), MIN_STRENGTH_M..=12000.0);
    }

    #[test]
    fn the_spacing_and_the_carry_set_the_stamp_count() {
        let brush = BrushSettings::default();
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        // The spacing is 0.012 radians. The arc is 0.1 radians in two parts.
        let radius = 0.1;
        let arc = 0.1_f64.to_degrees();
        stroke.add_sample(&brush, 1024, sample(0.0, radius), |_| 7, &mut out);
        assert_eq!(out.len(), 1);
        stroke.add_sample(&brush, 1024, sample(arc * 0.45, radius), |_| 9, &mut out);
        // The path ends at the middle of the two samples, at 0.0225 radians.
        assert_eq!(out.len(), 2);
        stroke.add_sample(&brush, 1024, sample(arc, radius), |_| 9, &mut out);
        // The path ends at 0.0725 radians.
        assert_eq!(out.len(), 7);
        stroke.finish(&brush, 1024, &mut out);
        // The stamps are at each 0.012 radians of the whole arc: 8 steps.
        assert_eq!(out.len(), 9);
        for (i, stamp) in out.iter().enumerate() {
            let at = angle(lonlat_to_dir(0.0, 0.0), stamp.center);
            assert!((at - 0.012 * i as f64).abs() < 1e-6, "stamp {i} at {at}");
            // The level comes from the start of the stroke.
            assert_eq!(stamp.level, 7);
        }
    }

    #[test]
    fn each_stamp_has_the_motion_from_the_stamp_before_it() {
        let brush = BrushSettings {
            mode: Mode::Push,
            ..BrushSettings::default()
        };
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        let arc = 0.1_f64.to_degrees();
        stroke.add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        stroke.add_sample(&brush, 1024, sample(arc, 0.1), |_| 7, &mut out);
        stroke.finish(&brush, 1024, &mut out);
        assert!(out.len() > 5);
        assert_eq!(out[0].motion, [0.0; 3]);
        for pair in out.windows(2) {
            let motion = pair[1].motion;
            assert!((length(motion) - angle(pair[0].center, pair[1].center)).abs() < 1e-12);
            // The stroke goes east along the equator.
            assert!(motion[1] > 0.0 && motion[2].abs() < 1e-12, "{motion:?}");
            assert_eq!(pair[1].flow, 1.0);
        }

        // A sample off the globe breaks the line, so the next stamp has no
        // motion.
        let count = out.len();
        let off = Sample {
            dir: None,
            ..sample(0.0, 0.1)
        };
        stroke.add_sample(&brush, 1024, off, |_| 7, &mut out);
        stroke.add_sample(&brush, 1024, sample(2.0 * arc, 0.1), |_| 7, &mut out);
        assert_eq!(out.len(), count + 1);
        assert_eq!(out[count].motion, [0.0; 3]);
    }

    /// The first stamp of a stroke with one sample of `flow` and a level of
    /// 7 under the brush.
    fn first_stamp(brush: &BrushSettings, flow: f64) -> Stamp {
        let mut out = Vec::new();
        let sample = Sample {
            flow,
            ..sample(0.0, 0.1)
        };
        Stroke::default().add_sample(brush, 1024, sample, |_| 7, &mut out);
        out[0]
    }

    #[test]
    fn the_rate_of_the_flatten_mode_sets_the_flow() {
        let mut brush = BrushSettings {
            mode: Mode::Flatten,
            flow: 0.5,
            ..BrushSettings::default()
        };
        assert_eq!(brush.flatten_rate, 0.3);
        assert!((first_stamp(&brush, 0.8).flow - 0.8 * 0.5 * 0.3).abs() < 1e-12);
        brush.flatten_rate = 0.9;
        assert!((first_stamp(&brush, 0.8).flow - 0.8 * 0.5 * 0.9).abs() < 1e-12);
        // The rate is for the flatten mode only.
        brush.mode = Mode::Smooth;
        assert!((first_stamp(&brush, 0.8).flow - 0.8 * 0.5 * 0.3).abs() < 1e-12);
    }

    #[test]
    fn a_paint_stamp_has_the_opacity_and_the_paint_level() {
        let mut brush = BrushSettings {
            mode: Mode::Paint,
            opacity: 0.4,
            paint_level: 40_000,
            ..BrushSettings::default()
        };
        assert!(!needs_height(Mode::Paint));
        // The stamp paints the paint level, not the level under the start.
        let stamp = first_stamp(&brush, FIXED_FLOW);
        assert_eq!(
            (stamp.mode, stamp.level, stamp.strength),
            (Mode::Paint, 40_000, 0.4)
        );
        // A mouse at full flow gives the full flow.
        assert_eq!(stamp.flow, 1.0);
        assert_eq!(first_stamp(&brush, FIXED_FLOW / 2.0).flow, 0.5);

        // The paint mode has its own level.
        brush.flatten_level = Some(100);
        assert_eq!(first_stamp(&brush, 1.0).level, 40_000);
        brush.mode = Mode::Flatten;
        assert_eq!(brush.target_level(), Some(100));
        assert_eq!(first_stamp(&brush, 1.0).level, 100);
    }

    #[test]
    fn a_terrace_stamp_has_the_step_in_levels() {
        let brush = BrushSettings {
            mode: Mode::Terrace,
            terrace_step_m: 300.0,
            ..BrushSettings::default()
        };
        let mut out = Vec::new();
        Stroke::default().add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        let step = f64::from(out[0].level) * Elevation::default().meters_per_level();
        assert!((step - 300.0).abs() < 0.1, "{step}");
        assert_eq!(out[0].flow, 0.3);
        assert!(needs_height(Mode::Terrace));
    }

    #[test]
    fn a_shape_stamp_has_the_shape_and_a_small_flow() {
        let brush = BrushSettings {
            mode: Mode::Shape,
            shape: 0.75,
            ..BrushSettings::default()
        };
        let mut out = Vec::new();
        Stroke::default().add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        assert_eq!(out[0].strength, 0.75);
        assert!(
            (out[0].flow - STAMP_SPACING).abs() < 1e-12,
            "{}",
            out[0].flow
        );
        assert!(needs_height(Mode::Shape));
    }

    #[test]
    fn the_shape_text_names_the_age_of_the_land() {
        assert_eq!(shape_text(-0.5), "Old 50%");
        assert_eq!(shape_text(1.0), "Young 100%");
        assert_eq!(shape_text(0.001), "Straight");
    }

    #[test]
    fn the_stamp_has_the_limits_of_the_brush_in_levels() {
        let stamp_of = |brush: &BrushSettings| {
            let mut out = Vec::new();
            Stroke::default().add_sample(brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
            out[0]
        };
        // Both limits are off at the start.
        let mut brush = BrushSettings::default();
        assert!(!brush.floor_on && !brush.ceiling_on);
        assert_eq!((brush.floor_m, brush.ceiling_m), (0.0, 1000.0));
        assert_eq!(brush.limits(), Limits::default());
        assert_eq!(stamp_of(&brush).limits, Limits::default());

        brush.floor_on = true;
        let floor = Elevation::default().level(0.0);
        assert_eq!(floor, 32768);
        assert_eq!(
            stamp_of(&brush).limits,
            Limits {
                floor,
                ceiling: 65535
            }
        );

        brush.ceiling_on = true;
        brush.ceiling_m = 3000.0;
        let ceiling = Elevation::default().level(3000.0);
        assert_eq!(ceiling, 49151);
        for mode in [
            Mode::Lower,
            Mode::Smooth,
            Mode::Weather,
            Mode::Uplift,
            Mode::Warp,
            Mode::Push,
            Mode::Noise,
        ] {
            brush.mode = mode;
            assert_eq!(stamp_of(&brush).limits, Limits { floor, ceiling });
        }

        // The floor can be above the ceiling.
        brush.floor_m = 4000.0;
        let limits = stamp_of(&brush).limits;
        assert_eq!(limits.floor, Elevation::default().level(4000.0));
        assert_eq!(limits.ceiling, ceiling);
    }

    #[test]
    fn the_spacing_is_at_least_half_a_texel() {
        let brush = BrushSettings::default();
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        let texel = FRAC_PI_2 / 256.0;
        stroke.add_sample(&brush, 256, sample(0.0, 1e-4), |_| 0, &mut out);
        let arc = (texel * 4.2).to_degrees();
        stroke.add_sample(&brush, 256, sample(arc, 1e-4), |_| 0, &mut out);
        stroke.finish(&brush, 256, &mut out);
        // The arc holds eight steps of half a texel.
        assert_eq!(out.len(), 9);
    }

    #[test]
    fn the_flow_changes_from_sample_to_sample() {
        let brush = BrushSettings {
            mode: Mode::Smooth,
            ..BrushSettings::default()
        };
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        let first = Sample {
            flow: 0.0,
            ..sample(0.0, 0.1)
        };
        stroke.add_sample(&brush, 1024, first, |_| 0, &mut out);
        let arc = 0.03_f64.to_degrees();
        stroke.add_sample(&brush, 1024, sample(arc, 0.1), |_| 0, &mut out);
        stroke.finish(&brush, 1024, &mut out);
        assert_eq!(out.len(), 3);
        // The stamps are at 0.4 and 0.8 of the arc. The smooth mode uses 0.3
        // of the flow.
        assert!((out[1].flow - 0.12).abs() < 1e-6, "{}", out[1].flow);
        assert!((out[2].flow - 0.24).abs() < 1e-6, "{}", out[2].flow);
    }

    #[test]
    fn the_points_of_a_basin_river_are_a_few_texels_apart_at_each_radius() {
        let brush = BrushSettings {
            mode: Mode::Basin,
            area_paint: AreaPaint::River,
            ..BrushSettings::default()
        };
        let texel = FRAC_PI_2 / 1024.0;
        let arc = 0.1_f64.to_degrees();
        for radius in [0.01, 0.1, 0.5] {
            let mut stroke = Stroke::default();
            let mut out = Vec::new();
            for lon in [0.0, arc * 0.5, arc] {
                stroke.add_sample(&brush, 1024, sample(lon, radius), |_| 0, &mut out);
            }
            stroke.finish(&brush, 1024, &mut out);
            let steps = (0.1 / (texel * BASIN_SPACING_TEXELS)) as usize;
            assert!(
                out.len().abs_diff(steps + 2) <= 1,
                "{radius}: {}",
                out.len()
            );
            let gap = angle(out[0].center, out[1].center);
            assert!((gap / texel - BASIN_SPACING_TEXELS).abs() < 1e-6, "{gap}");
        }
    }

    #[test]
    fn an_area_stroke_of_the_basin_mode_has_the_stamps_of_the_mountains_mode() {
        let arc = 0.1_f64.to_degrees();
        let stamps = |mode, area_paint| {
            let brush = BrushSettings {
                mode,
                area_paint,
                ..BrushSettings::default()
            };
            let mut stroke = Stroke::default();
            let mut out = Vec::new();
            for (lon, flow) in [(0.0, 0.2), (arc * 0.5, 0.4), (arc, 0.6)] {
                let sample = Sample {
                    flow,
                    ..sample(lon, 0.05)
                };
                stroke.add_sample(&brush, 1024, sample, |_| 0, &mut out);
            }
            stroke.finish(&brush, 1024, &mut out);
            out.iter().map(|s| (s.center, s.flow)).collect::<Vec<_>>()
        };
        for paint in [AreaPaint::Add, AreaPaint::Subtract] {
            assert_eq!(
                stamps(Mode::Basin, paint),
                stamps(Mode::Mountains, AreaPaint::Add)
            );
        }
        assert!(
            stamps(Mode::Basin, AreaPaint::River).len() > stamps(Mode::Basin, AreaPaint::Add).len()
        );
    }

    #[test]
    fn the_basin_spec_follows_the_settings() {
        let brush = BrushSettings {
            mode: Mode::Basin,
            strength_m: 2000.0,
            basin_density_km: 80.0,
            basin_age: 0.9,
            basin_lakes: 0.3,
            basin_river_cut: 0.6,
            basin_deposition: 0.4,
            basin_branching: 0.7,
            basin_uplift: false,
            erosion: 0.8,
            channel_km: 5.0,
            floor_on: true,
            floor_m: 100.0,
            ..BrushSettings::default()
        };
        let rain = Rain {
            wind: 270.0,
            shadow: 0.5,
        };
        let spec = brush.basin_spec(6371.0, 9, rain);
        let height = (2000.0 / Elevation::default().meters_per_level()).round();
        assert_eq!(spec.height, height);
        assert!((spec.density - 80.0 / 6371.0).abs() < 1e-12);
        assert_eq!(spec.erosion, brush.erosion);
        assert_eq!((spec.age, spec.lakes), (0.9, 0.3));
        assert_eq!((spec.river_cut, spec.uplift), (0.6, false));
        assert_eq!(spec.particles, None);
        let water = BrushSettings {
            basin_particles: true,
            ..BrushSettings::default()
        };
        let spec_with = water.basin_spec(6371.0, 9, rain);
        assert_eq!(spec_with.particles, Some(ParticleSettings::default()));
        assert_eq!(spec.deposition, 0.4);
        assert_eq!(BrushSettings::default().basin_deposition, 1.0);
        assert_eq!(spec.branching, 0.7);
        assert_eq!(BrushSettings::default().basin_branching, 0.0);
        assert_eq!(BrushSettings::default().deposition, 0.0);
        assert_eq!(spec.seed, 9);
        assert_eq!(spec.rain, rain);
        let channel = ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, 6371.0);
        assert_eq!(spec.channel, channel);
        assert_eq!(spec.world_km, 6371.0);
        assert_eq!(spec.limits, brush.limits());
        assert_eq!(BrushSettings::default().basin_density_km, 20.0);
        assert!(needs_height(Mode::Basin));
    }

    #[test]
    fn the_lowest_range_spacing_reaches_the_stroke() {
        for (face, world_km) in [(1024, 400.0), (4096, 6371.0), (16384, 6371.0)] {
            let limits = range_spacing_limits(face, world_km);
            let lowest = *limits.start();
            assert_eq!(lowest, 3.0 * FRAC_PI_2 / face as f64 * world_km);
            assert_eq!(*limits.end(), RANGE_MAX_SPACING_KM);
            let brush = BrushSettings {
                mode: Mode::Range,
                range_spacing_km: lowest,
                ..BrushSettings::default()
            };
            let spec = brush.range_spec(0.1, world_km, 1);
            let line = vale_terrain::RangeLine::new(spec, face);
            assert!((line.spec().spacing * world_km - lowest).abs() < 1e-9);
        }
        // On a coarse layer of a large world, the limits are not empty.
        let limits = range_spacing_limits(16, 60000.0);
        assert_eq!(limits, RANGE_MAX_SPACING_KM..=RANGE_MAX_SPACING_KM);
    }

    #[test]
    fn the_flow_of_a_range_stamp_follows_the_pressure() {
        let brush = BrushSettings {
            mode: Mode::Range,
            flow: 0.8,
            ..BrushSettings::default()
        };
        let flows = |pressure: [f64; 2]| {
            let mut stroke = Stroke::default();
            let mut out = Vec::new();
            let arc = 0.03_f64.to_degrees();
            for (lon, flow) in [(0.0, pressure[0]), (arc, pressure[1])] {
                let at = Sample {
                    flow,
                    ..sample(lon, 0.1)
                };
                stroke.add_sample(&brush, 1024, at, |_| 0, &mut out);
            }
            stroke.finish(&brush, 1024, &mut out);
            out
        };
        // The flow of a mouse gives the full height.
        let mouse = flows([FIXED_FLOW; 2]);
        assert!(mouse.iter().all(|s| (s.flow - 0.8).abs() < 1e-9));
        // A light pen gives a lower range, and a firm pen the full height.
        let pen = flows([0.1, 0.4]);
        assert!((pen[0].flow - 0.8 * 0.2).abs() < 1e-9, "{}", pen[0].flow);
        assert!(pen.windows(2).all(|w| w[1].flow > w[0].flow));
        let last = pen.last().unwrap();
        assert!((last.flow - 0.8 * 0.8).abs() < 1e-9, "{}", last.flow);
        assert!(flows([1.0; 2]).iter().all(|s| (s.flow - 0.8).abs() < 1e-9));
        // The stamps are the points of the line, and the last one is at the
        // last sample.
        let step = angle(pen[0].center, pen[1].center);
        assert!((step - 0.1 * LINE_SPACING).abs() < 1e-9, "{step}");
        let end = lonlat_to_dir(0.03_f64.to_degrees(), 0.0);
        assert!(angle(last.center, end) < 1e-9);
    }

    #[test]
    fn a_sample_off_the_globe_breaks_the_line() {
        let brush = BrushSettings::default();
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        stroke.add_sample(&brush, 1024, sample(0.0, 0.1), |_| 0, &mut out);
        let off = Sample {
            dir: None,
            ..sample(0.0, 0.1)
        };
        stroke.add_sample(&brush, 1024, off, |_| 0, &mut out);
        stroke.add_sample(&brush, 1024, sample(40.0, 0.1), |_| 0, &mut out);
        assert_eq!(out.len(), 2);
    }

    /// The largest angle between two steps of the path of the stamps, in
    /// radians.
    fn sharpest_turn(stamps: &[Stamp]) -> f64 {
        let turns = stamps.windows(3).map(|w| {
            let a = add(w[1].center, scale(w[0].center, -1.0));
            let b = add(w[2].center, scale(w[1].center, -1.0));
            angle(a, b)
        });
        turns.fold(0.0, f64::max)
    }

    #[test]
    fn a_fast_curve_with_a_small_brush_has_no_corners() {
        let brush = BrushSettings::default();
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        // A circle of 0.1 radians from 12 samples: each sample turns the pen
        // 30 degrees. The stamps are 0.00024 radians apart.
        let radius = 0.002;
        for i in 0..=12 {
            let turn = f64::from(i) * std::f64::consts::TAU / 12.0;
            let (lon, lat) = (0.1 * turn.cos(), 0.1 * turn.sin());
            let at = Sample {
                dir: Some(lonlat_to_dir(lon.to_degrees(), lat.to_degrees())),
                flow: 1.0,
                radius,
            };
            stroke.add_sample(&brush, 4096, at, |_| 0, &mut out);
        }
        stroke.finish(&brush, 4096, &mut out);
        assert!(out.len() > 2000, "{}", out.len());
        let turn = sharpest_turn(&out).to_degrees();
        assert!(turn < 2.0, "the sharpest turn is {turn} degrees");
    }

    #[test]
    fn the_radius_stops_at_the_limit() {
        assert_eq!(brush_radius(160.0, 360.0), MAX_BRUSH_RADIUS);
        assert!((brush_radius(36.0, 360.0) - 0.1).abs() < 1e-9);
        assert_eq!(brush_radius(0.0, 360.0), 1e-4);
        assert_eq!(pen_flow(0.25), 0.5);
        assert_eq!(pen_flow(3.0), 1.0);
    }

    #[test]
    fn the_radius_in_kilometers_uses_the_world_radius() {
        let mut brush = BrushSettings::default();
        // 36 points on a globe of 360 points are 0.1 radians.
        assert!((brush.radius_km(360.0, 6371.0) - 637.1).abs() < 1e-9);
        assert!((brush.radius_km(360.0, 1000.0) - 100.0).abs() < 1e-9);
        brush.set_radius_km(50.0, 360.0, 1000.0);
        assert!((brush.size_points - 18.0).abs() < 1e-4);
        assert!((brush.radius_km(360.0, 1000.0) - 50.0).abs() < 1e-3);
        let range = brush.radius_km_range(360.0, 1000.0);
        assert!((range.start() - 4.0 / 0.36).abs() < 1e-9);
        assert_eq!(*range.end(), MAX_BRUSH_RADIUS * 1000.0);
        brush.set_radius_km(1.0, 360.0, 1000.0);
        assert_eq!(brush.size_points, 4.0);

        brush.set_lock(true, 360.0);
        brush.set_radius_km(20.0, 360.0, 1000.0);
        assert_eq!(brush.lock, Some(0.02));
        assert_eq!(brush.radius_km(720.0, 500.0), 10.0);
        assert_eq!(brush.radius_km_range(720.0, 500.0), 0.05..=150.0);
    }

    #[test]
    fn each_mode_stops_at_its_cap_on_the_earth_and_on_a_small_world() {
        let general = MAX_BRUSH_RADIUS * EARTH_KM;
        let caps = [
            (Mode::Raise, general, MAX_BRUSH_RADIUS),
            (Mode::Lower, general, MAX_BRUSH_RADIUS),
            (Mode::Smooth, general, MAX_BRUSH_RADIUS),
            (Mode::Flatten, general, MAX_BRUSH_RADIUS),
            (Mode::Paint, general, MAX_BRUSH_RADIUS),
            (Mode::Noise, general, MAX_BRUSH_RADIUS),
            (Mode::Warp, general, MAX_BRUSH_RADIUS),
            (Mode::Push, general, MAX_BRUSH_RADIUS),
            (Mode::Erode, 1000.0, MAX_BRUSH_RADIUS),
            (Mode::Uplift, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Weather, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Terrace, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Shape, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Carve, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Ridge, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Deposit, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Coastline, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Levels, 1000.0, MAX_BRUSH_RADIUS),
            (Mode::Land, EARTH_KM * MAX_BRUSH_RADIUS, MAX_BRUSH_RADIUS),
            (Mode::Range, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Folds, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Mountains, 300.0, MAX_BRUSH_RADIUS),
            (Mode::Island, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Tilt, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Basin, 400.0, MAX_BRUSH_RADIUS),
            (Mode::Plateau, 750.0, MAX_BRUSH_RADIUS),
            (Mode::Seamounts, 300.0, MAX_BRUSH_RADIUS),
            (Mode::AbyssalHills, 500.0, MAX_BRUSH_RADIUS),
            (Mode::Margin, 300.0, MAX_BRUSH_RADIUS),
            (Mode::OceanRidge, f64::INFINITY, MAX_BRUSH_RADIUS),
            (Mode::Hotspot, 400.0, MAX_RIDGE_RADIUS / SWELL_REACH),
            (Mode::IslandChain, 200.0, MAX_RIDGE_RADIUS / ISLANDS_RIDGE),
            (
                Mode::Trench,
                TRENCH_LINE_RADIUS * EARTH_KM,
                TRENCH_LINE_RADIUS,
            ),
            (Mode::Scarp, 150.0, MAX_BRUSH_RADIUS),
        ];
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9 * b.max(1.0);
        for (mode, km, limit) in caps {
            for world_km in [EARTH_KM, 200.0] {
                let brush = BrushSettings {
                    mode,
                    world_km,
                    lock: Some(10.0),
                    size_points: *SIZE_POINTS.end(),
                    ..BrushSettings::default()
                };
                // On the Earth, the cap in kilometers holds. On a small
                // world, the cap in radians holds.
                let cap = (km / world_km).min(limit);
                assert!(cap <= limit, "{mode:?}");
                assert!(close(brush.radius(360.0), cap), "{mode:?} {world_km}");
                let range = brush.radius_km_range(360.0, world_km);
                assert!(close(*range.end(), cap * world_km), "{mode:?} {world_km}");
                // A brush that follows the zoom stops at the same cap.
                let free = BrushSettings {
                    lock: None,
                    ..brush
                };
                assert!(free.radius(1.0) <= cap + 1e-12, "{mode:?} {world_km}");
                let range = free.radius_km_range(1.0, world_km);
                assert!(*range.end() <= cap * world_km + 1e-9, "{mode:?}");
            }
            let earth = (km / EARTH_KM).min(limit);
            assert!(close(max_radius(mode, EARTH_KM), earth), "{mode:?}");
            assert_eq!(max_radius(mode, 200.0), limit, "{mode:?}");
        }
    }

    #[test]
    fn the_settings_of_a_trench_set_its_radius() {
        for world_km in [EARTH_KM, 3390.0] {
            for far_side in [FarSide::RemnantArc, FarSide::Continent] {
                for (dip, gap) in [(30.0, 60.0), (15.0, 150.0), (60.0, 10.0)] {
                    let mut brush = BrushSettings {
                        mode: Mode::Trench,
                        world_km,
                        trench_dip_deg: dip,
                        trench_gap_km: gap,
                        trench_far_side: far_side,
                        ..BrushSettings::default()
                    };
                    let plain = max_radius(Mode::Trench, world_km);
                    assert_eq!(brush.radius(360.0), plain);
                    (brush.trench_arc, brush.trench_back_arc) = (true, true);
                    let radius = brush.radius(360.0);
                    assert!(radius >= plain);
                    if (dip, gap) == (15.0, 150.0) {
                        assert!(radius > plain);
                    }
                    // A size from a tool file does not cut the trench.
                    brush.lock = Some(0.01);
                    assert_eq!(brush.radius(360.0), radius);
                }
            }
        }
    }

    #[test]
    fn the_ocean_ridge_radius_stops_at_its_limit() {
        let mut brush = BrushSettings {
            mode: Mode::OceanRidge,
            ..BrushSettings::default()
        };
        let range = brush.radius_km_range(360.0, 6371.0);
        assert_eq!(*range.end(), MAX_RIDGE_RADIUS * 6371.0);
        assert!(*range.end() > 1500.0);
        brush.set_radius_km(1e6, 360.0, 6371.0);
        assert_eq!(brush.radius(360.0), MAX_RIDGE_RADIUS);
        brush.mode = Mode::Raise;
        brush.lock = None;
        brush.size_points = 160.0;
        assert_eq!(brush.radius(360.0), MAX_BRUSH_RADIUS);
    }

    #[test]
    fn the_margin_spec_carries_the_shelf_depth() {
        let mut brush = BrushSettings {
            mode: Mode::Margin,
            ..BrushSettings::default()
        };
        assert!(!brush.size_is_fixed());
        let spec = brush.margin_spec(6371.0, 7);
        assert_eq!(spec.shelf_m, -130.0);
        brush.margin_shelf_m = -5000.0;
        let spec = brush.margin_spec(6371.0, 7);
        assert_eq!(spec.shelf_m, SHELF_DEPTH_RANGE.0);
    }

    #[test]
    fn the_hotspot_spec_carries_the_settings_and_the_size_starts_at_its_default() {
        let mut brush = BrushSettings {
            mode: Mode::Hotspot,
            ..BrushSettings::default()
        };
        assert!(brush.size_is_fixed());
        let radius = brush.radius(360.0);
        assert!(
            (radius * 6371.0 - HOTSPOT_RADIUS_KM).abs() < 1e-9,
            "{radius}"
        );
        assert_eq!(brush.radius(36.0), radius);
        let spec = brush.hotspot_spec(radius, 6371.0, 7);
        assert_eq!(
            (spec.speed_mm, spec.height_m),
            (HOTSPOT_SPEED_MM, HOTSPOT_HEIGHT_M)
        );
        assert!(!spec.reefs);
        assert!(spec.age_progression);
        assert_eq!(spec.spacing, HOTSPOT_SPACING);
        assert_eq!(spec.chain_age_myr, HOTSPOT_CHAIN_AGE_MYR);
        assert!((brush.hotspot_age_per_1000_km() - 1000.0 / HOTSPOT_SPEED_MM).abs() < 1e-9);
        brush.hotspot_speed_mm = 1.0;
        brush.hotspot_height_m = 1e6;
        brush.hotspot_reefs = true;
        brush.hotspot_age_progression = false;
        brush.hotspot_spacing = 100.0;
        brush.hotspot_chain_age_myr = 1e6;
        let spec = brush.hotspot_spec(radius, 6371.0, 7);
        assert_eq!(
            (spec.speed_mm, spec.height_m),
            (HOTSPOT_SPEED_RANGE.0, HOTSPOT_HEIGHT_RANGE.1)
        );
        assert!(spec.reefs);
        assert!(!spec.age_progression);
        assert_eq!(spec.spacing, HOTSPOT_SPACING_RANGE.1);
        assert_eq!(spec.chain_age_myr, HOTSPOT_CHAIN_AGE_RANGE.1);
        brush.hotspot_height_m = -1e6;
        brush.hotspot_spacing = 0.0;
        brush.hotspot_chain_age_myr = -1.0;
        let spec = brush.hotspot_spec(radius, 6371.0, 7);
        assert_eq!(spec.height_m, HOTSPOT_HEIGHT_RANGE.0);
        assert_eq!(spec.spacing, HOTSPOT_SPACING_RANGE.0);
        assert_eq!(spec.chain_age_myr, HOTSPOT_CHAIN_AGE_RANGE.0);
        // The size stops at the cap of the mode.
        brush.lock = Some(1.0);
        assert_eq!(brush.radius(360.0), max_radius(Mode::Hotspot, EARTH_KM));
    }

    #[test]
    fn the_fixed_hotspot_radius_keeps_its_width_in_km_on_a_small_world() {
        let mars = 3389.5;
        let brush = BrushSettings {
            mode: Mode::Hotspot,
            world_km: mars,
            ..BrushSettings::default()
        };
        assert!((brush.fixed_radius() - HOTSPOT_RADIUS_KM / mars).abs() < 1e-12);
        assert_eq!(brush.radius(360.0), brush.fixed_radius());
        // On a tiny world, the radius stops at the largest radius.
        let brush = BrushSettings {
            world_km: 100.0,
            ..brush
        };
        assert_eq!(brush.fixed_radius(), MAX_RIDGE_RADIUS / SWELL_REACH);
    }

    #[test]
    fn the_islands_spec_carries_the_settings_and_the_size_starts_at_its_default() {
        let mut brush = BrushSettings {
            mode: Mode::IslandChain,
            ..BrushSettings::default()
        };
        assert!(brush.size_is_fixed());
        let radius = brush.radius(360.0);
        assert!(
            (radius * 6371.0 - ISLANDS_RADIUS_KM).abs() < 1e-9,
            "{radius}"
        );
        assert_eq!(brush.radius(36.0), radius);
        let spec = brush.islands_spec(radius, 6371.0, 7);
        assert_eq!((spec.height_m, spec.land), (ISLANDS_HEIGHT_M, ISLANDS_LAND));
        assert_eq!((spec.radius, spec.world_km, spec.seed), (radius, 6371.0, 7));
        brush.islands_height_m = 1e6;
        brush.islands_land = 2.0;
        let spec = brush.islands_spec(radius, 6371.0, 7);
        assert_eq!((spec.height_m, spec.land), (ISLANDS_HEIGHT_RANGE.1, 1.0));
        brush.islands_height_m = 0.0;
        brush.islands_land = -1.0;
        let spec = brush.islands_spec(radius, 6371.0, 7);
        assert_eq!((spec.height_m, spec.land), (ISLANDS_HEIGHT_RANGE.0, 0.0));
        brush.lock = Some(1.0);
        assert_eq!(brush.radius(360.0), max_radius(Mode::IslandChain, EARTH_KM));
    }

    #[test]
    fn the_mountains_area_has_its_settings_in_their_limits() {
        let mut brush = BrushSettings {
            mode: Mode::Mountains,
            ..BrushSettings::default()
        };
        brush.set_layer((-11000.0, 9000.0), true);
        assert!(!brush.size_is_fixed());
        let anchor = lonlat_to_dir(0.0, 0.0);
        let area = |b: &BrushSettings| b.mountains_area(Vec::new(), anchor, 6371.0, 7);
        let a = area(&brush);
        assert_eq!((a.height_m, a.plateau), (MOUNTAINS_HEIGHT_M, 0.0));
        assert_eq!((a.anchor, a.world_km, a.seed), (anchor, 6371.0, 7));
        assert_eq!(a.limits, brush.limits());
        brush.mountains_height_m = 1e6;
        brush.mountains_plateau = 2.0;
        let a = area(&brush);
        assert_eq!((a.height_m, a.plateau), (MOUNTAINS_HEIGHT_RANGE.1, 1.0));
        brush.mountains_height_m = 0.0;
        brush.mountains_plateau = -1.0;
        let a = area(&brush);
        assert_eq!((a.height_m, a.plateau), (MOUNTAINS_HEIGHT_RANGE.0, 0.0));
        // The valleys and the variance start at 30 and 50 percent.
        brush = BrushSettings::default();
        assert_eq!((area(&brush).valleys, area(&brush).variance), (0.3, 0.5));
        (brush.mountains_valleys, brush.mountains_variance) = (2.0, -1.0);
        assert_eq!((area(&brush).valleys, area(&brush).variance), (1.0, 0.0));
        // The particles are off by default.
        assert_eq!(area(&brush).water, None);
        brush.mountains_particles = true;
        let water = area(&brush).water.unwrap();
        assert_eq!(water.settings, ParticleSettings::default());
        // The basins start at 0 percent and stay from 0 to 1.
        assert_eq!(BrushSettings::default().mountains_basins, 0.0);
        brush.mountains_basins = 2.0;
        assert_eq!(area(&brush).basins, 1.0);
        brush.mountains_basins = -1.0;
        assert_eq!(area(&brush).basins, 0.0);
        // The divide starts at 50 percent and stays from 0 to 1.
        assert_eq!(area(&brush).divide, 0.5);
        brush.mountains_divide = 2.0;
        assert_eq!(area(&brush).divide, 1.0);
        brush.mountains_divide = -1.0;
        assert_eq!(area(&brush).divide, 0.0);
    }

    #[test]
    fn the_island_area_has_its_settings_in_their_limits() {
        let mut brush = BrushSettings {
            mode: Mode::Island,
            ..BrushSettings::default()
        };
        brush.set_layer((-11000.0, 9000.0), true);
        assert!(!brush.size_is_fixed());
        assert!(needs_height(Mode::Island));
        let anchor = lonlat_to_dir(0.0, 0.0);
        let area = |b: &BrushSettings| b.island_area(Vec::new(), anchor, 6371.0, 7);
        let a = area(&brush);
        assert_eq!((a.height_m, a.follow), (ISLANDS_HEIGHT_M, ISLAND_FOLLOW));
        assert_eq!((a.anchor, a.world_km, a.seed), (anchor, 6371.0, 7));
        assert_eq!(a.limits, brush.limits());
        (brush.island_height_m, brush.island_follow) = (1e6, 2.0);
        let a = area(&brush);
        assert_eq!((a.height_m, a.follow), (ISLANDS_HEIGHT_RANGE.1, 1.0));
        (brush.island_height_m, brush.island_follow) = (0.0, -1.0);
        let a = area(&brush);
        assert_eq!((a.height_m, a.follow), (ISLANDS_HEIGHT_RANGE.0, 0.0));
    }

    #[test]
    fn the_tilt_area_has_its_settings_in_their_limits() {
        let mut brush = BrushSettings {
            mode: Mode::Tilt,
            ..BrushSettings::default()
        };
        assert!(brush.paints_area() && needs_height(Mode::Tilt));
        let anchor = lonlat_to_dir(0.0, 0.0);
        let values = |b: &BrushSettings| {
            let a = b.tilt_area(Vec::new(), anchor, 6371.0, 7);
            assert_eq!((a.anchor, a.world_km, a.seed), (anchor, 6371.0, 7));
            [a.angle, a.direction, a.height_m, a.erosion]
        };
        let first = [TILT_ANGLE, TILT_DIRECTION, TILT_HEIGHT_M, TILT_EROSION];
        assert_eq!(values(&brush), first);
        (brush.tilt_angle, brush.tilt_direction) = (90.0, 45.0);
        (brush.tilt_height_m, brush.tilt_erosion) = (1e6, 2.0);
        let high = [TILT_ANGLE_RANGE.1, 45.0, TILT_HEIGHT_RANGE.1, 1.0];
        assert_eq!(values(&brush), high);
        (brush.tilt_angle, brush.tilt_height_m) = (0.0, -1.0);
        brush.tilt_erosion = -1.0;
        let low = [TILT_ANGLE_RANGE.0, 45.0, TILT_HEIGHT_RANGE.0, 0.0];
        assert_eq!(values(&brush), low);
    }

    #[test]
    fn the_levels_area_has_its_feather_in_its_limits() {
        let mut brush = BrushSettings {
            mode: Mode::Levels,
            ..BrushSettings::default()
        };
        assert!(!brush.size_is_fixed());
        assert!(brush.paints_area());
        assert!(needs_height(Mode::Levels));
        let anchor = lonlat_to_dir(0.0, 0.0);
        let area = |b: &BrushSettings| b.levels_area(Vec::new(), anchor, 6371.0);
        let a = area(&brush);
        assert_eq!(a.settings, LevelsSettings::default());
        assert_eq!((a.anchor, a.world_km), (anchor, 6371.0));
        assert_eq!(a.limits, brush.limits());
        for (feather_km, limited) in [(1e6, LEVELS_FEATHER_KM_RANGE.1), (-1.0, 0.0)] {
            brush.levels.feather_km = feather_km;
            assert_eq!(area(&brush).settings.feather_km, limited);
        }
    }

    #[test]
    fn a_preset_of_the_levels_mode_sets_the_curve_and_the_ends() {
        let mut brush = BrushSettings::default();
        brush.levels.lock_sea = false;
        brush.levels.feather_km = 80.0;
        let start = brush.levels;
        brush.set_levels_low(-500.0, None);
        brush.set_levels_preset(LevelsPreset::Expand);
        assert!(brush.has_levels_preset(LevelsPreset::Expand));
        assert!(!brush.has_levels_preset(LevelsPreset::Compress));
        assert_eq!((brush.levels.low_m, brush.levels_high(None)), (None, None));
        assert!(!brush.levels.lock_sea && brush.levels.feather_km == 80.0);
        brush.reset_levels();
        assert_eq!(brush.levels, start);
    }

    #[test]
    fn the_old_height_of_an_end_follows_the_area_again() {
        let mut brush = BrushSettings::default();
        let ground = LevelsGround {
            range: [100.0, 3000.0],
            bins: vec![1],
        };
        brush.set_levels_low(50.0, Some(&ground));
        brush.set_levels_high(2000.0, Some(&ground));
        assert_eq!(brush.levels_change(&ground).new, [50.0, 2000.0]);
        assert_eq!(brush.levels_low(Some(&ground)), Some(50.0));
        assert_eq!(brush.levels_high(None), Some(2000.0));
        brush.set_levels_low(100.0, Some(&ground));
        brush.set_levels_high(3000.0, Some(&ground));
        assert_eq!(brush.levels, LevelsSettings::default());
    }

    #[test]
    fn the_plateau_spec_carries_the_height_and_the_age() {
        let mut brush = BrushSettings {
            mode: Mode::Plateau,
            ..BrushSettings::default()
        };
        assert!(needs_height(Mode::Plateau));
        let spec = brush.plateau_spec(6371.0, 7);
        assert_eq!((spec.height_m, spec.age_myr), (4000.0, 120.0));
        assert_eq!((spec.world_km, spec.seed), (6371.0, 7));
        brush.plateau_height_m = 1e6;
        brush.plateau_age_myr = 30.0;
        let spec = brush.plateau_spec(6371.0, 7);
        assert_eq!((spec.height_m, spec.age_myr), (8000.0, 30.0));
    }

    #[test]
    fn the_scarp_spec_carries_its_settings() {
        let mut brush = BrushSettings {
            mode: Mode::Scarp,
            ..BrushSettings::default()
        };
        assert!(needs_height(Mode::Scarp));
        let spec = brush.scarp_spec(6371.0, 7);
        assert_eq!((spec.drop_m, spec.width_km), (SCARP_DROP_M, SCARP_WIDTH_KM));
        assert_eq!((spec.steps, spec.scars), (1, false));
        assert_eq!((spec.world_km, spec.seed), (6371.0, 7));
        brush.scarp_drop_m = 1e6;
        brush.scarp_width_km = 0.0;
        brush.scarp_steps = 9;
        brush.scarp_scars = true;
        let spec = brush.scarp_spec(6371.0, 7);
        assert_eq!((spec.drop_m, spec.width_km), (6000.0, 1.0));
        assert_eq!((spec.steps, spec.scars), (5, true));
    }

    #[test]
    fn the_zoom_does_not_change_the_ocean_ridge_size() {
        let mut brush = BrushSettings {
            mode: Mode::OceanRidge,
            ..BrushSettings::default()
        };
        // A new ridge brush has its largest radius at each zoom.
        for globe_radius in [100.0, 360.0, 5000.0] {
            assert_eq!(brush.radius(globe_radius), MAX_RIDGE_RADIUS);
        }
        brush.set_radius_km(500.0, 360.0, 5000.0);
        for globe_radius in [100.0, 360.0, 5000.0] {
            assert!((brush.radius_km(globe_radius, 5000.0) - 500.0).abs() < 1e-9);
            let range = brush.radius_km_range(globe_radius, 5000.0);
            assert_eq!(*range.end(), MAX_RIDGE_RADIUS * 5000.0);
        }
        // The lock switch does nothing for the mode.
        brush.set_lock(false, 360.0);
        assert!((brush.radius(5000.0) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn the_size_lock_keeps_the_ground_size_at_each_zoom() {
        let mut brush = BrushSettings::default();
        // Without the lock, the size on screen stays, and the ground size
        // follows the zoom.
        assert!((brush.radius(360.0) - 0.1).abs() < 1e-9);
        assert!((brush.radius(720.0) - 0.05).abs() < 1e-9);
        assert_eq!(brush.points(720.0), 36.0);

        brush.set_lock(true, 360.0);
        for globe_radius in [180.0, 360.0, 720.0, 14400.0] {
            assert!((brush.radius(globe_radius) - 0.1).abs() < 1e-9);
            assert!((brush.radius_km(globe_radius, 6371.0) - 637.1).abs() < 1e-6);
        }
        assert!((brush.points(720.0) - 72.0).abs() < 1e-4);

        // The brush keeps its size on screen when the lock goes off.
        brush.set_lock(false, 720.0);
        assert_eq!(brush.lock, None);
        assert!((brush.size_points - 72.0).abs() < 1e-4);
        assert!((brush.radius(720.0) - 0.1).abs() < 1e-6);
    }

    fn plan(map: &Heightmap, radius: f64) -> StampPlan {
        plan_of(map, radius, Mode::Raise)
    }

    #[test]
    fn the_erosion_sets_the_variation_of_an_uplift_stamp() {
        let stamp = |erosion: f64| {
            let brush = BrushSettings {
                mode: Mode::Uplift,
                erosion,
                noise_ridged: true,
                ..BrushSettings::default()
            };
            let mut out = Vec::new();
            Stroke::default().add_sample(&brush, 256, sample(0.0, 0.1), |_| 7, &mut out);
            set_world(&mut out[0], &brush, 256, 1000.0, 9);
            out[0]
        };
        // With no erosion, the uplift is a raise.
        assert_eq!(stamp(0.0).relief, 0.0);
        assert!(stamp(0.25).relief > 0.0 && stamp(0.25).relief < stamp(0.5).relief);
        assert_eq!(stamp(1.0).relief, stamp(0.5).relief);
        let stamp = stamp(0.5);
        assert_eq!(stamp.scale, UPLIFT_MASSIF * stamp.radius);
        assert_eq!((stamp.seed, stamp.ridged), (9, false));
        assert_eq!(stamp.irregularity, 0.5);
    }

    #[test]
    fn a_noise_stamp_has_the_settings_of_the_noise_mode() {
        let brush = BrushSettings {
            mode: Mode::Noise,
            scale_km: 250.0,
            noise_ridged: true,
            noise_inverted: true,
            noise_relief: 0.75,
            strength_m: 3000.0,
            noise_raise_m: 1500.0,
            noise_lower_m: 375.0,
            ..BrushSettings::default()
        };
        let raise = BrushSettings {
            mode: Mode::Raise,
            ..brush
        };
        let first = |brush: &BrushSettings| {
            let mut out = Vec::new();
            Stroke::default().add_sample(brush, 256, sample(0.0, 0.1), |_| 7, &mut out);
            let mut stamp = out[0];
            set_world(&mut stamp, brush, 256, 1000.0, 9);
            stamp
        };
        let stamp = first(&brush);
        assert_eq!(stamp.mode, Mode::Noise);
        assert!(stamp.ridged && stamp.invert);
        assert_eq!(stamp.relief, 0.75);
        assert!((stamp.scale - 0.25).abs() < 1e-12);
        assert_eq!(stamp.seed, 9);
        // The flow is that of the raise mode, and the rise and the drop have
        // their own settings.
        let raised = first(&raise);
        assert_eq!(stamp.flow, raised.flow);
        assert!((stamp.strength - raised.strength / 2.0).abs() < 1e-9);
        assert!((stamp.lower - stamp.strength / 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_coastline_stamp_has_the_settings_of_the_coastline_mode() {
        let mut brush = BrushSettings {
            mode: Mode::Coastline,
            coast_land_km: 40.0,
            coast_sea_km: 10.0,
            coast_scale_km: 50.0,
            coast_scale_lock: true,
            noise_ridged: true,
            noise_relief: 1.0,
            ..BrushSettings::default()
        };
        let first = |brush: &BrushSettings| {
            let mut stamp = first_stamp(brush, FIXED_FLOW);
            set_world(&mut stamp, brush, 1024, 1000.0, 9);
            stamp
        };
        let stamp = first(&brush);
        assert_eq!(stamp.mode, Mode::Coastline);
        // The distances are angles on the sphere.
        assert!((stamp.strength - 0.04).abs() < 1e-12);
        assert!((stamp.lower - 0.01).abs() < 1e-12);
        assert!((stamp.scale - 0.05).abs() < 1e-12);
        assert_eq!(stamp.seed, 9);
        assert!(!stamp.ridged);
        assert_eq!(stamp.relief, vale_terrain::COAST_GAIN);
        brush.coast_detail = 0.8;
        assert_eq!(first(&brush).relief, 0.8);
        brush.coast_detail = 0.95;
        assert_eq!(first(&brush).relief, vale_terrain::COAST_DETAIL[1]);
        brush.coast_detail = vale_terrain::COAST_GAIN;
        assert_eq!(stamp.inlet, Inlet::default());
        brush.set_inlet_kind(InletKind::Fjord);
        let stamp = first(&brush);
        let fjord = Inlet::defaults(InletKind::Fjord, 1000.0, brush.elevation);
        assert_eq!(stamp.inlet, fjord);
    }

    #[test]
    fn the_scale_of_the_coastline_mode_follows_the_brush_size_until_the_lock() {
        let mut brush = BrushSettings {
            coast_land_km: 20.0,
            coast_sea_km: 10.0,
            ..BrushSettings::default()
        };
        assert_eq!(brush.coast_scale(200.0), 80.0);
        assert_eq!(brush.coast_scale(300.0), 120.0);
        // The features are not smaller than the move of the shore.
        assert_eq!(brush.coast_scale(10.0), 20.0);
        // A new value locks the scale.
        brush.set_coast_scale(50.0, 200.0);
        assert!(brush.coast_scale_lock);
        assert_eq!(brush.coast_scale(300.0), 50.0);
        // The lock keeps the scale of the brush size.
        brush.set_coast_scale_lock(false, 200.0);
        assert_eq!(brush.coast_scale(300.0), 120.0);
        brush.set_coast_scale_lock(true, 200.0);
        assert_eq!(brush.coast_scale(300.0), 80.0);
        // The value of the brush size opens the lock.
        brush.set_coast_scale(brush.follow_coast_scale(300.0), 300.0);
        assert!(!brush.coast_scale_lock);
    }

    #[test]
    fn a_new_kind_of_inlet_gets_its_defaults() {
        let mut brush = BrushSettings::default();
        assert_eq!(brush.inlet_kind, InletKind::None);
        brush.set_inlet_kind(InletKind::Fjord);
        let fjord = (
            vale_terrain::FJORD_WIDTH_KM,
            vale_terrain::FJORD_DEPTH_M,
            vale_terrain::FJORD_REACH_M,
        );
        let settings = |b: &BrushSettings| (b.inlet_width_km, b.inlet_depth_m, b.inlet_reach_m);
        assert_eq!(settings(&brush), fjord);
        brush.inlet_width_km = 5.0;
        // The same kind keeps the settings, and no inlets keeps them too.
        brush.set_inlet_kind(InletKind::Fjord);
        assert_eq!(brush.inlet_width_km, 5.0);
        brush.set_inlet_kind(InletKind::None);
        assert_eq!(brush.inlet_width_km, 5.0);
        brush.set_inlet_kind(InletKind::Ria);
        let ria = (
            vale_terrain::RIA_WIDTH_KM,
            vale_terrain::RIA_DEPTH_M,
            vale_terrain::RIA_REACH_M,
        );
        assert_eq!(settings(&brush), ria);
    }

    #[test]
    fn a_coastline_stamp_has_the_sides_of_its_profile() {
        let stamp = |profile: bool, sides: CoastSides| {
            let mut brush = BrushSettings {
                mode: Mode::Coastline,
                coast_profile: profile,
                coast_sides: sides,
                ..BrushSettings::default()
            };
            brush.coast_land.width_km = 50.0;
            brush.coast_sea.height_m = 1e6;
            let mut out = Vec::new();
            let mut stroke = Stroke::default();
            stroke.add_sample(&brush, 256, sample(0.0, 0.1), |_| 7, &mut out);
            stroke.finish(&brush, 256, &mut out);
            set_world(&mut out[0], &brush, 256, 1000.0, 9);
            out[0].profile
        };
        assert!(stamp(false, CoastSides::Both).is_none());
        let both = stamp(true, CoastSides::Both).unwrap();
        assert!((both.land.unwrap().width - 0.05).abs() < 1e-12);
        // A depth stays in its limits.
        let level = Elevation::default().meters_per_level();
        let depth = both.sea.unwrap().height * level;
        assert!((depth - COAST_DEPTH_M.end()).abs() < 1e-6, "{depth}");
        let land = stamp(true, CoastSides::Land).unwrap();
        assert!(land.land == both.land && land.sea.is_none());
        let sea = stamp(true, CoastSides::Sea).unwrap();
        assert!(sea.sea == both.sea && sea.land.is_none());
    }

    #[test]
    fn the_first_stamp_of_noise_with_grain_waits_for_a_direction() {
        let brush = BrushSettings {
            mode: Mode::Noise,
            noise_grain: 3.0,
            ..BrushSettings::default()
        };
        let mut stroke = Stroke::default();
        let mut out = Vec::new();
        stroke.add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        assert!(out.is_empty());
        stroke.add_sample(&brush, 1024, sample(6.0, 0.1), |_| 7, &mut out);
        stroke.finish(&brush, 1024, &mut out);
        assert!(out.len() > 5);
        assert_eq!(out[0].center, lonlat_to_dir(0.0, 0.0));
        for stamp in &out {
            assert_eq!(stamp.grain, 3.0);
            // The stroke goes east along the equator.
            let motion = stamp.motion;
            assert!(motion[1] > 0.0 && motion[2].abs() < 1e-12, "{motion:?}");
            assert!(dot(motion, stamp.center).abs() < 1e-12);
        }

        // A tap gives one stamp with no direction.
        let mut out = Vec::new();
        let mut tap = Stroke::default();
        tap.add_sample(&brush, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        tap.finish(&brush, 1024, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].motion, [0.0; 3]);

        // The other modes have no grain.
        let raise = BrushSettings {
            mode: Mode::Raise,
            ..brush
        };
        let mut out = Vec::new();
        Stroke::default().add_sample(&raise, 1024, sample(0.0, 0.1), |_| 7, &mut out);
        assert_eq!(out[0].grain, 0.0);
    }

    #[test]
    fn a_warp_stamp_takes_its_angles_from_the_world_radius() {
        let brush = BrushSettings {
            mode: Mode::Warp,
            warp_km: 100.0,
            scale_km: 250.0,
            ..BrushSettings::default()
        };
        let mut stamp = plan_of(&Heightmap::new(256, 0), 0.1, Mode::Warp).stamp;
        set_world(&mut stamp, &brush, 256, 1000.0, 9);
        assert!((stamp.strength - 0.1 * STAMP_SPACING).abs() < 1e-12);
        assert!((stamp.scale - 0.25).abs() < 1e-12);
        assert_eq!(stamp.seed, 9);

        // Another mode keeps its strength.
        let mut raise = plan_of(&Heightmap::new(256, 0), 0.1, Mode::Raise).stamp;
        set_world(&mut raise, &brush, 256, 1000.0, 9);
        assert_eq!(raise.strength, 1.0);
    }

    fn plan_of(map: &Heightmap, radius: f64, mode: Mode) -> StampPlan {
        map.stamp_plan(&Stamp {
            center: lonlat_to_dir(0.0, 0.0),
            radius,
            hardness: 0.3,
            flow: 1.0,
            mode,
            level: 0,
            strength: 1.0,
            lower: 1.0,
            talus: 0.0,
            scale: 0.0,
            seed: 0,
            motion: [0.0; 3],
            ridged: false,
            relief: 0.0,
            grain: 0.0,
            channel: vale_terrain::ChannelShape::default(),
            invert: false,
            inlet: vale_terrain::Inlet::default(),
            irregularity: 0.0,
            profile: None,
            limits: Limits::default(),
        })
    }

    #[test]
    fn smooth_stamps_cost_one_pass_each() {
        let map = Heightmap::new(256, 0);
        let start = Instant::now();
        let mut backlog = Backlog::default();
        for i in 0..FRAME_PASSES + 10 {
            let plan = plan_of(&map, 0.01, Mode::Smooth);
            backlog.push(plan, start + Duration::from_millis(i as u64));
        }
        assert_eq!(backlog.take_frame().len(), FRAME_PASSES);
        let second = backlog.take_frame();
        assert_eq!(second.len(), 10);
        assert_eq!(
            second[0].1,
            start + Duration::from_millis(FRAME_PASSES as u64)
        );

        // Half of the passes go to smooth stamps, and the other half to 32
        // times as many stamps of another mode.
        for mode in [Mode::Smooth, Mode::Flatten] {
            for _ in 0..2000 {
                backlog.push(plan_of(&map, 0.01, mode), start);
            }
            let frame = backlog.take_frame();
            let count = match mode {
                Mode::Smooth => FRAME_PASSES,
                _ => FRAME_PASSES * GROUP_STAMPS,
            };
            assert_eq!(frame.len(), count);
            backlog.clear();
        }
        for i in 0..2000 {
            let mode = if i < 24 { Mode::Smooth } else { Mode::Lower };
            backlog.push(plan_of(&map, 0.01, mode), start);
        }
        assert_eq!(backlog.take_frame().len(), 24 + 24 * GROUP_STAMPS);
    }

    #[test]
    fn the_budget_carries_the_rest_and_keeps_the_sample_times() {
        let map = Heightmap::new(256, 0);
        let start = Instant::now();
        let mut backlog = Backlog::default();
        // One frame takes 1536 small raise stamps.
        let most = FRAME_PASSES * GROUP_STAMPS;
        assert_eq!(most, 1536);
        for i in 0..most + 10 {
            backlog.push(plan(&map, 0.01), start + Duration::from_millis(i as u64));
        }
        let first = backlog.take_frame();
        assert_eq!(first.len(), most);
        assert_eq!(backlog.len(), 10);
        let second = backlog.take_frame();
        assert_eq!(second.len(), 10);
        assert_eq!(second[0].1, start + Duration::from_millis(most as u64));
        assert!(backlog.take_frame().is_empty());
    }

    #[test]
    fn the_budget_counts_texels_and_sends_one_stamp_at_least() {
        // One stamp of the largest brush covers about 9.8 million texels here.
        let map = Heightmap::new(8192, 0);
        let large = plan(&map, MAX_BRUSH_RADIUS);
        let texels = plan_texels(&large);
        assert!(texels > FRAME_TEXELS / 5 && texels < FRAME_TEXELS / 3);
        let mut backlog = Backlog::default();
        for _ in 0..8 {
            backlog.push(large.clone(), Instant::now());
        }
        let frame = backlog.take_frame();
        assert_eq!(frame.len() as u64, FRAME_TEXELS / texels);
        assert_eq!(backlog.len(), 8 - frame.len());

        // A stamp over the whole budget still goes out, alone.
        let map = Heightmap::new(32768, 0);
        let huge = plan(&map, MAX_BRUSH_RADIUS);
        assert!(plan_texels(&huge) > FRAME_TEXELS);
        let mut backlog = Backlog::default();
        backlog.push(huge.clone(), Instant::now());
        backlog.push(huge, Instant::now());
        assert_eq!(backlog.take_frame().len(), 1);
        assert_eq!(backlog.len(), 1);
    }
}
