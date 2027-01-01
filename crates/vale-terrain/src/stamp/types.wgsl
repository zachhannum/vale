// A group of brush stamps on one face of the cube map. The result is the same
// as `Heightmap::stamp` for each stamp in order. `gpu.rs` fills the uniforms
// and sets the order of the passes. The source of `tiles.wgsl` comes before
// this file, and each read of a level goes through its `tile_level`.

struct Stamp {
    // The brush center on this face in texels: the whole part and the rest.
    center: vec2<i32>,
    center_rest: vec2<f32>,
    // The flat face coordinates of the brush center, and the cosine of the
    // angle of each one.
    flat: vec2<f32>,
    cos_center: vec2<f32>,
    // The texels that the stamp can change: x0, y0, x1, y1.
    rect: vec4<i32>,
    radius: f32,
    hardness: f32,
    flow: f32,
    strength: f32,
    level: f32,
    // The steepest slope that the weather mode leaves, in levels for each
    // texel step. It is a multiple of 1/16.
    talus: f32,
    // The size of the features of the noise of the warp mode, or of the
    // largest features of the noise mode, as an angle, and the seed of that
    // noise.
    scale: f32,
    seed: u32,
    // The motion of the push mode, as in `Stamp::motion`.
    motion: vec3<f32>,
    // 0 for the soft noise of the noise mode, 1 for the ridged noise, and 2
    // for the inverted ridged noise.
    ridged: u32,
    // The relief setting of the noise mode, and the levels above 0 m where
    // the noise has its full effect.
    relief: f32,
    relief_span: f32,
    octaves: u32,
    // The largest drop of the noise mode. The strength is its largest rise.
    lower: f32,
    // The axis of the grain of the noise mode, and the grain. Both are zero
    // for a stamp without grain.
    grain_axis: vec3<f32>,
    grain: f32,
    // The inlets of the coastline mode: 0 for none, 1 for rias, and 2 for
    // fjords, then the width, the depth, and the reach.
    inlet: u32,
    inlet_width: f32,
    inlet_depth: f32,
    inlet_reach: f32,
    // The `inlet_ring` of the channel lines and of the window lines.
    inlet_rings: vec2<u32>,
    // The level of 0 m for the relief of the noise mode. It can be out of
    // the range.
    relief_base: f32,
    // The irregularity of the uplift mode, and the numbers of its shape, as in
    // `FaceStamp`.
    irregularity: f32,
    uplift_long: f32,
    uplift_bend: f32,
    uplift_edge: f32,
    uplift_rise: f32,
    uplift_flat: f32,
    uplift_floor: f32,
    uplift_piece: f32,
    uplift_depth: f32,
    uplift_open: f32,
    uplift_plain: u32,
    uplift_level: u32,
    pad: u32,
    // `land.wgsl` gives the numbers of the land mode.
}

// The same number as `GROUP_STAMPS` in `gpu.rs`.
const GROUP_STAMPS = 32;

struct Group {
    face: u32,
    // The distance between two nodes of the filter of a smooth stamp, in
    // texels.
    smooth_step: u32,
    reach: i32,
    size: i32,
    count: u32,
    // The level of the sea.
    sea: u32,
    // The number of texels along one side of a face of the channel map.
    channel_size: u32,
    // 1 if the carve mode, the ridge mode, or the deposit mode has a window,
    // and 0 if not. In an erode pass, 1 if the cells of the step are the cells of a window.
    window_on: u32,
    // The first texel, the face, and the cell size of the window.
    window_origin: vec2<i32>,
    window_face: u32,
    window_cell: u32,
    // The texel of the face at the first texel of the render target.
    origin: vec2<i32>,
    // The number of cells of an erode pass along one side of a face.
    cells: u32,
    // The limits of the stamps of the group or of the erode pass. The low 16
    // bits are the floor, and the high 16 bits are the ceiling.
    limits: u32,
    // The texels of the drop texture that hold the drops of an erode pass:
    // x0, y0, x1, y1. The drop of each other cell is 0.
    drop_rect: vec4<i32>,
    // The number of bins along one side of a face of the channel lines, of
    // the window lines, and of the lines of an erode step. 0 is no lines.
    lines_side: u32,
    window_bins: u32,
    erode_side: u32,
    // The angle of one texel step, in radians.
    texel: f32,
    // The width of a channel at its reference area, that area, and the width
    // of a floodplain, as in `ChannelShape`.
    channel: vec4<f32>,
    // The lowest and the highest elevation of the heightmap in meters, for
    // the land, margin, plateau, hotspot, and trench passes. A trench pass
    // gets the lowest level of land and the highest level of the sea after the
    // stroke in the other two, and the other passes get 0.
    elevation: vec4<f32>,
    // The first curve and the first index number of the straightened lines
    // in the buffers of the channel lines, then in those of the window lines.
    straight: vec4<u32>,
    // The place of the table of the inlet curves of the bins of the pass in
    // `window_index`, for the channel lines and the window lines, and then of
    // the table of the shore tiles.
    inlet_tables: vec4<u32>,
    // The first node of the filter that a smooth stamp reads, then the taps
    // of the filter on the nodes.
    smooth_nodes: vec2<i32>,
    smooth_taps: i32,
    // The variance of the filter on the nodes, in squared steps.
    smooth_variance: f32,
    // The largest distance of the shore field of a coastline pass, in radians.
    // The other three are 0.
    shore: vec4<f32>,
    stamps: array<Stamp, GROUP_STAMPS>,
}

const PI_4 = 0.7853981633974483;

// The numbers of the coast and of the inlets in `heightmap/noise.rs`, with the
// same names.
const COAST_GAIN = 0.65;
const COAST_SPAN = 2.2;
const COAST_WARP_SCALE = 0.7;
const COAST_WARP = 0.35;
const COAST_CALM_SCALE = 2.5;
const COAST_CALM = 0.25;
const COAST_WARP_SALT = 0x1b873593u;
const COAST_CALM_SALT = 0x3c6ef372u;
const INLET_EDGE = 2.8;
const INLET_CORE = vec2<f32>(0.15, 0.5);
const INLET_PAST = 2.0;
const INLET_GAP = 0.5;
const INLET_WALL_OCTAVES = 7u;
const INLET_WALL_SPAN = 2.0;
const INLET_WALL_SCALE = 2.0;
const INLET_SIZE = 1.6;
const INLET_VARY = 0.9;
const INLET_BASE = -0.1;
const INLET_LONGEST = 1.6;
const INLET_FULL = 0.15;
const INLET_WALL_SALT = 0x5f3ac71du;
// `INLET_REFERENCE_KM2` over `REFERENCE_AREA_KM2`, and `INLET_LEAST_WIDTH`.
const INLET_REFERENCE = 0.1;
const INLET_LEAST_WIDTH = 0.3;
const FJORD = 2u;
// The head, the wall, and the floor of an `InletShape`.
const RIA_SHAPE = vec3<f32>(0.3, 0.8, 0.35);
const FJORD_SHAPE = vec3<f32>(0.15, 0.7, 0.6);
// The relief and the rise of an `InletShape`.
const RIA_RELIEF = vec2<f32>(0.5, 2.0);
const FJORD_RELIEF = vec2<f32>(0.45, 1.5);
// The same numbers as those of `coast_islands` in `heightmap/noise.rs`.
const ISLAND_BELT = 4.0;
const SKERRY_SCALE = 1.2;
const STRAIT_SCALE = 2.2;
const ISLAND_PATCH_SCALE = 8.0;
const ISLAND_PATCH = vec2<f32>(-0.55, -0.1);
const SKERRY_LEAST = -0.19;
const SKERRY_FADE = 0.28;
const SKERRY_PATCH = 0.3;
const SKERRY_HEIGHT = 0.8;
const STRAIT_WIDTH = 0.22;
const STRAIT_SEA = 0.55;
const STRAIT_FULL = 0.04;
const SKERRY_OCTAVES = 6u;
const STRAIT_OCTAVES = 4u;
const SKERRY_SALT = 0x2c91b6e3u;
const STRAIT_SALTS = vec2<u32>(0x71d40f59u, 0x18abe327u);
const ISLAND_PATCH_SALT = 0x4be6529du;
// The same numbers as `NO_TABLE` and `NO_SHORE` in `gpu.rs`.
const NO_TABLE = 0xffffffffu;
const NO_SHORE = 0xffffffffu;
// The same numbers as `STEPS` and `SLOPE_PARTS` in `heightmap/shore.rs`.
const SHORE_STEPS = 32767.0;
const SLOPE_PARTS = 16.0;
// The same number as `PROFILE_PARTS` in `heightmap/shore.rs`.
const PROFILE_PARTS = 64u;
// The first number of the profile and that of the slots in a `shore_table`.
const SHORE_PROFILE = 5u;
const SHORE_SLOTS = 7u + 2u * (PROFILE_PARTS + 1u);
const PROFILE_NOISE = 0.3;
const PROFILE_FADE = 0.6;
const PROFILE_FREE = 0.3;

// The same number as `WARP_MARGIN` in `heightmap/noise.rs`.
const WARP_MARGIN = 3.0;

@group(0) @binding(0) var<uniform> group: Group;
// The channel map of all faces. The third byte of a texel is the distance to
// the river with the deepest valley there, in channel texels, times 32. The
// fourth byte is the size of that river, or 0 if no river is near.
@group(0) @binding(1) var channels: texture_2d_array<u32>;
// The channel texels of the window, with the same bytes.
@group(0) @binding(2) var window_channels: texture_2d<u32>;
// The drops (r) and the rises (g) of an erode step on the cells of all faces.
// A face has one more cell at each side, from the faces that are there.
@group(0) @binding(3) var drops: texture_2d_array<u32>;
// The levels that the deposit mode fills the ground to, on the cells of all
// faces. A cell is 2 channel texels wide.
@group(0) @binding(5) var fills: texture_2d_array<u32>;
// The same levels on the cells of the window.
@group(0) @binding(6) var window_fills: texture_2d<u32>;

// The nodes that a pass of a smooth stamp reads: the fine means, the means,
// or the filtered means. Each texel has the bits of a 32-bit float.
@group(2) @binding(0) var smooth_levels: texture_2d<u32>;

// The curve of one river node, as in `ChannelLines::to_gpu`.
struct Curve {
    p0: vec4<f32>,
    p1: vec4<f32>,
    p2: vec4<f32>,
    levels: vec4<f32>,
    areas: vec4<f32>,
    plains: vec4<f32>,
}

// The curves and the bin index of the channel lines, of the window lines,
// and of the lines of an erode step. An index holds the number of bin starts,
// then the starts, and then the curve of each item.
@group(0) @binding(8) var<storage, read> curves: array<Curve>;
@group(0) @binding(9) var<storage, read> curve_index: array<u32>;
@group(0) @binding(10) var<storage, read> window_curves: array<Curve>;
@group(0) @binding(11) var<storage, read> window_index: array<u32>;
@group(0) @binding(12) var<storage, read> erode_curves: array<Curve>;
// A step on a window has no lines. Then this has a number for each cell of
// `drop_rect`, row by row: the drop in the low 16 bits and the rise in the
// high ones.
@group(0) @binding(13) var<storage, read> erode_index: array<u32>;

// One piece of the line of an ocean ridge. The numbers are those of
// `RidgeSegment::to_f32`.
struct RidgeSegment {
    n: vec3<f32>,
    // The distance along the line at the start of the piece, from the place
    // of the cell.
    rest: f32,
    m0: vec3<f32>,
    len: f32,
    m1: vec3<f32>,
    q0: f32,
    q1: f32,
    // 1 for a round cap at the start, plus 2 for a round cap at the end.
    caps: f32,
    cell: f32,
    unused: f32,
}

// The same number as `RIDGE_SEGMENTS` in `ridge.rs`.
const RIDGE_SEGMENTS = 128;

// One drawn fracture zone of an ocean ridge, as `GuideUniforms` in `gpu.rs`.
struct RidgeGuide {
    // The boundary of the guide, and its place at the crest from `j`
    // segment lengths.
    j: i32,
    rest: f32,
    // The part of the group shift of the group of the guide.
    part: f32,
    unused: f32,
    // The moves of `Guide::m`: the left side, then the right side.
    samples: array<vec4<f32>, 16>,
}

// The numbers of `ridge.rs`.
const MAX_RIDGE_GUIDES = 16;
const GUIDE_SAMPLES = 32;
const GUIDE_GROUP = 268435456;
const GUIDE_JOINS = 8;

// The settings and the segments of a ridge pass, with the numbers of
// `RidgePlan::level` that are the same for each texel. The numbers are those
// of `RidgeUniforms` in `gpu.rs`.
struct RidgeLine {
    radius: f32,
    // The mean length of a crest segment.
    segment: f32,
    // The texel step at the center of a face, and the sine of the reach.
    texel: f32,
    sin_reach: f32,
    crest: f32,
    world_km: f32,
    spread: f32,
    offset: f32,
    seed: u32,
    count: u32,
    group: i32,
    level: f32,
    // The length of the line: the number of a multiple of the segment
    // length, and the distance from that multiple.
    length: vec2<f32>,
    round: f32,
    top: f32,
    foot: f32,
    mean: f32,
    magma: f32,
    spacing: f32,
    hill_height: f32,
    hill_scale: f32,
    hill_mean: f32,
    half_texel: f32,
    turn_cell: f32,
    blend: f32,
    valley: f32,
    high: f32,
    valley_part: f32,
    flat_floor: f32,
    band_km: f32,
    segment_depth: f32,
    // The numbers of a range pass: the height, the ridge spacing, the piece
    // length, and the tilt of a crest. A range pass has the piece length as
    // `segment`.
    range_height: f32,
    range_spacing: f32,
    range_piece: f32,
    range_tilt: f32,
    // The fit factor of the abyssal hills.
    fit: f32,
    lift: f32,
    texture_height: f32,
    // The length of `segment` in kilometers.
    segment_km: f32,
    // The number of guides, and the number of seeded transform faults that
    // they make plain offsets.
    guide_count: u32,
    excluded_count: u32,
    // The Length and Warp settings of the abyssal hills: one over the
    // length, and the warp.
    hill_short: f32,
    hill_warp: f32,
    // The uniformity of a range pass.
    range_even: f32,
    unused_a: f32,
    unused_b: f32,
    unused_c: f32,
    segments: array<RidgeSegment, RIDGE_SEGMENTS>,
    // The guides, in the order of their boundaries.
    guides: array<RidgeGuide, MAX_RIDGE_GUIDES>,
    excluded: array<vec4<i32>, 16>,
}

@group(0) @binding(7) var<uniform> ridge: RidgeLine;

// The volcanoes of a seamount pass, `VOLCANO_FLOATS` numbers for each, as
// in `SeamountPlan::floats`. `group.count` is the number of volcanoes.
@group(0) @binding(14) var<storage, read> volcanoes: array<f32>;

// The same number as `WINDOW_MARGIN` in `flow.rs`.
const WINDOW_MARGIN = 8.0;

