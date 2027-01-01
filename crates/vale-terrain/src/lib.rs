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
mod band_edge;
mod bands;
mod basin;
mod basin_evolve;
mod basin_network;
mod channel;
mod coast;
mod compress;
mod cube;
mod equirect;
mod erode;
mod exact;
mod flow;
mod folds;
#[cfg(feature = "gpu")]
mod gpu;
mod heightmap;
mod hotspot;
mod island;
mod islands;
mod lake;
mod land;
mod line;
mod line_field;
mod margin;
pub mod math;
mod mountains;
mod par;
mod particles;
#[cfg(feature = "gpu")]
mod particles_gpu;
mod patch;
mod plateau;
mod polygonize;
#[cfg(feature = "gpu")]
mod pyramid;
mod queue;
mod rain;
mod range;
mod reduce;
mod ridge;
mod rising;
mod rock;
mod route;
mod scarp;
mod seamount;
mod smooth;
mod stamp_kind;
#[cfg(feature = "gpu")]
mod stamp_pipelines;
mod strata;
mod swatch;
#[cfg(feature = "gpu")]
mod tiles;
mod tilt;
mod trench;
mod zonal;

pub use abyssal::{AbyssalHills, AbyssalPlan, AbyssalStroke};
pub use band_edge::BandEdges;
pub use bands::{
    Area, Band, Bands, FLAT_SEA, MAX_BANDS, MIN_BAND, Part, RampColors, Rgb, Round, SEA_LEVEL,
    SERIES, Stop, StopLine, default_interval, sample_ramp, sea_colors,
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
    DEFAULT_ELEV_MAX, DEFAULT_ELEV_MIN, ELEV_LIMIT, Elevation, FACES, FaceSizeValues, RangeFault,
    face_dir, face_of, face_size_values, unwarp, warp,
};
pub use equirect::{Equirect, EquirectGrid, LonLatBounds};
pub use erode::{
    ErodeBrush, ErodeGrid, ErodeStep, Erosion, FineErosion, FinePart, OuterFlow, ParticleBrush,
};
pub use flow::{
    CHANNEL_SCALE, ChannelMap, ChannelWindow, CoarseHeights, FLOW_REACH, FLOW_SIZE, FlowMap,
    FlowSample, RIDGE_REACH, RIVER_MIN_AREA, RIVER_MIN_CELLS, RIVER_OCTAVES, WINDOW_CELLS,
    WINDOW_MARGIN, Window, WindowHeights, channel_map, window_channels,
};
pub use folds::{
    FOLDS_ASYMMETRY, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY, FOLDS_LENGTH,
    FOLDS_TAPER_LENGTH, FoldsSpec, FoldsStroke, Taper, TaperCurve,
};
#[cfg(feature = "gpu")]
pub use gpu::{GROUP_STAMPS, GpuHeightmap, RIDGE_SLOTS, Readback, SEAMOUNT_SLOTS, STAMP_SLOTS};
pub use heightmap::{
    COAST_DETAIL, COAST_GAIN, COAST_OCTAVES, CoastPreset, CoastProfile, CoastSide, FJORD_DEPTH_M,
    FJORD_REACH_M, FJORD_WIDTH_KM, Heightmap, INLET_LEAST_WIDTH, INLET_REFERENCE_KM2, Inlet,
    InletKind, Limits, MAX_BRUSH_RADIUS, Mode, NOISE_OCTAVES, NOISE_RELIEF_M, PresetSide,
    RIA_DEPTH_M, RIA_REACH_M, RIA_WIDTH_KM, RangeMode, Stamp, StampPlan, TILE_SIZE, TexelRect,
    UNDO_MEMORY_LIMIT, range_levels, talus_levels, uplift_shape,
};
pub use hotspot::{
    HOTSPOT_CHAIN_AGE_MYR, HOTSPOT_CHAIN_AGE_RANGE, HOTSPOT_ERODE_RATE, HOTSPOT_ERODE_STEPS,
    HOTSPOT_HEIGHT_M, HOTSPOT_HEIGHT_RANGE, HOTSPOT_RADIUS_KM, HOTSPOT_SPACING,
    HOTSPOT_SPACING_RANGE, HOTSPOT_SPEED_MM, HOTSPOT_SPEED_RANGE, Hotspot, HotspotLine,
    HotspotPlan, HotspotWindows, IslandErosion, SWELL_REACH, erode_hotspot, erode_islands,
    hotspot_window, hotspot_windows,
};
pub use island::{
    ISLAND_FOLLOW, ISLAND_FOLLOW_RANGE, Island, IslandArea, erode_island, island_fine_window,
    island_window, refine_island,
};
pub use islands::{
    ChainWork, ISLANDS_ERODE_RATE, ISLANDS_ERODE_STEPS, ISLANDS_HEIGHT_M, ISLANDS_HEIGHT_RANGE,
    ISLANDS_LAND, ISLANDS_RADIUS_KM, ISLANDS_REACH, ISLANDS_RIDGE, IslandLine, Islands,
};
pub use lake::LAKE_MIN_AREA;
pub use land::{
    LAND_ROUGHNESS, LAND_ROUGHNESS_RANGE, LAND_SHELF_NOISE, LAND_SHELF_NOISE_RANGE, Land,
    LandField, LandPlan, LandStroke,
};
pub use line::{LINE_SEGMENTS, LINE_SPACING, LinePlan, LineSegment, PART_TEXELS, StrokeLine};
pub use margin::{
    FIELD_CELLS, FIELD_FLOATS, Margin, MarginField, MarginInputs, MarginPlan, MarginStroke,
    SHELF_DEPTH_RANGE, erode_margin, margin_window,
};
pub use particles::{Momentum, ParticleSettings, Particles, RunWater, Water, WaterMaps};
#[cfg(feature = "gpu")]
pub use particles_gpu::GpuParticles;
pub use patch::Patch;
pub use plateau::{
    PLATEAU_AGE_MYR, PLATEAU_DRAW_TEXELS, PLATEAU_FLOATS, PLATEAU_HEADER, PLATEAU_HEIGHT_M,
    PLATEAU_HEIGHT_RANGE, PLATEAU_NODES, PLATEAU_RATE, Plateau, PlateauPlan, PlateauStroke,
    plateau_floor, plateau_top_m,
};
pub use polygonize::{BandRings, Contours, Trace, polygonize};
#[cfg(feature = "gpu")]
pub use pyramid::{FIELD_BASE_WGSL, FIELD_WGSL, GpuPyramid, PyramidPipelines, pyramid_layout};
pub use rain::Rain;
pub use reduce::{reduced_bytes, reduced_cap, reduced_face_size, reduction_factor};
pub use ridge::{
    HILL_LENGTH_RANGE, HILL_WARP_RANGE, MAX_RIDGE_GUIDES, MAX_RIDGE_RADIUS, Ridge, RidgeLine,
    RidgePlan,
};
pub use rising::{RisingSpec, RisingStroke};
pub use rock::{
    READY_ROCK_SETS, ROCK_CELLS, ROCK_LAYER_M, ROCK_LIFT_KM, ROCK_SET_LAYERS, ReadyRockSet,
    RockLayer, RockMap, RockReader, RockRule, RockSet, RockTypesFull,
};
pub use route::{MAX_GRADE, RouteSpec, fit_route, is_water};
pub use scarp::{
    SCARP_DROP_M, SCARP_DROP_RANGE, SCARP_STEPS, SCARP_WIDTH_KM, SCARP_WIDTH_RANGE, Scarp,
    ScarpPlan, ScarpStroke,
};
pub use seamount::{
    FABRIC_COHERENCE, PLAN_VOLCANOES, PenPlace, SEAMOUNT_RATE, SeaFloor, SeamountPlan,
    SeamountStroke, Seamounts, VOLCANO_FLOATS, Volcano, elastic_km, sea_floor,
};
pub use smooth::{
    LocalPyramid, Pyramid, block_mean, combine_sea, level_size, max_level, next_level,
    pyramid_bytes, smoothing_level,
};
pub use stamp_kind::StampKind;
#[cfg(feature = "gpu")]
pub use stamp_pipelines::{MakePipeline, StampPipelines};
pub use strata::{BELT_BRANCHING, BELT_ERODE_GAIN, Strata, StrataRock, StrataShape};
pub use swatch::swatches;
#[cfg(feature = "gpu")]
pub use tiles::{GpuTiles, TILES_WGSL, tiles_layout};
pub use tilt::{
    TILT_ANGLE, TILT_ANGLE_RANGE, TILT_DIRECTION, TILT_EROSION, TILT_HEIGHT_M, TILT_HEIGHT_RANGE,
    Tilt, TiltArea,
};
pub use trench::{
    ARC_ERODE_RATE, ARC_ERODE_STEPS, FarSide, MAX_TRENCH_RADIUS, TRENCH_BEND_RANGE, TRENCH_DIP_DEG,
    TRENCH_GAP_KM_RANGE, TRENCH_LINE_RADIUS, Trench, TrenchLine, TrenchMargin, TrenchPlan,
    TrenchSide, arc_front_km, erode_trench, outer_rise_km, trench_window,
};
pub use zonal::{Zonal, level_areas, line_zonal, polygon_zonal, rects_meet};

// A worker thread makes the pipelines, and the main thread uses them.
#[cfg(feature = "gpu")]
const _: fn() = || {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<PyramidPipelines>();
    send_sync::<StampPipelines>();
};
pub use mountains::{
    MOUNTAINS_ERODE_RATE, MOUNTAINS_ERODE_STEPS, MOUNTAINS_HEIGHT_M, MOUNTAINS_HEIGHT_RANGE,
    MountainArea, MountainChanges, MountainRock, MountainWater, Mountains, erode_mountains,
    mountains_window,
};
pub use range::{
    RANGE_ERODE_RATE, RANGE_STEPS, RangeLine, RangePlan, RangeSpec, erode_range, min_range_spacing,
};
