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
}

// The same number as `GROUP_STAMPS` in `gpu.rs`.
const GROUP_STAMPS = 32;

struct Group {
    face: u32,
    mode: u32,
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
    // the margin, plateau, hotspot, and trench passes. A trench pass gets
    // the lowest level of land and the highest level of the sea after the
    // stroke in the other two, and the other passes get 0.
    elevation: vec4<f32>,
    // The first curve and the first index number of the straightened lines
    // in the buffers of the channel lines, then in those of the window lines.
    straight: vec4<u32>,
    // The place of the table of the inlet curves of the bins of the pass in
    // `window_index`, for the channel lines and the window lines.
    inlet_tables: vec4<u32>,
    stamps: array<Stamp, GROUP_STAMPS>,
}

const PI_4 = 0.7853981633974483;

const RAISE = 0u;
const LOWER = 1u;
const SMOOTH = 2u;
const CARVE = 4u;
// A pass of this mode has no stamps. It applies one step of the erode brush,
// as `Heightmap::erode` does.
const ERODE = 5u;
const WEATHER = 6u;
const WARP = 7u;
const RIDGE = 8u;
const DEPOSIT = 9u;
// A pass of this mode has no stamps. It lays the ocean ridge of `ridge`, as
// `Heightmap::ridge` does.
const OCEAN_RIDGE = 10u;
// The mode of a range pass.
const RANGE = 11u;
const PUSH = 12u;
const NOISE = 13u;
const TERRACE = 14u;
const SHAPE = 15u;
// The start set of the tiles holds the levels from the start of the stroke.
const PAINT = 16u;
const COASTLINE = 24u;
// The same numbers as `COAST_SPREAD` and `COAST_EDGE` in `heightmap.rs`.
const COAST_SPREAD = 2.0;
const COAST_EDGE = 1.0;
// The same number as `COAST_GAIN` in `heightmap.rs`.
const COAST_GAIN = 0.65;
// `INLET_REFERENCE_KM2` over `REFERENCE_AREA_KM2`, and `INLET_LEAST_WIDTH`.
const INLET_REFERENCE = 0.1;
const INLET_LEAST_WIDTH = 0.3;
const FJORD = 2u;
// The same number as `NO_TABLE` in `gpu.rs`.
const NO_TABLE = 0xffffffffu;
// The same numbers as `FJORD_HEAD`, `FJORD_WALL`, `FJORD_WALL_OCTAVES`,
// `FJORD_WALL_SCALE`, `FJORD_WALL_SALT`, `FJORD_HALO`, and `FJORD_ISLANDS`.
const FJORD_HEAD = 0.15;
const FJORD_WALL = 0.45;
const FJORD_WALL_OCTAVES = 4u;
const FJORD_WALL_SCALE = 2.0;
const FJORD_WALL_SALT = 0x5f3ac71du;
const FJORD_HALO = 3.0;
const FJORD_ISLANDS = 3.0;
const SEAMOUNTS = 17u;
const ABYSSAL = 18u;
const MARGIN = 19u;
const HOTSPOT = 20u;
// The mode of a trench pass.
const TRENCH = 22u;
const SCARP = 23u;

// The same number as `WARP_MARGIN` in `heightmap.rs`.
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
// The drops and the rises of an erode step on the cells of a window.
@group(0) @binding(4) var window_drops: texture_2d<u32>;
// The levels that the deposit mode fills the ground to, on the cells of all
// faces. A cell is 2 channel texels wide.
@group(0) @binding(5) var fills: texture_2d_array<u32>;
// The same levels on the cells of the window.
@group(0) @binding(6) var window_fills: texture_2d<u32>;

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

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 4.0 - 1.0;
    return vec4<f32>(p, 0.0, 1.0);
}

// The flat coordinate of a texel index that can be past the face edge.
fn flat_of(i: i32) -> f32 {
    let s = clamp((f32(i) + 0.5) / f32(group.size) * 2.0 - 1.0, -1.99, 1.99);
    if abs(s) <= 1.0 {
        return tan_series(s * PI_4);
    }
    // Past the edge, the tangent is one over the tangent of the angle from
    // the far end of the range.
    return sign(s) / tan_series((2.0 - abs(s)) * PI_4);
}

// The direction of a texel of a face, not as a unit vector. The texel can be
// past the face edge.
fn texel_dir(face: u32, p: vec2<i32>) -> vec3<f32> {
    let axis = face / 2u;
    var d: vec3<f32>;
    d[axis] = 1.0 - 2.0 * f32(face % 2u);
    d[(axis + 1u) % 3u] = flat_of(p.x);
    d[(axis + 2u) % 3u] = flat_of(p.y);
    return d;
}

// The level of a texel past the face edge. The texel grid continues past the
// edge, and the read gets the nearest texel of the face that is there.
fn level_past_edge(p: vec2<i32>) -> u32 {
    let d = texel_dir(group.face, p);
    let size = abs(d);
    var to = 2u;
    if size.x >= size.y && size.x >= size.z {
        to = 0u;
    } else if size.y >= size.z {
        to = 1u;
    }
    let flat = vec2<f32>(d[(to + 1u) % 3u], d[(to + 2u) % 3u]) / size[to];
    let warp = vec2<f32>(atan_unit(flat.x), atan_unit(flat.y)) / PI_4;
    let texel = floor((warp + 1.0) * 0.5 * f32(group.size));
    let at = clamp(vec2<i32>(texel), vec2<i32>(0), vec2<i32>(group.size - 1));
    var face = 2 * i32(to);
    if d[to] < 0.0 {
        face += 1;
    }
    return tile_level(face, at);
}

fn level_before(p: vec2<i32>) -> f32 {
    if all(p >= vec2<i32>(0)) && all(p < vec2<i32>(group.size)) {
        return f32(tile_level(i32(group.face), p));
    }
    return f32(level_past_edge(p));
}

// The builtin functions of a driver can be wrong in the fifth digit. The
// weight of the brush needs the seventh digit, so these series replace them.

// The sine of an angle of less than 1 radian.
fn sin_series(x: vec2<f32>) -> vec2<f32> {
    let q = x * x;
    return x * (1.0 + q * (-1.0 / 6.0 + q * (1.0 / 120.0 + q * (-1.0 / 5040.0
        + q * (1.0 / 362880.0 + q * (-1.0 / 39916800.0))))));
}

// The cosine of an angle of less than 1 radian.
fn cos_series(x: vec2<f32>) -> vec2<f32> {
    let q = x * x;
    return 1.0 + q * (-1.0 / 2.0 + q * (1.0 / 24.0 + q * (-1.0 / 720.0
        + q * (1.0 / 40320.0 + q * (-1.0 / 3628800.0 + q * (1.0 / 479001600.0))))));
}

// The largest tangent that `atan_series` takes. Its angle is more than the
// largest brush radius.
const MAX_TANGENT = 0.35;

fn atan_series(t: f32) -> f32 {
    let q = t * t;
    return t * (1.0 + q * (-1.0 / 3.0 + q * (1.0 / 5.0 + q * (-1.0 / 7.0
        + q * (1.0 / 9.0 + q * (-1.0 / 11.0 + q * (1.0 / 13.0)))))));
}

// The tangent of an angle from -PI / 4 to PI / 4.
fn tan_series(x: f32) -> f32 {
    let pair = vec2<f32>(x);
    return sin_series(pair).x / cos_series(pair).x;
}

// The arc tangent of a number from -1 to 1. Each step halves the angle.
fn atan_unit(t: f32) -> f32 {
    let half = t / (1.0 + sqrt(1.0 + t * t));
    let quarter = half / (1.0 + sqrt(1.0 + half * half));
    return 4.0 * atan_series(quarter);
}

// The pair of a channel texel that the ridge mode reads: the nearest river.
fn pair_of(texel: vec4<u32>) -> vec2<f32> {
    return vec2<f32>(texel.rg);
}

// The distance from a texel to the river of its pair, in channel texels, and
// the size of that river. The steps are those of `ChannelMap::valley` and
// `ChannelMap::ridge`.
fn river_at(at: vec2<i32>) -> vec2<f32> {
    let size = f32(group.channel_size);
    let c = (vec2<f32>(at) + 0.5) * size / f32(group.size) - 0.5;
    let whole = floor(c);
    let t = c - whole;
    let last = vec2<i32>(i32(group.channel_size) - 1);
    let p0 = clamp(vec2<i32>(whole), vec2<i32>(0), last);
    let p1 = clamp(vec2<i32>(whole) + 1, vec2<i32>(0), last);
    let face = i32(group.face);
    let a = pair_of(textureLoad(channels, p0, face, 0));
    let b = pair_of(textureLoad(channels, vec2<i32>(p1.x, p0.y), face, 0));
    let c0 = pair_of(textureLoad(channels, vec2<i32>(p0.x, p1.y), face, 0));
    let d = pair_of(textureLoad(channels, p1, face, 0));
    // The products are exact when both sizes are powers of two. The builtin
    // `mix` can use other steps.
    let top = a * (1.0 - t.x) + b * t.x;
    let bottom = c0 * (1.0 - t.x) + d * t.x;
    let both = top * (1.0 - t.y) + bottom * t.y;
    return vec2<f32>(both.x / 32.0, both.y);
}

// The arc tangent of each number.
fn atan_any(t: f32) -> f32 {
    if abs(t) <= 1.0 {
        return atan_unit(t);
    }
    return sign(t) * (2.0 * PI_4 - atan_unit(1.0 / abs(t)));
}

// The place of a texel in the window, in cells. The center of the first cell
// is at 0.5. The third number is 1 if the texel has a place, and 0 if it is
// too far from the face of the window. The steps are those of `Window::place`.
fn window_place(at: vec2<i32>) -> vec3<f32> {
    let cell = f32(group.window_cell);
    if group.face == group.window_face {
        // The difference of the whole numbers is exact.
        return vec3<f32>((vec2<f32>(at - group.window_origin) + 0.5) / cell, 1.0);
    }
    // The direction of the texel, then its place on the face of the window.
    // The texel grid of that face continues past its edges.
    let d = texel_dir(group.face, at);
    let to = group.window_face / 2u;
    let depth = d[to] * (1.0 - 2.0 * f32(group.window_face % 2u));
    if depth <= 0.2 * length(d) {
        return vec3<f32>(0.0);
    }
    let flat = vec2<f32>(d[(to + 1u) % 3u], d[(to + 2u) % 3u]) / depth;
    let warp = vec2<f32>(atan_any(flat.x), atan_any(flat.y)) / PI_4;
    let texel = (warp + 1.0) * 0.5 * f32(group.size);
    return vec3<f32>((texel - vec2<f32>(group.window_origin)) / cell, 1.0);
}

// The place of a texel in the window, in channel texels of the window. The
// third number is 1 if the window covers the texel, and 0 if not. The steps
// are those of `Window::channel_of_texel`, `Window::channel_of_dir`, and
// `Window::covers`.
fn window_channel_at(at: vec2<i32>) -> vec3<f32> {
    if group.window_on == 0u {
        return vec3<f32>(0.0);
    }
    let place = window_place(at);
    if place.z == 0.0 {
        return vec3<f32>(0.0);
    }
    // A cell is 2 channel texels wide.
    let c = place.xy * 2.0 - 0.5;
    let last = f32(textureDimensions(window_channels).x) - 1.0 - WINDOW_MARGIN;
    if any(c < vec2<f32>(WINDOW_MARGIN)) || any(c > vec2<f32>(last)) {
        return vec3<f32>(0.0);
    }
    return vec3<f32>(c, 1.0);
}

// The distance from a texel to the river of its pair in the window, in
// channel texels of the window, and the size of that river from 0 to 255.
// The third number is 1 if the window covers the texel, and 0 if not. The
// steps are those of `ChannelWindow::valley` and `ChannelWindow::ridge`.
fn window_river_at(at: vec2<i32>) -> vec3<f32> {
    let place = window_channel_at(at);
    if place.z == 0.0 {
        return vec3<f32>(0.0);
    }
    let c = place.xy;
    let whole = floor(c);
    let t = c - whole;
    let p0 = vec2<i32>(whole);
    let p1 = p0 + 1;
    let a = pair_of(textureLoad(window_channels, p0, 0));
    let b = pair_of(textureLoad(window_channels, vec2<i32>(p1.x, p0.y), 0));
    let c0 = pair_of(textureLoad(window_channels, vec2<i32>(p0.x, p1.y), 0));
    let d = pair_of(textureLoad(window_channels, p1, 0));
    let top = a * (1.0 - t.x) + b * t.x;
    let bottom = c0 * (1.0 - t.x) + d * t.x;
    let both = top * (1.0 - t.y) + bottom * t.y;
    return vec3<f32>(both.x / 32.0, both.y, 1.0);
}

// The blend of 4 fill levels as a whole number. The steps are those of
// `fill_at` in `flow.rs`.
fn fill_blend(a: f32, b: f32, c: f32, d: f32, t: vec2<f32>) -> f32 {
    let top = a * (1.0 - t.x) + b * t.x;
    let bottom = c * (1.0 - t.x) + d * t.x;
    return floor(top * (1.0 - t.y) + bottom * t.y + 0.5);
}

// The fill level at a texel, from the cells of the face. The steps are those
// of `ChannelMap::fill_level`.
fn fill_at(at: vec2<i32>) -> f32 {
    let cells = i32(textureDimensions(fills).x);
    let c = (vec2<f32>(at) + 0.5) * f32(cells) / f32(group.size) - 0.5;
    let whole = floor(c);
    let last = vec2<i32>(cells - 1);
    let p0 = clamp(vec2<i32>(whole), vec2<i32>(0), last);
    let p1 = clamp(vec2<i32>(whole) + 1, vec2<i32>(0), last);
    let face = i32(group.face);
    return fill_blend(
        f32(textureLoad(fills, p0, face, 0).r),
        f32(textureLoad(fills, vec2<i32>(p1.x, p0.y), face, 0).r),
        f32(textureLoad(fills, vec2<i32>(p0.x, p1.y), face, 0).r),
        f32(textureLoad(fills, p1, face, 0).r),
        c - whole,
    );
}

// The fill level at a texel, from the cells of the window. The second number
// is 1 if the window covers the texel, and 0 if not. The steps are those of
// `ChannelWindow::fill_level`.
fn window_fill_at(at: vec2<i32>) -> vec2<f32> {
    let place = window_channel_at(at);
    if place.z == 0.0 {
        return vec2<f32>(0.0);
    }
    let c = place.xy / 2.0 - 0.25;
    let whole = floor(c);
    let last = vec2<i32>(textureDimensions(window_fills)) - 1;
    let p0 = clamp(vec2<i32>(whole), vec2<i32>(0), last);
    let p1 = clamp(vec2<i32>(whole) + 1, vec2<i32>(0), last);
    let level = fill_blend(
        f32(textureLoad(window_fills, p0, 0).r),
        f32(textureLoad(window_fills, vec2<i32>(p1.x, p0.y), 0).r),
        f32(textureLoad(window_fills, vec2<i32>(p0.x, p1.y), 0).r),
        f32(textureLoad(window_fills, p1, 0).r),
        c - whole,
    );
    return vec2<f32>(level, 1.0);
}

// The drop and the rise of a cell of an erode pass. The cell can be one place
// past the end of the grid.
fn cell_drop(cell: vec2<i32>) -> vec2<f32> {
    if group.window_on == 0u {
        let p = cell + 1;
        if any(p < group.drop_rect.xy) || any(p >= group.drop_rect.zw) {
            return vec2<f32>(0.0);
        }
        return vec2<f32>(textureLoad(drops, p, i32(group.face), 0).rg);
    }
    if any(cell < group.drop_rect.xy) || any(cell >= group.drop_rect.zw) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(textureLoad(window_drops, cell, 0).rg);
}

// The drop and the rise of an erode pass at a texel, in levels, without the
// channels. The steps are those of `ErodeStep::change_at`.
fn drop_at(at: vec2<i32>) -> vec2<f32> {
    var c: vec2<f32>;
    if group.window_on == 0u {
        c = (vec2<f32>(at) + 0.5) * f32(group.cells) / f32(group.size) - 0.5;
    } else {
        let place = window_place(at);
        if place.z == 0.0 {
            return vec2<f32>(0.0);
        }
        c = place.xy - 0.5;
    }
    var wide = group.cells < u32(group.size);
    if group.window_on != 0u {
        wide = group.window_cell > 1u;
    }
    if !wide {
        let whole = floor(c);
        let t = c - whole;
        let p = vec2<i32>(whole);
        let top = cell_drop(p) * (1.0 - t.x) + cell_drop(p + vec2<i32>(1, 0)) * t.x;
        let bottom = cell_drop(p + vec2<i32>(0, 1)) * (1.0 - t.x) + cell_drop(p + 1) * t.x;
        return top * (1.0 - t.y) + bottom * t.y;
    }
    // The weights of a quadratic B-spline on the 9 cells around the texel.
    let whole = floor(c + 0.5);
    let t = c - whole;
    let p = vec2<i32>(whole);
    let wx = array<f32, 3>(0.5 * (0.5 - t.x) * (0.5 - t.x), 0.75 - t.x * t.x, 0.5 * (0.5 + t.x) * (0.5 + t.x));
    let wy = array<f32, 3>(0.5 * (0.5 - t.y) * (0.5 - t.y), 0.75 - t.y * t.y, 0.5 * (0.5 + t.y) * (0.5 + t.y));
    var drop = vec2<f32>(0.0);
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            drop += wx[i] * wy[j] * cell_drop(p + vec2<i32>(i - 1, j - 1));
        }
    }
    return drop;
}

// The same numbers as in `channel.rs` and `flow.rs`.
const RIVER_MIN_AREA = 5.0e-4;
const RIVER_OCTAVES = 12.0;
const WINDOW_BIN_CELLS = 4.0;

const LINES = 0u;
const WINDOW_LINES = 1u;
const ERODE_LINES = 2u;
// The straightened lines after the channel lines and the window lines.
const STRAIGHT_LINES = 3u;
const STRAIGHT_WINDOW_LINES = 4u;

fn index_of(source: u32, i: u32) -> u32 {
    switch source {
        case LINES {
            return curve_index[i];
        }
        case WINDOW_LINES {
            return window_index[i];
        }
        case STRAIGHT_LINES {
            return curve_index[group.straight.y + i];
        }
        case STRAIGHT_WINDOW_LINES {
            return window_index[group.straight.w + i];
        }
        default {
            return erode_index[i];
        }
    }
}

fn curve_of(source: u32, k: u32) -> Curve {
    switch source {
        case LINES {
            return curves[k];
        }
        case WINDOW_LINES {
            return window_curves[k];
        }
        case STRAIGHT_LINES {
            return curves[group.straight.x + k];
        }
        case STRAIGHT_WINDOW_LINES {
            return window_curves[group.straight.z + k];
        }
        default {
            return erode_curves[k];
        }
    }
}

// The distance from `p` to one straight piece from `a` to `b`, and the
// place along it from 0 to 1.
fn to_piece(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>) -> vec2<f32> {
    let e = b - a;
    let pa = p - a;
    let ee = dot(e, e);
    var t = 0.0;
    if ee > 0.0 {
        t = clamp(dot(pa, e) / ee, 0.0, 1.0);
    }
    return vec2<f32>(length(pa - e * t), t);
}

// The place beside a curve: the distance, the level, the area, and the plain
// part. The steps are those of `ChannelCurve::nearest`.
fn nearest(c: Curve, p: vec3<f32>) -> vec4<f32> {
    let first = to_piece(p, c.p0.xyz, c.p1.xyz);
    let second = to_piece(p, c.p1.xyz, c.p2.xyz);
    if second.x < first.x {
        let t = second.y;
        return vec4<f32>(
            second.x,
            c.levels.y + (c.levels.z - c.levels.y) * t,
            c.areas.y + (c.areas.z - c.areas.y) * t,
            c.plains.y + (c.plains.z - c.plains.y) * t,
        );
    }
    let t = first.y;
    return vec4<f32>(
        first.x,
        c.levels.x + (c.levels.y - c.levels.x) * t,
        c.areas.x + (c.areas.y - c.areas.x) * t,
        c.plains.x + (c.plains.y - c.plains.x) * t,
    );
}

// The steps of `channel_size` in `channel.rs`.
fn channel_size(area: f32) -> f32 {
    let octaves = log2(max(area, 1e-30) / RIVER_MIN_AREA) / RIVER_OCTAVES;
    return 0.25 + 0.75 * clamp(octaves, 0.0, 1.0);
}

// The half-width of the bed of a channel, as in `ChannelCut::half_width`.
fn half_width(area: f32) -> f32 {
    let width = group.channel.x * sqrt(max(area, 0.0) / group.channel.y);
    return max(0.5 * width, 0.5 * group.texel);
}

fn toward(old: f32, goal: f32, most: f32) -> f32 {
    if old > goal {
        return old - min(old - goal, max(most, 0.0));
    }
    return old;
}

// The level of a texel at `old` after the cut of the curves of one bin. The
// steps are those of `ChannelLines::lowered`.
fn lowered(source: u32, bin: u32, p: vec3<f32>, old: f32, rate: f32, depth: f32) -> f32 {
    let count = index_of(source, 0u);
    let first = index_of(source, 1u + bin);
    let last = index_of(source, 2u + bin);
    var low = old;
    var plain_distance = 1e30;
    var plain = vec2<f32>(0.0);
    var has_plain = false;
    for (var i = first; i < last; i++) {
        let q = nearest(curve_of(source, index_of(source, 1u + count + i)), p);
        let size = channel_size(q.z);
        let half = half_width(q.z);
        let edge = half + 0.5 * q.w * group.channel.z;
        let weight = 1.0 - clamp((q.x - half) / group.texel, 0.0, 1.0);
        let goal = q.y - depth * size * weight;
        low = min(low, toward(old, goal, rate * size * weight));
        var plain_weight = 0.0;
        if edge > half {
            plain_weight = clamp((edge + group.texel - q.x) / group.texel, 0.0, 1.0);
        }
        if q.x < plain_distance && plain_weight > 0.0 {
            plain_distance = q.x;
            plain = vec2<f32>(q.y, rate * size * plain_weight);
            has_plain = true;
        }
    }
    if has_plain {
        low = min(low, toward(old, plain.x, plain.y));
    }
    return low;
}

// The floor, the weight, and the halo of the inlets at a texel so far, and
// the noise of the walls of the fjords once a fjord reaches the texel.
struct InletCut {
    floor: f32,
    most: f32,
    halo: f32,
    wall: f32,
    has_wall: bool,
}

// Adds the inlet of one curve to `cut`, as in `coast_target`.
fn inlet_of(c: Curve, p: vec3<f32>, start: f32, stamp: Stamp, cut: ptr<function, InletCut>) {
    let q = nearest(c, p);
    let sea = f32(group.sea);
    let reference = group.channel.y * INLET_REFERENCE;
    let size = channel_size(q.z);
    let grow = max(sqrt(sqrt(max(q.z, 0.0) / reference)), INLET_LEAST_WIDTH);
    var width = max(stamp.inlet_width * grow, group.texel);
    let k = 1.0 - smooth_between(0.0, max(stamp.inlet_reach * size, 1.0), q.y - sea);
    var bottom: f32;
    var weight: f32;
    if stamp.inlet == FJORD {
        if k <= 0.0 {
            return;
        }
        width *= FJORD_HEAD + (1.0 - FJORD_HEAD) * sqrt(k);
        (*cut).halo = max((*cut).halo, k * (1.0 - smooth_between(0.0, FJORD_HALO * width, q.x)));
        if q.x >= (1.0 + FJORD_WALL) * width {
            return;
        }
        if !(*cut).has_wall {
            var noise = stamp;
            noise.scale = FJORD_WALL_SCALE * stamp.inlet_width;
            noise.seed = stamp.seed ^ FJORD_WALL_SALT;
            noise.octaves = FJORD_WALL_OCTAVES;
            noise.ridged = 0u;
            noise.grain = 0.0;
            (*cut).wall = fractal_with(p, noise, COAST_GAIN);
            (*cut).has_wall = true;
        }
        let d = q.x + FJORD_WALL * width * (*cut).wall;
        let across = 1.0 - smooth_between(0.6 * width, width, d);
        bottom = q.y - (q.y - sea + stamp.inlet_depth * size) * k;
        weight = across * min(2.0 * k, 1.0);
    } else {
        let t = min(q.x / width, 1.0);
        let across = (1.0 - t * t) * (1.0 - t * t);
        bottom = sea - stamp.inlet_depth * size;
        weight = across * k;
    }
    (*cut).floor = min((*cut).floor, start - max(start - bottom, 0.0) * weight);
    (*cut).most = max((*cut).most, weight);
}

// The floor, the weight, and the halo of the inlets of the curves near the
// bin of a texel, from the level at the start of the stroke. The steps are
// those of `coast_target`.
fn inlet_cut(lines: u32, bin: u32, p: vec3<f32>, start: f32, stamp: Stamp) -> vec3<f32> {
    // The fjords follow the straightened lines.
    var source = lines;
    if stamp.inlet == FJORD {
        source = select(STRAIGHT_LINES, STRAIGHT_WINDOW_LINES, lines == WINDOW_LINES);
    }
    var side = i32(group.lines_side);
    var ring = i32(stamp.inlet_rings.x);
    var table = group.inlet_tables.x;
    if lines == WINDOW_LINES {
        side = i32(group.window_bins);
        ring = i32(stamp.inlet_rings.y);
        table = group.inlet_tables.y;
    }
    let rest = i32(bin) % (side * side);
    let base = i32(bin) - rest;
    let center = vec2<i32>(rest % side, rest / side);
    var cut = InletCut(start, 0.0, 0.0, 0.0, false);
    // The list of the curves of the bin in the table of the pass, as in
    // `GpuHeightmap::inlet_tables`.
    if table != NO_TABLE {
        let first_bin = vec2<i32>(i32(window_index[table]), i32(window_index[table + 1u]));
        let bins = vec2<i32>(i32(window_index[table + 2u]), i32(window_index[table + 3u]));
        let at = center - first_bin;
        if all(at >= vec2<i32>(0)) && all(at < bins) {
            let slot = table + 4u + u32(at.y * bins.x + at.x);
            let items = table + 5u + u32(bins.x * bins.y);
            for (var i = window_index[slot]; i < window_index[slot + 1u]; i++) {
                inlet_of(curve_of(source, window_index[items + i]), p, start, stamp, &cut);
            }
            return vec3<f32>(cut.floor, cut.most, cut.halo);
        }
    }
    // With no table, the bins of the ring around the bin, as in
    // `ChannelLines::ring`.
    let count = index_of(source, 0u);
    let low = max(center - ring, vec2<i32>(0));
    let high = min(center + ring, vec2<i32>(side - 1));
    for (var y = low.y; y <= high.y; y++) {
        for (var x = low.x; x <= high.x; x++) {
            let b = u32(base + y * side + x);
            let first = index_of(source, 1u + b);
            let last = index_of(source, 2u + b);
            for (var i = first; i < last; i++) {
                inlet_of(curve_of(source, index_of(source, 1u + count + i)), p, start, stamp, &cut);
            }
        }
    }
    return vec3<f32>(cut.floor, cut.most, cut.halo);
}

// The set and the bin of the channel lines at a texel. The window comes
// first. The third number is 0 if no lines are there. The steps are those
// of the carve mode in `Heightmap::stamp_face`.
fn lines_at(at: vec2<i32>) -> vec3<u32> {
    let place = window_channel_at(at);
    if place.z > 0.0 {
        if group.window_bins == 0u {
            return vec3<u32>(0u);
        }
        let bin = vec2<u32>(0.5 * (place.xy + 0.5) / WINDOW_BIN_CELLS);
        return vec3<u32>(WINDOW_LINES, bin.y * group.window_bins + bin.x, 1u);
    }
    let side = group.lines_side;
    if side == 0u {
        return vec3<u32>(0u);
    }
    let n = u32(group.size);
    let texel = vec2<u32>(at);
    let bin = (group.face * side + texel.y * side / n) * side + texel.x * side / n;
    return vec3<u32>(LINES, bin, 1u);
}

// The drop of an erode step from the channels at a texel. The steps are those
// of `ChannelLines::channel_drop`.
fn channel_drop(at: vec2<i32>) -> f32 {
    let side = group.erode_side;
    if side == 0u {
        return 0.0;
    }
    let n = u32(group.size);
    let texel = vec2<u32>(at);
    let bin = (group.face * side + texel.y * side / n) * side + texel.x * side / n;
    let p = normalize(texel_dir(group.face, at));
    let count = index_of(ERODE_LINES, 0u);
    let first = index_of(ERODE_LINES, 1u + bin);
    let last = index_of(ERODE_LINES, 2u + bin);
    var drop = 0.0;
    for (var i = first; i < last; i++) {
        let q = nearest(curve_of(ERODE_LINES, index_of(ERODE_LINES, 1u + count + i)), p);
        let half = half_width(q.z);
        let rise = clamp((q.x - half) / group.texel, 0.0, 1.0);
        drop = max(drop, (1.0 - rise) * q.y);
    }
    return drop;
}

// The same numbers as `COVERAGE_BAND`, `COVERAGE_SAMPLES`,
// `SMALL_BRUSH_SAMPLES`, `SMALL_BRUSH`, and `COVERAGE_REACH` in
// `heightmap.rs`.
const COVERAGE_BAND = 8.0;
const COVERAGE_SAMPLES = 4;
const SMALL_BRUSH_SAMPLES = 8;
const SMALL_BRUSH = 2.0;
const COVERAGE_REACH = 0.75;

// The effect of a stamp at a texel, from 0 to the flow of the stamp. It is 0
// outside the rectangle of the stamp and where the brush does not cover the
// texel. The steps are those of `Falloff::texel`.
fn amount_at(stamp: Stamp, p: vec2<i32>) -> f32 {
    if any(p < stamp.rect.xy) || any(p >= stamp.rect.zw) {
        return 0.0;
    }
    let angle = angle_at(stamp, p, vec2<f32>(0.0));
    let texel = 2.0 * PI_4 / f32(group.size);
    if (1.0 - stamp.hardness) * stamp.radius >= COVERAGE_BAND * texel {
        return weight_at(stamp, angle) * stamp.flow;
    }
    let reach = COVERAGE_REACH * texel;
    if angle + reach <= stamp.hardness * stamp.radius {
        return stamp.flow;
    }
    if angle - reach >= stamp.radius {
        return 0.0;
    }
    var k = COVERAGE_SAMPLES;
    if stamp.radius < SMALL_BRUSH * texel {
        k = SMALL_BRUSH_SAMPLES;
    }
    var sum = 0.0;
    for (var j = 0; j < k; j++) {
        for (var i = 0; i < k; i++) {
            let at = (vec2<f32>(f32(i), f32(j)) + 0.5) / f32(k) - 0.5;
            sum += weight_at(stamp, angle_at(stamp, p, at));
        }
    }
    return sum / f32(k * k) * stamp.flow;
}

// The effect of a stamp at a texel center without the coverage of the
// texel, and the angle from the brush center to the texel. Both are 0
// outside the brush.
fn brush_at(stamp: Stamp, p: vec2<i32>) -> vec2<f32> {
    // `Heightmap::stamp` visits the texels of this rectangle only.
    if any(p < stamp.rect.xy) || any(p >= stamp.rect.zw) {
        return vec2<f32>(0.0);
    }
    let angle = angle_at(stamp, p, vec2<f32>(0.0));
    if angle >= stamp.radius {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(weight_at(stamp, angle) * stamp.flow, angle);
}

// The angle from the brush center to a place in texel `p`. `offset` is the
// place from the texel center, in texels. The angle is larger than any
// brush radius where it is too large to compute.
fn angle_at(stamp: Stamp, p: vec2<i32>, offset: vec2<f32>) -> f32 {
    let n = f32(group.size);
    let theta = ((vec2<f32>(p) + 0.5 + offset) / n * 2.0 - 1.0) * PI_4;
    let cos_theta = cos_series(theta);
    // The angle from the brush center to the place along each face axis.
    // The whole part of the center keeps the difference exact.
    let step = (vec2<f32>(p - stamp.center) + 0.5 + offset - stamp.center_rest) * (2.0 * PI_4 / n);
    // The flat coordinates of the place minus those of the center.
    let d = sin_series(step) / (cos_theta * stamp.cos_center);
    let flat = stamp.flat + d;
    // The tangent of the angle between (1, center) and (1, place), from
    // the cross product and the dot product.
    let twist = d.x * stamp.flat.y - d.y * stamp.flat.x;
    let across = sqrt(twist * twist + dot(d, d));
    let along = 1.0 + dot(flat, stamp.flat);
    if across >= MAX_TANGENT * along {
        return 4.0;
    }
    return atan_series(across / along);
}

// The falloff of a stamp at an angle from its center, from 0 to 1.
fn weight_at(stamp: Stamp, angle: f32) -> f32 {
    if angle >= stamp.radius {
        return 0.0;
    }
    let k = angle / stamp.radius;
    if k <= stamp.hardness {
        return 1.0;
    }
    let t = (k - stamp.hardness) / (1.0 - stamp.hardness);
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

// A hash of a lattice point. The steps are those of `hash` in
// `heightmap.rs`, and the bits are the same.
fn hash(i: vec3<u32>, seed: u32) -> u32 {
    var h = seed ^ 0x9e3779b9u ^ (i.x * 0x8da6b343u) ^ (i.y * 0xd8163841u) ^ (i.z * 0xcb1ab31fu);
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    return h ^ (h >> 16u);
}

// The noise vector of a lattice point, with each part from -1 to 1.
fn lattice_noise(i: vec3<u32>, seed: u32) -> vec3<f32> {
    let h = hash(i, seed);
    let k = vec3<u32>(h, h >> 10u, h >> 20u) & vec3<u32>(1023u);
    return (vec3<f32>(k) - 511.5) / 511.5;
}

// A noise vector at a point. The steps are those of `noise3` in
// `heightmap.rs`.
fn noise3(p: vec3<f32>, seed: u32) -> vec3<f32> {
    let cell = floor(p);
    // A cell below zero has the bits of its whole number, as in Rust.
    let i = vec3<u32>(vec3<i32>(cell));
    let rest = p - cell;
    let t = rest * rest * (3.0 - 2.0 * rest);
    var along_y = array<vec3<f32>, 2>();
    for (var z = 0u; z < 2u; z++) {
        var along_x = array<vec3<f32>, 2>();
        for (var y = 0u; y < 2u; y++) {
            let a = lattice_noise(i + vec3<u32>(0u, y, z), seed);
            let b = lattice_noise(i + vec3<u32>(1u, y, z), seed);
            along_x[y] = a + (b - a) * t.x;
        }
        along_y[z] = along_x[0] + (along_x[1] - along_x[0]) * t.y;
    }
    return along_y[0] + (along_y[1] - along_y[0]) * t.z;
}

// The constants of `line_field.rs`, with the same names.
const LACUNARITY = 2.2;
const MAX_OCTAVES = 10u;
const SALT_OCTAVE = 0x2c1b3c6du;

// `turned` in `line_field.rs`.
fn line_turned(p: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.8 * p.y + 0.6 * p.z,
        -0.8 * p.x + 0.36 * p.y - 0.48 * p.z,
        -0.6 * p.x - 0.48 * p.y + 0.64 * p.z,
    );
}

// `LineField::bend` in `line_field.rs`: the move across the line and the
// move along it.
fn line_bend(
    p: vec3<f32>,
    seed: u32,
    coarse: f32,
    texel: f32,
    along_fine: f32,
    slope: f32,
    along_slope: f32,
) -> vec2<f32> {
    var bend = vec2<f32>(0.0);
    var q = p;
    var size = coarse;
    for (var k = 0u; k < MAX_OCTAVES; k++) {
        let weight = smooth_between(2.0 * texel, 4.0 * texel, size);
        if weight <= 0.0 {
            break;
        }
        let n = noise3(q / size, seed ^ (SALT_OCTAVE * (k + 1u)));
        bend.x += weight * slope * size * n.x;
        if size >= along_fine {
            bend.y += weight * along_slope * size * n.y;
        }
        q = line_turned(q);
        size /= LACUNARITY;
    }
    return bend;
}

// `wander` in `line_field.rs`.
fn line_wander(p: vec3<f32>, size: f32, seed: u32) -> vec3<f32> {
    let wide = noise3(p / size, seed);
    let fine = noise3(line_turned(p) / (0.4 * size), seed ^ SALT_OCTAVE);
    return (wide + fine * 0.5) / 1.5;
}

// The face of a direction, and the place of the direction in the texels of
// that face. A texel center is at a whole number.
fn place_of(d: vec3<f32>) -> vec3<f32> {
    let size = abs(d);
    var to = 2u;
    if size.x >= size.y && size.x >= size.z {
        to = 0u;
    } else if size.y >= size.z {
        to = 1u;
    }
    var face = 2.0 * f32(to);
    if d[to] < 0.0 {
        face += 1.0;
    }
    let flat = vec2<f32>(d[(to + 1u) % 3u], d[(to + 2u) % 3u]) / size[to];
    let warp = vec2<f32>(atan_unit(flat.x), atan_unit(flat.y)) / PI_4;
    return vec3<f32>(face, (warp + 1.0) * 0.5 * f32(group.size) - 0.5);
}

// The level at a place between 4 texels, in the ratio of the distances to
// their centers. `rest` is the place from the first texel. The texels are in
// rows.
fn blend(levels: array<f32, 4>, rest: vec2<f32>) -> f32 {
    // With 4 equal levels, each step gives that level.
    let top = levels[0] + (levels[1] - levels[0]) * rest.x;
    let bottom = levels[2] + (levels[3] - levels[2]) * rest.x;
    return top + (bottom - top) * rest.y;
}

// The level at a direction, from the 4 texels around it on its face. The
// texels at the face edge continue past the edge.
fn level_on_face(d: vec3<f32>) -> f32 {
    let place = place_of(d);
    let whole = floor(place.yz);
    let last = vec2<i32>(group.size - 1);
    var levels = array<f32, 4>();
    for (var i = 0; i < 4; i++) {
        let p = vec2<i32>(whole) + vec2<i32>(i & 1, i >> 1u);
        levels[i] = f32(tile_level(i32(place.x), clamp(p, vec2<i32>(0), last)));
    }
    return blend(levels, place.yz - whole);
}

// The level at a direction, from the 4 texels around it on its face. The
// texel grid continues past the face edges, and the level of a texel there
// comes from `level_on_face`.
fn level_between(d: vec3<f32>) -> f32 {
    let place = place_of(d);
    let face = u32(place.x);
    let whole = floor(place.yz);
    var levels = array<f32, 4>();
    for (var i = 0; i < 4; i++) {
        let p = vec2<i32>(whole) + vec2<i32>(i & 1, i >> 1u);
        if all(p >= vec2<i32>(0)) && all(p < vec2<i32>(group.size)) {
            levels[i] = f32(tile_level(i32(face), p));
        } else {
            levels[i] = level_on_face(texel_dir(face, p));
        }
    }
    return blend(levels, place.yz - whole);
}

// The level of a texel after one warp stamp. The texel takes the level of
// the ground at an offset place. The steps are those of `warp_offset` and
// `Heightmap::level_between`.
fn warp_level(stamp: Stamp, at: vec2<i32>, old: f32) -> f32 {
    let brush = brush_at(stamp, at);
    let margin = WARP_MARGIN * 2.0 * PI_4 / f32(group.size);
    let len = min(stamp.strength * brush.x, stamp.radius - brush.y - margin);
    if len <= 0.0 {
        return old;
    }
    let p = normalize(texel_dir(group.face, at));
    let v = noise3(p / stamp.scale, stamp.seed);
    // The part of the noise vector along the ground.
    let t = v - p * dot(v, p);
    let source = p + t * (len / max(length(t), 1.0));
    return floor(level_between(source) + 0.5);
}

// The level of a texel after one push stamp. The texel takes the level of
// the ground behind it along the motion. The steps are those of
// `push_offset` and `Heightmap::level_between`.
fn push_level(stamp: Stamp, at: vec2<i32>, old: f32) -> f32 {
    let brush = brush_at(stamp, at);
    let margin = WARP_MARGIN * 2.0 * PI_4 / f32(group.size);
    let len = min(length(stamp.motion) * brush.x, stamp.radius - brush.y - margin);
    let p = normalize(texel_dir(group.face, at));
    // The part of the motion along the ground.
    let t = stamp.motion - p * dot(stamp.motion, p);
    let full = length(t);
    if len <= 0.0 || full == 0.0 {
        return old;
    }
    return floor(level_between(p - t * (len / full)) + 0.5);
}

// The change of a texel at `level` that moves the shore by `shift`, as
// `coast_change` in `heightmap.rs`.
fn coast_change(level: f32, sea: f32, shift: f32) -> f32 {
    let off = level - (sea - shift);
    let spread = select(COAST_EDGE, COAST_SPREAD, off * shift > 0.0);
    let t = min(abs(off) / max(spread * abs(shift), 1.0), 1.0);
    return shift * (1.0 - t * t) * (1.0 - t * t);
}

// The fractal noise of a noise stamp at a unit direction. The steps are
// those of `fractal` in `heightmap.rs`.
fn fractal(at: vec3<f32>, stamp: Stamp) -> f32 {
    return fractal_with(at, stamp, 0.5);
}

// The fractal noise of `fractal`, where the weight of each octave is `gain`
// times the weight of the one before it, as `fractal_with` in `heightmap.rs`.
fn fractal_with(at: vec3<f32>, stamp: Stamp, gain: f32) -> f32 {
    var p = at;
    if stamp.grain > 0.0 {
        let g = 1.0 + stamp.grain;
        p = at / g + stamp.grain_axis * ((1.0 - 1.0 / g) * dot(at, stamp.grain_axis));
    }
    var sum = 0.0;
    var total = 0.0;
    var size = stamp.scale;
    var weight = 1.0;
    for (var octave = 0u; octave < stamp.octaves; octave++) {
        let seed = stamp.seed ^ ((octave + 1u) * 0x6d2b79f5u);
        var v = noise3(p / size, seed).x;
        if stamp.ridged != 0u {
            v = 1.0 - 2.0 * abs(v);
        }
        sum += weight * v;
        total += weight;
        size *= 0.5;
        weight *= gain;
    }
    if stamp.ridged == 2u {
        return -sum / total;
    }
    return sum / total;
}

// A number from 0 to 1 from the low 24 bits of a hash.
fn unit(h: u32) -> f32 {
    return f32(h & 0xffffffu) / 16777216.0;
}

// The builtin `smoothstep` can use other steps.
fn smooth_between(low: f32, high: f32, x: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The builtin functions of a driver can be wrong in the fifth digit, and a
// level of the ridge needs about the sixth. These functions replace them.

// The exponential function. The steps split the number into a power of 2
// and a rest of less than half of ln 2.
fn exp_precise(x: f32) -> f32 {
    if x < -80.0 {
        return 0.0;
    }
    let k = round(x * 1.4426950408889634);
    // The high part of ln 2 has few bits, so its product with `k` is exact.
    let r = (x - k * 0.693145751953125) - k * 1.4286068203094172e-6;
    let e = 1.0 + r * (1.0 + r * (1.0 / 2.0 + r * (1.0 / 6.0 + r * (1.0 / 24.0
        + r * (1.0 / 120.0 + r * (1.0 / 720.0 + r * (1.0 / 5040.0 + r / 40320.0)))))));
    return ldexp(e, i32(k));
}

// The natural logarithm of a number above zero.
fn ln_precise(x: f32) -> f32 {
    let parts = frexp(x);
    var m = parts.fract;
    var e = parts.exp;
    if m < 0.70710678 {
        m *= 2.0;
        e -= 1;
    }
    // ln m = 2 atanh z.
    let z = (m - 1.0) / (m + 1.0);
    let q = z * z;
    let s = 2.0 * z * (1.0 + q * (1.0 / 3.0 + q * (1.0 / 5.0 + q * (1.0 / 7.0
        + q * (1.0 / 9.0 + q / 11.0)))));
    return f32(e) * 0.6931471805599453 + s;
}

// `x` to the power `y`, for `x` of zero or more. Zero to a power above zero
// is zero.
fn pow_precise(x: f32, y: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    return exp_precise(y * ln_precise(x));
}

// The cosine of `TAU * t`.
fn cos_turn(t: f32) -> f32 {
    let half_angle = 4.0 * PI_4 * (t - round(t));
    let s = sin_series(vec2<f32>(half_angle)).x;
    return 1.0 - 2.0 * s * s;
}

// The hyperbolic tangent of a number of zero or more.
fn tanh_precise(x: f32) -> f32 {
    let e = exp_precise(-2.0 * min(x, 40.0));
    return (1.0 - e) / (1.0 + e);
}

// The constants of `ridge.rs`, with the same names. `RIDGE_REACH` is `REACH`.
const RIDGE_REACH = 1.5;
const CURVE = 0.3;
const LINE_COARSE = 2.0;
const LINE_ALONG_FINE = 0.1;
const LINE_SLOPE = 0.07;
const LINE_ALONG_SLOPE = 0.03;
const ALONG_FROM = 0.3;
const SALT_LINE = 0x9e6c63d0u;
const SALT_ABYSSAL_LINE = 0x61626c66u;
const SALT_PIECE = 0x2b7e1516u;
const SALT_OBLIQUE = 0x58c2e417u;
const OBLIQUE = vec2<f32>(0.1, 0.45);
const SALT_BAND_WANDER = 0x3b4a9f21u;
const SALT_FRACTURE_WANDER = 0x71d60c5eu;
const BUMP_TURN = 1.1;
const OVERLAP_STEP = 1.5;
const OVERLAP_GAP = 0.2;
const FRACTURE_WANDER = 0.4;
const FRACTURE_DEPTH_VARY = 0.6;
const FRACTURE_WIDTH_VARY = 0.5;
const FADE_SHARE = 0.4;
const FADE_MYR = vec2<f32>(3.0, 25.0);
const FADE_SOFT_MYR = 5.0;
const FADE_WANDER_MYR = 6.0;
const BAND_WANDER_KM = 80.0;
const BAND_WANDER_MYR = 1.2;
const SUNK_WANDER = 0.6;
const SALT_TURN = 0x6c8e9cf5u;
const SALT_BUMP = 0x1b873593u;
const SALT_SEAM = 0x4cf5ad43u;
const BUMP_KM = 6.0;
const BUMP_ASPECT = 1.5;
const BUMP_GAIN = 0.9;
const BUMPS = 3.0;
const BUMP_FAST = 0.25;
const BUMP_OLD = 0.4;
const BUMP_MYR = 25.0;
const SEAM_SIZE_KM = 24.0;
const SEAM_KM = 4.0;
const SALT_MIGRATE = 0x3d4fa1c7u;
const SALT_TRACE_WARP = 0x8e2b4d61u;
const SALT_MAGMA = 0x9b05688cu;
const SALT_WALL = 0x4c95e1a3u;
const SALT_LUMP = 0x2d8e7f19u;
const SALT_FRACTURE = 0x5f3ac2e1u;
const SALT_HILL = 0x7e4b15d3u;
const SALT_PATCH = 0x1f83d9abu;
const SALT_WARP = 0x5be0cd19u;
const SALT_GABOR = 0x6a09e667u;
const SALT_LINK = 0x3c6ef372u;
const SALT_GRAIN = 0xa54ff53au;
const JITTER = 0.3;
const GROUP_SHIFT = 0.8;
const TAN_TURN = 0.14;
const MIGRATE = 0.35;
const MIGRATE_MYR = 3.0;
const WANDER_KM = 3.0;
const WANDER_MYR = 0.8;
const TRACE_WARP_KM = 16.0;
const TRACE_WARP_OLD_MYR = 10.0;
const TRACE_WARP_STEP_MYR = 0.05;
const MIGRATE_ROUND = 0.5;
const SHORTEST_PART = 0.2;
const MAGMA_MYR = 2.0;
const MAGMA_BAND = 0.26;
const THROW_SPACING = 0.65;
const MAGMA_RELIEF = 0.12;
const MAGMA_MEAN = 0.5;
const WAVE_MYR = 0.8;
const WAVE_KM = 40.0;
const SEGMENT_MYR = 6.0;
const SEGMENT_CHANGE = 0.35;
const HOOK_PART = 0.15;
const TROUGH_DEPTH = 1.3;
const TROUGH_OFFSET_KM = 100.0;
const TROUGH_POWER = 1.3;
const STRENGTH = vec2<f32>(0.5, 1.6);
const TROUGH_MAX = 1.5;
const OFFSET_TROUGH = 0.35;
const TROUGH_KM = 5.0;
const TROUGH_WIDENS = 0.8;
const TROUGH_KM_RANGE = vec2<f32>(1.0, 10.0);
const TROUGH_FLOOR = 0.3;
const ACTIVE = 0.4;
const ACTIVE_MYR = 3.0;
const PATCH_MYR = 4.0;
const PATCH_OLD_MYR = 10.0;
const PATCH = 0.3;
const GAP_MYR = 5.0;
const GAP_SHARE = -0.1;
const GAP_EDGE = 0.08;
const KINK = 0.12;
const KINK_MYR = 4.0;
const KINK_OLD_MYR = 6.0;
const SWELL = 1.4;
const SAG = 0.4;
const TROUGH_LEAST = 0.3;
const TROUGH_LEAST_KM = 10.0;
const OFFSET_HALF_KM = 6.0;
const OFFSET_RATE = vec2<f32>(40.0, 90.0);
const OFFSET_FAST = 0.15;
const TROUGH_FILL = 0.15;
const TROUGH_MYR = 20.0;
const TRANSVERSE_SHARE = 0.5;
const TRANSVERSE = 0.6;
const TRANSVERSE_AT = 1.4;
const TRANSVERSE_WIDTH = 0.9;
const NODAL_DEPTH = 0.005;
const NODAL_MAX = 0.6;
const NODAL_KM = 8.0;
const NODAL_ALONG_KM = 30.0;
const NODAL_IN = 0.3;
const HIGH_KM = 5.0;
const FLOOR_HALF = vec2<f32>(3.0, 5.0);
const WALL_WIDTH = vec2<f32>(6.0, 9.0);
const VALLEY_ALONG = 0.15;
const DOWN = 0.85;
const DOWN_KM = 25.0;
const BAND = 0.25;
const WALL_FAULTS = 4;
const STAIR = 0.65;
const MOUNT_KM = 24.0;
const WALL_JITTER = 0.3;
const WALL_PIECE = vec2<f32>(15.0, 40.0);
const JOG = 0.25;
const RISE_BEND_KM = 70.0;
const VALLEY_END = 0.5;
const INSIDE_CORNER = 1.25;
const ABOVE_CREST = 0.2;
const LUMP_KM = 4.0;
const LUMP_TEXELS = 1.2;
const LUMP_HEIGHT = 0.25;
const LUMP_SIZE = 0.4;
const AVR_HEIGHT = 0.5;
const AVR_KM = 4.0;
const AVR_END = 0.12;
const AVR_PIECE_KM = 18.0;
const AVR_GAPS = 0.3;
const SEDIMENT_RATE = 0.012;
const RIDGE_PATCH = 0.35;
const SEDIMENT_SOFT = 0.3;
const POND = 0.3;
const HILL_LOW = 1.0;
const TAPER = 1.2;
const TAPER_WIDTH = 0.2;
const FOOT = 0.25;
const DIP_TAN = 1.2;
const INWARD = 0.8;
const PIECE_JITTER = 0.15;
const OVERLAP = 0.3;
const HILL_TOP = 4.0;
const GROW = 1.5;
const GROW_FLOOR = 0.5;
const PIECE_KM = 25.0;
const PIECE_KEEP = 0.15;
const PIECE_EDGE = 0.15;
const RAGGED_KM = 4.0;
const VALLEY_BREAK = 1.2;
const VALLEY_LEAST = 0.1;
const WIDTH_BREAK = 0.5;
const HILL_FADE = 0.8;
const MAX_SMOOTH = 0.3;
const CAP_KNEE = 0.85;
const FAULT_SPACING = array<vec2<f32>, 5>(
    vec2<f32>(0.5, 8.0),
    vec2<f32>(0.6, 5.0),
    vec2<f32>(0.7, 4.0),
    vec2<f32>(0.8, 3.0),
    vec2<f32>(0.9, 2.0),
);

// The abyssal hills of `ridge.rs`.
const FAULT_LENGTH = vec2<f32>(15.0, 60.0);
const HILL_CELL = vec2<f32>(25.0, 3.0);
const HILLS = 2u;
const HILL_TILT = 0.05;
const SCARP_KM = 0.5;
const BACK_TILT = vec2<f32>(3.0, 8.0);
const GRABENS = 0.2;
const GRABEN = vec2<f32>(0.3, 2.0);
const THROW_MIN = 0.3;
const THROW_MAX = 2.0;
const THROW_CAP = 1.1;
const PATCH_KM = 80.0;
const PATCH_FINE = 0.43;
const PATCH_EDGE = 0.6;
const PATCH_THROW = vec2<f32>(0.5, 1.3);
const PATCH_DENSITY = vec2<f32>(0.4, 0.85);
const SHOW_SOFT = 0.15;
const HILL_WARP = vec2<f32>(40.0, 10.0);
const HILL_WARP_KM = 1.5;
const GABOR_CELL = 4.0;
const GABOR_ASPECT = 1.5;
const GABOR_STRETCH = vec2<f32>(3.0, 1.0);
const LINK_KM = 10.0;
const LINK_GAP = 0.1;
const RELAY = 0.3;
const STEP_KM = 0.6;
const ROUGH_KM = 0.15;
const ROUGH_ALONG = 2.5;
const VARY = vec2<f32>(0.35, 0.2);
const VARY_KM = vec2<f32>(5.0, 1.5);
const SHARP = 0.6;
const FACE_ROUGH_KM = 0.08;
const FACE_KM = 0.9;
const GULLY = 0.3;
const GULLY_KM = 1.0;
const GRAIN = 0.15;
const GRAIN_KM = 0.8;
const GRAIN_TURN = 0.6;
const GABOR_KERNELS = 3u;
const GABOR_WIDTH = 2.5;
const GABOR_OCTAVES = vec2<f32>(-1.0, 4.0);
const HURST = 0.9;
const GABOR_SHARE = 1.0 / 3.0;
const GABOR_RMS_UNIT = 0.336;
const HILL_RMS_UNIT = 0.479;
const GABOR_PER_THROW = GABOR_SHARE * HILL_RMS_UNIT / (GABOR_RMS_UNIT * 0.9428090415820634);

// `patch_of` in `ridge.rs`.
fn patch_of(noise: f32) -> vec2<f32> {
    let w = smooth_between(-PATCH_EDGE, PATCH_EDGE, noise);
    return vec2<f32>(
        ridge_mix(PATCH_THROW.x, PATCH_THROW.y, w),
        ridge_mix(PATCH_DENSITY.x, PATCH_DENSITY.y, w),
    );
}

// `lerp_table` in `ridge.rs`, for a table of 5 points.
fn lerp_table(table: array<vec2<f32>, 5>, x: f32) -> f32 {
    var t = table;
    if x <= t[0].x {
        return t[0].y;
    }
    for (var i = 0; i < 4; i++) {
        if x <= t[i + 1].x {
            let a = t[i];
            let b = t[i + 1];
            return a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x);
        }
    }
    return t[4].y;
}

// `gdh1_depth` in `seamount.rs`.
fn ridge_depth(age: f32) -> f32 {
    if age < 20.0 {
        return 2600.0 + 365.0 * sqrt(age);
    }
    return 5651.0 - 2473.0 * exp_precise(-0.0278 * age);
}

// `mix` in `ridge.rs`. The builtin `mix` can use other steps.
fn ridge_mix(a: f32, b: f32, t: f32) -> f32 {
    return a + (b - a) * t;
}

// `bump` in `ridge.rs`.
fn bump(q: f32) -> f32 {
    let x = max(1.0 - q * q, 0.0);
    return x * x;
}

// `soft_cap` in `ridge.rs`.
fn soft_cap(value: f32, cap: f32) -> f32 {
    let knee = CAP_KNEE * cap;
    if value <= knee {
        return value;
    }
    let room = cap - knee;
    if room <= 0.0 {
        return knee;
    }
    return knee + room * tanh_precise((value - knee) / room);
}

// `smooth_max` in `ridge.rs`.
fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return max(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    return max(a, b) + 0.25 * k * h * h;
}

// `pond` in `ridge.rs`.
fn pond(height: f32, level: f32) -> f32 {
    let full = smooth_max(height, level, SEDIMENT_SOFT * level);
    return height + POND * (full - height);
}

// `block` in `ridge.rs`.
fn block_area(y: f32, scarp: f32, w: f32) -> f32 {
    if y <= -scarp {
        return 0.0;
    } else if y < 0.0 {
        let t = (y + scarp) / scarp;
        return scarp * t * t * t * (1.0 - 0.5 * t);
    } else if y < w {
        let t = y / w;
        return 0.5 * scarp + w * t * (1.0 - t * t * (1.0 - 0.5 * t));
    }
    return 0.5 * (scarp + w);
}

fn block(y: f32, scarp: f32, w: f32, b: f32) -> f32 {
    if y + b <= -scarp || y - b >= w {
        return 0.0;
    }
    return (block_area(y + b, scarp, w) - block_area(y - b, scarp, w)) / (2.0 * b);
}

// `ellipse` in `ridge.rs`. The arc sine is the arc tangent of `x / s`, so
// an error of `s` changes the area little.
fn ellipse_area(x: f32) -> f32 {
    let c = clamp(x, -1.0, 1.0);
    let s = sqrt(max(1.0 - c * c, 0.0));
    var angle = sign(c) * 2.0 * PI_4;
    if s > 0.0 {
        angle = atan_any(c / s);
    }
    return 0.5 * (c * s + angle);
}

fn ellipse(q: f32, b: f32) -> f32 {
    return (ellipse_area(q + b) - ellipse_area(q - b)) / (2.0 * b);
}

// A hash of a whole number and two other numbers. A number below zero has
// the bits of its whole number, as in Rust.
fn ridge_hash(a: i32, b: u32, c: u32, seed: u32) -> u32 {
    return hash(vec3<u32>(bitcast<u32>(a), b, c), seed);
}

// `noise1` in `ridge.rs`: the value and its change.
fn noise1(x: f32, a: u32, b: u32, seed: u32) -> vec2<f32> {
    let n = floor(x);
    let s = x - n;
    let c = i32(n);
    let h0 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(c), a, b), seed)) - 1.0;
    let h1 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(c + 1), a, b), seed)) - 1.0;
    return vec2<f32>(h0 + (h1 - h0) * s * s * (3.0 - 2.0 * s), (h1 - h0) * 6.0 * s * (1.0 - s));
}

// `kink1` in `ridge.rs`.
fn kink1(x: f32, a: u32, b: u32, seed: u32) -> vec2<f32> {
    let n = floor(x);
    let s = x - n;
    let c = i32(n);
    let h0 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(c), a, b), seed)) - 1.0;
    let h1 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(c + 1), a, b), seed)) - 1.0;
    return vec2<f32>(h0 + (h1 - h0) * s, h1 - h0);
}

// `noise1_round` in `ridge.rs`.
fn noise1_round(x: f32, a: u32, b: u32, seed: u32) -> vec2<f32> {
    let n = floor(x);
    let s = x - n;
    let c = i32(n);
    var h: array<f32, 4>;
    for (var i = 0; i < 4; i++) {
        h[i] = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(c + i - 1), a, b), seed)) - 1.0;
    }
    let m1 = 0.5 * (h[2] - h[0]);
    let m2 = 0.5 * (h[3] - h[1]);
    let s2 = s * s;
    let s3 = s * s * s;
    let value = (2.0 * s3 - 3.0 * s2 + 1.0) * h[1]
        + (s3 - 2.0 * s2 + s) * m1
        + (-2.0 * s3 + 3.0 * s2) * h[2]
        + (s3 - s2) * m2;
    let slope = (6.0 * s2 - 6.0 * s) * (h[1] - h[2])
        + (3.0 * s2 - 4.0 * s + 1.0) * m1
        + (3.0 * s2 - 2.0 * s) * m2;
    return vec2<f32>(clamp(value, -1.0, 1.0), slope);
}

// The place of a direction on the line of a ridge. `cell` and `rest` give the
// distance along the line: the number of a multiple of the segment length,
// and the distance from that multiple.
struct RidgePoint {
    on: bool,
    cell: f32,
    rest: f32,
    across: f32,
    // The square of the distance past the end of the line.
    past2: f32,
    flow: f32,
    // The distance along the line to its nearer end.
    end: f32,
    // The segment of the place, and the part of the segment before it.
    segment: u32,
    along: f32,
}

// The arc sine of a number below 0.3.
fn asin_small(x: f32) -> f32 {
    return atan_series(x / sqrt(1.0 - x * x));
}

// The angle between two unit vectors, or more than the reach if they are far
// apart.
fn angle_to(p: vec3<f32>, q: vec3<f32>) -> f32 {
    return 2.0 * asin_small(min(0.5 * length(p - q), 0.3));
}

// The place of a unit direction on the line. The steps are those of
// `RidgePlan::place`. The pool holds the ground from before the stroke, so a
// texel far from the new part of the line has no own case.
fn ridge_place(p: vec3<f32>) -> RidgePoint {
    let reach = RIDGE_REACH * ridge.radius;
    var best = RidgePoint(false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0u, 0.0);
    var best_distance = reach;
    for (var i = 0u; i < ridge.count; i++) {
        let s = ridge.segments[i];
        let side = dot(p, s.n);
        if abs(side) >= ridge.sin_reach {
            continue;
        }
        let across = asin_small(side);
        // The distance to the nearest point of the segment.
        let a = normalize(cross(s.m0, s.n));
        let b = normalize(cross(s.m1, s.n));
        var nearest = abs(across);
        if dot(p, cross(s.n, a)) < 0.0 {
            nearest = angle_to(p, a);
        } else if dot(p, cross(s.n, b)) > 0.0 {
            nearest = angle_to(p, b);
        }
        if nearest >= reach {
            continue;
        }
        let da = dot(p, s.m0);
        let db = -dot(p, s.m1);
        let caps = u32(s.caps);
        var along = 0.0;
        var distance = nearest;
        if (caps & 1u) != 0u && da < 0.0 {
            along = 0.0;
        } else if (caps & 2u) != 0u && db < 0.0 {
            along = 1.0;
        } else if da >= 0.0 && db >= 0.0 {
            if da + db > 0.0 {
                along = da / (da + db);
            }
            distance = max(abs(across), nearest * nearest / reach);
        } else {
            continue;
        }
        if distance < best_distance {
            best_distance = distance;
            // The numbers stay small, so the distance from the boundary of
            // the crest segment keeps its digits.
            let local = s.rest + along * s.len;
            let cells = floor(local / ridge.segment + 0.5);
            let rest = local - cells * ridge.segment;
            // Near an end, each of the two distances is small.
            let from_start = (s.cell + cells) * ridge.segment + rest;
            let to_end = (ridge.length.x - s.cell - cells) * ridge.segment
                + (ridge.length.y - rest);
            best = RidgePoint(
                true,
                s.cell + cells,
                rest,
                across,
                max(distance * distance - across * across, 0.0),
                s.q0 + (s.q1 - s.q0) * along,
                max(min(from_start, to_end), 0.0),
                i,
                along,
            );
        }
    }
    return best;
}

// The noise at the place of a texel, as `RidgeNoise` in `ridge.rs`.
struct RidgeNoise {
    bend: vec3<f32>,
    slow: vec3<f32>,
    area: f32,
    seam: f32,
    line: vec2<f32>,
    band: vec3<f32>,
    fracture: vec3<f32>,
    piece: vec3<f32>,
}

// The steps are those of `RidgePlan::noise`.
fn ridge_noise(p: vec3<f32>) -> RidgeNoise {
    let r = ridge.radius;
    let wide = noise3(p / (0.9 * r), ridge.seed ^ 0x51ed270bu);
    let fine = noise3(p / (0.37 * r), ridge.seed ^ 0x2f6b8a35u);
    let km = ridge.world_km / ridge.fit;
    let seam = noise3(p * (km / SEAM_SIZE_KM), ridge.seed ^ SALT_SEAM).y
        + 0.5 * noise3(p * (km / (0.5 * SEAM_SIZE_KM)), ridge.seed ^ SALT_SEAM).y;
    return RidgeNoise(
        wide + fine * 0.5,
        noise3(p / (1.7 * r), ridge.seed ^ 0x7a3c91d7u),
        patch_noise(p),
        seam,
        line_bend(
            p,
            ridge.seed ^ SALT_LINE,
            LINE_COARSE * r,
            ridge.texel,
            LINE_ALONG_FINE * r,
            LINE_SLOPE,
            LINE_ALONG_SLOPE,
        ),
        line_wander(p, BAND_WANDER_KM / ridge.world_km, ridge.seed ^ SALT_BAND_WANDER),
        line_wander(p, FRACTURE_WANDER * r, ridge.seed ^ SALT_FRACTURE_WANDER),
        line_wander(p, PIECE_KM / ridge.world_km, ridge.seed ^ SALT_PIECE),
    );
}

// `patch_noise` in `ridge.rs`.
fn patch_noise(p: vec3<f32>) -> f32 {
    let km = ridge.world_km / sqrt(ridge.fit);
    return noise3(p * (km / PATCH_KM), ridge.seed ^ SALT_PATCH).x
        + 0.5 * noise3(p * (km / (PATCH_FINE * PATCH_KM)), ridge.seed ^ SALT_PATCH).y;
}

// `hill_place` in `ridge.rs`, with the settings in `hill_short` and
// `hill_warp`.
const SLOW_WARP_KM = vec2<f32>(6.0, 10.0);
const SLOW_WARP_SIZE_KM = vec2<f32>(40.0, 16.0);
const SALT_SLOW_WARP = 0x68777270u;

fn hill_place(along: f32, across: f32, off: f32) -> vec2<f32> {
    if ridge.hill_warp <= 0.0 {
        return vec2<f32>(along * ridge.hill_short, across);
    }
    let size = 0.5 * ridge.fit;
    let seed = ridge.seed ^ SALT_SLOW_WARP;
    let x = along / (SLOW_WARP_SIZE_KM.x * size);
    let y = off / (SLOW_WARP_SIZE_KM.y * size);
    let w = ridge.hill_warp * size;
    return vec2<f32>(
        (along + w * SLOW_WARP_KM.y * trench_noise2(x, y, 1u, seed)) * ridge.hill_short,
        across + w * SLOW_WARP_KM.x * trench_noise2(x, y, 0u, seed),
    );
}

// The level of a texel after an abyssal hills pass, from its level `old`
// from before the stroke. The steps are those of `AbyssalPlan::level`. The
// hardness is in `range_height`.
fn abyssal_level(at: RidgePoint, p: vec3<f32>, old: f32) -> f32 {
    let r = ridge.radius;
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let width = r * (TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper);
    let d = sqrt(at.across * at.across + at.past2) / width;
    if d >= 1.0 {
        return old;
    }
    let hard = ridge.range_height;
    var envelope = 1.0;
    if d > hard {
        let k = (d - hard) / (1.0 - hard);
        envelope = 1.0 - k * k * (3.0 - 2.0 * k);
    }
    let weight = at.flow * taper * envelope;
    if weight <= 0.0 {
        return old;
    }
    let km = ridge.world_km;
    // The line field bends the hills, as `AbyssalPlan::line_field`.
    let bend = line_bend(
        p,
        ridge.seed ^ SALT_ABYSSAL_LINE,
        LINE_COARSE * r,
        ridge.texel,
        LINE_ALONG_FINE * r,
        LINE_SLOPE,
        LINE_ALONG_SLOPE,
    );
    let across_km = (at.across + bend.x) * km;
    let along_km = at.cell * ridge.segment_km + at.rest * km + bend.y * km;
    let place = hill_place(along_km, across_km, across_km);
    let along = place.x;
    let across = place.y;
    let area = patch_of(patch_noise(p));
    let height = ridge_hills(ridge.seed, 0, 0u, along, across, area)
        + ridge_texture(ridge.seed, 0, 0u, along, across, area.x)
        - ridge.hill_mean * area.x * area.y;
    let change = height * ridge.level * weight;
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}

// The lowest elevation of the heightmap, at level 0, in meters.
fn elevation_low() -> f32 {
    return group.elevation.x;
}

// The 16-bit steps of one meter of the heightmap.
fn levels_per_m() -> f32 {
    return 65535.0 / (group.elevation.y - group.elevation.x);
}
// The numbers of `scarp.rs`.
const SCARP_BEND = 0.15;
const SCARP_DROP_CHANGE = 0.5;
const SCARP_STEP_CHANGE = 0.3;
const SALT_SCARP_BEND = 0x5ca70001u;
const SALT_SCARP_DROP = 0x5ca70002u;
const SALT_SCARP_STEP = 0x5ca70003u;
const SALT_SCARP_SCAR = 0x5ca70004u;
const SALT_SCARP_WIDTH = 0x5ca70005u;
const SCARP_WIDTH_CHANGE = 0.4;
const SCARP_MIN_WIDTH_TEXELS = 4.0;

// The level of a texel after a scarp pass, from its level `old` from before
// the stroke. The steps are those of `ScarpPlan::level`. The pass has the
// width as `crest`, the drop as `level`, the number of steps as
// `range_spacing`, the number of slide scars along one brush radius as
// `range_piece`, the hardness as `range_height`, and the brush radius as
// `segment`.
fn scarp_level(at: RidgePoint, p: vec3<f32>, old: f32) -> f32 {
    let r = ridge.segment;
    let seed = ridge.seed;
    let ur = at.cell + at.rest / r;
    let q = p * (1.0 / r);
    let width_seed = seed ^ SALT_SCARP_WIDTH;
    let width = clamp(
        ridge.crest * (1.0 + SCARP_WIDTH_CHANGE * (0.6 * noise3(q, width_seed).y
            + 0.4 * noise3(q * 2.0, width_seed).z)),
        SCARP_MIN_WIDTH_TEXELS * ridge.texel,
        r,
    );
    let c = 0.5 * width;
    let bend_seed = seed ^ SALT_SCARP_BEND;
    let bend = SCARP_BEND * r * (0.5 * noise3(q * 0.5, bend_seed).z
        + 0.5 * noise3(q * 2.0, bend_seed).x);
    let drop_seed = seed ^ SALT_SCARP_DROP;
    let drop = ridge.level * (1.0 + SCARP_DROP_CHANGE * (0.7 * noise3(q, drop_seed).x
        + 0.3 * noise3(q * 2.0, drop_seed).y));
    // The target of the ground on the right, as in `ScarpPlan::level`.
    let base = at.segment * 4u;
    let top = volcanoes[base] + (volcanoes[base + 2u] - volcanoes[base]) * at.along;
    let low = volcanoes[base + 1u] + (volcanoes[base + 3u] - volcanoes[base + 1u]) * at.along;
    let goal = min(top - drop, low);
    let amount = max(old - goal, 0.0);
    let relief = top - goal;
    let s = bend - at.across;
    if at.past2 >= r * r {
        return old;
    }
    let e = sqrt(at.past2) / r;
    let hard = ridge.range_height;
    var envelope = 1.0;
    if e > hard {
        let k = (e - hard) / (1.0 - hard);
        envelope = 1.0 - k * k * (3.0 - 2.0 * k);
    }
    let side = 1.0 - smooth_between(r, 2.0 * r, abs(at.across));
    let weight = at.flow * envelope * side;
    if weight <= 0.0 {
        return old;
    }
    // The faults of the steps, each with a seeded share of the drop.
    let n = u32(ridge.range_spacing);
    let w = width / f32(2u * n - 1u);
    var total = 0.0;
    var part = 0.0;
    for (var i = 0u; i < n; i++) {
        let share = 1.0 + SCARP_STEP_CHANGE * noise1(0.5 * ur, i, SALT_SCARP_STEP, seed).x;
        let center = -c + 0.5 * w + 2.0 * f32(i) * w;
        total += share;
        part += share * smooth_between(center - 0.5 * w, center + 0.5 * w, s);
    }
    let profile = part / total;
    // The slide scars, as in `ScarpPlan::scars`.
    var scars = 0.0;
    let m = ridge.range_piece;
    if m > 0.0 {
        let v = at.cell * m + at.rest * m / r;
        let j = i32(floor(v));
        let apron = min(0.6 * width, 0.5 * (r - c));
        for (var k = j - 1; k <= j + 1; k++) {
            let h0 = unit(hash(vec3<u32>(bitcast<u32>(k), SALT_SCARP_SCAR, 0u), seed));
            if h0 >= 0.5 {
                continue;
            }
            let h1 = unit(hash(vec3<u32>(bitcast<u32>(k), SALT_SCARP_SCAR, 1u), seed));
            let h2 = unit(hash(vec3<u32>(bitcast<u32>(k), SALT_SCARP_SCAR, 2u), seed));
            let h3 = unit(hash(vec3<u32>(bitcast<u32>(k), SALT_SCARP_SCAR, 3u), seed));
            let dv = v - (f32(k) + 0.25 + 0.5 * h1);
            let half = 0.25 + 0.15 * h2;
            let depth = (0.25 + 0.25 * h3) * relief;
            let q = dv / half;
            let head = -c + 0.15 * width - 0.5 * width * (1.0 - q * q);
            let cut = bump(q) * smooth_between(head, head + 0.12 * width, s) * (1.0 - profile);
            let a = q / 1.2;
            let b = (s - c - 0.5 * apron) / (0.5 * apron);
            scars += depth * (cut - 0.45 * bump(sqrt(a * a + b * b)));
        }
    }
    let change = weight * (amount * profile + scars);
    if change == 0.0 {
        return old;
    }
    return clamp(old + floor(0.5 - change), 0.0, 65535.0);
}

// The lowest and the highest elevation of a level, as in `cube.rs`.
const ELEVATION_LOW = -6000.0;
const ELEVATION_HIGH = 6000.0;

// The numbers of `margin.rs`.
const MARGIN_SLOPE_DEG = 4.0;
const MARGIN_SLOPE_LOW = 1.0;
const MARGIN_SLOPE_HIGH = 10.0;
const MARGIN_ANGLE_KM = 200.0;
const MARGIN_ANGLE_SMALL_KM = 50.0;
const MARGIN_ANGLE_SMALL = 0.8;
const MARGIN_EDGE_PART = 0.3;
const MARGIN_RELIEF_FADE_KM = 30.0;
const MARGIN_RISE_PART = 0.4;
const MARGIN_RISE_KM_PER_M = 0.25;
const MARGIN_RISE_FADE = 0.7;
const MARGIN_BREAK_ROUND = 30.0;
const MARGIN_TOP = -0.5;
const MARGIN_SCAR_KM = 70.0;
const MARGIN_SCAR_TEXELS = 48.0;
const MARGIN_SCAR_DEPTH = 260.0;
const MARGIN_DEBRIS_PART = 0.45;
const SALT_MARGIN_ANGLE = 0x736c6f70u;
const SALT_MARGIN_SCAR = 0x73636172u;
const SALT_MARGIN_RELIEF = 0x72656c66u;

// The distance field of a margin pass: for each cell, the distance to the
// land and the signed distance to the smoothed coast in kilometers, and the
// east and north parts of the direction toward the sea from the smoothed
// coast.
@group(0) @binding(15) var<storage, read> margin_field: array<f32>;

// The numbers of a margin pass: the geometry of the field and the stamp.
// They are in the first two segments of `ridge`, in the order of
// `GpuHeightmap::margin`.
struct MarginPass {
    center: vec3<f32>,
    east: vec3<f32>,
    north: vec3<f32>,
    half: f32,
    cell: f32,
    size: u32,
    stamp: vec3<f32>,
    radius: f32,
    hardness: f32,
    flow: f32,
}

fn margin_pass() -> MarginPass {
    let a = ridge.segments[0];
    let b = ridge.segments[1];
    return MarginPass(
        a.n,
        vec3<f32>(a.rest, a.m0.x, a.m0.y),
        vec3<f32>(a.m0.z, a.len, a.m1.x),
        a.m1.y,
        a.m1.z,
        u32(a.q0),
        vec3<f32>(a.q1, a.caps, a.cell),
        a.unused,
        b.n.x,
        b.n.y,
    );
}

// `smooth_min` in `margin.rs`.
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return b + (a - b) * h - k * h * (1.0 - h);
}

// The place of a texel for the profile: the distance to the land, the
// signed distance to the shelf edge, and the nearest point of the shelf
// edge. `ok` is false outside the field.
struct MarginPlace {
    ok: bool,
    d: f32,
    s: f32,
    edge: vec3<f32>,
}

// `MarginField::sample` and `MarginPlan::place`.
fn margin_place(m: MarginPass, p: vec3<f32>) -> MarginPlace {
    var out = MarginPlace(false, 0.0, 0.0, p);
    let z = dot(p, m.center);
    if z <= 0.0 {
        return out;
    }
    let half = 0.5 * f32(m.size) * m.cell;
    let fx = (dot(p, m.east) / z + half) / m.cell - 0.5;
    let fy = (dot(p, m.north) / z + half) / m.cell - 0.5;
    let last = f32(m.size - 1u);
    if fx < 0.0 || fx >= last || fy < 0.0 || fy >= last {
        return out;
    }
    let i = u32(floor(fx));
    let j = u32(floor(fy));
    let tx = fx - f32(i);
    let ty = fy - f32(j);
    let ks = array<u32, 4>(j * m.size + i, j * m.size + i + 1u, (j + 1u) * m.size + i, (j + 1u) * m.size + i + 1u);
    let ws = array<f32, 4>((1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty);
    var sum = vec4<f32>(0.0);
    for (var c = 0u; c < 4u; c++) {
        let k = ks[c] * 4u;
        let d = margin_field[k];
        if d >= 3.0e38 {
            return out;
        }
        sum += ws[c] * vec4<f32>(d, margin_field[k + 1u], margin_field[k + 2u], margin_field[k + 3u]);
    }
    let away = m.east * sum.z + m.north * sum.w;
    let tangent = away - p * dot(away, p);
    let size = length(tangent);
    var edge = p;
    if size >= 1e-6 {
        let a = sum.y / ridge.world_km;
        edge = normalize(p * cos(a) - tangent * (sin(a) / size));
    }
    return MarginPlace(true, sum.x, sum.y, edge);
}

// `MarginPlan::noise`.
fn margin_noise(q: vec3<f32>, size_km: f32, salt: u32) -> vec3<f32> {
    return noise3(q * (ridge.world_km / size_km), ridge.seed ^ salt);
}

// The level of the margin at a place, in meters, from the level `old` in
// meters. The steps are those of `MarginPlan::profile`. The shelf depth is
// in `crest`, the floor in `range_spacing`, and the texel width in
// kilometers in `spacing`.
fn margin_profile(at: MarginPlace, p: vec3<f32>, old: f32) -> f32 {
    let b = ridge.crest;
    let floor_m = ridge.range_spacing;
    let texel = ridge.spacing;
    let n_angle = clamp(1.4 * margin_noise(at.edge, MARGIN_ANGLE_KM, SALT_MARGIN_ANGLE).x, -1.0, 1.0)
        + MARGIN_ANGLE_SMALL * margin_noise(at.edge, MARGIN_ANGLE_SMALL_KM, SALT_MARGIN_ANGLE).y;
    let deg = clamp(MARGIN_SLOPE_DEG * exp2(2.0 * n_angle), MARGIN_SLOPE_LOW, MARGIN_SLOPE_HIGH);
    let tan_slope = tan(radians(deg));
    // `MarginPlan::shape`.
    let drop = b - floor_m;
    let down = at.s + MARGIN_EDGE_PART * drop / (1000.0 * tan_slope);
    var part = 1.0;
    if down < 0.0 {
        part = at.d / (at.d - down);
    }
    let upper = smooth_min(b * part, b - 1000.0 * tan_slope * down, MARGIN_BREAK_ROUND);
    let height = MARGIN_RISE_PART * drop;
    let slope = (drop - height) / (1000.0 * tan_slope);
    let rise = MARGIN_RISE_KM_PER_M * height;
    let t = clamp((down - slope) / rise, 0.0, 1.0);
    let apron = floor_m + height * (1.0 - t) * (1.0 - t);
    let base = -smooth_min(-upper, -apron, 0.25 * height + 1.0);
    var level = base;
    // The slide scars and their debris.
    let scar_size = max(MARGIN_SCAR_KM, MARGIN_SCAR_TEXELS * texel);
    let ns = margin_noise(at.edge, scar_size, SALT_MARGIN_SCAR);
    let here = smooth_between(0.25, 0.6, ns.x);
    let scar_depth = MARGIN_SCAR_DEPTH * (0.3 + 0.35 * (ns.y + 1.0));
    let head = slope * (0.55 + 0.1 * (ns.z + 1.0));
    let cut = smooth_between(head, head + 0.08 * slope + 0.5 * texel, down)
        * (1.0 - smooth_between(0.85 * slope, slope + 0.05 * rise + texel, down));
    let lobe_length = 0.15 * rise + 0.3 * scar_size;
    let q = (down - slope - 0.5 * lobe_length) / (0.5 * lobe_length + texel);
    let lobe = max(1.0 - q * q, 0.0);
    level += here * scar_depth * (MARGIN_DEBRIS_PART * lobe * lobe - cut);
    // The fine relief.
    let least = 2.0 * texel;
    let sizes = array<f32, 4>(40.0, 16.0, 7.0, 3.5);
    let heights = array<f32, 4>(20.0, 15.0, 10.0, 6.0);
    var relief = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let fade = smooth_between(least, 2.0 * least, sizes[k]);
        relief += margin_noise(p, sizes[k], SALT_MARGIN_RELIEF + k).x * heights[k] * fade;
    }
    let rough = (0.3 + 0.7 * smooth_between(0.0, slope, down)) * smooth_between(0.0, MARGIN_RELIEF_FADE_KM, at.d);

    level += rough * relief;
    let fade = smooth_between(MARGIN_RISE_FADE, 1.0, t);
    return min(level + (old - level) * fade, max(MARGIN_TOP, old));
}

// The level of a texel after a margin stamp, from its level `start` from
// before the stroke and its level `now`. The steps are those of
// `MarginPlan::level`.
fn margin_level(p: vec3<f32>, start: f32, now: f32) -> f32 {
    if start >= f32(group.sea) {
        return now;
    }
    let old_m = elevation_low() + start / levels_per_m();
    let m = margin_pass();
    let k = 2.0 * asin(min(0.5 * length(p - m.stamp), 1.0)) / m.radius;
    if k >= 1.0 {
        return now;
    }
    var weight = m.flow;
    if k > m.hardness {
        let e = (k - m.hardness) / (1.0 - m.hardness);
        weight *= 1.0 - e * e * (3.0 - 2.0 * e);
    }
    if weight <= 0.0 {
        return now;
    }
    let at = margin_place(m, p);
    if !at.ok {
        return now;
    }
    let goal = (margin_profile(at, p, old_m) - elevation_low()) * levels_per_m();
    return clamp(now + floor((goal - now) * weight + 0.5), 0.0, 65535.0);
}

// The shader keeps each distance along the line as a distance from the
// start of crest cell `cell`: the place `cell * ridge.segment` with no
// bend. Thus the numbers stay small.

// `RidgePlan::boundary`, from the start of crest cell `cell`.
fn ridge_boundary(j: i32, cell: i32) -> f32 {
    let jitter = 2.0 * unit(ridge_hash(j, 0u, 0u, ridge.seed)) - 1.0;
    return (f32(j - cell) + JITTER * jitter) * ridge.segment;
}

// `RidgePlan::seeded_start`.
fn ridge_seeded_start(c: i32) -> i32 {
    let choices = u32(ridge.group / 2 + 1);
    let h = ridge_hash(c, 1u, 0u, ridge.seed);
    return c * ridge.group + i32(h % choices);
}

// `RidgePlan::seeded_group`. The division rounds down, as `div_euclid` does.
fn ridge_seeded_group(k: i32) -> i32 {
    var c = k / ridge.group;
    if c * ridge.group > k {
        c -= 1;
    }
    if k >= ridge_seeded_start(c) {
        return c;
    }
    return c - 1;
}

// `RidgePlan::seeded_transform`.
fn ridge_seeded_transform(j: i32) -> bool {
    return j == ridge_seeded_start(ridge_seeded_group(j));
}

// Boundary `j` is in the list of the seeded transform faults that are plain
// offsets.
fn ridge_excluded(j: i32) -> bool {
    for (var i = 0u; i < ridge.excluded_count; i++) {
        if ridge.excluded[i / 4u][i % 4u] == j {
            return true;
        }
    }
    return false;
}

// Group `c` is the group of a guide.
fn ridge_guided(c: i32) -> bool {
    return ridge.guide_count > 0u && c >= GUIDE_GROUP && c - GUIDE_GROUP < i32(ridge.guide_count);
}

// `RidgePlan::group_start`.
fn ridge_group_start(c: i32) -> i32 {
    if ridge_guided(c) {
        return ridge.guides[c - GUIDE_GROUP].j;
    }
    return ridge_seeded_start(c);
}

// `RidgePlan::group`.
fn ridge_group(k: i32) -> i32 {
    var c = ridge_seeded_group(k);
    if ridge.guide_count == 0u {
        return c;
    }
    for (var n = 0; n < GUIDE_JOINS; n++) {
        if !ridge_excluded(ridge_seeded_start(c)) {
            break;
        }
        c -= 1;
    }
    var start = ridge_seeded_start(c);
    var id = c;
    for (var g = 0u; g < ridge.guide_count; g++) {
        let j = ridge.guides[g].j;
        if j <= k && j > start {
            start = j;
            id = GUIDE_GROUP + i32(g);
        }
    }
    return id;
}

// `RidgePlan::transform`.
fn ridge_transform(j: i32) -> bool {
    if ridge.guide_count == 0u {
        return ridge_seeded_transform(j);
    }
    for (var g = 0u; g < ridge.guide_count; g++) {
        if ridge.guides[g].j == j {
            return true;
        }
    }
    return ridge_seeded_transform(j) && !ridge_excluded(j);
}

// `RidgePlan::group_shift`.
fn ridge_group_shift(c: i32) -> f32 {
    var part = 2.0 * unit(ridge_hash(c, 3u, 0u, ridge.seed)) - 1.0;
    if ridge_guided(c) {
        part = ridge.guides[c - GUIDE_GROUP].part;
    }
    return ridge.offset * GROUP_SHIFT * part;
}

// Sample `i` of side `side` of guide `g`.
fn ridge_guide_sample(g: u32, side: u32, i: u32) -> f32 {
    let n = side * u32(GUIDE_SAMPLES) + i;
    return ridge.guides[g].samples[n / 4u][n % 4u];
}

// `Guide::at`: the move of the trace of guide `g` at `across`, and its
// change with `across`.
fn ridge_guide_at(g: u32, across: f32) -> vec2<f32> {
    let side = select(0u, 1u, across < 0.0);
    let step = RIDGE_REACH * ridge.radius / f32(GUIDE_SAMPLES - 1);
    let last = f32(GUIDE_SAMPLES - 1);
    let x = min(abs(across) / step, last);
    let k = min(u32(floor(x)), u32(GUIDE_SAMPLES - 2));
    let t = x - f32(k);
    let p0 = ridge_guide_sample(g, side, k);
    let p1 = ridge_guide_sample(g, side, k + 1u);
    var d0 = p1 - p0;
    if k > 0u {
        d0 = 0.5 * (p1 - ridge_guide_sample(g, side, k - 1u));
    }
    var d1 = p1 - p0;
    if k + 1u < u32(GUIDE_SAMPLES - 1) {
        d1 = 0.5 * (ridge_guide_sample(g, side, k + 2u) - p0);
    }
    let t2 = t * t;
    let t3 = t2 * t;
    let value = (2.0 * t3 - 3.0 * t2 + 1.0) * p0
        + (t3 - 2.0 * t2 + t) * d0
        + (3.0 * t2 - 2.0 * t3) * p1
        + (t3 - t2) * d1;
    if x >= last {
        return vec2<f32>(value, 0.0);
    }
    let slope = ((6.0 * t2 - 6.0 * t) * (p0 - p1)
        + (3.0 * t2 - 4.0 * t + 1.0) * d0
        + (3.0 * t2 - 2.0 * t) * d1) / step;
    return vec2<f32>(value, select(slope, -slope, across < 0.0));
}

// The place of guide `g` at the crest, from the start of crest cell `cell`.
fn ridge_guide_start(g: u32, cell: i32) -> f32 {
    return f32(ridge.guides[g].j - cell) * ridge.segment + ridge.guides[g].rest;
}

// `Guides::turn`, with `b` from the start of crest cell `cell`.
fn ridge_guide_turn(b: f32, cell: i32, across: f32) -> vec2<f32> {
    let count = ridge.guide_count;
    var n = 0u;
    while n < count && ridge_guide_start(n, cell) <= b {
        n++;
    }
    if n == 0u {
        return ridge_guide_at(0u, across);
    }
    if n == count {
        return ridge_guide_at(count - 1u, across);
    }
    let a0 = ridge_guide_start(n - 1u, cell);
    let a1 = ridge_guide_start(n, cell);
    let t = (b - a0) / (a1 - a0);
    let m0 = ridge_guide_at(n - 1u, across);
    let m1 = ridge_guide_at(n, across);
    return m0 + t * (m1 - m0);
}

// `Guides::base`, with `u` and the result from the start of crest cell
// `cell`.
fn ridge_guide_base(u: f32, cell: i32, across: f32) -> f32 {
    let count = ridge.guide_count;
    var n = 0u;
    while n < count && ridge_guide_start(n, cell) + ridge_guide_at(n, across).x <= u {
        n++;
    }
    if n == 0u {
        return u - ridge_guide_at(0u, across).x;
    }
    if n == count {
        return u - ridge_guide_at(count - 1u, across).x;
    }
    let a0 = ridge_guide_start(n - 1u, cell);
    let a1 = ridge_guide_start(n, cell);
    let p0 = a0 + ridge_guide_at(n - 1u, across).x;
    let p1 = a1 + ridge_guide_at(n, across).x;
    return a0 + (u - p0) / (p1 - p0) * (a1 - a0);
}

// `RidgePlan::shift`.
fn ridge_shift(k: i32) -> f32 {
    let own = 2.0 * unit(ridge_hash(k, 4u, 0u, ridge.seed)) - 1.0;
    return ridge_group_shift(ridge_group(k)) + ridge.offset * (1.0 - GROUP_SHIFT) * own;
}

// `RidgePlan::turn`: the move and its change.
fn ridge_turn(tau: f32) -> vec2<f32> {
    let seed = ridge.seed ^ SALT_TURN;
    let x = tau / ridge.turn_cell;
    let nf = floor(x);
    let s = x - nf;
    let n = i32(nf);
    var sum = 0.0;
    var last = TAN_TURN * (2.0 * unit(ridge_hash(min(n, 0), 5u, 0u, seed)) - 1.0);
    for (var c = min(n, 0); c < max(n, 0); c++) {
        let next = TAN_TURN * (2.0 * unit(ridge_hash(c + 1, 5u, 0u, seed)) - 1.0);
        sum += 0.5 * (last + next);
        last = next;
    }
    if n < 0 {
        sum = -sum;
    }
    let h0 = TAN_TURN * (2.0 * unit(ridge_hash(n, 5u, 0u, seed)) - 1.0);
    let h1 = TAN_TURN * (2.0 * unit(ridge_hash(n + 1, 5u, 0u, seed)) - 1.0);
    sum += h0 * s + (h1 - h0) * s * s * s * (1.0 - 0.5 * s);
    let slope = h0 + (h1 - h0) * s * s * (3.0 - 2.0 * s);
    return vec2<f32>(ridge.spread * ridge.turn_cell * sum, slope);
}

// `RidgePlan::migration`.
fn ridge_migration(j: i32, tau: f32) -> vec2<f32> {
    let seed = ridge.seed ^ SALT_MIGRATE;
    let wander = WANDER_KM / ridge.world_km;
    let room = min(
        ridge_boundary(j, 0) - ridge_boundary(j - 1, 0),
        ridge_boundary(j + 1, 0) - ridge_boundary(j, 0),
    );
    var migrate = MIGRATE * room;
    if ridge_transform(j) {
        migrate = 0.0;
    }
    let a = bitcast<u32>(j);
    let slow = noise1(tau / MIGRATE_MYR, a, 0u, seed);
    let slow_zero = noise1(0.0, a, 0u, seed).x;
    let small = noise1(tau / WANDER_MYR, a, 1u, seed);
    let small_zero = noise1(0.0, a, 1u, seed).x;
    var sum = vec2<f32>(0.0);
    sum.x += 0.5 * migrate * (slow.x - slow_zero);
    sum.y += 0.5 * migrate * slow.y / MIGRATE_MYR;
    sum.x += 0.5 * wander * (small.x - small_zero);
    sum.y += 0.5 * wander * small.y / WANDER_MYR;
    if migrate > 0.0 {
        let t = clamp(tau / KINK_OLD_MYR, 0.0, 1.0);
        let grow = t * t * (3.0 - 2.0 * t);
        let change = 6.0 * t * (1.0 - t) / KINK_OLD_MYR;
        let size = 0.5 * KINK * ridge.segment;
        let kink = kink1(tau / KINK_MYR, a, 3u, seed);
        let kink_zero = kink1(0.0, a, 3u, seed).x;
        sum.x += size * grow * (kink.x - kink_zero);
        sum.y += size * (change * (kink.x - kink_zero) + grow * kink.y / KINK_MYR);
    }
    return sum;
}

// `RidgePlan::warp`, the move at one age.
fn ridge_warp_at(along: f32, tau: f32, side: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRACE_WARP;
    let t = clamp(tau / TRACE_WARP_OLD_MYR, 0.0, 1.0);
    let grow = t * t * (3.0 - 2.0 * t);
    let first = noise3(vec3<f32>(along / 200.0, tau / 10.0, side), seed).x;
    let second = noise3(vec3<f32>(along / 90.0, tau / 4.0, side + 3.0), seed).x;
    return TRACE_WARP_KM / ridge.world_km * grow * (first + 0.45 * second);
}

// `RidgePlan::warp`: the move and its change with the age.
fn ridge_warp(j: i32, tau: f32, right: bool) -> vec2<f32> {
    let along = f32(j) * ridge.segment * ridge.world_km;
    var side = 0.5;
    if right {
        side = 8.5;
    }
    let h = TRACE_WARP_STEP_MYR;
    let ahead = ridge_warp_at(along, tau + h, side);
    let behind = ridge_warp_at(along, tau - h, side);
    return vec2<f32>(ridge_warp_at(along, tau, side), (ahead - behind) / (2.0 * h));
}

// `RidgePlan::trace`: the place along the line from the start of crest cell
// `cell`, its change with the distance across the line, and the age.
// `RidgePlan::oblique`.
fn ridge_oblique() -> f32 {
    if ridge.guide_count > 0u || ridge.offset <= 0.0 {
        return 0.0;
    }
    let seed = ridge.seed ^ SALT_OBLIQUE;
    let size = ridge_mix(OBLIQUE.x, OBLIQUE.y, unit(hash(vec3<u32>(0u, 0u, 0u), seed)));
    return select(-size, size, (hash(vec3<u32>(0u, 1u, 0u), seed) & 1u) == 0u);
}

// `RidgePlan::crest_at`, with `u` from the start of crest cell `cell`.
fn ridge_crest_at(k: i32, cell: i32, u: f32) -> f32 {
    let middle = 0.5 * (ridge_boundary(k, cell) + ridge_boundary(k + 1, cell));
    return ridge_shift(k) - ridge_oblique() * (u - middle);
}

// `RidgePlan::crests_at`.
fn ridge_crests_at(j: i32, cell: i32) -> vec2<f32> {
    let b = ridge_boundary(j, cell);
    return vec2<f32>(ridge_crest_at(j - 1, cell, b), ridge_crest_at(j, cell, b));
}

fn ridge_trace(j: i32, cell: i32, across: f32, turn: vec2<f32>) -> vec3<f32> {
    let v = ridge.spread;
    let crests = ridge_crests_at(j, cell);
    let middle = 0.5 * (crests.x + crests.y);
    let oblique = ridge_oblique();
    let off = across - middle;
    let tau_off = off / v;
    let tau = sqrt(tau_off * tau_off + MIGRATE_ROUND * MIGRATE_ROUND) - MIGRATE_ROUND;
    let moved = ridge_migration(j, tau);
    let warp = ridge_warp(j, tau, off < 0.0);
    let to_tau = off / v / (tau + MIGRATE_ROUND);
    return vec3<f32>(
        ridge_boundary(j, cell) + turn.x + moved.x + warp.x + oblique * off,
        turn.y + (moved.y + warp.y) * to_tau / v + oblique,
        tau,
    );
}

// `RidgePlan::fracture`: the depth, the half width, the height of the
// transverse ridge, and its side.
fn ridge_fracture(j: i32, offset_km: f32, is_transform: bool, age: f32, vary: vec3<f32>) -> vec4<f32> {
    let seed = ridge.seed ^ SALT_FRACTURE;
    let size = offset_km / TROUGH_OFFSET_KM;
    let strength = ridge_mix(STRENGTH.x, STRENGTH.y, unit(ridge_hash(j, 0u, 0u, seed)));
    let full_rate = 2.0 * ridge.spread * ridge.world_km;
    var kind = OFFSET_TROUGH
        * ridge_mix(1.0, OFFSET_FAST, smooth_between(OFFSET_RATE.x, OFFSET_RATE.y, full_rate));
    if is_transform {
        kind = 1.0;
    }
    let leave = 0.5 * offset_km / (ridge.spread * ridge.world_km);
    let fresh = 1.0 + ACTIVE * (1.0 - smooth_between(leave, leave + ACTIVE_MYR, age));
    var keep = 1.0;
    if is_transform {
        let patches = noise1(age / PATCH_MYR, bitcast<u32>(j), 1u, seed).x;
        let patchy = PATCH * smooth_between(0.0, PATCH_OLD_MYR, age);
        keep = 1.0 - patchy * (1.0 - smooth_between(-0.5, 0.5, patches));
    } else {
        let pieces = noise1(age / GAP_MYR, bitcast<u32>(j), 1u, seed).x;
        let broken = smooth_between(0.0, PATCH_OLD_MYR, age);
        keep = 1.0 - broken * (1.0 - smooth_between(-GAP_EDGE, GAP_EDGE, pieces - GAP_SHARE));
    }
    if unit(ridge_hash(j, 4u, 0u, seed)) < FADE_SHARE {
        let fade_at = ridge_mix(FADE_MYR.x, FADE_MYR.y, unit(ridge_hash(j, 5u, 0u, seed)))
            + FADE_WANDER_MYR * vary.x;
        keep *= 1.0 - smooth_between(fade_at, fade_at + FADE_SOFT_MYR, age);
    }
    let filled = 1.0 - TROUGH_FILL * smooth_between(0.0, TROUGH_MYR, age);
    let least = TROUGH_LEAST * smooth_between(0.0, TROUGH_LEAST_KM, offset_km);
    let full = max(TROUGH_DEPTH * pow_precise(size, TROUGH_POWER), least) * strength * kind * fresh;
    var half_len = clamp(
        TROUGH_KM * (1.0 + FRACTURE_WIDTH_VARY * vary.z)
            * pow_precise(size * strength * kind, TROUGH_WIDENS),
        TROUGH_KM_RANGE.x,
        TROUGH_KM_RANGE.y,
    );
    if !is_transform {
        half_len = max(half_len, OFFSET_HALF_KM);
    }
    let depth = min(full, TROUGH_MAX) * keep * filled * (1.0 + FRACTURE_DEPTH_VARY * vary.y);
    var height = 0.0;
    if is_transform && unit(ridge_hash(j, 2u, 0u, seed)) < TRANSVERSE_SHARE {
        height = TRANSVERSE * depth;
    }
    var side = 1.0;
    if unit(ridge_hash(j, 3u, 0u, seed)) < 0.5 {
        side = -1.0;
    }
    return vec4<f32>(depth, half_len, height, side);
}

// One segment of `RidgePlan::linked`: segment `m` at `r` segments from
// its start.
fn ridge_link(base: u32, fault: u32, m: i32, r: f32) -> vec2<f32> {
    let seed = base ^ SALT_LINK;
    let half_relay = 0.5 * RELAY;
    let ramp = smooth_between(-half_relay, half_relay, r)
        * (1.0 - smooth_between(1.0 - half_relay, 1.0 + half_relay, r));
    if ramp <= 0.0 {
        return vec2<f32>(0.0);
    }
    let u = unit(hash(vec3<u32>(bitcast<u32>(m), fault, 0u), seed));
    let link_throw = smooth_between(LINK_GAP, LINK_GAP + 0.3, u) * (0.5 + u);
    let place = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(m), fault, 1u), seed)) - 1.0;
    return vec2<f32>(link_throw * ramp, place);
}

// `noise1` with the weight `w`, or zero without the noise if `w` is zero.
fn fine_noise(w: f32, x: f32, a: u32, b: u32, seed: u32) -> f32 {
    if w <= 0.0 {
        return 0.0;
    }
    return w * noise1(x, a, b, seed).x;
}

// The face of a scarp of `RidgePlan::hill_sum`.
fn ridge_face(y: f32, scarp: f32, back: f32, blur: f32, gully: f32) -> f32 {
    let on_face = bump((y + 0.5 * scarp) / (scarp + blur));
    return block(y, scarp, back, blur) * (1.0 + gully * on_face);
}

// `RidgePlan::hills`, with the seed `base`.
fn ridge_hills(base: u32, band_group: i32, side: u32, along_in: f32, across_fit: f32, area: vec2<f32>) -> f32 {
    let along = along_in / ridge.fit;
    let across_in = across_fit / ridge.fit;
    let seed = base ^ SALT_HILL ^ (bitcast<u32>(band_group) * 0x9e3779b9u);
    let sp = ridge.spacing;
    let s = ridge.hill_scale;
    let bend = noise3(
        vec3<f32>(along / (HILL_WARP.x * s), across_in / (HILL_WARP.y * s), f32(side)),
        seed ^ SALT_WARP,
    );
    let across = across_in + HILL_WARP_KM * s * bend.x;
    let cell_along = HILL_CELL.x * s;
    let cell_across = HILL_CELL.y * sp;
    let blur = ridge.half_texel / ridge.fit;
    let fine_vary = VARY.y * smooth_between(2.0 * blur, 4.0 * blur, VARY_KM.y * s);
    let fine_face = smooth_between(2.0 * blur, 4.0 * blur, FACE_KM);
    let fine_rough = ROUGH_KM * smooth_between(2.0 * blur, 4.0 * blur, ROUGH_ALONG);
    let fine_gully = GULLY * smooth_between(2.0 * blur, 4.0 * blur, GULLY_KM);
    let fine_grain = GRAIN * smooth_between(2.0 * blur, 4.0 * blur, GRAIN_KM * s);
    let reach_along = 0.5 * length(vec2<f32>(FAULT_LENGTH.y * s, blur));
    let reach_across = 0.5 * GRABEN.y + SCARP_KM + BACK_TILT.y * s + blur
        + HILL_TILT * reach_along + STEP_KM * s + ROUGH_KM + FACE_ROUGH_KM + SCARP_KM * SHARP
        + 0.5 * GRABEN.y * VARY.x + BACK_TILT.y * s * VARY.x;
    let ratio = FAULT_LENGTH.y / FAULT_LENGTH.x;
    var sum = 0.0;
    for (var i = i32(floor((along - reach_along) / cell_along));
        i <= i32(floor((along + reach_along) / cell_along)); i++) {
        for (var j = i32(floor((across - reach_across) / cell_across));
            j <= i32(floor((across + reach_across) / cell_across)); j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            for (var n = 0u; n < HILLS; n++) {
                let key = side * 64u + n * 16u;
                let middle = (f32(i) + unit(hash(vec3<u32>(at, key), seed))) * cell_along;
                let t = along - middle;
                // A fault is at most `reach_along` long on each side.
                if abs(t) >= reach_along * 1.001 {
                    continue;
                }
                let place = (f32(j) + unit(hash(vec3<u32>(at, key + 1u), seed))) * cell_across;
                // The faces of the fault are zero past these distances across.
                let kind = unit(hash(vec3<u32>(at, key + 7u), seed));
                let tilt = HILL_TILT * (2.0 * unit(hash(vec3<u32>(at, key + 6u), seed)) - 1.0);
                let back_base = ridge_mix(BACK_TILT.x, BACK_TILT.y, unit(hash(vec3<u32>(at, key + 5u), seed))) * s;
                let back_most = back_base * (1.0 + VARY.x);
                let loose = STEP_KM * s + ROUGH_KM + FACE_ROUGH_KM + blur + 1e-3;
                let y_mid = across - place - tilt * t;
                var y_low = -SCARP_KM * (1.0 + SHARP) - loose;
                var y_high = back_most + loose;
                if kind < GRABENS {
                    y_high += 0.5 * ridge_mix(GRABEN.x, GRABEN.y, kind / GRABENS) * (1.0 + VARY.x);
                    y_low = -y_high;
                } else if kind >= GRABENS + INWARD * (1.0 - GRABENS) {
                    let low = -y_high;
                    y_high = -y_low;
                    y_low = low;
                }
                if y_mid <= y_low || y_mid >= y_high {
                    continue;
                }
                let shown = smooth_between(
                    -SHOW_SOFT,
                    SHOW_SOFT,
                    area.y - unit(hash(vec3<u32>(at, key + 8u), seed)),
                );
                if shown <= 0.0 {
                    continue;
                }
                let longer = max(
                    unit(hash(vec3<u32>(at, key + 2u), seed)),
                    unit(hash(vec3<u32>(at, key + 3u), seed)),
                );
                let fault_length = FAULT_LENGTH.x * s * pow_precise(ratio, longer);
                let long = length(vec2<f32>(fault_length, blur));
                let q = 2.0 * t / long;
                if abs(q) >= 1.0 {
                    continue;
                }
                let tall = THROW_MIN + (1.0 - THROW_MIN)
                    * min(-ln_precise(1.0 - unit(hash(vec3<u32>(at, key + 4u), seed))), THROW_MAX);
                let fault = hash(vec3<u32>(at, key + 9u), seed);
                let z = t / (LINK_KM * s) + unit(hash(vec3<u32>(at, key + 10u), seed));
                let zk = floor(z);
                let rest = z - zk;
                let k = i32(zk);
                let vary = 1.0
                    + VARY.x * noise1(t / (VARY_KM.x * s), fault, 3u, seed).x
                    + fine_noise(fine_vary, t / (VARY_KM.y * s), fault, 4u, seed);
                let units = area.x * tall * (fault_length / long) * (1.0 - q * q) * vary;
                let back = back_base
                    * (1.0 + VARY.x * noise1(t / (VARY_KM.x * s), fault, 5u, seed).x);
                let scarp = SCARP_KM * (1.0 + fine_noise(SHARP * fine_face, t / FACE_KM, fault, 6u, seed));
                let rough = fine_noise(fine_rough, t / ROUGH_ALONG, fault, 2u, seed)
                    + fine_noise(FACE_ROUGH_KM * fine_face, t / FACE_KM, fault, 7u, seed);
                let y0 = across - place - tilt * t - rough;
                let gully = fine_noise(fine_gully, t / GULLY_KM, fault, 8u, seed);
                let half_gap = 0.5 * ridge_mix(GRABEN.x, GRABEN.y, kind / GRABENS)
                    * (1.0 + VARY.x * noise1(t / (VARY_KM.x * s), fault, 9u, seed).x);
                var shape = 0.0;
                for (var m = 0; m < 3; m++) {
                    let link = ridge_link(base, fault, k + m - 1, rest + 1.0 - f32(m));
                    if link.x <= 0.0 {
                        continue;
                    }
                    let y = y0 - STEP_KM * s * link.y;
                    var one = 0.0;
                    if kind < GRABENS {
                        one = ridge_face(y - half_gap, scarp, back, blur, gully)
                            + ridge_face(-y - half_gap, scarp, back, blur, gully);
                    } else if kind < GRABENS + INWARD * (1.0 - GRABENS) {
                        one = ridge_face(y, scarp, back, blur, gully);
                    } else {
                        one = ridge_face(-y, scarp, back, blur, gully);
                    }
                    shape += THROW_CAP * tanh_precise(units * link.x / THROW_CAP) * one;
                }
                sum += ridge.hill_height * shown * shape;
            }
        }
    }
    let gs = sin(GRAIN_TURN);
    let gc = cos(GRAIN_TURN);
    let grain = noise3(
        vec3<f32>(
            (along * gc - across * gs) / (GRAIN_KM * s),
            (along * gs + across * gc) / (GRAIN_KM * s),
            f32(side),
        ),
        seed ^ SALT_GRAIN,
    );
    return sum * (1.0 + fine_grain * grain.x);
}

// `RidgePlan::texture`, with the seed `base`.
fn ridge_texture(base: u32, band_group: i32, side: u32, along_in: f32, across_in: f32, scale: f32) -> f32 {
    let grow = sqrt(ridge.fit);
    let along = along_in / grow;
    let across = across_in / grow;
    let seed = base ^ SALT_GABOR ^ (bitcast<u32>(band_group) * 0x9e3779b9u);
    let s = ridge.hill_scale;
    let cell = GABOR_CELL * s;
    let x = across / cell;
    let y = along / (GABOR_ASPECT * cell);
    let ix = i32(floor(x));
    let iy = i32(floor(y));
    let texel = 2.0 * ridge.half_texel / grow;
    let corner = 8.0 * PI_4 * GABOR_WIDTH * s;
    var sum = 0.0;
    for (var i = ix - 1; i <= ix + 1; i++) {
        for (var j = iy - 1; j <= iy + 1; j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            for (var n = 0u; n < GABOR_KERNELS; n++) {
                let key = side * 64u + n * 8u;
                let dx = x - f32(i) - unit(hash(vec3<u32>(at, key), seed));
                let dy = y - f32(j) - unit(hash(vec3<u32>(at, key + 1u), seed));
                let r2 = dx * dx + dy * dy;
                if r2 >= 1.0 {
                    continue;
                }
                let octave = ridge_mix(GABOR_OCTAVES.x, GABOR_OCTAVES.y, unit(hash(vec3<u32>(at, key + 2u), seed)));
                let q = exp2(octave);
                let wavelength = corner / q;
                let keep = smooth_between(2.0 * texel, 4.0 * texel, wavelength);
                if keep <= 0.0 {
                    continue;
                }
                let weight = q / pow_precise(1.0 + q * q, 0.5 * (HURST + 1.0));
                let part = (octave - GABOR_OCTAVES.x) / (GABOR_OCTAVES.y - GABOR_OCTAVES.x);
                let stretch = ridge_mix(GABOR_STRETCH.x, GABOR_STRETCH.y, part);
                let angle = 8.0 * PI_4 * unit(hash(vec3<u32>(at, key + 3u), seed));
                let ax = dx * cell;
                let ay = dy * GABOR_ASPECT * cell;
                let phase = (ax * cos(angle) + ay * sin(angle) / stretch) / wavelength
                    + unit(hash(vec3<u32>(at, key + 4u), seed));
                let window = (1.0 - r2) * (1.0 - r2);
                sum += keep * weight * window * cos_turn(phase);
            }
        }
    }
    return sum * ridge.texture_height * scale;
}

// `RidgePlan::walls`.
fn ridge_walls(band_group: i32, side: u32, along: f32, x: f32, floor_half: f32, wall: f32) -> f32 {
    // The last fault is less than `wall` past the floor.
    if x >= floor_half + wall + MOUNT_KM + ridge.half_texel {
        return 0.0;
    }
    let seed = ridge.seed ^ SALT_WALL;
    let key = (bitcast<u32>(band_group) * 2u + side) * 8u;
    let row = wall / f32(WALL_FAULTS);
    var sum = 0.0;
    for (var n = 0; n < WALL_FAULTS; n++) {
        let fault = bitcast<u32>(n);
        let piece = ridge_mix(
            WALL_PIECE.x,
            WALL_PIECE.y,
            unit(hash(vec3<u32>(fault, 0xffffffffu, key), seed)),
        );
        let phase = unit(hash(vec3<u32>(fault, 0xffffffffu, key + 1u), seed));
        let cell = i32(floor(along / piece + phase));
        for (var j = cell - 1; j <= cell + 1; j++) {
            let at = vec2<u32>(fault, bitcast<u32>(j));
            let middle = f32(j) + 0.5 - phase
                + PIECE_JITTER * (2.0 * unit(hash(vec3<u32>(at, key + 2u), seed)) - 1.0);
            let half_len = 0.5 * (1.0 + OVERLAP * unit(hash(vec3<u32>(at, key + 3u), seed)));
            let soft_end = min(ridge.half_texel, MAX_SMOOTH * piece);
            let start = (middle - half_len) * piece;
            let end = (middle + half_len) * piece;
            if along <= start - soft_end || along >= end + soft_end {
                continue;
            }
            let q = (2.0 * along - start - end) / (end - start);
            let taper = ellipse(q, 2.0 * soft_end / (end - start));
            let fault_throw = (0.5 + unit(hash(vec3<u32>(at, key + 4u), seed))) / f32(WALL_FAULTS);
            let jitter = WALL_JITTER * (2.0 * unit(hash(vec3<u32>(at, key + 5u), seed)) - 1.0);
            let place = floor_half + row * (f32(n) + 0.5 + jitter);
            let scarp = max(fault_throw * row / DIP_TAN, 1e-3);
            sum += fault_throw * taper * block(x - place, scarp, MOUNT_KM, ridge.half_texel);
        }
    }
    return sum;
}

// `RidgePlan::lumps`.
fn ridge_lumps(band_group: i32, along: f32, across: f32, cell: f32) -> f32 {
    let seed = ridge.seed ^ SALT_LUMP;
    let a = along / cell;
    let c = across / cell;
    let ia = i32(floor(a));
    let ic = i32(floor(c));
    let key = bitcast<u32>(band_group) * 4u;
    var sum = 0.0;
    for (var i = ia - 1; i <= ia + 1; i++) {
        for (var j = ic - 1; j <= ic + 1; j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            let pa = f32(i) + unit(hash(vec3<u32>(at, key), seed));
            let pc = f32(j) + unit(hash(vec3<u32>(at, key + 1u), seed));
            let radius = ridge_mix(LUMP_SIZE, 1.0, unit(hash(vec3<u32>(at, key + 2u), seed)));
            let tall = unit(hash(vec3<u32>(at, key + 3u), seed));
            let da = a - pa;
            let dc = c - pc;
            sum += tall * tall * bump(sqrt(da * da + dc * dc) / radius);
        }
    }
    return sum;
}

// The numbers of a texel that `ridge_crest_segment` takes.
struct RidgeTexel {
    // The distance along the line with the bend, from the start of crest
    // cell `cell`.
    u: f32,
    cell: i32,
    across: f32,
    past2: f32,
    lift: f32,
    low: f32,
    lens: f32,
    taper: f32,
    fade: f32,
    // The noise of the swell, and the sag, of `RidgePlan::level_in`.
    swell: f32,
    sag: f32,
    // The patch noise of `RidgeNoise`.
    area: f32,
    // The fractal relief of `RidgePlan::level_in`.
    bumps: f32,
    // The band field and the piece field of `RidgeNoise`.
    band: vec3<f32>,
    piece: vec3<f32>,
}

// The age of the sea floor at a distance from the crest, as `age` in
// `RidgePlan::level_in`.
fn ridge_age(d: f32) -> f32 {
    let a = d / ridge.spread;
    return sqrt(a * a + ridge.round * ridge.round) - ridge.round;
}

// The abyssal hills and the texture of a crest segment at a texel. The
// part of the blocks of the segment that they give is
// `scale * (pond(grow * hills, fill) + grow * texture * buried)`.
struct RidgeHillCall {
    side: u32,
    along: f32,
    across: f32,
    area: vec2<f32>,
    scale: f32,
    grow: f32,
    fill: f32,
    buried: f32,
}

// The parts of a crest segment without its hills and texture, and the call
// that gives them. Outside the loop over the segments, the hills need fewer
// registers.
struct RidgeCrestPart {
    parts: vec3<f32>,
    hill: RidgeHillCall,
}

// The rise, the blocks, and the axial high of crest segment `k`, from the
// trace `lower` at its start to the trace `upper` at its end. The steps are
// those of `segment` in `RidgePlan::level_in`.
fn ridge_crest_segment(at: RidgeTexel, k: i32, lower: f32, upper: f32, overlap: vec2<f32>) -> RidgeCrestPart {
    let km = ridge.world_km;
    let v = ridge.spread;
    let level = ridge.level;
    let u = at.u;
    let across = at.across;
    let magma_seed = ridge.seed ^ SALT_MAGMA;
    let crest = ridge_crest_at(k, at.cell, u);
    let off = across - crest;
    let from_crest = sqrt(off * off + at.past2);
    let len = max(upper - lower, SHORTEST_PART * ridge.segment);
    let place = clamp((u - lower) / len, 0.0, 1.0);
    let ends = 0.5 * (1.0 + cos_turn(place));
    let tau = from_crest / v;
    let end = select(k + 1, k, place < 0.5);
    let end_crests = ridge_crests_at(end, at.cell);
    let middle = 0.5 * (end_crests.x + end_crests.y);
    let deeper_noise = noise1(
        (across - middle) / v / SEGMENT_MYR,
        bitcast<u32>(end),
        4u,
        magma_seed,
    ).x;
    let deeper = (1.0 - SEGMENT_CHANGE * (1.0 - deeper_noise)) * (1.0 + SUNK_WANDER * at.band.y);
    let sunk = ridge.segment_depth * clamp(len / ridge.segment, 0.5, 1.5)
        * level * ends * ends * deeper;
    var near = 1.0 - place;
    var next = k + 1;
    if place < 0.5 {
        near = place;
        next = k - 1;
    }
    let hook = max(1.0 - near / HOOK_PART, 0.0);
    let is_transform = ridge_transform(end);
    var fade_out = 0.0;
    var beyond = u - lower - len;
    var overlap_end = overlap.y;
    if place < 0.5 {
        beyond = lower - u;
        overlap_end = overlap.x;
    }
    var jog = 0.5 * smooth_between(-JOG * len, overlap_end, beyond);
    if is_transform {
        fade_out = smooth_between(0.0, 1.0, hook);
        jog = 0.0;
    }
    let next_shift = ridge_crest_at(next, at.cell, u);
    let valley_axis = crest + (next_shift - crest) * jog;
    let valley_off = across - valley_axis;
    let wall_off = valley_off + RAGGED_KM / km * at.piece.y;
    let from_axis = sqrt(wall_off * wall_off + at.past2) * km;
    let wider = 1.0 + WIDTH_BREAK * at.piece.x;
    let floor_half = ridge_mix(FLOOR_HALF.x, FLOOR_HALF.y, ends) * wider;
    let wall = ridge_mix(WALL_WIDTH.x, WALL_WIDTH.y, ends) * wider;
    let grow_end = floor_half + GROW * ridge.spacing + ridge.texel * km;
    let floor_grow = GROW_FLOOR
        * smooth_between(0.0, floor_half, sqrt(valley_off * valley_off + at.past2) * km);
    let grow = floor_grow
        + (1.0 - floor_grow) * smooth_between(0.5 * floor_half, grow_end, min(from_axis, from_crest * km));
    let area = patch_of(RIDGE_PATCH * at.area);
    let local = area.x * area.y;
    let flat_part = grow * (ridge.mean * local + MAGMA_MEAN * MAGMA_RELIEF * level);
    let near_axis = 1.0
        - ridge.valley_part * (1.0 - smooth_between(0.0, RISE_BEND_KM, from_crest * km));
    let from_rise = max(ridge_mix(from_axis / km, from_crest, near_axis), ridge.flat_floor)
        / at.lens;
    let top = ridge.top;
    let foot = ridge.foot;
    let w0 = clamp((foot - ridge_depth(ridge_age(from_rise))) / (foot - top), 0.0, 1.0);
    let curve = w0 * w0 * (1.0 + FOOT) / (w0 + FOOT);
    let w = pow_precise(curve, exp_precise(-SWELL * at.swell)) * (1.0 - at.sag);
    let rise = at.taper * max(w * (at.lift - at.low * flat_part) - at.low * sunk * w * (2.0 - w), 0.0);
    let band_group = ridge_group(k);
    let center = ridge_group_shift(band_group) + (crest - ridge_shift(k));
    let origin = ridge_boundary(ridge_group_start(band_group), at.cell);
    let group_along = (u - origin) * km;
    let wave = noise1(group_along / WAVE_KM, bitcast<u32>(band_group), 2u, magma_seed).x;
    let band = noise1_round(
        ((across - center) / v + WAVE_MYR * wave + BAND_WANDER_MYR * at.band.x) / MAGMA_MYR,
        bitcast<u32>(band_group),
        0u,
        magma_seed,
    );
    let rate = 1.0 + MAGMA_BAND * band.y;
    let grown = pow_precise(rate, -THROW_SPACING);
    let toward = select(1.0, -1.0, (next_shift - crest) * off > 0.0);
    let hill_side = select(0u, 1u, valley_off < 0.0);
    let hill_across_km = sqrt(valley_off * valley_off + at.past2) * km;
    let hill_at = hill_place(
        f32(at.cell) * ridge.segment_km + u * km,
        hill_across_km,
        select(hill_across_km, -hill_across_km, valley_off < 0.0),
    );
    let line_along = hill_at.x;
    let hill_across = max(hill_at.y, 0.0);
    let held = ridge.hill_mean * local * grow * grown;
    let fill = max(2.0 * SEDIMENT_RATE * tau - HILL_LOW * held, 0.0);
    let buried = ridge.hill_height / max(ridge.hill_height + fill, 1e-9);
    let blocks = -(pond(held, fill) - held)
        + grow * grown * (at.bumps * area.x * ridge_mix(1.0, BUMP_OLD, smooth_between(0.0, BUMP_MYR, tau))) * buried
        + grow * MAGMA_RELIEF * 0.5 * (1.0 + band.x);
    let valley = ridge.valley * (1.0 + VALLEY_ALONG * (2.0 * ends - 1.0));
    let down = DOWN * valley * (1.0 - VALLEY_END * fade_out) * bump(from_axis / DOWN_KM)
        * max(1.0 + VALLEY_BREAK * at.piece.z, VALLEY_LEAST);
    var inside = 0.0;
    if toward < 0.0 {
        inside = INSIDE_CORNER;
    }
    let valley_side = select(0u, 1u, wall_off < 0.0);
    let stairs = STAIR * valley * (1.0 + (inside - 1.0) * fade_out)
        * ridge_walls(band_group, valley_side, group_along, from_axis, floor_half, wall);
    let on_floor = 1.0 - smooth_between(floor_half, floor_half + 0.5 * wall, from_axis);
    let cell = max(LUMP_KM, 2.0 * LUMP_TEXELS * ridge.half_texel);
    var lumps = 0.0;
    if on_floor > 0.0 {
        lumps = ridge_lumps(band_group, group_along, valley_off * km, cell);
    }
    let gaps = noise1(group_along / AVR_PIECE_KM, bitcast<u32>(k), 9u, magma_seed).x;
    let ridge_top = smooth_between(AVR_END, 0.5, near) * smooth_between(-AVR_GAPS, AVR_GAPS, gaps);
    let axial_ridge = AVR_HEIGHT * ridge_top * bump(from_axis / AVR_KM);
    let floor_height = LUMP_HEIGHT * lumps * on_floor + axial_ridge;
    let past_walls = smooth_between(floor_half, floor_half + wall, from_axis);
    let young = BAND * valley * past_walls * bump(from_axis / ridge.band_km);
    let relief = stairs - down + young + floor_height * (1.0 - fade_out);
    let axis = level * at.low * at.taper;
    let scale = level * at.low * at.taper * at.fade;
    return RidgeCrestPart(
        vec3<f32>(rise, blocks * scale + relief * axis, ridge.high * bump(from_axis / HIGH_KM) * axis),
        RidgeHillCall(hill_side, line_along, hill_across, area, scale, grow * grown, fill, buried),
    );
}

// The level of a texel on the ridge. `old` is its level from before the
// stroke. The steps are those of `RidgePlan::level`, without the limits.
fn ridge_level(at: RidgePoint, noise: RidgeNoise, old: f32) -> f32 {
    let r = ridge.radius;
    let km = ridge.world_km;
    let v = ridge.spread;
    let level = ridge.level;
    let cell_len = ridge.segment;
    let from_line = sqrt(at.across * at.across + at.past2);
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let lens = TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper;
    let far = from_line / (r * lens);
    let hold = 1.0 - smooth_between(r, RIDGE_REACH * r, from_line);
    // `RidgePlan::bent`.
    let far_line = from_line / (RIDGE_REACH * r);
    let curve = 0.5 * (noise.slow.y - noise.slow.z);
    let along = noise.line.y * smooth_between(0.0, ALONG_FROM * r, from_line);
    let bent = at.rest + along + r * CURVE * curve * far_line * far_line
        + SEAM_KM * ridge.fit / km * noise.seam;
    let cells = floor(bent / cell_len + 0.5);
    let cell = i32(at.cell + cells);
    let u = bent - cells * cell_len;
    let across = at.across + hold * noise.line.x;
    let lift = max(ridge.crest - old, 0.0);
    let low = min(lift / (HILL_TOP * ridge.hill_height / ridge.lift * ridge.level + 1.0), 1.0);
    let fade = 1.0 - smooth_between(HILL_FADE, RIDGE_REACH, far);
    let sag = SAG * clamp(noise.slow.x, 0.0, 1.0);
    let texel_km = 2.0 * ridge.half_texel;
    let line_km = f32(cell) * ridge.segment_km + u * km;
    var bumps = 0.0;
    var total = 0.0;
    var weight = 1.0;
    for (var o = 0u; o < 4u; o++) {
        let size = BUMP_KM * ridge.fit * exp2(-f32(o));
        let turn = BUMP_TURN * f32(o);
        let s = sin_any(turn);
        let c = cos_any(turn);
        let a = line_km / (BUMP_ASPECT * size);
        let b = across * km / size;
        let place = vec3<f32>(c * a - s * b, s * a + c * b, 0.5 + f32(o));
        let keep = smooth_between(2.0 * texel_km, 4.0 * texel_km, size);
        if keep > 0.0 {
            bumps += weight * keep * noise3(place, ridge.seed ^ (SALT_BUMP + o)).x;
        }
        total += weight;
        weight *= BUMP_GAIN;
    }
    let fast = smooth_between(OFFSET_RATE.x, OFFSET_RATE.y, 2.0 * v * km);
    bumps = BUMPS * ridge_mix(1.0, BUMP_FAST, fast) * ridge.hill_height * bumps / total;
    let texel = RidgeTexel(
        u, cell, across, at.past2, lift, low, lens, taper, fade, noise.bend.z, sag, noise.area, bumps,
        noise.band,
        noise.piece,
    );
    let blend_width = ridge.blend;
    // With guides, the turn is that of the guides at each boundary, and the
    // search has one more boundary on each side.
    var turn = vec2<f32>(0.0);
    var i = 0;
    var wide = 1;
    if ridge.guide_count == 0u {
        turn = ridge_turn(across / v);
        i = cell + i32(floor((u - turn.x - ridge_oblique() * across) / cell_len));
    } else {
        i = cell + i32(floor(ridge_guide_base(u, cell, across) / cell_len));
        wide = 2;
    }
    var rise = 0.0;
    var hills = 0.0;
    var deep = 0.0;
    var above = 0.0;
    var ridges = 0.0;
    var below = 0.0;
    var before = 0.0;
    var overlap_below = 0.0;
    // One call for each segment with a weight, at most one less than the
    // boundaries of the search.
    var calls: array<RidgeHillCall, 7>;
    var count = 0u;
    for (var j = i - 1 - wide; j <= i + 2 + wide; j++) {
        var turn_j = turn;
        if ridge.guide_count > 0u {
            turn_j = ridge_guide_turn(ridge_boundary(j, cell), cell, across);
        }
        let trace = ridge_trace(j, cell, across, turn_j);
        let crests = ridge_crests_at(j, cell);
        let shift_before = crests.x;
        let shift_after = crests.y;
        let is_transform = ridge_transform(j);
        var overlap = 0.0;
        if !is_transform {
            let gap_before = ridge_boundary(j, cell) - ridge_boundary(j - 1, cell);
            let gap_after = ridge_boundary(j + 1, cell) - ridge_boundary(j, cell);
            overlap = min(
                OVERLAP_STEP * abs(shift_after - shift_before),
                OVERLAP_GAP * min(gap_before, gap_after),
            );
        }
        let off = (u - trace.x) / sqrt(trace.y * trace.y + 1.0);
        let blend = blend_width + overlap;
        let past = smooth_between(-blend, blend, u - trace.x);
        if j > i - 1 - wide {
            let weight = before - past;
            if weight > 0.0 {
                let segment = ridge_crest_segment(
                    texel,
                    j - 1,
                    below,
                    trace.x,
                    vec2<f32>(overlap_below, overlap),
                );
                let parts = segment.parts;
                rise += weight * parts.x;
                hills += weight * parts.y;
                above += weight * parts.z;
                if segment.hill.scale != 0.0 {
                    calls[count] = segment.hill;
                    calls[count].scale *= weight;
                    count++;
                }
            }
        }
        below = trace.x;
        before = past;
        overlap_below = overlap;
        let offset_km = abs(shift_after - shift_before) * km;
        // The trough and its ridge are at most `width_most` wide.
        let width_most = 0.5 * blend_width + TROUGH_KM_RANGE.y / km;
        let ragged_most = RAGGED_KM / km * abs(noise.piece.y);
        if abs(off) < (TRANSVERSE_AT + TRANSVERSE_WIDTH) * width_most * 1.001 + ragged_most {
            let fz = ridge_fracture(j, offset_km, is_transform, trace.z, noise.fracture);
            let width = 0.5 * blend_width + fz.y / km;
            let ragged = off + RAGGED_KM / km * noise.piece.y;
            let whole = smooth_between(-PIECE_EDGE, PIECE_EDGE, noise.piece.x + PIECE_KEEP);
            deep += fz.x * whole * (1.0 - smooth_between(TROUGH_FLOOR, 1.0, abs(ragged / width)));
            let ridge_at = off - fz.w * TRANSVERSE_AT * width;
            ridges += fz.z * bump(ridge_at / (TRANSVERSE_WIDTH * width));
        }
        if is_transform {
            let nodal = min(NODAL_DEPTH * offset_km, NODAL_MAX);
            let size = blend_width + NODAL_KM / km;
            let long_size = blend_width + NODAL_ALONG_KM / km;
            for (var end = 0; end < 2; end++) {
                var crest = shift_before;
                var other = shift_after;
                if end == 1 {
                    crest = shift_after;
                    other = shift_before;
                }
                // `signum` in Rust is 1 for zero.
                let toward = select(-1.0, 1.0, other - crest >= 0.0);
                let middle = crest + toward * NODAL_IN * long_size;
                let a = off / size;
                let b = (across - middle) / long_size;
                deep += nodal * bump(sqrt(a * a + b * b));
            }
        }
    }
    for (var c = 0u; c < count; c++) {
        let call = calls[c];
        let blocks = call.grow * ridge_hills(ridge.seed, 0, call.side, call.along, call.across, call.area);
        let texture = ridge_texture(ridge.seed, 0, call.side, call.along, call.across, call.area.x);
        hills += call.scale * (pond(blocks, call.fill) + call.grow * texture * call.buried);
    }
    let axis = level * low * taper;
    let room = ABOVE_CREST * ridge.valley * axis;
    let capped = soft_cap(hills + ridges * axis * fade, max(lift - rise, 0.0) + room);
    let up = min(rise + capped, lift + room) - deep * axis * fade + above;
    let change = at.flow * up;
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}

// The numbers of `range.rs`.
const RANGE_BREAK_JITTER = 0.2;
const RANGE_OVERLAP = 0.15;
const RANGE_SHIFT = 0.15;
const RANGE_HALF = 0.6;
const RANGE_CORE_FLAT = 0.15;
const RANGE_CORE = 0.55;
const RANGE_CORE_SHARE = 0.55;
const RANGE_BASE = 0.2;
const RANGE_BREAK = 0u;
const RANGE_SHIFT_CHANNEL = 1u;
const RANGE_HEIGHT = 2u;
const RANGE_PHASE = 4u;

// The hash of piece `j` of ridge `k`. The seed has the salt of the range.
fn range_hash(k: i32, j: i32, c: u32) -> u32 {
    return hash(vec3<u32>(bitcast<u32>(k), bitcast<u32>(j), c), ridge.seed);
}

// `RangePlan::start`, from the start of cell `cell`.
fn range_start(k: i32, j: i32, cell: i32, phase: f32) -> f32 {
    let jitter = RANGE_BREAK_JITTER * (2.0 * unit(range_hash(k, j, RANGE_BREAK)) - 1.0);
    return (f32(j - cell) + phase + jitter) * ridge.range_piece;
}

// `RangePlan::ridge_part`. The distance along the line is `rest` from the
// start of cell `cell`.
fn range_part(cell: i32, rest: f32, across: f32) -> f32 {
    let spacing = ridge.range_spacing;
    let piece = ridge.range_piece;
    let o = RANGE_OVERLAP * piece;
    let half = RANGE_HALF * spacing;
    let k0 = i32(round(across / spacing));
    var part = 0.0;
    for (var k = k0 - 2; k <= k0 + 2; k++) {
        let phase = unit(range_hash(k, 0, RANGE_PHASE));
        let j0 = cell + i32(floor(rest / piece - phase));
        for (var j = j0 - 1; j <= j0 + 1; j++) {
            let b0 = range_start(k, j, cell, phase);
            let b1 = range_start(k, j + 1, cell, phase);
            let along = smooth_between(b0 - o, b0 + o, rest)
                * (1.0 - smooth_between(b1 - o, b1 + o, rest));
            let shift = RANGE_SHIFT * (2.0 * unit(range_hash(k, j, RANGE_SHIFT_CHANNEL)) - 1.0);
            let center = spacing * (f32(k) + shift) + ridge.range_tilt * (rest - 0.5 * (b0 + b1));
            let height = 0.75 + 0.25 * unit(range_hash(k, j, RANGE_HEIGHT));
            part = max(part, height * along * bump(abs(across - center) / half));
        }
    }
    return part;
}

// The level of a texel on the range. `old` is its level from before the
// stroke. The steps are those of `RangePlan::level`, without the limits.
fn range_level(at: RidgePoint, old: f32) -> f32 {
    let r = ridge.radius;
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let d = sqrt(at.across * at.across + at.past2) / (r * (TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper));
    let core = 1.0 - smooth_between(RANGE_CORE_FLAT, RANGE_CORE, d);
    let foot = 1.0 - smooth_between(0.0, 1.0, d);
    let envelope = RANGE_CORE_SHARE * core + (1.0 - RANGE_CORE_SHARE) * foot;
    if envelope <= 0.0 {
        return old;
    }
    let part = range_part(i32(at.cell), at.rest, at.across);
    let ridges = RANGE_BASE + (1.0 - RANGE_BASE) * part;
    let change = ridge.range_height * at.flow * taper * envelope * ridges;
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}

// The numbers of `trench.rs`, with a `TRENCH_` prefix.
const TRENCH_DEEP_WIDE_KM = 400.0;
const TRENCH_DEEP_WIDE = 0.3;
const TRENCH_DEEP_FINE_KM = 100.0;
const TRENCH_DEEP_FINE = 0.12;
const TRENCH_BEND_VARY = 0.25;
const TRENCH_BEND_VARY_KM = 300.0;
const TRENCH_BEND_FINE = 0.08;
const TRENCH_BEND_FINE_KM = 90.0;
const TRENCH_LINE_COARSE = 2.0;
const TRENCH_LINE_SLOPE = 0.05;
const TRENCH_DENT_FROM_M = 300.0;
const TRENCH_DENT_KM_PER_M = 0.008;
const TRENCH_DENT_MOST = 0.5;
const TRENCH_DENT_FADE_LOW = 0.5;
const TRENCH_DENT_FADE_HIGH = 1.5;
const TRENCH_DENT_RISE = 0.25;
const TRENCH_FAULT_SPACING_LOW = 0.7;
const TRENCH_FAULT_SPACING_HIGH = 1.5;
const TRENCH_FAULT_SPACING_VARY = 0.15;
const TRENCH_FAULT_SPACING_VARY_KM = 250.0;
const TRENCH_FAULT_THROW_LOW = 0.6;
const TRENCH_FAULT_THROW_HIGH = 1.5;
const TRENCH_FAULT_THROW_VARY = 0.35;
const TRENCH_FAULT_THROW_VARY_KM = 120.0;
const TRENCH_FLOOR_KM = 1.5;
const TRENCH_FLOOR_VARY = 0.7;
const TRENCH_FLOOR_VARY_KM = 25.0;
const TRENCH_AXIS_WANDER_KM = 1.5;
const TRENCH_AXIS_WANDER_LENGTH_KM = 45.0;
const TRENCH_FAULT_KM = 6.0;
const TRENCH_FAULT_TEXELS = 3.0;
const TRENCH_FAULT_JITTER = 0.25;
const TRENCH_FAULT_WANDER = 0.6;
const TRENCH_FAULT_WANDER_KM = 60.0;
const TRENCH_FAULT_LENGTH_KM = 40.0;
const TRENCH_THROW_PART = 0.15;
const TRENCH_THROW_MAX_M = 500.0;
const TRENCH_SCARP_KM = 0.8;
const TRENCH_TILTED = 0.6;
const TRENCH_GRABENS = 0.2;
const TRENCH_WALL_ACCRETIONARY = 1.0;
const TRENCH_WALL_ERODING = 0.55;
const TRENCH_LOWER_WIDTH = 0.45;
const TRENCH_LOWER_SHARE = 0.6;
const TRENCH_WALL_VARY = 0.15;
const TRENCH_WALL_VARY_KM = 200.0;
const TRENCH_WALL_EDGE_WIDE = 0.12;
const TRENCH_WALL_EDGE_WIDE_KM = 35.0;
const TRENCH_WALL_EDGE_FINE = 0.06;
const TRENCH_WALL_EDGE_FINE_KM = 11.0;
const TRENCH_PRISM_KM = 12.0;
const TRENCH_PRISM_TEXELS = 4.0;
const TRENCH_PRISM_PIECE_KM = 35.0;
const TRENCH_PRISM_BREAK = 0.4;
const TRENCH_PRISM_OVERLAP = 0.25;
const TRENCH_PRISM_BOW = 0.6;
const TRENCH_PRISM_SWELL_KM = 12.0;
const TRENCH_PRISM_LOW_PART = 0.25;
const TRENCH_PRISM_TOP_LOW = 0.35;
const TRENCH_PRISM_TOP_HIGH = 0.6;
const TRENCH_PRISM_SHIFT = 0.2;
const TRENCH_PRISM_WANDER = 0.3;
const TRENCH_PRISM_WANDER_KM = 40.0;
const TRENCH_PRISM_ECHELON = 0.5;
const TRENCH_PRISM_FRONT = 0.25;
const TRENCH_PRISM_BACK = 0.55;
const TRENCH_PRISM_LOW_M = 150.0;
const TRENCH_PRISM_HIGH_M = 400.0;
const TRENCH_BASIN_WIDTH = 0.8;
const TRENCH_BASIN_DEPTH = 0.2;
const TRENCH_BASIN_VARY = 0.2;
const TRENCH_BASIN_VARY_KM = 150.0;
const TRENCH_ROUGH_ACCRETIONARY = 0.18;
const TRENCH_ROUGH_ERODING = 0.27;
const TRENCH_BLOCK_ACCRETIONARY = 0.4;
const TRENCH_BLOCK_ERODING = 0.6;
const TRENCH_BLOCK_WIDE_ALONG_KM = 14.0;
const TRENCH_BLOCK_WIDE_ACROSS_KM = 9.0;
const TRENCH_BLOCK_FINE_ALONG_KM = 6.0;
const TRENCH_BLOCK_FINE_ACROSS_KM = 4.0;
const TRENCH_BLOCK_FINE = 0.5;
const TRENCH_BLOCK_EDGE = 0.25;
const TRENCH_BLOCK_WARP = 0.8;
const TRENCH_BLOCK_WARP_KM = 20.0;
const TRENCH_BLOCK_RISE_0 = 0.3;
const TRENCH_BLOCK_RISE_1 = 0.55;
const TRENCH_BLOCK_RISE_2 = 0.9;
const TRENCH_BLOCK_RISE_3 = 1.1;
const TRENCH_BLOCK_PAST = 0.3;
const TRENCH_BLOCK_DOWN = 0.6;
const TRENCH_SCAR_CELL_KM = 30.0;
const TRENCH_SCAR_NARROW_KM = 8.0;
const TRENCH_SCAR_WIDE_KM = 20.0;
const TRENCH_SCAR_TEXELS = 4.0;
const TRENCH_SCAR_DEPTH = 0.1;
const TRENCH_SCAR_HEAD_LOW = 0.65;
const TRENCH_SCAR_HEAD_HIGH = 0.85;
const TRENCH_SCAR_LENGTH = 0.5;
const TRENCH_SCAR_HEAD_KM = 1.0;
const TRENCH_SCAR_HEAD_TEXELS = 1.5;
const SALT_TRENCH_DEEP = 0x74726e63u;
const SALT_TRENCH_LINE = 0x61786973u;
const SALT_TRENCH_FAULT = 0x666c7473u;
const SALT_TRENCH_PRISM = 0x7072736du;
const SALT_TRENCH_ROUGH = 0x72676877u;
const SALT_TRENCH_SCAR = 0x73637273u;
const SALT_TRENCH_BLOCK = 0x626c6b73u;
const TRENCH_FRONT_VARY = 0.06;
const TRENCH_FRONT_VARY_KM = 300.0;
const TRENCH_FRONT_WANDER_KM = 15.0;
const TRENCH_FRONT_WANDER_LENGTH_KM = 110.0;
const TRENCH_PLATFORM_M = 700.0;
const TRENCH_PLATFORM_VARY = 0.5;
const TRENCH_PLATFORM_VARY_KM = 160.0;
const TRENCH_PLATFORM_BEHIND_KM = 15.0;
const TRENCH_PLATFORM_HALF_KM = 45.0;
const TRENCH_PLATFORM_HALF_VARY = 0.25;
const TRENCH_PLATFORM_HALF_VARY_KM = 200.0;
const TRENCH_PLATFORM_ROUGH_M = 200.0;
const TRENCH_APRON = 0.3;
const TRENCH_APRON_RADII = 2.2;
const TRENCH_VOLCANO_CELL_KM = 55.0;
const TRENCH_VOLCANO_GAP = 0.12;
const TRENCH_VOLCANO_JITTER = 0.3;
const TRENCH_VOLCANO_BEHIND_KM = 20.0;
const TRENCH_VOLCANO_LOW_M = 1500.0;
const TRENCH_VOLCANO_HIGH_M = 3400.0;
const TRENCH_VOLCANO_VARY = 0.25;
const TRENCH_VOLCANO_VARY_KM = 200.0;
const TRENCH_VOLCANO_RATIO_LOW = 0.12;
const TRENCH_VOLCANO_RATIO_HIGH = 0.18;
const TRENCH_SATELLITE_RATIO_LOW = 0.15;
const TRENCH_SATELLITE_RATIO_HIGH = 0.22;
const TRENCH_VOLCANO_LOBE_2 = 0.1;
const TRENCH_VOLCANO_LOBE_3 = 0.06;
const TRENCH_GULLY = 0.15;
const TRENCH_VOLCANO_TEXELS = 2.0;
const TRENCH_CALDERA = 0.4;
const TRENCH_CALDERA_RADII_LOW = 0.07;
const TRENCH_CALDERA_RADII_HIGH = 0.13;
const TRENCH_CALDERA_DEPTH_LOW = 0.05;
const TRENCH_CALDERA_DEPTH_HIGH = 0.12;
const TRENCH_SATELLITES = 4u;
const TRENCH_SATELLITE_TURN = 1.0;
const TRENCH_SATELLITE_STEP_LOW_KM = 6.0;
const TRENCH_SATELLITE_STEP_HIGH_KM = 11.0;
const TRENCH_SATELLITE_JITTER_KM = 3.0;
const TRENCH_SATELLITE_HEIGHT_LOW = 0.3;
const TRENCH_SATELLITE_HEIGHT_HIGH = 0.7;
const TRENCH_SATELLITE_FALL = 0.8;
const TRENCH_SMALL = 4u;
const TRENCH_SMALL_BEHIND_LOW_KM = -25.0;
const TRENCH_SMALL_BEHIND_HIGH_KM = 55.0;
const TRENCH_SMALL_LOW_M = 300.0;
const TRENCH_SMALL_HIGH_M = 1300.0;
const TRENCH_BACK_GAP_VARY = 0.3;
const TRENCH_BACK_GAP_VARY_KM = 220.0;
const TRENCH_MASSIF_M = 1600.0;
const TRENCH_MASSIF_FROM = 0.6;
const TRENCH_MASSIF_RISE_KM = 70.0;
const TRENCH_MASSIF_FALL_KM = 80.0;
const TRENCH_MASSIF_VARY = 0.3;
const TRENCH_MASSIF_VARY_KM = 250.0;
const TRENCH_MASSIF_PAST_KM = 90.0;
const TRENCH_CRUST_M = 750.0;
const TRENCH_BACK_STEPS = 3.0;
const SALT_TRENCH_MASSIF = 0x6d617373u;
const TRENCH_BACK_WANDER_FINE_KM = 4.0;
const TRENCH_BACK_WANDER_FINE_LENGTH_KM = 80.0;
const TRENCH_BACK_SEGMENT_KM = 60.0;
const TRENCH_BACK_OFFSET_KM = 12.0;
const TRENCH_BACK_JOG_KM = 6.0;
const TRENCH_BACK_SEGMENT_JITTER = 0.35;
const TRENCH_BACK_HALF_KM = 85.0;
const TRENCH_BACK_HALF_VARY = vec3<f32>(0.45, 0.2, 0.1);
const TRENCH_BACK_HALF_VARY_KM = vec3<f32>(350.0, 100.0, 30.0);
const TRENCH_BACK_HALF_LEAST_KM = 20.0;
const TRENCH_BACK_SIDE_BLEND_KM = 10.0;
const TRENCH_BACK_RAGGED_KM = vec2<f32>(12.0, 5.0);
const TRENCH_BACK_RAGGED_SIZE_KM = vec2<f32>(25.0, 10.0);
const TRENCH_CAP_RELAX_M = 4000.0;
const TRENCH_BACK_LINE_COARSE_KM = 200.0;
const TRENCH_BACK_LINE_ALONG_FINE_KM = 20.0;
const TRENCH_BACK_LINE_SLOPE = vec2<f32>(0.04, 0.015);
const TRENCH_BACK_HOLD_KM = 15.0;
const TRENCH_BACK_SHAPE = 20u;
const SALT_TRENCH_BACK_LINE = 0x626b6c66u;
const TRENCH_BACK_EDGE_KM = 36.0;
const TRENCH_BACK_RATE_MM = 40.0;
const TRENCH_BACK_DEEPER_M = 800.0;
const TRENCH_BACK_VALLEY_M = 400.0;
const TRENCH_BACK_VALLEY_KM = 10.0;
const TRENCH_BACK_VALLEY_VARY = 0.5;
const TRENCH_BACK_VALLEY_VARY_KM = 60.0;
const TRENCH_BACK_HILL_FROM_KM = 4.0;
const TRENCH_BACK_HILL_DENSITY = 1.0;
const TRENCH_BACK_HILL_SHORT = 1.7;
const TRENCH_BACK_WARP_KM = vec2<f32>(3.0, 5.0);
const TRENCH_BACK_WARP_COARSE_KM = vec2<f32>(5.0, 8.0);
const TRENCH_BACK_WARP_COARSE_SIZE_KM = vec2<f32>(110.0, 45.0);
const TRENCH_BACK_CALM_KM = 120.0;
const TRENCH_BACK_BUSY = vec2<f32>(0.1, 0.6);
const TRENCH_BACK_WARP_SIZE_KM = vec2<f32>(40.0, 16.0);
const SALT_TRENCH_BACK_WARP = 0x62777270u;
const SALT_TRENCH_ARC = 0x61726373u;
const SALT_TRENCH_BACK = 0x6261636bu;
const SALT_TRENCH_ARC_FIELD = 0x61726366u;
const SALT_TRENCH_ARC_ROUGH = 0x61726372u;
const TRENCH_REMNANT_M = 1100.0;
const TRENCH_REMNANT_VARY = 0.25;
const TRENCH_REMNANT_VARY_KM = 180.0;
const TRENCH_REMNANT_FACE_KM = 33.0;
const TRENCH_REMNANT_FACE_VARY = 0.2;
const TRENCH_REMNANT_FACE_VARY_KM = 120.0;
const TRENCH_REMNANT_BACK_KM = 80.0;
const TRENCH_REMNANT_ROUGH_M = 150.0;
const TRENCH_REMNANT_CELL_KM = 40.0;
const TRENCH_REMNANT_CONES = 8u;
const TRENCH_REMNANT_FEWEST = 3u;
const TRENCH_REMNANT_SPREAD_LOW_KM = 5.0;
const TRENCH_REMNANT_SPREAD_HIGH_KM = 90.0;
const TRENCH_REMNANT_LOW_M = 600.0;
const TRENCH_REMNANT_HIGH_M = 2700.0;
const TRENCH_REMNANT_RATIO_LOW = 0.09;
const TRENCH_REMNANT_RATIO_HIGH = 0.14;
const TRENCH_REMNANT_CAP_LOW_M = 100.0;
const TRENCH_REMNANT_CAP_HIGH_M = 900.0;
const TRENCH_CAP_ROUND_M = 120.0;
const TRENCH_TERRACE_M = -1300.0;
const TRENCH_TERRACE_ROUGH_M = 120.0;
const TRENCH_TERRACE_KM = 60.0;
const TRENCH_TERRACE_VARY = 0.9;
const TRENCH_TERRACE_VARY_KM = 150.0;
const TRENCH_TERRACE_VARY_FINE = 0.4;
const TRENCH_TERRACE_VARY_FINE_KM = 50.0;
const TRENCH_TERRACE_BLOCK_M = 400.0;
const TRENCH_TERRACE_BLOCK_ALONG_KM = 35.0;
const TRENCH_TERRACE_BLOCK_ACROSS_KM = 20.0;
const TRENCH_TERRACE_FOOT_KM = 15.0;
const TRENCH_TERRACE_FOOT_LENGTH_KM = 40.0;
const TRENCH_SLOPE_KM = 35.0;
const TRENCH_TERRACE_EDGE_KM = 50.0;
const TRENCH_COAST_WOBBLE_KM = 8.0;
const TRENCH_COAST_WOBBLE_LENGTH_KM = 30.0;
const TRENCH_BURIED = 0.08;
const TRENCH_FILL_M = 900.0;
const TRENCH_SWELL_M = 330.0;
const TRENCH_KNOLLS = 7u;
const TRENCH_KNOLLS_FEWEST = 3u;
const TRENCH_KNOLL_CELL_KM = 40.0;
const TRENCH_KNOLL_LOW_M = 150.0;
const TRENCH_KNOLL_HIGH_M = 800.0;
const TRENCH_KNOLL_RATIO_LOW = 0.08;
const TRENCH_KNOLL_RATIO_HIGH = 0.15;
const TRENCH_SHOULDER_M = 500.0;
const TRENCH_SHOULDER_VARY = 0.3;
const TRENCH_SHOULDER_VARY_KM = 200.0;
const TRENCH_SHOULDER_IN_KM = 20.0;
const TRENCH_SHOULDER_OUT_KM = 90.0;
const TRENCH_ISLAND_CELL_KM = 120.0;
const TRENCH_ISLAND_PART = 0.6;
const TRENCH_ISLAND_SPREAD_NEAR = 0.6;
const TRENCH_ISLAND_SPREAD_FAR_KM = 10.0;
const TRENCH_ISLAND_LOW_M = 1500.0;
const TRENCH_ISLAND_HIGH_M = 3200.0;
const SALT_TRENCH_FAR = 0x66617273u;
const SALT_TRENCH_SWELL = 0x73776c6cu;

// The settings of the profile at one place along the axis, as `Section` in
// `trench.rs`.
struct TrenchSection {
    depth: f32,
    bend: f32,
    amp: f32,
}

// The sine of PI / 4 times `x`. The steps take the angle to less than
// PI / 4 and use the series.
fn trench_sin_quarter(x: f32) -> f32 {
    let m = round(x / 4.0);
    let f = x / 4.0 - m;
    let half = vec2<f32>(2.0 * PI_4 * f);
    var s = 2.0 * sin_series(half).x * cos_series(half).x;
    if (i32(m) & 1) != 0 {
        s = -s;
    }
    return s;
}

// `caldwell` in `trench.rs`.
fn trench_caldwell(x: f32) -> f32 {
    return 1.4142135623730951 * exp_precise(-PI_4 * (x + 1.0)) * trench_sin_quarter(x);
}

// `lattice2` in `trench.rs`.
fn trench_lattice2(x: f32, y: f32, tx: f32, ty: f32, octave: u32, seed: u32) -> f32 {
    let i = i32(floor(x));
    let j = i32(floor(y));
    let v00 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(i), bitcast<u32>(j), octave), seed)) - 1.0;
    let v10 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(i + 1), bitcast<u32>(j), octave), seed)) - 1.0;
    let v01 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(i), bitcast<u32>(j + 1), octave), seed)) - 1.0;
    let v11 = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(i + 1), bitcast<u32>(j + 1), octave), seed)) - 1.0;
    let low = v00 + (v10 - v00) * tx;
    let high = v01 + (v11 - v01) * tx;
    return low + (high - low) * ty;
}

// `noise2` in `trench.rs`.
fn trench_noise2(x: f32, y: f32, octave: u32, seed: u32) -> f32 {
    let sx = x - floor(x);
    let sy = y - floor(y);
    let tx = sx * sx * (3.0 - 2.0 * sx);
    let ty = sy * sy * (3.0 - 2.0 * sy);
    return trench_lattice2(x, y, tx, ty, octave, seed);
}

// `steps2` in `trench.rs`.
fn trench_steps2(x: f32, y: f32, octave: u32, seed: u32) -> f32 {
    return trench_steps2_with(x, y, vec2<f32>(TRENCH_BLOCK_EDGE), octave, seed);
}

// `steps2_with` in `trench.rs`.
fn trench_steps2_with(x: f32, y: f32, edge: vec2<f32>, octave: u32, seed: u32) -> f32 {
    let tx = smooth_between(0.5 - edge.x, 0.5 + edge.x, x - floor(x));
    let ty = smooth_between(0.5 - edge.y, 0.5 + edge.y, y - floor(y));
    return trench_lattice2(x, y, tx, ty, octave, seed);
}

// The half width of a block step on a cell of `cell` kilometers, as in
// `TrenchPlan::blocks`.
fn trench_block_edge(cell: f32) -> f32 {
    return min(max(TRENCH_BLOCK_EDGE, ridge.half_texel / cell), 0.5);
}

// `TrenchPlan::section`. The depth is in `range_height`, and π/4 times the
// flexural parameter in `range_spacing`.
fn trench_section(u_km: f32, amp: f32) -> TrenchSection {
    let seed = ridge.seed ^ SALT_TRENCH_DEEP;
    let field = 1.0
        + TRENCH_DEEP_WIDE * noise1(u_km / TRENCH_DEEP_WIDE_KM, 0u, 0u, seed).x
        + TRENCH_DEEP_FINE * noise1(u_km / TRENCH_DEEP_FINE_KM, 1u, 0u, seed).x;
    let vary = 1.0 + TRENCH_BEND_VARY * noise1(u_km / TRENCH_BEND_VARY_KM, 2u, 0u, seed).x
        + TRENCH_BEND_FINE * noise1(u_km / TRENCH_BEND_FINE_KM, 10u, 0u, seed).x;
    return TrenchSection(ridge.range_height * field * amp, ridge.range_spacing * vary, amp);
}

// `TrenchPlan::faults`. Half of the texel width in kilometers is in
// `half_texel`.
fn trench_faults(u_km: f32, xp: f32, s: TrenchSection) -> f32 {
    let texel = 2.0 * ridge.half_texel;
    let seed = ridge.seed ^ SALT_TRENCH_FAULT;
    let stroke_spacing = TRENCH_FAULT_SPACING_LOW + (TRENCH_FAULT_SPACING_HIGH
        - TRENCH_FAULT_SPACING_LOW) * unit(hash(vec3<u32>(0u, 0u, 7u), seed));
    let stroke_throw = TRENCH_FAULT_THROW_LOW + (TRENCH_FAULT_THROW_HIGH
        - TRENCH_FAULT_THROW_LOW) * unit(hash(vec3<u32>(0u, 1u, 7u), seed));
    let vary_spacing = 1.0 + TRENCH_FAULT_SPACING_VARY
        * noise1(u_km / TRENCH_FAULT_SPACING_VARY_KM, 5u, 0u, seed).x;
    let vary_throw = 1.0 + TRENCH_FAULT_THROW_VARY
        * noise1(u_km / TRENCH_FAULT_THROW_VARY_KM, 6u, 0u, seed).x;
    let spacing = max(TRENCH_FAULT_KM * stroke_spacing * vary_spacing, TRENCH_FAULT_TEXELS * texel);
    let scarp = max(TRENCH_SCARP_KM, texel);
    let most = min(TRENCH_THROW_PART * s.depth, TRENCH_THROW_MAX_M * s.amp) * stroke_throw
        * vary_throw;
    let wander = TRENCH_FAULT_WANDER * spacing
        * noise1(u_km / TRENCH_FAULT_WANDER_KM, 3u, 0u, seed).x;
    let k = i32(floor((xp - wander) / spacing));
    var sum = 0.0;
    for (var j = k - 1; j <= k + 1; j++) {
        let ja = bitcast<u32>(j);
        let jb = bitcast<u32>(j + 1);
        let a = spacing * (f32(j) + TRENCH_FAULT_JITTER
            * (2.0 * unit(hash(vec3<u32>(ja, 0u, 0u), seed)) - 1.0)) + wander;
        let b = spacing * (f32(j + 1) + TRENCH_FAULT_JITTER
            * (2.0 * unit(hash(vec3<u32>(jb, 0u, 0u), seed)) - 1.0)) + wander;
        let window = smooth_between(a - 0.5 * scarp, a + 0.5 * scarp, xp)
            - smooth_between(b - 0.5 * scarp, b + 0.5 * scarp, xp);
        if window <= 0.0 {
            continue;
        }
        let middle = 0.5 * (a + b) / s.bend - 1.0;
        let grow = 1.0 - smooth_between(-1.0, 1.0, middle);
        let fade = noise1(u_km / TRENCH_FAULT_LENGTH_KM, ja, 4u, seed).x;
        let fault_throw = most * grow * smooth_between(-0.3, 0.3, fade)
            * (0.6 + 0.4 * unit(hash(vec3<u32>(ja, 1u, 0u), seed)));
        let kind = unit(hash(vec3<u32>(ja, 2u, 0u), seed));
        var block = 0.5 * fault_throw;
        if kind < TRENCH_TILTED {
            let t = clamp((xp - a) / (b - a), 0.0, 1.0);
            block = fault_throw * (0.5 - t);
        } else if kind < TRENCH_TILTED + TRENCH_GRABENS {
            block = -0.5 * fault_throw;
        }
        sum += window * block;
    }
    return sum * smooth_between(0.0, spacing, xp);
}

// `TrenchPlan::wall_km`. The margin is in `range_piece`: 0 for an
// accretionary margin, 1 for an eroding margin.
fn trench_wall(u_km: f32, s: TrenchSection) -> f32 {
    var part = TRENCH_WALL_ACCRETIONARY;
    if ridge.range_piece > 0.5 {
        part = TRENCH_WALL_ERODING;
    }
    let seed = ridge.seed ^ SALT_TRENCH_DEEP;
    let vary = TRENCH_WALL_VARY * noise1(u_km / TRENCH_WALL_VARY_KM, 3u, 0u, seed).x
        + TRENCH_WALL_EDGE_WIDE * noise1(u_km / TRENCH_WALL_EDGE_WIDE_KM, 8u, 0u, seed).x
        + TRENCH_WALL_EDGE_FINE * noise1(u_km / TRENCH_WALL_EDGE_FINE_KM, 9u, 0u, seed).x;
    return part * s.bend * (1.0 + vary);
}

// `TrenchPlan::floor`: the middle of the axis floor and its widths toward
// the incoming plate and toward the overriding plate.
fn trench_floor(u_km: f32) -> vec3<f32> {
    let seed = ridge.seed ^ SALT_TRENCH_DEEP;
    let base = ridge.half_texel;
    let incoming = base + TRENCH_FLOOR_KM
        * (1.0 + TRENCH_FLOOR_VARY * noise1(u_km / TRENCH_FLOOR_VARY_KM, 5u, 0u, seed).x);
    let overriding = base + TRENCH_FLOOR_KM
        * (1.0 + TRENCH_FLOOR_VARY * noise1(u_km / TRENCH_FLOOR_VARY_KM, 6u, 0u, seed).x);
    let middle = TRENCH_AXIS_WANDER_KM
        * noise1(u_km / TRENCH_AXIS_WANDER_LENGTH_KM, 7u, 0u, seed).x;
    return vec3<f32>(middle, incoming, overriding);
}

// `TrenchPlan::prism`.
fn trench_prism(u_km: f32, yp: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_PRISM;
    let spacing = max(TRENCH_PRISM_KM, TRENCH_PRISM_TEXELS * 2.0 * ridge.half_texel);
    let piece = TRENCH_PRISM_PIECE_KM;
    let overlap = TRENCH_PRISM_OVERLAP * piece;
    var side = 1.0;
    if (hash(vec3<u32>(0u, 0u, 4u), seed) & 1u) != 0u {
        side = -1.0;
    }
    let tilt = side * TRENCH_PRISM_ECHELON * spacing / piece;
    let k0 = i32(round(yp / spacing));
    var best = 0.0;
    for (var k = k0 - 2; k <= k0 + 2; k++) {
        let kb = bitcast<u32>(k);
        let phase = unit(hash(vec3<u32>(kb, 0u, 0u), seed));
        let wander = TRENCH_PRISM_WANDER
            * noise1(u_km / TRENCH_PRISM_WANDER_KM, kb, 3u, seed).x;
        let j0 = i32(floor(u_km / piece - phase));
        for (var j = j0 - 1; j <= j0 + 1; j++) {
            let ja = bitcast<u32>(j);
            let jb = bitcast<u32>(j + 1);
            let b0 = (f32(j) + phase + TRENCH_PRISM_BREAK
                * (2.0 * unit(hash(vec3<u32>(kb, ja, 1u), seed)) - 1.0)) * piece;
            let b1 = (f32(j + 1) + phase + TRENCH_PRISM_BREAK
                * (2.0 * unit(hash(vec3<u32>(kb, jb, 1u), seed)) - 1.0)) * piece;
            let along = smooth_between(b0 - overlap, b0 + overlap, u_km)
                * (1.0 - smooth_between(b1 - overlap, b1 + overlap, u_km));
            if along <= 0.0 {
                continue;
            }
            let shift = TRENCH_PRISM_SHIFT * (2.0 * unit(hash(vec3<u32>(kb, ja, 2u), seed)) - 1.0);
            let middle = 0.5 * (b0 + b1);
            let q = clamp((u_km - middle) / (0.5 * (b1 - b0)), -1.0, 1.0);
            let bow = TRENCH_PRISM_BOW * (2.0 * unit(hash(vec3<u32>(kb, ja, 5u), seed)) - 1.0)
                * (1.0 - q * q);
            let center = spacing * (f32(k) + shift + wander + bow) + tilt * (u_km - middle);
            let d = yp - center;
            var width = TRENCH_PRISM_BACK * spacing;
            if d < 0.0 {
                width = TRENCH_PRISM_FRONT * spacing;
            }
            let swell = noise1(u_km / TRENCH_PRISM_SWELL_KM, kb, 6u, seed).x;
            let height = (TRENCH_PRISM_LOW_M + (TRENCH_PRISM_HIGH_M - TRENCH_PRISM_LOW_M)
                * unit(hash(vec3<u32>(kb, ja, 3u), seed)))
                * (TRENCH_PRISM_LOW_PART + (1.0 - TRENCH_PRISM_LOW_PART)
                * smooth_between(-0.6, 0.6, swell));
            best = max(best, height * along * bump(abs(d) / width));
        }
    }
    return best;
}

// `TrenchPlan::roughness`.
fn trench_roughness(u_km: f32, yp: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_ROUGH;
    let texel = 2.0 * ridge.half_texel;
    let fade = vec4<f32>(
        smooth_between(texel, 1.5 * texel, 12.0),
        smooth_between(texel, 1.5 * texel, 6.0),
        smooth_between(texel, 1.5 * texel, 3.0),
        smooth_between(texel, 1.5 * texel, 1.5),
    );
    let sum = fade.x * (2.0 * abs(trench_noise2(u_km / 12.0, yp / 25.0, 0u, seed)) - 1.0)
        + fade.y * 0.6 * (2.0 * abs(trench_noise2(u_km / 6.0, yp / 12.0, 1u, seed)) - 1.0)
        + fade.z * 0.36 * (2.0 * abs(trench_noise2(u_km / 3.0, yp / 6.0, 2u, seed)) - 1.0)
        + fade.w * 0.2 * (2.0 * abs(trench_noise2(u_km / 1.5, yp / 3.0, 3u, seed)) - 1.0);
    return sum / 2.16;
}

// `TrenchPlan::blocks`.
fn trench_blocks(u_km: f32, yp: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_BLOCK;
    let du = TRENCH_BLOCK_WARP
        * trench_noise2(u_km / TRENCH_BLOCK_WARP_KM, yp / TRENCH_BLOCK_WARP_KM, 4u, seed);
    let dy = TRENCH_BLOCK_WARP
        * trench_noise2(u_km / TRENCH_BLOCK_WARP_KM, yp / TRENCH_BLOCK_WARP_KM, 5u, seed);
    let wide = vec2<f32>(
        trench_block_edge(TRENCH_BLOCK_WIDE_ALONG_KM),
        trench_block_edge(TRENCH_BLOCK_WIDE_ACROSS_KM),
    );
    let fine = vec2<f32>(
        trench_block_edge(TRENCH_BLOCK_FINE_ALONG_KM),
        trench_block_edge(TRENCH_BLOCK_FINE_ACROSS_KM),
    );
    let sum = trench_steps2_with(u_km / TRENCH_BLOCK_WIDE_ALONG_KM + du,
            yp / TRENCH_BLOCK_WIDE_ACROSS_KM + dy, wide, 0u, seed)
        + TRENCH_BLOCK_FINE * trench_steps2_with(u_km / TRENCH_BLOCK_FINE_ALONG_KM + du,
            yp / TRENCH_BLOCK_FINE_ACROSS_KM + dy, fine, 1u, seed);
    return sum / (1.0 + TRENCH_BLOCK_FINE);
}

// `TrenchPlan::scars`.
fn trench_scars(u_km: f32, yp: f32, wall: f32, s: TrenchSection) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_SCAR;
    let texel = 2.0 * ridge.half_texel;
    let head_width = max(TRENCH_SCAR_HEAD_KM, TRENCH_SCAR_HEAD_TEXELS * texel);
    let length = TRENCH_SCAR_LENGTH * wall;
    let c0 = i32(floor(u_km / TRENCH_SCAR_CELL_KM));
    var deepest = 0.0;
    for (var c = c0 - 1; c <= c0 + 1; c++) {
        let cb = bitcast<u32>(c);
        let center = (f32(c) + 0.2 + 0.6 * unit(hash(vec3<u32>(cb, 0u, 0u), seed)))
            * TRENCH_SCAR_CELL_KM;
        let width = max(TRENCH_SCAR_NARROW_KM + (TRENCH_SCAR_WIDE_KM - TRENCH_SCAR_NARROW_KM)
            * unit(hash(vec3<u32>(cb, 1u, 0u), seed)), TRENCH_SCAR_TEXELS * texel);
        let q = (u_km - center) / (0.5 * width);
        let lateral = bump(q);
        if lateral <= 0.0 {
            continue;
        }
        let head = wall * (TRENCH_SCAR_HEAD_LOW + (TRENCH_SCAR_HEAD_HIGH - TRENCH_SCAR_HEAD_LOW)
            * unit(hash(vec3<u32>(cb, 2u, 0u), seed))) - 0.35 * length * q * q;
        let below = 1.0 - smooth_between(head - head_width, head, yp);
        let down = smooth_between(head - length, head - 0.3 * length, yp);
        let depth = TRENCH_SCAR_DEPTH * s.depth * (0.7 + 0.6 * unit(hash(vec3<u32>(cb, 3u, 0u), seed)));
        deepest = max(deepest, depth * lateral * below * down);
    }
    return deepest;
}

// `TrenchPlan::dent`: the distance from the edge of the axis floor with the
// dent, and the rise of the wall above the dent.
fn trench_dent(u_km: f32, yp: f32, s: TrenchSection, relief: f32) -> vec2<f32> {
    if relief <= 0.0 {
        return vec2<f32>(yp, 0.0);
    }
    let wall = trench_wall(u_km, s);
    let reach = TRENCH_DENT_FADE_HIGH * wall;
    if yp >= reach {
        return vec2<f32>(yp, 0.0);
    }
    let shift = min(TRENCH_DENT_KM_PER_M * relief, TRENCH_DENT_MOST * wall) * s.amp;
    let fade = 1.0 - smooth_between(TRENCH_DENT_FADE_LOW * wall, reach, yp);
    let t = yp / reach;
    let bump = 4.0 * t * (1.0 - t);
    return vec2<f32>(max(yp - shift * fade, 0.0), TRENCH_DENT_RISE * relief * s.amp * bump * bump);
}

// The level from before the stroke at a direction, from the 4 texels around
// it on its face. The texels at the face edge continue. The steps are those
// of `Heightmap::level_before_between`.
fn start_level_between(d: vec3<f32>) -> f32 {
    let place = place_of(d);
    let whole = floor(place.yz);
    let last = vec2<i32>(group.size - 1);
    var levels = array<f32, 4>();
    for (var i = 0; i < 4; i++) {
        let p = vec2<i32>(whole) + vec2<i32>(i & 1, i >> 1u);
        levels[i] = f32(tile_level_of(i32(place.x), clamp(p, vec2<i32>(0), last), tiles.levels));
    }
    return blend(levels, place.yz - whole);
}

// `TrenchPlan::dent_places` and `TrenchPlan::relief_m`: the relief of the
// incoming plate that dents the inner wall at the direction `p`, with the
// move `bend` of the axis. The bend distance is `s.bend`.
fn trench_relief(p: vec3<f32>, point: RidgePoint, bend: f32, s: TrenchSection) -> f32 {
    let n = ridge.segments[point.segment].n;
    let flat = normalize(p - n * dot(p, n));
    let r_km = ridge.radius * ridge.world_km;
    var parts = array<f32, 6>(0.0, 0.2, 0.4, 0.6, 1.2, 1.6);
    var near = -1e30;
    var low = 1e30;
    for (var i = 0; i < 6; i++) {
        let d = min(parts[i] * s.bend, r_km);
        let across = ridge.range_tilt * d / ridge.world_km - bend;
        let level = start_level_between(flat * cos(across) + n * sin(across));
        if i < 4 {
            near = max(near, level);
        }
        low = min(low, level);
    }
    return max((near - low) / levels_per_m() - TRENCH_DENT_FROM_M, 0.0);
}

// `TrenchPlan::overriding`.
fn trench_overriding(u_km: f32, yp: f32, s: TrenchSection) -> f32 {
    let wall = trench_wall(u_km, s);
    let rise = TRENCH_LOWER_SHARE * smooth_between(0.0, TRENCH_LOWER_WIDTH * wall, yp)
        + (1.0 - TRENCH_LOWER_SHARE) * smooth_between(0.0, wall, yp);
    var change = -s.depth * (1.0 - rise);
    let t = clamp(yp / wall, 0.0, 1.0);
    let rough = trench_roughness(u_km, yp) * 4.0 * t * (1.0 - t) * s.depth;
    let q = yp / wall;
    let b = trench_blocks(u_km, yp);
    let blocks = (b * smooth_between(TRENCH_BLOCK_RISE_0, TRENCH_BLOCK_RISE_1, q)
        * (1.0 - smooth_between(TRENCH_BLOCK_RISE_2, TRENCH_BLOCK_RISE_3, q))
        + TRENCH_BLOCK_DOWN * min(b, 0.0) * bump((q - TRENCH_BLOCK_RISE_3) / TRENCH_BLOCK_PAST))
        * s.depth;
    if ridge.range_piece < 0.5 {
        let vary = noise1(u_km / TRENCH_BASIN_VARY_KM, 4u, 0u, ridge.seed ^ SALT_TRENCH_DEEP).x;
        let width = TRENCH_BASIN_WIDTH * wall * (1.0 + TRENCH_BASIN_VARY * vary);
        let basin = smooth_between(0.95 * wall, wall + 0.3 * width, yp)
            * (1.0 - smooth_between(wall + 0.7 * width, wall + width, yp));
        let toe = smooth_between(0.0, 0.15 * wall, yp);
        let top = 1.0 - smooth_between(TRENCH_PRISM_TOP_LOW * wall, TRENCH_PRISM_TOP_HIGH * wall, yp);
        change += trench_prism(u_km, yp) * s.amp * toe * top - TRENCH_BASIN_DEPTH * s.depth * basin;
        change += TRENCH_ROUGH_ACCRETIONARY * rough + TRENCH_BLOCK_ACCRETIONARY * blocks;
    } else {
        change += TRENCH_ROUGH_ERODING * rough + TRENCH_BLOCK_ERODING * blocks;
        change -= trench_scars(u_km, yp, wall, s);
    }
    return change;
}

// `TrenchPlan::front_km`. The distance to the front with no change along
// the axis is in `crest`.
fn trench_front(u_km: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_ARC_FIELD;
    let vary = noise1(u_km / TRENCH_FRONT_VARY_KM, 0u, 0u, seed).x;
    let wander = noise1(u_km / TRENCH_FRONT_WANDER_LENGTH_KM, 1u, 0u, seed).x;
    return ridge.crest * (1.0 + TRENCH_FRONT_VARY * vary) + TRENCH_FRONT_WANDER_KM * wander;
}

// One volcano of the arc, as `ArcVolcano`. The phases of the lobes are in
// turns.
struct TrenchVolcano {
    u: f32,
    y: f32,
    height: f32,
    radius: f32,
    lobes: vec2<f32>,
    caldera: vec2<f32>,
}

// The hash of cell `j` of the arc, as `r` in `TrenchPlan::volcanoes`.
fn trench_arc_hash(j: i32, channel: u32, k: u32) -> u32 {
    return hash(vec3<u32>(bitcast<u32>(j), channel, k), ridge.seed ^ SALT_TRENCH_ARC);
}

fn trench_r(j: i32, channel: u32, k: u32) -> f32 {
    return unit(trench_arc_hash(j, channel, k));
}

// The number from 0 to `most` of a count of `TrenchPlan::volcanoes`. The
// integer steps give the floor of `(most + 1)` times the unit exactly.
fn trench_count(j: i32, channel: u32, most: u32) -> u32 {
    return min(((trench_arc_hash(j, channel, 0u) & 0xffffffu) * (most + 1u)) >> 24u, most);
}

// `TrenchPlan::cone_radius`.
fn trench_cone_radius(height: f32, ratio: f32) -> f32 {
    return max(0.001 * height / ratio, TRENCH_VOLCANO_TEXELS * 2.0 * ridge.half_texel);
}

// `TrenchPlan::cone`.
fn trench_cone(v: TrenchVolcano, du: f32, dy: f32) -> f32 {
    let d = sqrt(du * du + dy * dy);
    if d >= v.radius * (1.0 + TRENCH_VOLCANO_LOBE_2 + TRENCH_VOLCANO_LOBE_3) {
        return 0.0;
    }
    // The angle in turns.
    let turn = atan2_any(dy, du) / (8.0 * PI_4);
    let radius = v.radius * (1.0
        + TRENCH_VOLCANO_LOBE_2 * cos_turn(2.0 * turn + v.lobes.x)
        + TRENCH_VOLCANO_LOBE_3 * cos_turn(3.0 * turn + v.lobes.y));
    if d >= radius {
        return 0.0;
    }
    if d < v.caldera.x {
        let rim_q = 1.0 - v.caldera.x / radius;
        let rim = v.height * rim_q * rim_q;
        return rim - v.caldera.y * (1.0 - smooth_between(0.6 * v.caldera.x, v.caldera.x, d));
    }
    let q = 1.0 - d / radius;
    return v.height * q * q;
}

// The height of the apron of volcano `v` to the power `APRON_BLEND` of
// `trench.rs`, `out` apron radii from its center.
fn trench_apron4(v: TrenchVolcano, out: f32) -> f32 {
    let a = TRENCH_APRON * v.height * bump(out);
    let a2 = a * a;
    return a2 * a2;
}

// Adds volcano `v` at `u_km` and `y` to the highest volcano and the sum of
// the aprons to the power `APRON_BLEND` in `top`, as the loop of
// `TrenchPlan::arc_m`. The volcano is inside its apron.
fn trench_add_cone(v: TrenchVolcano, u_km: f32, y: f32, top: vec2<f32>) -> vec2<f32> {
    let du = u_km - v.u;
    let dy = y - v.y;
    let out = sqrt(du * du + dy * dy) / (TRENCH_APRON_RADII * v.radius);
    if out >= 1.0 {
        return top;
    }
    return vec2<f32>(max(top.x, trench_cone(v, du, dy)), top.y + trench_apron4(v, out));
}

// Adds the cones of cell `j` of `TrenchPlan::volcanoes` to `top`, as
// `trench_add_cone`.
fn trench_cell(j: i32, u_km: f32, y: f32, top_in: vec2<f32>) -> vec2<f32> {
    var top = top_in;
    if trench_r(j, 0u, 0u) >= TRENCH_VOLCANO_GAP {
        // `TrenchPlan::chain`.
        let u = (f32(j) + 0.5 + TRENCH_VOLCANO_JITTER * (2.0 * trench_r(j, 1u, 0u) - 1.0))
            * TRENCH_VOLCANO_CELL_KM;
        let field = noise1(u / TRENCH_VOLCANO_VARY_KM, 4u, 0u, ridge.seed ^ SALT_TRENCH_ARC_FIELD).x;
        let height = ridge_mix(TRENCH_VOLCANO_LOW_M, TRENCH_VOLCANO_HIGH_M, trench_r(j, 3u, 0u))
            * (1.0 + TRENCH_VOLCANO_VARY * field);
        let radius = trench_cone_radius(
            height,
            ridge_mix(TRENCH_VOLCANO_RATIO_LOW, TRENCH_VOLCANO_RATIO_HIGH, trench_r(j, 4u, 0u)),
        );
        var caldera = vec2<f32>(0.0);
        if trench_r(j, 6u, 0u) < TRENCH_CALDERA {
            caldera = vec2<f32>(
                ridge_mix(TRENCH_CALDERA_RADII_LOW, TRENCH_CALDERA_RADII_HIGH, trench_r(j, 6u, 1u)) * radius,
                ridge_mix(TRENCH_CALDERA_DEPTH_LOW, TRENCH_CALDERA_DEPTH_HIGH, trench_r(j, 6u, 2u)) * height,
            );
        }
        let main_y = trench_front(u) + TRENCH_VOLCANO_BEHIND_KM * trench_r(j, 2u, 0u);
        let lobes = vec2<f32>(trench_r(j, 5u, 0u), trench_r(j, 5u, 1u));
        top = trench_add_cone(TrenchVolcano(u, main_y, height, radius, lobes, caldera), u_km, y, top);
        let count = trench_count(j, 7u, TRENCH_SATELLITES);
        let turn = TRENCH_SATELLITE_TURN * (2.0 * trench_r(j, 8u, 0u) - 1.0) / (8.0 * PI_4);
        // The parts of a step along the line and back from it.
        let along = cos_turn(turn - 0.25);
        let back = cos_turn(turn);
        let step = ridge_mix(TRENCH_SATELLITE_STEP_LOW_KM, TRENCH_SATELLITE_STEP_HIGH_KM, trench_r(j, 8u, 1u));
        var tall = height
            * ridge_mix(TRENCH_SATELLITE_HEIGHT_LOW, TRENCH_SATELLITE_HEIGHT_HIGH, trench_r(j, 8u, 2u));
        for (var s = 1u; s <= count; s++) {
            let out = step * f32(s);
            let su = u + along * out + TRENCH_SATELLITE_JITTER_KM * (2.0 * trench_r(j, 1u, s) - 1.0);
            let sy = main_y + back * out + TRENCH_SATELLITE_JITTER_KM * (2.0 * trench_r(j, 2u, s) - 1.0);
            let sr = trench_cone_radius(
                tall,
                ridge_mix(TRENCH_SATELLITE_RATIO_LOW, TRENCH_SATELLITE_RATIO_HIGH, trench_r(j, 4u, s)),
            );
            let sl = vec2<f32>(trench_r(j, 5u, 2u * s), trench_r(j, 5u, 2u * s + 1u));
            top = trench_add_cone(TrenchVolcano(su, sy, tall, sr, sl, vec2<f32>(0.0)), u_km, y, top);
            tall *= TRENCH_SATELLITE_FALL;
        }
    }
    let small = trench_count(j, 9u, TRENCH_SMALL);
    for (var i = 0u; i < small; i++) {
        let k = 16u + i;
        let u = (f32(j) + trench_r(j, 1u, k)) * TRENCH_VOLCANO_CELL_KM;
        let t = trench_r(j, 3u, k);
        let height = ridge_mix(TRENCH_SMALL_LOW_M, TRENCH_SMALL_HIGH_M, t * t);
        let v = TrenchVolcano(
            u,
            trench_front(u) + ridge_mix(TRENCH_SMALL_BEHIND_LOW_KM, TRENCH_SMALL_BEHIND_HIGH_KM, trench_r(j, 2u, k)),
            height,
            trench_cone_radius(
                height,
                ridge_mix(TRENCH_SATELLITE_RATIO_LOW, TRENCH_SATELLITE_RATIO_HIGH, trench_r(j, 4u, k)),
            ),
            vec2<f32>(trench_r(j, 5u, 2u * k), trench_r(j, 5u, 2u * k + 1u)),
            vec2<f32>(0.0),
        );
        top = trench_add_cone(v, u_km, y, top);
    }
    return top;
}

// `TrenchPlan::platform_roughness`.
fn trench_platform_roughness(u_km: f32, y: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_ARC_ROUGH;
    let sum = trench_noise2(u_km / 30.0, y / 15.0, 0u, seed)
        + 0.6 * trench_noise2(u_km / 12.0, y / 6.0, 1u, seed)
        + 0.35 * trench_noise2(u_km / 5.0, y / 2.5, 2u, seed);
    return sum / (1.0 + 0.6 + 0.35);
}

// `TrenchPlan::gullies`.
fn trench_gullies(u_km: f32, y: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_ARC_ROUGH;
    let sum = (2.0 * abs(trench_noise2(u_km / 5.0, y / 5.0, 8u, seed)) - 1.0)
        + 0.5 * (2.0 * abs(trench_noise2(u_km / 2.5, y / 2.5, 9u, seed)) - 1.0);
    return sum / 1.5;
}

// `TrenchPlan::arc_m`. A pass with an arc has the front in `crest`, and 0
// there with no arc.
fn trench_arc(u_km: f32, y: f32, amp: f32) -> f32 {
    if ridge.crest <= 0.0 {
        return 0.0;
    }
    let seed = ridge.seed ^ SALT_TRENCH_ARC_FIELD;
    let vary = noise1(u_km / TRENCH_PLATFORM_VARY_KM, 2u, 0u, seed).x;
    let half_vary = noise1(u_km / TRENCH_PLATFORM_HALF_VARY_KM, 3u, 0u, seed).x;
    let half = TRENCH_PLATFORM_HALF_KM * (1.0 + TRENCH_PLATFORM_HALF_VARY * half_vary);
    let front = trench_front(u_km);
    let crest = front + TRENCH_PLATFORM_BEHIND_KM;
    let shape = bump((y - crest) / half);
    var platform = 0.0;
    if shape > 0.0 {
        platform = shape * (TRENCH_PLATFORM_M * (1.0 + TRENCH_PLATFORM_VARY * vary)
            + TRENCH_PLATFORM_ROUGH_M * trench_platform_roughness(u_km, y));
    }
    // No cone or apron reaches farther than this from the front.
    let far = 300.0 + TRENCH_APRON_RADII * TRENCH_VOLCANO_TEXELS * 2.0 * ridge.half_texel;
    var top = vec2<f32>(0.0);
    if abs(y - front) < far {
        let k = i32(floor(u_km / TRENCH_VOLCANO_CELL_KM));
        for (var j = k - 2; j <= k + 2; j++) {
            top = trench_cell(j, u_km, y, top);
        }
    }
    var gully = 0.0;
    if top.x > 0.0 {
        gully = trench_gullies(u_km, y);
    }
    return amp * (platform + sqrt(sqrt(top.y)) + top.x * (1.0 + TRENCH_GULLY * gully));
}

// The offset of segment `k` of `TrenchPlan::back_axis_km`.
fn trench_segment_offset(k: f32) -> f32 {
    let h = hash(vec3<u32>(bitcast<u32>(i32(k)), 3u, 0u), ridge.seed ^ SALT_TRENCH_BACK);
    return TRENCH_BACK_OFFSET_KM * (2.0 * unit(h) - 1.0);
}

// The start of segment `k` of `TrenchPlan::back_axis_km`.
fn trench_segment_end(k: f32) -> f32 {
    let h = hash(vec3<u32>(bitcast<u32>(i32(k)), 3u, 1u), ridge.seed ^ SALT_TRENCH_BACK);
    return (k + TRENCH_BACK_SEGMENT_JITTER * (2.0 * unit(h) - 1.0)) * TRENCH_BACK_SEGMENT_KM;
}

// The jog at the start of segment `k` of `TrenchPlan::back_axis_km`.
fn trench_jog(k: f32, u_km: f32) -> f32 {
    let at = trench_segment_end(k);
    return smooth_between(at - 0.5 * TRENCH_BACK_JOG_KM, at + 0.5 * TRENCH_BACK_JOG_KM, u_km);
}

// `TrenchPlan::back_axis_km`.
fn trench_back_axis(u_km: f32) -> f32 {
    var k = floor(u_km / TRENCH_BACK_SEGMENT_KM);
    if u_km < trench_segment_end(k) {
        k -= 1.0;
    } else if u_km >= trench_segment_end(k + 1.0) {
        k += 1.0;
    }
    let before = trench_segment_offset(k - 1.0);
    let at = trench_segment_offset(k);
    let after = trench_segment_offset(k + 1.0);
    let segments = before + (at - before) * trench_jog(k, u_km) + (after - at) * trench_jog(k + 1.0, u_km);
    let fine = noise1(u_km / TRENCH_BACK_WANDER_FINE_LENGTH_KM, TRENCH_BACK_SHAPE, 5u,
        ridge.seed ^ SALT_TRENCH_BACK).x;
    // Only the slow octave of the half on the side of the arc moves the
    // axis, as in `TrenchPlan::back_axis_km`.
    let slow_n = noise1(u_km / TRENCH_BACK_HALF_VARY_KM.x, TRENCH_BACK_SHAPE + 6u, 5u,
        ridge.seed ^ SALT_TRENCH_BACK).x;
    let slow = max(TRENCH_BACK_HALF_KM * (1.0 + TRENCH_BACK_HALF_VARY.x * slow_n),
        TRENCH_BACK_HALF_LEAST_KM);
    let half = slow + segments + TRENCH_BACK_WANDER_FINE_KM * fine;
    return trench_near_edge(u_km) + max(half, TRENCH_BACK_HALF_LEAST_KM);
}

// `TrenchPlan::near_edge_km`. The Gap setting is in `foot`.
fn trench_near_edge(u_km: f32) -> f32 {
    let vary = noise1(u_km / TRENCH_BACK_GAP_VARY_KM, TRENCH_BACK_SHAPE + 30u, 5u,
        ridge.seed ^ SALT_TRENCH_BACK).x;
    return trench_front(u_km) + ridge.foot * (1.0 + TRENCH_BACK_GAP_VARY * vary);
}

// `TrenchPlan::crust`: the blocks and the lumps of the shared high.
fn trench_crust(u_km: f32, y: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_MASSIF;
    let texel = 2.0 * ridge.half_texel;
    let along = vec4<f32>(40.0, 16.0, 9.0, 4.0);
    let across = vec4<f32>(22.0, 9.0, 7.0, 3.0);
    let weight = vec4<f32>(1.0, 0.5, 0.45, 0.25);
    var sum = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let edge = vec2<f32>(trench_block_edge(along[i]), trench_block_edge(across[i]));
        sum += weight[i] * trench_steps2_with(u_km / along[i], y / across[i], edge, 1u + i, seed);
    }
    for (var i = 2u; i < 4u; i++) {
        let fade = smooth_between(texel, 1.5 * texel, along[i]);
        sum += fade * weight[i] * trench_noise2(u_km / along[i], y / across[i], 8u + i, seed);
    }
    return sum / (weight.x + weight.y + weight.z + weight.w);
}

// `TrenchPlan::massif_m`: the rise of the shared high of the overriding
// plate.
fn trench_massif(u_km: f32, y: f32, amp: f32, wall: f32) -> f32 {
    if ridge.crest <= 0.0 {
        return 0.0;
    }
    let start = TRENCH_MASSIF_FROM * wall;
    var end = trench_front(u_km) + TRENCH_PLATFORM_BEHIND_KM + TRENCH_MASSIF_PAST_KM;
    if ridge.spread > 0.5 {
        end = trench_back_axis(u_km) + trench_back_half(u_km);
        if !trench_continent() {
            end += TRENCH_REMNANT_FACE_KM + 0.5 * TRENCH_REMNANT_BACK_KM;
        }
    }
    let shape = smooth_between(start, start + TRENCH_MASSIF_RISE_KM, y)
        * (1.0 - smooth_between(end, end + TRENCH_MASSIF_FALL_KM, y));
    if shape <= 0.0 {
        return 0.0;
    }
    let vary = noise1(u_km / TRENCH_MASSIF_VARY_KM, 0u, 0u, ridge.seed ^ SALT_TRENCH_MASSIF).x;
    return amp * shape * (TRENCH_MASSIF_M * (1.0 + TRENCH_MASSIF_VARY * vary)
        + TRENCH_CRUST_M * trench_crust(u_km, y));
}

// `TrenchPlan::half_on`: the half of the basin on side 1 or 2 of the axis.
fn trench_half_on(u_km: f32, side: u32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_BACK;
    var vary = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let channel = TRENCH_BACK_SHAPE + 3u * side + i;
        vary += TRENCH_BACK_HALF_VARY[i] * noise1(u_km / TRENCH_BACK_HALF_VARY_KM[i], channel, 5u, seed).x;
    }
    return max(TRENCH_BACK_HALF_KM * (1.0 + vary), TRENCH_BACK_HALF_LEAST_KM);
}

// `TrenchPlan::ragged_km`: the move of the edges of the basin.
fn trench_ragged(u_km: f32, off: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_BACK;
    var sum = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let size = TRENCH_BACK_RAGGED_SIZE_KM[i];
        sum += TRENCH_BACK_RAGGED_KM[i]
            * trench_noise2(u_km / size, off / size, TRENCH_BACK_SHAPE + 20u + i, seed);
    }
    return sum;
}

// `TrenchPlan::back_half_km`.
fn trench_back_half(u_km: f32) -> f32 {
    return trench_half_on(u_km, 1u);
}

// `TrenchPlan::terrace_km`.
fn trench_terrace(u_km: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_FAR;
    let n = TRENCH_TERRACE_VARY * noise1(u_km / TRENCH_TERRACE_VARY_KM, 6u, 0u, seed).x
        + TRENCH_TERRACE_VARY_FINE * noise1(u_km / TRENCH_TERRACE_VARY_FINE_KM, 12u, 0u, seed).x;
    return max(TRENCH_TERRACE_KM * (1.0 + n), 0.0);
}

// `TrenchPlan::basin_floor_m`. A pass with the faults of
// `TrenchPlan::back_faulting` has them in the numbers of the abyssal hills.
fn trench_basin_floor(u_km: f32, off: f32, bend: vec2<f32>) -> f32 {
    let seed = ridge.seed ^ SALT_TRENCH_BACK;
    let d = abs(off);
    let valley = TRENCH_BACK_VALLEY_M
        * (1.0 + TRENCH_BACK_VALLEY_VARY
            * noise1(u_km / TRENCH_BACK_VALLEY_VARY_KM, 2u, 0u, seed).x)
        * bump(d / TRENCH_BACK_VALLEY_KM);
    let side = select(0u, 1u, off > 0.0);
    let area = vec2<f32>(1.0, TRENCH_BACK_HILL_DENSITY);
    let warp_at = vec2<f32>(u_km / TRENCH_BACK_WARP_SIZE_KM.x, off / TRENCH_BACK_WARP_SIZE_KM.y);
    let coarse_at = vec2<f32>(u_km / TRENCH_BACK_WARP_COARSE_SIZE_KM.x,
        off / TRENCH_BACK_WARP_COARSE_SIZE_KM.y);
    let warp_seed = seed ^ SALT_TRENCH_BACK_WARP;
    let calm = trench_noise2(u_km / TRENCH_BACK_CALM_KM, off / TRENCH_BACK_CALM_KM, 4u, warp_seed);
    let busy = TRENCH_BACK_BUSY.x + (TRENCH_BACK_BUSY.y - TRENCH_BACK_BUSY.x)
        * smooth_between(-0.5, 0.5, calm);
    let warp = busy * vec2<f32>(
        TRENCH_BACK_WARP_KM.x * trench_noise2(warp_at.x, warp_at.y, 0u, warp_seed)
            + TRENCH_BACK_WARP_COARSE_KM.x * trench_noise2(coarse_at.x, coarse_at.y, 2u, warp_seed),
        TRENCH_BACK_WARP_KM.y * trench_noise2(warp_at.x, warp_at.y, 1u, warp_seed)
            + TRENCH_BACK_WARP_COARSE_KM.y * trench_noise2(coarse_at.x, coarse_at.y, 3u, warp_seed),
    );
    let hold = smooth_between(0.0, TRENCH_BACK_HOLD_KM, d);
    let toward = select(-1.0, 1.0, off > 0.0);
    let across = max(d + toward * hold * busy * bend.x + warp.x, 0.0);
    let along = (u_km + busy * bend.y + warp.y) * TRENCH_BACK_HILL_SHORT;
    let hills = ridge_hills(seed, 0, side, along, across, area)
        - TRENCH_BACK_HILL_DENSITY * ridge.hill_mean
        + ridge_texture(seed, 0, side, along, across, 1.0);
    var buried = 1.0;
    var fill = 0.0;
    if trench_continent() {
        let swell_seed = seed ^ SALT_TRENCH_SWELL;
        let sum = trench_noise2(u_km / 30.0, off / 30.0, 0u, swell_seed)
            + 0.7 * trench_noise2(u_km / 12.0, off / 12.0, 1u, swell_seed);
        buried = TRENCH_BURIED;
        fill = TRENCH_FILL_M + TRENCH_SWELL_M * sum / 1.7;
    }
    let hills_m = 1000.0 * buried * hills * smooth_between(0.0, TRENCH_BACK_HILL_FROM_KM, d);
    let age = d / (0.5 * TRENCH_BACK_RATE_MM);
    return -(ridge_depth(age) + TRENCH_BACK_DEEPER_M + valley - hills_m - fill);
}

// A pass with a continent on the far side of the back-arc basin has 1 in
// `offset`.
fn trench_continent() -> bool {
    return ridge.offset > 0.5;
}

// The hash of cell `j` of the far side, as `r` in
// `TrenchPlan::remnant_cones`.
fn trench_far_hash(j: i32, channel: u32, k: u32) -> u32 {
    return hash(vec3<u32>(bitcast<u32>(j), channel, k), ridge.seed ^ SALT_TRENCH_FAR);
}

fn trench_far_r(j: i32, channel: u32, k: u32) -> f32 {
    return unit(trench_far_hash(j, channel, k));
}

// The volcanoes of the far side at a texel: the sum of their aprons to the
// power `APRON_BLEND`, the highest volcano, and the level of its flat top
// in meters. `TRENCH_NO_CAP` is no flat top.
struct TrenchFar {
    apron: f32,
    top: f32,
    cap: f32,
}

const TRENCH_NO_CAP = 1e30;

// Adds volcano `v` with the flat top `cap` to `far`, as `add` in
// `TrenchPlan::back_arc`.
fn trench_add_far(v: TrenchVolcano, cap: f32, u_km: f32, y: f32, far_in: TrenchFar) -> TrenchFar {
    var far = far_in;
    let du = u_km - v.u;
    let dy = y - v.y;
    let out = sqrt(du * du + dy * dy) / (TRENCH_APRON_RADII * v.radius);
    if out >= 1.0 {
        return far;
    }
    let cone = trench_cone(v, du, dy);
    far.top = max(far.top, cone);
    if cap < 0.5 * TRENCH_NO_CAP {
        let r = out * TRENCH_APRON_RADII;
        far.cap = min(far.cap, cap + TRENCH_CAP_RELAX_M * smooth_between(1.0, TRENCH_APRON_RADII, r));
    }
    far.apron += trench_apron4(v, out);
    return far;
}

// Adds the old volcanoes of cell `j` of `TrenchPlan::remnant_cones` to
// `far`.
fn trench_remnant_cell(j: i32, u_km: f32, y: f32, far_in: TrenchFar) -> TrenchFar {
    var far = far_in;
    let more = TRENCH_REMNANT_CONES - TRENCH_REMNANT_FEWEST;
    let count = TRENCH_REMNANT_FEWEST
        + min(((trench_far_hash(j, 7u, 0u) & 0xffffffu) * (more + 1u)) >> 24u, more);
    for (var i = 0u; i < count; i++) {
        let u = (f32(j) + trench_far_r(j, 1u, i)) * TRENCH_REMNANT_CELL_KM;
        let past = ridge_mix(TRENCH_REMNANT_SPREAD_LOW_KM, TRENCH_REMNANT_SPREAD_HIGH_KM, trench_far_r(j, 2u, i));
        let t = trench_far_r(j, 3u, i);
        let height = ridge_mix(TRENCH_REMNANT_LOW_M, TRENCH_REMNANT_HIGH_M, t * sqrt(t));
        let v = TrenchVolcano(
            u,
            trench_back_axis(u) + trench_back_half(u) + past,
            height,
            trench_cone_radius(
                height,
                ridge_mix(TRENCH_REMNANT_RATIO_LOW, TRENCH_REMNANT_RATIO_HIGH, trench_far_r(j, 4u, i)),
            ),
            vec2<f32>(trench_far_r(j, 5u, 2u * i), trench_far_r(j, 5u, 2u * i + 1u)),
            vec2<f32>(0.0),
        );
        let depth = ridge_mix(TRENCH_REMNANT_CAP_LOW_M, TRENCH_REMNANT_CAP_HIGH_M, trench_far_r(j, 10u, i));
        far = trench_add_far(v, -depth, u_km, y, far);
    }
    return far;
}

// Adds the young volcano of cell `j` of `TrenchPlan::island` to `far`, if
// the cell has one.
fn trench_island(j: i32, u_km: f32, y: f32, far: TrenchFar) -> TrenchFar {
    if trench_far_r(j, 0u, 64u) >= TRENCH_ISLAND_PART {
        return far;
    }
    let u = (f32(j) + 0.5 + TRENCH_VOLCANO_JITTER * (2.0 * trench_far_r(j, 1u, 64u) - 1.0))
        * TRENCH_ISLAND_CELL_KM;
    let half = trench_back_half(u);
    let near = (1.0 - TRENCH_ISLAND_SPREAD_NEAR) * half;
    let reach = half + trench_terrace(u) + TRENCH_ISLAND_SPREAD_FAR_KM;
    let height = ridge_mix(TRENCH_ISLAND_LOW_M, TRENCH_ISLAND_HIGH_M, trench_far_r(j, 3u, 64u));
    let v = TrenchVolcano(
        u,
        trench_back_axis(u) + ridge_mix(near, reach, trench_far_r(j, 2u, 64u)),
        height,
        trench_cone_radius(
            height,
            ridge_mix(TRENCH_SATELLITE_RATIO_LOW, TRENCH_SATELLITE_RATIO_HIGH, trench_far_r(j, 4u, 64u)),
        ),
        vec2<f32>(trench_far_r(j, 5u, 64u), trench_far_r(j, 8u, 64u)),
        vec2<f32>(0.0),
    );
    return trench_add_far(v, TRENCH_NO_CAP, u_km, y, far);
}

// Adds the knolls of cell `j` of `TrenchPlan::knolls` to `far`.
fn trench_knolls(j: i32, u_km: f32, y: f32, far_in: TrenchFar) -> TrenchFar {
    var far = far_in;
    let more = TRENCH_KNOLLS - TRENCH_KNOLLS_FEWEST;
    let count = TRENCH_KNOLLS_FEWEST
        + min(((trench_far_hash(j, 7u, 128u) & 0xffffffu) * (more + 1u)) >> 24u, more);
    for (var i = 0u; i < count; i++) {
        let k = 129u + i;
        let u = (f32(j) + trench_far_r(j, 1u, k)) * TRENCH_KNOLL_CELL_KM;
        let half = trench_back_half(u);
        let height = ridge_mix(TRENCH_KNOLL_LOW_M, TRENCH_KNOLL_HIGH_M, trench_far_r(j, 3u, k));
        let lobe = 2u * (1u + i);
        let v = TrenchVolcano(
            u,
            trench_back_axis(u) + ridge_mix(-0.5 * half, half + trench_terrace(u), trench_far_r(j, 2u, k)),
            height,
            trench_cone_radius(
                height,
                ridge_mix(TRENCH_KNOLL_RATIO_LOW, TRENCH_KNOLL_RATIO_HIGH, trench_far_r(j, 4u, k)),
            ),
            vec2<f32>(trench_far_r(j, 5u, 128u + lobe), trench_far_r(j, 5u, 128u + lobe + 1u)),
            vec2<f32>(0.0),
        );
        far = trench_add_far(v, TRENCH_NO_CAP, u_km, y, far);
    }
    return far;
}

// The change of a texel by the back-arc basin and its far side, as
// `BackArc`. `cap_m` is `TRENCH_NO_CAP` with no flat top.
struct TrenchBackArc {
    weight: f32,
    floor_m: f32,
    rise_m: f32,
    cone_m: f32,
    cap_m: f32,
}

// `TrenchPlan::back_arc`. All numbers are 0 outside the basin and its far
// side. A pass with a back-arc basin has 1 in `spread`.
fn trench_back_arc(u_km: f32, y: f32, amp: f32, bend: vec2<f32>) -> TrenchBackArc {
    var out = TrenchBackArc(0.0, 0.0, 0.0, 0.0, TRENCH_NO_CAP);
    if ridge.crest <= 0.0 || ridge.spread < 0.5 {
        return out;
    }
    let axis = trench_back_axis(u_km);
    let off = y - axis;
    let d = abs(off);
    let side = smooth_between(-TRENCH_BACK_SIDE_BLEND_KM, TRENCH_BACK_SIDE_BLEND_KM, off);
    let near = axis - trench_near_edge(u_km);
    let half = near + (trench_back_half(u_km) - near) * side + trench_ragged(u_km, off);
    let continent = trench_continent();
    // The wall steps down in fault blocks.
    let t = smooth_between(half - TRENCH_BACK_EDGE_KM, half, d) * TRENCH_BACK_STEPS;
    let k = min(floor(t), TRENCH_BACK_STEPS - 1.0);
    out.weight = amp * (1.0 - (k + smooth_between(0.6, 1.0, t - k)) / TRENCH_BACK_STEPS);
    let seed = ridge.seed ^ SALT_TRENCH_FAR;
    let past = d - half;
    if off > 0.0 && continent {
        let wobble = noise1(u_km / TRENCH_COAST_WOBBLE_LENGTH_KM, 11u, 0u, seed).x;
        let terrace = trench_terrace(u_km) + TRENCH_COAST_WOBBLE_KM * wobble;
        out.weight = amp * (1.0 - smooth_between(terrace, terrace + TRENCH_SLOPE_KM, past));
        let coast = past - terrace - TRENCH_SLOPE_KM;
        let vary = noise1(u_km / TRENCH_SHOULDER_VARY_KM, 8u, 0u, seed).x;
        out.rise_m = amp
            * TRENCH_SHOULDER_M
            * (1.0 + TRENCH_SHOULDER_VARY * vary)
            * smooth_between(-10.0, TRENCH_SHOULDER_IN_KM, coast)
            * (1.0 - smooth_between(TRENCH_SHOULDER_IN_KM, TRENCH_SHOULDER_IN_KM + TRENCH_SHOULDER_OUT_KM, coast));
    } else if off > 0.0 {
        let face_vary = noise1(u_km / TRENCH_REMNANT_FACE_VARY_KM, 5u, 0u, seed).x;
        let face = TRENCH_REMNANT_FACE_KM * (1.0 + TRENCH_REMNANT_FACE_VARY * face_vary);
        let vary = noise1(u_km / TRENCH_REMNANT_VARY_KM, 4u, 0u, seed).x;
        let shape = smooth_between(0.0, face, past)
            * (1.0 - smooth_between(face, face + TRENCH_REMNANT_BACK_KM, past));
        if shape > 0.0 {
            let rough = trench_platform_roughness(u_km, y);
            out.rise_m = amp * shape
                * (TRENCH_REMNANT_M * (1.0 + TRENCH_REMNANT_VARY * vary) + TRENCH_REMNANT_ROUGH_M * rough);
        }
    }
    if out.weight > 0.0 {
        out.floor_m = trench_basin_floor(u_km, off, bend);
        if off > 0.0 && continent {
            let blocks = trench_steps2(
                u_km / TRENCH_TERRACE_BLOCK_ALONG_KM,
                past / TRENCH_TERRACE_BLOCK_ACROSS_KM,
                14u,
                seed,
            );
            let rough = TRENCH_TERRACE_BLOCK_M * blocks
                + TRENCH_TERRACE_ROUGH_M * trench_noise2(u_km / 10.0, past / 5.0, 7u, seed);
            let foot = TRENCH_TERRACE_FOOT_KM
                * noise1(u_km / TRENCH_TERRACE_FOOT_LENGTH_KM, 13u, 0u, seed).x;
            let step = smooth_between(
                foot - 0.5 * TRENCH_TERRACE_EDGE_KM,
                foot + 0.5 * TRENCH_TERRACE_EDGE_KM,
                past,
            );
            out.floor_m += (TRENCH_TERRACE_M + rough - out.floor_m) * step;
        }
    }
    // No volcano of the far side or its apron reaches farther than this
    // from the far edge of the basin.
    let reach = 300.0 + TRENCH_APRON_RADII * TRENCH_VOLCANO_TEXELS * 2.0 * ridge.half_texel;
    var far = TrenchFar(0.0, 0.0, TRENCH_NO_CAP);
    if abs(off - half) < reach {
        if continent {
            let k = i32(floor(u_km / TRENCH_ISLAND_CELL_KM));
            for (var j = k - 1; j <= k + 1; j++) {
                far = trench_island(j, u_km, y, far);
            }
            let m = i32(floor(u_km / TRENCH_KNOLL_CELL_KM));
            for (var j = m - 1; j <= m + 1; j++) {
                far = trench_knolls(j, u_km, y, far);
            }
        } else {
            let k = i32(floor(u_km / TRENCH_REMNANT_CELL_KM));
            for (var j = k - 2; j <= k + 2; j++) {
                far = trench_remnant_cell(j, u_km, y, far);
            }
        }
    }
    out.rise_m += amp * sqrt(sqrt(far.apron));
    if far.top > 0.0 {
        out.cone_m = amp * far.top * (1.0 + TRENCH_GULLY * trench_gullies(u_km, y));
    }
    // The cut of a flat top reaches past its cone, over its apron.
    out.cap_m = far.cap;
    return out;
}

// The level of a texel on the trench. `old` is its level from before the
// stroke. The steps are those of `TrenchPlan::level`, without the limits.
// The side of the incoming plate is in `range_tilt`: 1 on the right of the
// line, -1 on the left.
fn trench_level(at: RidgePoint, p: vec3<f32>, old: f32) -> f32 {
    let r = ridge.radius;
    let km = ridge.world_km;
    let window = 1.0 - smooth_between(r, RIDGE_REACH * r, sqrt(at.across * at.across + at.past2));
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let amp = at.flow * taper * window;
    if amp <= 0.0 {
        return old;
    }
    let u_km = at.cell * ridge.segment_km + at.rest * km;
    let x = ridge.range_tilt * at.across * km;
    let per_m = levels_per_m();
    // The trench does not change land. The pass gets the lowest level of
    // land and the highest level of the sea after the stroke in the free
    // numbers of the elevation.
    let land = old >= group.elevation.z;
    var level = old;
    if !land {
        // The move of the axis across the line, as `TrenchPlan::axis_bend`.
        let hold = 1.0 - smooth_between(r, RIDGE_REACH * r, sqrt(at.across * at.across + at.past2));
        let bend = hold * line_bend(
            p,
            ridge.seed ^ SALT_TRENCH_LINE,
            TRENCH_LINE_COARSE * r,
            ridge.texel,
            TRENCH_LINE_COARSE * r,
            TRENCH_LINE_SLOPE * ridge.magma,
            0.0,
        ).x;
        let bent = x + ridge.range_tilt * bend * km;
        let s = trench_section(u_km, amp);
        let floor_at = trench_floor(u_km);
        var change = 0.0;
        if bent >= floor_at.x {
            let xp = max(bent - floor_at.x - floor_at.y, 0.0);
            change = s.depth * trench_caldwell(xp / s.bend - 1.0) + trench_faults(u_km, xp, s);
        } else {
            let raw = floor_at.x - bent - floor_at.z;
            var relief = 0.0;
            if raw > 0.0 && raw < TRENCH_DENT_FADE_HIGH * trench_wall(u_km, s) {
                relief = trench_relief(p, at, bend, s);
            }
            let dent = trench_dent(u_km, max(raw, 0.0), s, relief);
            change = trench_overriding(u_km, dent.x, s) + dent.y;
        }
        change += trench_massif(u_km, -x, amp, trench_wall(u_km, s));
        level += change * per_m;
    }
    // The move of the hills of the back-arc basin, as `TrenchPlan::bends`.
    var back_bend = vec2<f32>(0.0);
    if ridge.crest > 0.0 && ridge.spread > 0.5 {
        back_bend = km * line_bend(
            p,
            ridge.seed ^ SALT_TRENCH_BACK_LINE,
            TRENCH_BACK_LINE_COARSE_KM / km,
            ridge.texel,
            TRENCH_BACK_LINE_ALONG_FINE_KM / km,
            TRENCH_BACK_LINE_SLOPE.x,
            TRENCH_BACK_LINE_SLOPE.y,
        );
    }
    let back = trench_back_arc(u_km, -x, amp, back_bend);
    if back.weight > 0.0 {
        let floor_level = (back.floor_m - group.elevation.x) * per_m;
        level += back.weight * (floor_level - level);
    }
    let rise = trench_arc(u_km, -x, amp) + back.rise_m;
    let ceiling = select(max(group.elevation.w, old), old, land);
    var next = clamp(floor(level + 0.5), 0.0, ceiling);
    next = clamp(next + floor(rise * per_m + 0.5), 0.0, 65535.0);
    if back.cone_m > 0.0 || back.cap_m < 0.5 * TRENCH_NO_CAP {
        var flat = next + floor(back.cone_m * per_m + 0.5);
        // Only the old volcanoes of a remnant arc have flat tops, and the
        // cut also flattens the ground under them.
        if back.cap_m < 0.5 * TRENCH_NO_CAP {
            let cap = floor((back.cap_m - group.elevation.x) * per_m);
            flat = smooth_min(flat, cap, TRENCH_CAP_ROUND_M * per_m);
        }
        next = clamp(floor(flat + 0.5), 0.0, 65535.0);
    }
    return next;
}

// The level of a texel after a change from `old` to `next`. The steps are
// those of `Limits::apply`.
fn limited(old: f32, next: f32) -> f32 {
    let low = f32(group.limits & 0xffffu);
    let high = f32(group.limits >> 16u);
    if old < low || old > high {
        return old;
    }
    if next < old {
        return max(next, low);
    }
    return min(next, high);
}

// The constants of `seamount.rs`, with the same names but for `CONE_FOOT`
// for `FOOT`, `SLIDE_APRON` for `APRON`, and a `CONE_` prefix for the
// lumps, and the places in `Volcano`.
const VOLCANO_FLOATS = 64u;
const RIFT_WIDTH = 0.3;
const CONE_FOOT = 0.35;
const SLIDE_APRON = 1.9;
const BREAK_SLOPES = 10.0;
const BREAK_FOOT = 0.18;
const CONE_LUMPS = 0.16;
const CONE_LUMP_SIZE = 3.0;
const CONE_FINE = 3.0;
const PEDESTAL = 0.75;
const PEDESTAL_SEA = 0.85;
const PEDESTAL_FLAT = 0.35;
const ARM_BLEND = 0.35;
const LOBES = 0.22;
const LOBE_SIZE = 2.5;
const LOBE_GAIN = 0.7;
const OCTAVES = 6u;
const SUBMARINE = 2.0;
const FLOWS = 0.01;
const CINDER_SIZE = 0.03;
const CINDER_HEIGHT = 0.05;
const SCAR_WALL = 0.03;
const OLD_SCAR_WALL = 0.12;
const OLD_SCAR = 0.6;
const SEAMOUNT_RIDGE = 0.7;
const SCAR_FLOOR = 0.03;
const SCAR_FALL = 1.2;
const SCAR_MOST = 0.2;
const SCAR_END = 0.9;
const SCAR_BEND = 0.03;
const DEBRIS_FROM = 0.8;
const DEBRIS = 0.06;
const DEBRIS_FAR = 3.2;
const BLOCK_SIZE = 9.0;
const BLOCK = 1.0;
const GIANT_SIZE = 3.5;
const GIANT = 3.0;
const RIFT_RIDGE_END = 1.8;
const RIFT_RIDGE_TOP = 0.85;
const RIFT_RIDGE_FALL = 1.6;
const RIFT_RIDGE_WIDTH = 0.16;
const RIFT_RIDGE_SPREAD = 0.08;
const RIFT_RIDGE_KNOBS = 0.4;
const RIFT_RIDGE_ROUND = 0.04;
const WARP_SIZE = 1.1;
const WARP_FINE = 0.15;
const V_PEDESTAL_WIDTH = 28u;
const V_WARP = 41u;
const V_RIDGE_PART = 42u;
const V_ARM_LENGTH = 15u;
const V_ARM_WIDTH = 19u;
const V_ARM_BEND = 49u;
const V_CORE = 53u;
const V_TEXEL = 54u;
const V_CINDERS = 14u;
const V_SLIDE_HEAD = 29u;
const V_SLIDE_3 = 32u;
const V_LOWER = 55u;
const V_CENTER = 0u;
const V_AXIS = 3u;
const V_GROWTH = 6u;
const V_HEIGHT = 7u;
const V_RADIUS = 8u;
const V_SHIELD = 9u;
const V_TOP = 10u;
const V_CRATER_RADIUS = 11u;
const V_CRATER_DEPTH = 12u;
const V_CONES = 13u;
const V_CONE_OFFSET = 14u;
const V_CONE_HEIGHT = 18u;
const V_CONE_SIDE = 48u;
const V_CONE_TURN = 52u;
const V_STRETCH = 22u;
const V_RIFTS = 23u;
const V_RIFT_ANGLE = 24u;
const V_RIFT_SIZE = 28u;
const V_OUTLINE = 29u;
const V_OUTLINE_PHASE = 32u;
const V_SLIDE = 35u;
const V_GULLIES = 41u;
const V_GULLY_SIZE = 42u;
const V_SEED = 43u;
const V_FLEX = 44u;
const V_FLEX_LENGTH = 45u;
const V_REACH = 46u;
const V_CAP = 56u;
const V_RIM = 57u;
const V_LAGOON = 58u;
const V_EXTENT = 59u;
const V_SHORE = 60u;
const V_REEF = 61u;
const V_CONVEX = 62u;
const V_BREAK = 63u;
const V_PEDESTAL_REACH = 47u;

// Number `i` of volcano `v`.
fn volcano(v: u32, i: u32) -> f32 {
    return volcanoes[v * VOLCANO_FLOATS + i];
}

fn volcano_v3(v: u32, i: u32) -> vec3<f32> {
    return vec3<f32>(volcano(v, i), volcano(v, i + 1u), volcano(v, i + 2u));
}

// The cosine of an angle.
fn cos_any(a: f32) -> f32 {
    return cos_turn(a / (8.0 * PI_4));
}

// The sine of an angle.
fn sin_any(a: f32) -> f32 {
    return cos_turn(a / (8.0 * PI_4) - 0.25);
}

// The angle of a point from the x axis, from -PI to PI. The angle of the
// origin is 0.
fn atan2_any(y: f32, x: f32) -> f32 {
    let ax = abs(x);
    let ay = abs(y);
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    var a = atan_unit(min(ax, ay) / max(ax, ay));
    if ay > ax {
        a = 2.0 * PI_4 - a;
    }
    if x < 0.0 {
        a = 4.0 * PI_4 - a;
    }
    if y < 0.0 {
        a = -a;
    }
    return a;
}

// An angle in the range from -PI to PI. The steps are those of `wrap` in
// `seamount.rs`.
fn wrap_angle(a: f32) -> f32 {
    let t = a + 4.0 * PI_4;
    let turn = 8.0 * PI_4;
    return t - turn * floor(t / turn) - 4.0 * PI_4;
}

// The steps of `foot` of `seamount.rs`.
fn volcano_foot(u: f32, w: f32) -> f32 {
    if u >= w {
        return u;
    }
    if u > -w {
        return (u + w) * (u + w) / (4.0 * w);
    }
    return 0.0;
}

// The steps of `broken` of `seamount.rs`.
fn volcano_broken(x: f32, b: f32) -> f32 {
    let at = b / (b + BREAK_SLOPES * (1.0 - b));
    if x <= at || at >= 1.0 {
        return b * min(x, 1.0) / at;
    }
    let t = (x - at) / (1.0 - at);
    return b + (1.0 - b) * (t + 0.5 * t * (1.0 - t));
}

// The steps of `lumps` of `seamount.rs`.
fn volcano_lumps(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let f = CONE_FINE;
    let a = noise3(vec3<f32>(x, y, z), seed).x;
    let b = noise3(vec3<f32>(f * x, f * y, z + 2.0), seed).x;
    let c = noise3(vec3<f32>(f * f * x, f * f * y, z + 4.0), seed).x;
    return a + 0.8 * b + 0.5 * c;
}

// The steps of `Volcano::pedestal`.
fn volcano_pedestal(v: u32, u: f32, w: f32, b: f32) -> f32 {
    let seed = u32(volcano(v, V_SEED)) ^ 3u;
    let lu = u * CONE_LUMP_SIZE;
    let lw = w * CONE_LUMP_SIZE;
    let n = noise3(vec3<f32>(lu, lw, 0.5), seed);
    let du = u / volcano(v, V_PEDESTAL_REACH);
    let dw = w / volcano(v, V_PEDESTAL_WIDTH);
    let t = sqrt(du * du + dw * dw) * (1.0 + 0.15 * n.x);
    let island = 1.0 - smooth_between(PEDESTAL_SEA, 1.0, b);
    let top = PEDESTAL * b * island * (1.0 + CONE_LUMPS * volcano_lumps(lu, lw, 7.5, seed));
    return top * (1.0 - smooth_between(PEDESTAL_FLAT, 1.0, t));
}

// The steps of `Volcano::profile`.
fn volcano_profile(v: u32, r: f32, theta: f32, index: u32) -> f32 {
    var outline = 1.0;
    for (var k = 0u; k < 3u; k++) {
        let phase = volcano(v, V_OUTLINE_PHASE + k);
        outline += volcano(v, V_OUTLINE + k) * cos_any(f32(k + 1u) * theta - phase);
    }
    let shield = volcano(v, V_SHIELD);
    var star = 0.0;
    let rifts = u32(volcano(v, V_RIFTS));
    for (var k = 0u; k < rifts; k++) {
        let off = wrap_angle(theta - volcano(v, V_RIFT_ANGLE + k)) / RIFT_WIDTH;
        star += exp_precise(-off * off);
    }
    star = 1.0 + volcano(v, V_RIFT_SIZE) * shield * star;
    var re = r / (outline * star);
    let around = volcano(v, V_GULLIES) / (8.0 * PI_4);
    let seed = u32(volcano(v, V_SEED)) + index;
    let q = vec3<f32>(cos_any(theta) * around, sin_any(theta) * around, re * 3.0);
    let n = noise3(q, seed);
    let fade = 1.0 - smooth_between(1.0 - CONE_FOOT, 1.0 + CONE_FOOT, re);
    re = re * (1.0 + 0.05 * n.x * fade);
    let b = volcano(v, V_BREAK);
    var f = 0.0;
    if b > 0.0 {
        f = volcano_broken(volcano_foot(1.0 - re, BREAK_FOOT), b);
    } else {
        let x = volcano_foot(1.0 - re, CONE_FOOT);
        f = x + (x * sqrt(x) - x) * shield;
        f += (x * (2.0 - x) - f) * volcano(v, V_CONVEX);
    }
    f *= 1.0 + volcano(v, V_GULLY_SIZE) * n.y * 4.0 * min(re, 1.0) * max(1.0 - re, 0.0);
    if b > 0.0 {
        let k = r * CONE_LUMP_SIZE;
        let s = sin_any(theta);
        let c = cos_any(theta);
        let lump = volcano_lumps(k * c, k * s, 2.5, seed ^ 2u);
        let below = min(f / b, 1.0);
        f += CONE_LUMPS * lump * 4.0 * below * (1.0 - below);
    }
    let top = volcano(v, V_TOP);
    f = min(f, top) / top;
    let crater_radius = volcano(v, V_CRATER_RADIUS);
    if crater_radius > 0.0 {
        f = min(f, 1.0 - crater_radius);
        if re < crater_radius {
            let k = re / crater_radius;
            f -= volcano(v, V_CRATER_DEPTH) * (1.0 - k * k);
        }
    }
    var apron = 0.0;
    for (var s = 0u; s < 2u; s++) {
        let depth = volcano(v, V_SLIDE + 3u * s + 2u);
        if depth <= 0.0 {
            continue;
        }
        let off = wrap_angle(theta - volcano(v, V_SLIDE + 3u * s));
        let width = volcano(v, V_SLIDE + 3u * s + 1u);
        var k = off / width;
        let scar = smooth_between(0.2, 0.5, re) * (1.0 - smooth_between(0.85, 1.05, re));
        f *= 1.0 - depth * exp_precise(-k * k) * scar;
        k = off / (1.3 * width);
        let lobe = smooth_between(0.8, 1.0, re) * (1.0 - smooth_between(1.0, SLIDE_APRON, re));
        let hummocks = noise3(vec3<f32>(q.x * 6.0, q.y * 6.0, re * 8.0), seed ^ 1u);
        apron += depth * 0.15 * exp_precise(-k * k) * lobe * (0.7 + 0.3 * hummocks.z);
    }
    return max(f, 0.0) + apron;
}

// The steps of `octaves` of `seamount.rs`.
fn volcano_octaves(u: f32, w: f32, seed: u32, texel: f32) -> f32 {
    var size = LOBE_SIZE;
    var gain = 1.0;
    var sum = 0.0;
    for (var i = 0u; i < OCTAVES; i++) {
        let keep = 1.0 - smooth_between(0.25, 0.5, size * texel);
        if keep <= 0.0 {
            break;
        }
        sum += gain * keep * noise3(vec3<f32>(u * size, w * size, 1.5 * f32(i)), seed).x;
        size *= 2.0;
        gain *= LOBE_GAIN;
    }
    return sum;
}

// The steps of `Volcano::island`.
fn volcano_island(v: u32, u: f32, w: f32, b: f32) -> f32 {
    let seed = u32(volcano(v, V_SEED));
    let texel = volcano(v, V_TEXEL);
    let su = u / volcano(v, V_STRETCH);
    var re = sqrt(su * su + w * w) / volcano(v, V_CORE);
    let rifts = u32(volcano(v, V_RIFTS));
    for (var k = 0u; k < rifts; k++) {
        let angle = volcano(v, V_RIFT_ANGLE + k);
        let s = sin_any(angle);
        let c = cos_any(angle);
        let along = su * c + w * s;
        let t = along / volcano(v, V_ARM_LENGTH + k);
        let width = volcano(v, V_ARM_WIDTH + k) * (1.0 - 0.45 * clamp(t, 0.0, 1.0));
        let across = (w * c - su * s - volcano(v, V_ARM_BEND + k) * along * along) / width;
        let behind = min(along, 0.0) / width;
        let ahead = max(t, 0.0);
        let arm = sqrt(ahead * ahead + behind * behind + across * across);
        re = smooth_min(re, arm, ARM_BLEND);
    }
    let fade = 1.0 - smooth_between(0.8, 1.1, re);
    re *= 1.0 + LOBES * volcano_octaves(su, w, seed ^ 5u, texel) * fade;
    let at = b / (b + BREAK_SLOPES * (1.0 - b));
    re = min(re, 1.0 - at) + max(re - 1.0 + at, 0.0) / SUBMARINE;
    var f = volcano_broken(volcano_foot(1.0 - re, BREAK_FOOT), b);
    let lu = su * CONE_LUMP_SIZE;
    let lw = w * CONE_LUMP_SIZE;
    let below = min(f / b, 1.0);
    f += CONE_LUMPS * volcano_lumps(lu, lw, 2.5, seed ^ 2u) * 4.0 * below * (1.0 - below);
    for (var k = 0u; k < rifts; k++) {
        let angle = volcano(v, V_RIFT_ANGLE + k);
        let s = sin_any(angle);
        let c = cos_any(angle);
        let along = su * c + w * s;
        let length = volcano(v, V_ARM_LENGTH + k);
        let t = along / (RIFT_RIDGE_END * length);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let bend = volcano(v, V_ARM_BEND + k) * along * min(along, length);
        let part = volcano(v, V_RIDGE_PART);
        let width = (RIFT_RIDGE_WIDTH + RIFT_RIDGE_SPREAD * along) * (2.0 - part);
        let x = (w * c - su * s - bend) / width;
        if abs(x) >= 1.0 {
            continue;
        }
        let knobs = clamp(
            1.0 + RIFT_RIDGE_KNOBS * volcano_octaves(su, w, seed ^ 19u, texel),
            0.5,
            1.0 / RIFT_RIDGE_TOP,
        );
        let low = 1.0 - SEAMOUNT_RIDGE * smooth_between(0.85, 1.0, b);
        let crest = b * RIFT_RIDGE_TOP * part * low * pow(1.0 - t, RIFT_RIDGE_FALL) * knobs;
        let ridge = crest * (1.0 - x * x) * (1.0 - x * x);
        let round = min(min(RIFT_RIDGE_ROUND * b, ridge), f);
        if round > 0.0 {
            f = -smooth_min(-f, -ridge, round);
        } else {
            f = max(f, ridge);
        }
    }
    f += FLOWS * volcano_octaves(su, w, seed ^ 9u, texel) * smooth_between(0.5 * b, b, f);
    let cinders = volcano(v, V_CINDERS);
    if cinders > 0.0 && b < 1.0 {
        let n = noise3(vec3<f32>(u / CINDER_SIZE, w / CINDER_SIZE, 3.5), seed ^ 11u).x;
        let cone = max((n - 0.55) / 0.45, 0.0);
        f += cinders * CINDER_HEIGHT * cone * cone * smooth_between(b, 1.0, f);
    }
    let lower = volcano(v, V_LOWER);
    if lower > 0.0 {
        f -= lower * smooth_between(b - 1.6 * lower, b, f);
    }
    let crater = volcano(v, V_CRATER_RADIUS);
    if crater > 0.0 {
        let k = sqrt(su * su + w * w) / crater;
        f -= volcano(v, V_CRATER_DEPTH) * (1.0 - smooth_between(0.7, 1.0, k));
    }
    var debris = 0.0;
    for (var s = 0u; s < 3u; s++) {
        var at = V_SLIDE_3;
        if s < 2u {
            at = V_SLIDE + 3u * s;
        }
        let depth = volcano(v, at + 2u);
        if depth <= 0.0 {
            continue;
        }
        let angle = volcano(v, at);
        let sn = sin_any(angle);
        let cs = cos_any(angle);
        let width = volcano(v, at + 1u);
        let along = su * cs + w * sn;
        let across = w * cs - su * sn;
        let out = along - volcano(v, V_SLIDE_HEAD + s);
        let wide = width * (1.0 + 0.6 * max(out, 0.0));
        let side = 1.0 - smooth_between(0.6, 1.0, abs(across) / wide);
        let bent = out - across * across / width
            + SCAR_BEND * volcano_octaves(u, w, seed ^ 17u, texel);
        let end = 1.0 - smooth_between(SCAR_END, SCAR_END + 0.3, along);
        var wear = max(
            smooth_between(0.05, 0.25, volcano(v, V_LOWER)),
            smooth_between(0.85, 0.98, b),
        );
        if volcano(v, V_CAP) < 65535.0 || volcano(v, V_REEF) > 0.0 {
            wear = 1.0;
        }
        let wall = SCAR_WALL + (OLD_SCAR_WALL - SCAR_WALL) * wear;
        let keep = 1.0 - (1.0 - OLD_SCAR) * wear;
        let scar = smooth_between(0.0, wall, bent) * side * end;
        let floor = b + SCAR_FLOOR - SCAR_FALL * out;
        f += max(min(f, floor) - f, -SCAR_MOST) * scar * depth * keep;
        let ragged = 1.0 + 0.4 * noise3(vec3<f32>(u * 2.5, w * 2.5, 2.5), seed ^ 29u).x;
        let lobe = smooth_between(DEBRIS_FROM, 1.0, along)
            * (1.0 - smooth_between(0.75 * DEBRIS_FAR, DEBRIS_FAR, along))
            * (1.0 - smooth_between(0.4, 1.0, abs(across) / (1.3 * wide * ragged)));
        let thin = 1.0 - 0.5 * smooth_between(1.0, DEBRIS_FAR, along);
        let small = noise3(vec3<f32>(u * BLOCK_SIZE, w * BLOCK_SIZE, 6.5), seed ^ 13u).x;
        let small_block = max((small - 0.2) / 0.8, 0.0);
        let giant = noise3(vec3<f32>(u * GIANT_SIZE, w * GIANT_SIZE, 8.5), seed ^ 21u).x;
        let giant_block = max((giant - 0.3) / 0.7, 0.0);
        let blocks = BLOCK * small_block * small_block + GIANT * giant_block * giant_block;
        debris += depth * DEBRIS * lobe * thin * (0.3 + blocks);
    }
    let top = max(f, 0.0);
    return top + debris * (1.0 - smooth_between(0.05 * b, 0.3 * b, top));
}

// The steps of `Volcano::edifice`: the edifice at a unit direction at full
// growth.
fn volcano_edifice(v: u32, p: vec3<f32>) -> f32 {
    let c = volcano_v3(v, V_CENTER);
    let reach = volcano(v, V_REACH);
    if dot(p, c) <= cos_series(vec2<f32>(volcano(v, V_EXTENT))).x {
        return 0.0;
    }
    let a = volcano_v3(v, V_AXIS);
    let b = cross(c, a);
    let x = dot(p, a);
    let y = dot(p, b);
    let d = sqrt(x * x + y * y);
    let radius = volcano(v, V_RADIUS);
    let u = x / radius;
    let w = y / radius;
    var edifice = 0.0;
    let brk = volcano(v, V_BREAK);
    if brk > 0.0 {
        // The steps of `Volcano::warped`.
        let seed = u32(volcano(v, V_SEED)) ^ 23u;
        let wu = u * WARP_SIZE;
        let ww = w * WARP_SIZE;
        let n = noise3(vec3<f32>(wu, ww, 9.5), seed);
        let fine = noise3(vec3<f32>(2.3 * wu, 2.3 * ww, 4.5), seed ^ 1u);
        let finest = noise3(vec3<f32>(3.5 * wu, 3.5 * ww, 7.5), seed ^ 2u);
        let amount = volcano(v, V_WARP);
        let mu = u + amount * (n.x + 0.4 * fine.x) + WARP_FINE * finest.x;
        let mw = w + amount * (n.y + 0.4 * fine.y) + WARP_FINE * finest.y;
        edifice = max(volcano_island(v, mu, mw, brk), volcano_pedestal(v, mu, mw, brk));
    } else {
        let cones = u32(volcano(v, V_CONES));
        for (var i = 0u; i < cones; i++) {
            let du = (u - volcano(v, V_CONE_OFFSET + i)) / volcano(v, V_STRETCH);
            let dw = w - volcano(v, V_CONE_SIDE + i);
            let r = sqrt(du * du + dw * dw);
            let theta = atan2_any(dw, du) + volcano(v, V_CONE_TURN + i);
            edifice = max(edifice, volcano(v, V_CONE_HEIGHT + i) * volcano_profile(v, r, theta, i));
        }
    }
    return edifice * volcano(v, V_HEIGHT) * (1.0 - smooth_between(0.85 * reach, reach, d));
}

// The steps of `Volcano::moat`: the moat at a unit direction at full growth,
// positive down.
fn volcano_moat(v: u32, p: vec3<f32>) -> f32 {
    let c = volcano_v3(v, V_CENTER);
    let reach = volcano(v, V_REACH);
    if dot(p, c) <= cos_series(vec2<f32>(reach)).x {
        return 0.0;
    }
    let a = volcano_v3(v, V_AXIS);
    let b = cross(c, a);
    let x = dot(p, a);
    let y = dot(p, b);
    let d = sqrt(x * x + y * y);
    let xi = d / volcano(v, V_FLEX_LENGTH);
    let moat = volcano(v, V_FLEX) * exp_precise(-xi) * (cos_any(xi) + sin_any(xi));
    return moat * (1.0 - smooth_between(0.6 * reach, reach, d));
}

// The level of a texel after a seamount pass, from its level from before
// the stroke. The steps are those of `SeamountPlan::level`.
fn seamounts_level(at: vec2<i32>) -> f32 {
    let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
    let p = normalize(texel_dir(group.face, at));
    var sum = 0.0;
    for (var v = 0u; v < group.count; v++) {
        sum += volcano(v, V_GROWTH) * (volcano_edifice(v, p) - volcano_moat(v, p));
    }
    return limited(start, clamp(floor(start + sum + 0.5), 0.0, 65535.0));
}

// The constants of `plateau.rs`, with a `PLATEAU_` prefix. The plan is in
// the volcano buffer: a header and the grid of distances to the edge.
const PLATEAU = 21u;
const PLATEAU_HEADER = 24u;
const PLATEAU_FLOOR_LEVEL = 0u;
const PLATEAU_TOP_LEVEL = 1u;
const PLATEAU_TOP_M = 2u;
const PLATEAU_WORLD_KM = 3u;
const PLATEAU_SEED_LOW = 4u;
const PLATEAU_SEED_HIGH = 5u;
const PLATEAU_WARP_KM = 6u;
const PLATEAU_TEXEL_KM = 7u;
const PLATEAU_SIZE = 8u;
const PLATEAU_CENTER = 12u;
const PLATEAU_EAST = 15u;
const PLATEAU_NORTH = 18u;
const PLATEAU_CELL = 21u;
const PLATEAU_FAR_KM = 22u;
const PLATEAU_WARP_TEXELS = 3.0;
const PLATEAU_SCARP = 8.0;
const PLATEAU_FOOT = 0.35;
const PLATEAU_RAMP = 24.0;
const PLATEAU_RAMP_WARP = 0.25;
const PLATEAU_FAULT_HEIGHT = vec3<f32>(0.45, 0.35, 0.2);
const PLATEAU_FAULT_LOW = vec3<f32>(0.0, 0.4, 0.8);
const PLATEAU_FAULT_HIGH = vec3<f32>(0.22, 0.58, 0.95);
const PLATEAU_FAULT_SHIFT = 0.25;
const PLATEAU_FAULT_KM = 60.0;
const PLATEAU_EDGE_KM = 160.0;
const PLATEAU_EDGE_GAIN = 0.5;
const PLATEAU_EDGE_REACH = 0.2;
const PLATEAU_RELIEF_M = vec3<f32>(300.0, 120.0, 40.0);
const PLATEAU_RELIEF_KM = vec3<f32>(250.0, 60.0, 15.0);
const PLATEAU_CEILING_M = -50.0;
const PLATEAU_CEILING_ROUND_M = 300.0;
const PLATEAU_SALT_FAULT = 0x5a171000u;
const PLATEAU_SALT_RELIEF = 0x5a174000u;
const PLATEAU_SALT_EDGE = 0x5a176000u;

fn plateau(slot: u32) -> f32 {
    return volcanoes[slot];
}

fn plateau_v3(slot: u32) -> vec3<f32> {
    return vec3<f32>(plateau(slot), plateau(slot + 1u), plateau(slot + 2u));
}

fn plateau_seed() -> u32 {
    return u32(plateau(PLATEAU_SEED_LOW)) | (u32(plateau(PLATEAU_SEED_HIGH)) << 16u);
}

// How far the fractal noise moves the edge out, in kilometers. The steps
// are those of `PlateauPlan::edge_noise`.
fn plateau_edge_noise(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    let last = PLATEAU_WARP_TEXELS * plateau(PLATEAU_TEXEL_KM);
    var wavelength = PLATEAU_EDGE_KM;
    var amplitude = PLATEAU_EDGE_REACH * (1.0 - PLATEAU_EDGE_GAIN) * plateau(PLATEAU_WARP_KM);
    var sum = 0.0;
    var k = 0u;
    while wavelength >= last && k < 12u {
        let n = noise3(p * (world / wavelength), plateau_seed() ^ (PLATEAU_SALT_EDGE + k));
        sum += amplitude * n.x;
        wavelength *= 0.5;
        amplitude *= PLATEAU_EDGE_GAIN;
        k += 1u;
    }
    return sum;
}

// The signed distance to the edge in kilometers, from the grid. The steps
// are those of `PlateauPlan::distance_at`.
fn plateau_distance(p: vec3<f32>) -> f32 {
    let far = plateau(PLATEAU_FAR_KM);
    let size = u32(plateau(PLATEAU_SIZE));
    let cell = plateau(PLATEAU_CELL);
    let up = dot(p, plateau_v3(PLATEAU_CENTER));
    if up <= 0.0 || size < 2u {
        return -far;
    }
    let middle = f32(size - 1u) * 0.5;
    let x = dot(p, plateau_v3(PLATEAU_EAST)) / up / cell + middle;
    let y = dot(p, plateau_v3(PLATEAU_NORTH)) / up / cell + middle;
    let top = f32(size - 1u);
    if x < 0.0 || x > top || y < 0.0 || y > top {
        return -far;
    }
    let i = min(u32(floor(x)), size - 2u);
    let j = min(u32(floor(y)), size - 2u);
    let tx = x - f32(i);
    let ty = y - f32(j);
    let a = plateau(PLATEAU_HEADER + j * size + i);
    let b = plateau(PLATEAU_HEADER + j * size + i + 1u);
    let c = plateau(PLATEAU_HEADER + (j + 1u) * size + i);
    let d = plateau(PLATEAU_HEADER + (j + 1u) * size + i + 1u);
    let low = a + (b - a) * tx;
    let high = c + (d - c) * tx;
    return low + (high - low) * ty;
}

// The part of the height of the plateau. The steps are those of
// `PlateauPlan::part`.
fn plateau_part(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    let d = plateau_distance(p) + plateau_edge_noise(p);
    let top_km = plateau(PLATEAU_TOP_M) / 1000.0;
    let u = d / (PLATEAU_SCARP * top_km);
    if u <= -PLATEAU_FAULT_SHIFT {
        return 0.0;
    }
    let n = noise3(p * (world / PLATEAU_FAULT_KM), plateau_seed() ^ PLATEAU_SALT_FAULT);
    var foot = 0.0;
    for (var k = 0u; k < 3u; k++) {
        let shift = PLATEAU_FAULT_SHIFT * (0.8 * n.x + 0.2 * n[k]);
        foot += PLATEAU_FAULT_HEIGHT[k]
            * smooth_between(PLATEAU_FAULT_LOW[k] + shift, PLATEAU_FAULT_HIGH[k] + shift, u);
    }
    let ramp = min(PLATEAU_RAMP * top_km, PLATEAU_RAMP_WARP * plateau(PLATEAU_WARP_KM));
    let rise = 1.0 - exp(-max(d, 0.0) / ramp);
    return PLATEAU_FOOT * foot + (1.0 - PLATEAU_FOOT) * rise * smooth_between(0.0, 1.0, u);
}

// The level of the top of the plateau. The steps are those of
// `PlateauPlan::target`.
fn plateau_target(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    var level = plateau(PLATEAU_FLOOR_LEVEL) + plateau(PLATEAU_TOP_LEVEL);
    for (var k = 0u; k < 3u; k++) {
        let n = noise3(p * (world / PLATEAU_RELIEF_KM[k]), plateau_seed() ^ (PLATEAU_SALT_RELIEF + k));
        level += levels_per_m() * PLATEAU_RELIEF_M[k] * n.x;
    }
    let ceiling = (PLATEAU_CEILING_M - elevation_low()) * levels_per_m();
    return smooth_min(level, ceiling, PLATEAU_CEILING_ROUND_M * levels_per_m());
}

// The level of a texel after a plateau pass, from its level from before
// the stroke. The steps are those of `PlateauPlan::level`.
fn plateau_level(at: vec2<i32>) -> f32 {
    let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
    let p = normalize(texel_dir(group.face, at));
    let f = plateau_part(p);
    if f <= 0.0 {
        return start;
    }
    let base = min(start, plateau(PLATEAU_FLOOR_LEVEL));
    let next = max(base + f * (plateau_target(p) - base), start);
    return limited(start, clamp(floor(next + 0.5), 0.0, 65535.0));
}

// The constants of `hotspot.rs`, with a `HOTSPOT_` prefix.
const HOTSPOT_JOIN_M = 800.0;
const HOTSPOT_FREE_M = 100.0;
const HOTSPOT_CAP_ROUND_M = 60.0;
const HOTSPOT_WAVE_BASE_M = 20.0;
const HOTSPOT_PLATFORM_M = 400.0;
const HOTSPOT_PLATFORM_RELIEF = 0.15;
const HOTSPOT_REEF_TOP_M = -1.0;
const HOTSPOT_REEF_WALL = 2.0;
const HOTSPOT_SWELL_SIZE = 3.0;
const HOTSPOT_SWELL_WIDTH = 0.3;
const HOTSPOT_SWELL_HEIGHT = 0.25;
const HOTSPOT_SWELL_SHIFT = 0.12;
const HOTSPOT_SALT_SWELL = 0x73776cu;

// The steps of `shaped` in `hotspot.rs`: the height of volcano `v` with the
// edifice `e` over the level `base`, with its top and its reef, and the part
// of the rounding of the join that it takes.
fn hotspot_shaped(v: u32, base: f32, e: f32) -> vec2<f32> {
    let z = base + e;
    let cap = volcano(v, V_CAP);
    var s = z;
    if cap < 65535.0 {
        let k = HOTSPOT_PLATFORM_RELIEF;
        let rise = (HOTSPOT_PLATFORM_M + HOTSPOT_WAVE_BASE_M) * levels_per_m();
        let edge = cap - k / (1.0 - k) * rise;
        s = smooth_min(z, edge + k * (z - edge), HOTSPOT_CAP_ROUND_M * levels_per_m());
    }
    let band = volcano(v, V_RIM);
    if band > 0.0 {
        let shore = volcano(v, V_SHORE);
        let top = (HOTSPOT_REEF_TOP_M - elevation_low()) * levels_per_m();
        let reef = min(top - HOTSPOT_REEF_WALL * (shore - band - z), top);
        let outer = max(s, reef);
        let lagoon = volcano(v, V_LAGOON);
        var inner = 0.0;
        if lagoon > 0.0 {
            inner = smooth_between(0.0, 0.15, (z - shore) / band);
        }
        let reefed = outer + (lagoon - outer) * inner;
        s += (reefed - s) * volcano(v, V_REEF);
    }
    var free = 0.0;
    if cap >= 65535.0 {
        free = max(1.0 - abs(s - z) / (HOTSPOT_FREE_M * levels_per_m()), 0.0);
    }
    return vec2<f32>(max(s - base, 0.0), free);
}

// The steps of `join` in `hotspot.rs`.
fn hotspot_join(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let free = min(a.y, b.y);
    let k = min(min(HOTSPOT_JOIN_M * levels_per_m() * free, a.x), b.x);
    if k <= 0.0 {
        return vec2<f32>(max(a.x, b.x), free);
    }
    let h = max(k - abs(a.x - b.x), 0.0) / k;
    return vec2<f32>(max(a.x, b.x) + 0.25 * k * h * h, free);
}

// The level of a texel of a hotspot track, from its level from before the
// stroke. The steps are those of `HotspotPlan::level_of`. The header has
// the depth of the floor at the end of the line as `crest`, the reset age as
// `offset`, the plate speed as `spread`, the seed of the chain as `seed`,
// and the age of a non-age-progressive chain as `range_height`, or -1.
fn hotspot_level(at: RidgePoint, p: vec3<f32>, start: f32) -> f32 {
    let to_end = (ridge.length.x - at.cell) * ridge.segment + (ridge.length.y - at.rest);
    var age = max(to_end, 0.0) / ridge.spread;
    if ridge.range_height >= 0.0 {
        age = ridge.range_height;
    }
    // The steps of `Chain::swell_part`.
    let w = line_wander(p, HOTSPOT_SWELL_SIZE * ridge.radius, ridge.seed ^ HOTSPOT_SALT_SWELL);
    let across = at.across / ridge.radius - HOTSPOT_SWELL_SHIFT * w.z;
    let past2 = at.past2 / (ridge.radius * ridge.radius);
    let d = sqrt(across * across + past2) / (1.0 + HOTSPOT_SWELL_WIDTH * w.x);
    let part = (1.0 + HOTSPOT_SWELL_HEIGHT * w.y) * bump(d);
    let swell = max(ridge.crest - ridge_depth(ridge.offset + age), 0.0) * part;
    var moat = 0.0;
    for (var v = 0u; v < group.count; v++) {
        moat += volcano(v, V_GROWTH) * volcano_moat(v, p);
    }
    let base = start + swell * levels_per_m() - moat;
    var top = vec2<f32>(0.0, 1.0);
    for (var v = 0u; v < group.count; v++) {
        let e = volcano(v, V_GROWTH) * volcano_edifice(v, p);
        if e > 0.0 {
            top = hotspot_join(top, hotspot_shaped(v, base, e));
        }
    }
    return clamp(floor(base + top.x + 0.5), 0.0, 65535.0);
}

// The change of the level of a texel from one weather stamp. Each pair of
// texels that are side by side moves a whole number of levels from the higher
// texel to the lower one. The limits bound the move. The steps are those of
// `Heightmap::weather_face`.
fn weather(stamp: Stamp, at: vec2<i32>, old: f32) -> f32 {
    // The texel, then its four neighbors. One call of `amount_at` in the
    // source gives the same bits for a texel in each pass that reads it, so
    // the two texels of a pair get the same flux.
    var steps = array<vec2<i32>, 5>(
        vec2<i32>(0, 0),
        vec2<i32>(-1, 0),
        vec2<i32>(1, 0),
        vec2<i32>(0, -1),
        vec2<i32>(0, 1),
    );
    let low = f32(group.limits & 0xffffu);
    let high = f32(group.limits >> 16u);
    var own = 0.0;
    var change = 0.0;
    for (var i = 0; i < 5; i++) {
        let p = at + steps[i];
        let amount = amount_at(stamp, p);
        if i == 0 {
            own = amount;
            continue;
        }
        // A pair with a texel outside the rectangle has no weight. The
        // rectangle is inside the face.
        let weight = min(min(own, amount), 1.0);
        if weight <= 0.0 {
            continue;
        }
        let other = f32(tile_level(i32(group.face), p));
        let drop = old - other;
        let over = abs(drop) - stamp.talus;
        // The steps are those of `Limits::pair_room`.
        let held = min(old, other) >= low && max(old, other) <= high;
        if over > 0.0 && held {
            let down = max(old, other) - low;
            let up = high - min(old, other);
            let room = floor(min(down, up) * 0.25);
            change -= sign(drop) * min(floor(weight * over * 0.125), room);
        }
    }
    return change;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = vec2<i32>(floor(position.xy)) + group.origin;
    // The level after each stamp is a whole number, as it is in the texture
    // between two passes.
    var value = f32(tile_level(i32(group.face), at));
    if group.mode == ERODE {
        // The levels stay in 0 to 65535. A texel does not go past the floor
        // or the ceiling, and a texel outside the limits stays.
        let change = drop_at(at);
        let drop = floor(max(change.x, channel_drop(at)) - change.y + 0.5);
        if drop != 0.0 {
            value = limited(value, clamp(value - drop, 0.0, 65535.0));
        }
    }
    if group.mode == OCEAN_RIDGE {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, ridge_level(point, ridge_noise(p), value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == SEAMOUNTS {
        return vec4<u32>(u32(seamounts_level(at)), 0u, 0u, 0u);
    }
    if group.mode == PLATEAU {
        return vec4<u32>(u32(plateau_level(at)), 0u, 0u, 0u);
    }
    if group.mode == ABYSSAL {
        // The pass lays the hills on the ground from before the stroke.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        value = start;
        if point.on {
            value = limited(start, abyssal_level(point, p, start));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == SCARP {
        // The pass lays the scarp on the ground from before the stroke.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        value = start;
        if point.on {
            value = limited(start, scarp_level(point, p, start));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == MARGIN {
        // The stamp reads the ground from before the stroke, as a seamounts
        // pass does.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        value = limited(value, margin_level(p, start, value));
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == HOTSPOT {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, hotspot_level(point, p, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == TRENCH {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, trench_level(point, p, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == RANGE {
        let point = ridge_place(normalize(texel_dir(group.face, at)));
        if point.on {
            value = limited(value, range_level(point, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    // The distance to the river and its size. The window comes first. With
    // no river near, the size is 0.
    var river = vec2<f32>(0.0);
    var lines = vec3<u32>(0u);
    var p = vec3<f32>(0.0);
    if group.mode == CARVE || group.mode == COASTLINE {
        lines = lines_at(at);
        p = normalize(texel_dir(group.face, at));
    }
    if group.mode == RIDGE {
        let in_window = window_river_at(at);
        if in_window.z > 0.0 {
            river = in_window.xy;
        } else {
            river = river_at(at);
        }
    }
    // The fill level. The window comes first.
    var fill = 0.0;
    if group.mode == DEPOSIT {
        let in_window = window_fill_at(at);
        if in_window.y > 0.0 {
            fill = in_window.x;
        } else {
            fill = fill_at(at);
        }
    }
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        if group.mode == WEATHER {
            // The change is a whole number, and the new level is between
            // the old levels of the pair texels.
            value += weather(stamp, at, value);
            continue;
        }
        if group.mode == WARP {
            value = limited(value, warp_level(stamp, at, value));
            continue;
        }
        if group.mode == PUSH {
            value = limited(value, push_level(stamp, at, value));
            continue;
        }
        // With no effect, each mode keeps the level.
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        let old = value;
        // The change of the level. A sum of the old level and a small change
        // has too few digits after the point for the rounding step.
        var change = 0.0;
        switch group.mode {
            case RAISE {
                change = amount * stamp.strength;
            }
            case LOWER {
                change = -amount * stamp.strength;
            }
            case SMOOTH {
                let r = group.reach;
                let sum = level_before(at + vec2<i32>(-r, -r))
                    + level_before(at + vec2<i32>(0, -r))
                    + level_before(at + vec2<i32>(r, -r))
                    + level_before(at + vec2<i32>(-r, 0))
                    + level_before(at + vec2<i32>(r, 0))
                    + level_before(at + vec2<i32>(-r, r))
                    + level_before(at + vec2<i32>(0, r))
                    + level_before(at + vec2<i32>(r, r))
                    + old;
                change = (sum - 9.0 * old) / 9.0 * min(amount, 1.0);
            }
            case CARVE {
                // With no channel near, the level stays.
                if lines.z > 0u {
                    let rate = amount * stamp.strength;
                    change = lowered(lines.x, lines.y, p, old, rate, stamp.strength) - old;
                }
            }
            case RIDGE {
                // The sea floor stays. The distance is 32 times the byte of
                // the texel, and the largest byte is 255.
                if old >= f32(group.sea) {
                    change = amount * stamp.strength * (river.x * 32.0 / 255.0);
                }
            }
            case DEPOSIT {
                // The sea floor stays, and so does ground at or above the
                // fill level.
                if old >= f32(group.sea) {
                    change = max(fill - old, 0.0) * min(amount, 1.0);
                }
            }
            case NOISE {
                let p = normalize(texel_dir(group.face, at));
                let height = clamp((old - stamp.relief_base) / stamp.relief_span, 0.0, 1.0);
                let gain = 1.0 - stamp.relief + stamp.relief * height;
                let value = fractal(p, stamp);
                let size = select(stamp.lower, stamp.strength, value > 0.0);
                change = amount * size * value * gain;
            }
            case TERRACE {
                // The steps are those of `terrace_level`.
                let sea = f32(group.sea);
                let step = max(stamp.level, 1.0);
                var nearest = sea + floor((old - sea) / step + 0.5) * step;
                if old < sea {
                    nearest = min(nearest, sea - 1.0);
                }
                change = (nearest - old) * min(amount, 1.0);
            }
            case SHAPE {
                // The same samples and curve as `shape_level`. The strength
                // is the bend.
                let r = group.reach;
                var low = old;
                var high = old;
                for (var j = -4; j <= 4; j++) {
                    for (var i = -4; i <= 4; i++) {
                        let level = level_before(at + vec2<i32>(i * r / 4, j * r / 4));
                        low = min(low, level);
                        high = max(high, level);
                    }
                }
                let span = high - low;
                if span > 0.0 {
                    let t = (old - low) / span;
                    var curve = low + span * t / (t + stamp.strength * (1.0 - t));
                    let sea = f32(group.sea);
                    if old < sea {
                        curve = min(curve, sea - 1.0);
                    } else {
                        curve = max(curve, sea);
                    }
                    change = (curve - old) * min(amount, 1.0);
                }
            }
            case PAINT {
                // The texel moves toward its level at the start of the stroke
                // plus the opacity times the change to the target. The
                // strength is the opacity.
                let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
                let cap = start + (stamp.level - start) * stamp.strength;
                change = (cap - old) * min(amount, 1.0);
            }
            case COASTLINE {
                // The target is that of `coast_level`, from the level at the
                // start of the stroke.
                let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
                // The relief of a coastline stamp is the weight of each
                // octave.
                let value = fractal_with(p, stamp, stamp.relief);
                // The floor and the fade of the inlets, as in `coast_target`.
                var cut = vec3<f32>(start, 0.0, 0.0);
                if stamp.inlet != 0u && lines.z > 0u {
                    cut = inlet_cut(lines.x, lines.y, p, start, stamp);
                }
                let floor = cut.x;
                let size = select(stamp.lower, stamp.strength, value > 0.0);
                let islands = 1.0 + (FJORD_ISLANDS - 1.0) * cut.z;
                let shift = size * value * islands * (1.0 - cut.y);
                let goal = floor + coast_change(floor, f32(group.sea), shift);
                change = (goal - old) * min(amount, 1.0);
            }
            default {
                change = (stamp.level - old) * min(amount, 1.0);
            }
        }
        // Round half up, as Rust `round` does for a positive number. The old
        // level is a whole number, so the rounding of the change is enough.
        value = clamp(old + floor(change + 0.5), 0.0, 65535.0);
        if group.mode == CARVE {
            // Land does not go below sea level.
            value = max(value, min(old, f32(group.sea)));
        }
        value = limited(old, value);
    }
    // A copy moves each texel of the rectangle to the tiles, so a texel with
    // no change keeps its level here.
    return vec4<u32>(u32(value), 0u, 0u, 0u);
}
