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
    let place = cell - group.drop_rect.xy;
    let change = erode_index[place.y * (group.drop_rect.z - group.drop_rect.x) + place.x];
    return vec2<f32>(f32(change & 0xffffu), f32(change >> 16u));
}

// The weights of a quadratic B-spline for 3 cells, at the distance `t` from the
// center of the middle one.
fn cell_weights(t: f32) -> array<f32, 3> {
    return array<f32, 3>(0.5 * (0.5 - t) * (0.5 - t), 0.75 - t * t, 0.5 * (0.5 + t) * (0.5 + t));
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
    let wx = cell_weights(t.x);
    let wy = cell_weights(t.y);
    var drop = vec2<f32>(0.0);
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            drop += wx[i] * wy[j] * cell_drop(p + vec2<i32>(i - 1, j - 1));
        }
    }
    return drop;
}

// The smooth surface of the cells at a texel after an erode pass. The steps
// are those of `ErodeStep::surface_at`. The second number is 0 for a texel too
// far from the window.
fn surface_at(at: vec2<i32>) -> vec2<f32> {
    let place = window_place(at);
    if place.z == 0.0 {
        return vec2<f32>(0.0);
    }
    let whole = floor(place.xy);
    let t = place.xy - 0.5 - whole;
    let p = vec2<i32>(whole) - group.drop_rect.xy;
    let size = group.drop_rect.zw - group.drop_rect.xy;
    let wx = cell_weights(t.x);
    let wy = cell_weights(t.y);
    var surface = 0.0;
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            let cell = clamp(p + vec2<i32>(i - 1, j - 1), vec2<i32>(0), size - 1);
            let level = erode_index[size.x * (size.y + cell.y) + cell.x];
            surface += wx[i] * wy[j] * f32(level);
        }
    }
    return vec2<f32>(surface, 1.0);
}

// The number of levels that a texel at the level `old` goes down in an erode
// pass. The steps are those of `ErodeStep::net_at`.
fn net_at(at: vec2<i32>, old: f32) -> f32 {
    let change = drop_at(at);
    let drop = max(change.x, channel_drop(at));
    var net = drop - change.y;
    if drop + change.y > 0.0 && group.count != 0u {
        let after = surface_at(at);
        if after.y != 0.0 {
            let above = old - (after.x + net);
            let left = sign(above) * max(abs(above) - drop - change.y, 0.0);
            net = old - (after.x + left);
        }
    }
    return floor(net + 0.5);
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

// The floor and the weight of the inlets at a texel so far, and the noise of
// the walls once an inlet reaches the texel.
struct InletCut {
    floor: f32,
    most: f32,
    wall: f32,
    // The distance to the old shore in the sea, and 0 on land.
    past: f32,
    has_noise: bool,
}

// Adds the inlet of one curve to `cut`, as in `coast_target`.
fn inlet_of(c: Curve, p: vec3<f32>, start: f32, stamp: Stamp, cut: ptr<function, InletCut>) {
    let q = nearest(c, p);
    let sea = f32(group.sea);
    let part_of_reference = max(q.z, 1e-30) / (group.channel.y * INLET_REFERENCE);
    let grow = max(sqrt(sqrt(part_of_reference)), INLET_LEAST_WIDTH);
    var width = max(stamp.inlet_width * grow, group.texel);
    if q.x >= INLET_EDGE * width {
        return;
    }
    if !(*cut).has_noise {
        var noise = stamp;
        noise.scale = INLET_WALL_SCALE * stamp.inlet_width;
        noise.seed = stamp.seed ^ INLET_WALL_SALT;
        noise.octaves = INLET_WALL_OCTAVES;
        noise.ridged = 0u;
        noise.grain = 0.0;
        (*cut).wall = clamp(INLET_WALL_SPAN * fractal_with(p, noise, COAST_GAIN), -1.0, 1.0);
        (*cut).has_noise = true;
    }
    // The steps of `inlet_size` and `inlet_part`.
    let size = clamp(1.0 + ln_precise(part_of_reference) / 6.907755278982137, 0.0, 1.0);
    let length = INLET_BASE + INLET_SIZE * size + INLET_VARY * c.p0.w;
    let part = clamp(length, 0.0, INLET_LONGEST);
    let reach = max(stamp.inlet_reach * part, 1.0);
    let k = (1.0 - smooth_between(0.0, reach, q.y - sea)) * smooth_between(0.0, INLET_FULL, part);
    if k <= 0.0 {
        return;
    }
    var shape = RIA_SHAPE;
    var relief = RIA_RELIEF;
    var flare = k * k;
    if stamp.inlet == FJORD {
        shape = FJORD_SHAPE;
        relief = FJORD_RELIEF;
        flare = k;
    }
    width = max(width * (shape.x + (1.0 - shape.x) * flare), group.texel);
    let rise = clamp((start - max(q.y, sea)) / max(relief.y * stamp.inlet_depth, 1.0), 0.0, 1.0);
    let push = shape.y * (*cut).wall + relief.x * (2.0 * rise - 1.0);
    let core = smooth_between(INLET_CORE.x * width, INLET_CORE.y * width, q.x);
    let d = q.x + width * push * core;
    let across = 1.0 - smooth_between(shape.z * width, width, d);
    let bottom = q.y - (q.y - sea + stamp.inlet_depth * (0.5 + 0.5 * size)) * k;
    let weight = across * min(2.0 * k, 1.0);
    (*cut).most = max((*cut).most, weight);
    let near_shore = 1.0 - smooth_between(0.0, INLET_PAST * width, (*cut).past);
    (*cut).floor = min((*cut).floor, start - max(start - bottom, 0.0) * weight * near_shore);
}

// The floor and the weight of the inlets of the curves near the bin of a
// texel, from the level at the start of the stroke. The steps are
// those of `coast_target`.
fn inlet_cut(lines: u32, bin: u32, p: vec3<f32>, start: f32, distance: f32, stamp: Stamp) -> vec2<f32> {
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
    var cut = InletCut(start, 0.0, 0.0, max(-distance, 0.0), false);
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
            return vec2<f32>(cut.floor, cut.most);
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
    return vec2<f32>(cut.floor, cut.most);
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
// `heightmap/noise.rs`.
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

