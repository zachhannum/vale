//! The heightmap of a Vale world: a 16-bit cube map in tiles, and the brush
//! that paints it. The heightmap owns the color stops of the elevation
//! preview. Coarser levels of the map smooth the display at a small scale.
//!
//! With no features, the crate has no dependencies. It works in sphere
//! directions and texels, and it knows nothing about the screen. The `gpu`
//! feature adds a copy of the heightmap in wgpu textures, and the same brush
//! and the coarser levels as a shader.

mod abyssal;
mod area;
mod bands;
mod basin;
mod basin_evolve;
mod channel;
mod compress;
mod cube;
mod desert;
mod equirect;
mod erode;
mod flow;
#[cfg(feature = "gpu")]
mod gpu;
mod heightmap;
mod hotspot;
mod island;
mod islands;
mod lake;
mod line;
mod line_field;
mod margin;
pub mod math;
mod mountains;
mod plateau;
mod polygonize;
#[cfg(feature = "gpu")]
mod pyramid;
mod rain;
mod range;
mod realism;
mod reduce;
mod ridge;
mod route;
mod scarp;
mod scarp_profile;
mod seamount;
mod smooth;
mod swatch;
#[cfg(feature = "gpu")]
mod tiles;
mod trench;
mod zonal;

pub use abyssal::{AbyssalHills, AbyssalPlan, AbyssalStroke};
pub use bands::{
    Area, Band, Bands, MAX_BANDS, MIN_BAND, Part, RampColors, Rgb, Round, SEA_LEVEL, SERIES, Stop,
    StopLine, default_interval, sample_ramp, sea_colors,
};
pub use basin::{BASIN_DENSITY_KM, BasinCut, BasinLine, BasinSpec, basin, basin_until};
pub use channel::{
    CHANNEL_WIDTH_KM, CHANNEL_WIDTHS_KM, CURVE_FLOATS, ChannelBuffers, ChannelCurve, ChannelCut,
    ChannelLines, ChannelPlace, ChannelShape, FJORD_STRAIGHT_KM, FLOODPLAIN_KM, FLOODPLAINS_KM,
    PLAIN_AREAS_KM2, PLAIN_SLOPES, REFERENCE_AREA_KM2, WINDOW_BIN_CELLS, channel_size,
};
pub use compress::{
    COMPRESS_CURVE, COMPRESS_CURVE_RANGE, COMPRESS_FEATHER_KM, COMPRESS_FEATHER_KM_RANGE,
    COMPRESS_TARGET_M, COMPRESS_TARGET_RANGE, Compress, CompressArea,
};
pub use cube::{
    DEFAULT_ELEV_MAX, DEFAULT_ELEV_MIN, ELEV_LIMIT, ELEV_MAX_LOWEST, ELEV_MIN_HIGHEST, Elevation,
    FACES, FaceSizeValues, face_dir, face_of, face_size_values, unwarp, warp,
};
pub use desert::{
    DESERT_BURY, DESERT_BURY_RANGE, DESERT_FEATHER_KM, DESERT_FEATHER_KM_RANGE, DESERT_HEIGHT_M,
    DESERT_HEIGHT_RANGE, DESERT_SPACING_KM, DESERT_SPACING_KM_RANGE, DESERT_WIND_DEG,
    DESERT_WIND_RANGE, Desert, DesertArea, DunePattern,
};
pub use equirect::{Equirect, EquirectGrid, LonLatBounds};
pub use erode::{ErodeBrush, ErodeGrid, ErodeStep, Erosion, OuterFlow};
pub use flow::{
    CHANNEL_SCALE, ChannelMap, ChannelWindow, CoarseHeights, FLOW_REACH, FLOW_SIZE, FlowMap,
    FlowSample, RIDGE_REACH, RIVER_MIN_AREA, RIVER_MIN_CELLS, RIVER_OCTAVES, WINDOW_CELLS,
    WINDOW_MARGIN, Window, WindowHeights, channel_map, window_channels,
};
#[cfg(feature = "gpu")]
pub use gpu::{
    GROUP_STAMPS, GpuHeightmap, RIDGE_SLOTS, Readback, SEAMOUNT_SLOTS, STAMP_SLOTS, StampPipeline,
};
pub use heightmap::{
    COAST_DETAIL, COAST_EDGE, COAST_GAIN, COAST_OCTAVES, COAST_SPREAD, FJORD_DEPTH_M, FJORD_HALO,
    FJORD_HEAD, FJORD_ISLANDS, FJORD_REACH_M, FJORD_WALL, FJORD_WALL_OCTAVES, FJORD_WALL_SCALE,
    FJORD_WIDTH_KM, Heightmap, INLET_LEAST_WIDTH, INLET_REFERENCE_KM2, Inlet, InletKind, Limits,
    MAX_BRUSH_RADIUS, Mode, NOISE_OCTAVES, NOISE_RELIEF_M, RIA_DEPTH_M, RIA_REACH_M, RIA_WIDTH_KM,
    RangeMode, Stamp, StampPlan, TILE_SIZE, TexelRect, UNDO_MEMORY_LIMIT, talus_levels,
};
pub use hotspot::{
    HOTSPOT_CHAIN_AGE_MYR, HOTSPOT_CHAIN_AGE_RANGE, HOTSPOT_ERODE_RATE, HOTSPOT_ERODE_STEPS,
    HOTSPOT_HEIGHT_M, HOTSPOT_HEIGHT_RANGE, HOTSPOT_RADIUS_KM, HOTSPOT_SPACING,
    HOTSPOT_SPACING_RANGE, HOTSPOT_SPEED_MM, HOTSPOT_SPEED_RANGE, Hotspot, HotspotLine,
    HotspotPlan, HotspotWindows, IslandErosion, SWELL_REACH, erode_hotspot, erode_islands,
    hotspot_window, hotspot_windows,
};
pub use island::{
    ISLAND_FOLLOW, ISLAND_FOLLOW_RANGE, Island, IslandArea, erode_island, island_window,
};
pub use islands::{
    ISLANDS_ERODE_RATE, ISLANDS_ERODE_STEPS, ISLANDS_HEIGHT_M, ISLANDS_HEIGHT_RANGE, ISLANDS_LAND,
    ISLANDS_RADIUS_KM, ISLANDS_REACH, ISLANDS_RIDGE, IslandLine, IslandPlan, Islands,
    erode_island_chain, island_chain_windows,
};
pub use lake::LAKE_MIN_AREA;
pub use line::{LINE_SEGMENTS, LINE_SPACING, LinePlan, LineSegment, StrokeLine};
pub use margin::{
    FIELD_CELLS, FIELD_FLOATS, Margin, MarginField, MarginInputs, MarginPlan, MarginStroke,
    SHELF_DEPTH_RANGE, erode_margin, margin_window,
};
pub use plateau::{
    PLATEAU_AGE_MYR, PLATEAU_FIELD_CELLS, PLATEAU_FLOATS, PLATEAU_HEADER, PLATEAU_HEIGHT_M,
    PLATEAU_HEIGHT_RANGE, Plateau, PlateauPlan, PlateauStroke, plateau_floor, plateau_top_m,
};
pub use polygonize::{BandRings, Contours, Trace, polygonize};
#[cfg(feature = "gpu")]
pub use pyramid::{FIELD_WGSL, GpuPyramid, PyramidPipelines, pyramid_layout};
pub use rain::Rain;
pub use realism::{
    ALEUTIAN_TRENCH, ATLANTIC_RIDGE, EPR_RIDGE, HAWAII, JAPAN_SEA_MARGIN, MANIHIKI, MARIANA_ARC,
    MARIANA_REMNANT, MIN_WAVELENGTH_CELLS, PACIFIC_FLANK, Patch, Realism, Reference,
    SLOPE_BINS_DEG, US_EAST_MARGIN, WEDGE_HALF_WIDTH, realism,
};
pub use reduce::{reduced_bytes, reduced_cap, reduced_face_size, reduction_factor};
pub use ridge::{
    HILL_LENGTH_RANGE, HILL_WARP_RANGE, MAX_RIDGE_GUIDES, MAX_RIDGE_RADIUS, Ridge, RidgeLine,
    RidgePlan,
};
pub use route::{MAX_GRADE, RouteSpec, fit_route, is_water};
pub use scarp::{
    SCARP_DROP_M, SCARP_DROP_RANGE, SCARP_STEPS, SCARP_WIDTH_KM, SCARP_WIDTH_RANGE, Scarp,
    ScarpPlan, ScarpStroke,
};
pub use scarp_profile::{
    MANIHIKI_SCARP, PROFILE_HALF_KM, PROFILE_STEP_KM, SHAPE_SAMPLES, SMOOTHSTEP_10_90,
    ScarpProfile, ScarpReference, median, scarp_profile,
};
pub use seamount::{
    FABRIC_COHERENCE, PLAN_VOLCANOES, SeaFloor, SeamountPlan, SeamountStroke, Seamounts,
    VOLCANO_FLOATS, Volcano, elastic_km, sea_floor,
};
pub use smooth::{
    LocalPyramid, Pyramid, combine_sea, level_size, max_level, next_level, pyramid_bytes,
    smoothing_level,
};
pub use swatch::swatches;
#[cfg(feature = "gpu")]
pub use tiles::{GpuTiles, TILES_WGSL, tiles_layout};
pub use trench::{
    ARC_ERODE_RATE, ARC_ERODE_STEPS, FarSide, MAX_TRENCH_RADIUS, TRENCH_BEND_RANGE, TRENCH_DIP_DEG,
    TRENCH_GAP_KM_RANGE, Trench, TrenchLine, TrenchMargin, TrenchPlan, TrenchSide, arc_front_km,
    erode_trench, outer_rise_km, trench_window,
};
pub use zonal::{Zonal, level_areas, line_zonal, polygon_zonal, rects_meet};

// A worker thread makes the pipelines, and the main thread uses them.
#[cfg(feature = "gpu")]
const _: fn() = || {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<PyramidPipelines>();
    send_sync::<StampPipeline>();
};
pub use mountains::{
    MOUNTAINS_ERODE_RATE, MOUNTAINS_ERODE_STEPS, MOUNTAINS_HEIGHT_M, MOUNTAINS_HEIGHT_RANGE,
    MountainArea, MountainChanges, Mountains, erode_mountains, mountains_window,
};
pub use range::{RANGE_ERODE_RATE, RANGE_STEPS, RangeLine, RangePlan, RangeSpec, erode_range};
