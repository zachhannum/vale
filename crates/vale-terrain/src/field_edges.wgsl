// The edges of the bands from the texels, for `field.wgsl`. Put this file
// after it. `band_edge.rs` has the same functions on the CPU, with the same
// constants.

const EDGE_PER_TEXEL: f32 = 0.375;
const EDGE_SPREAD: vec2<f32> = vec2<f32>(0.12, 0.25);
const EDGE_PRIOR: f32 = 0.02;
const EDGE_CORNERS: f32 = 0.5;
const EDGE_THIN: vec3<f32> = vec3<f32>(1.0, 0.2, 1.3);
const EDGE_FULL_THIN: f32 = 0.4;

// The texels of the rows 2 to 5 in a feature 1, 2, and 3 texels wide, and in
// a channel that goes on across a corner. `a` has the rows 0 to 3, and `b`
// has the rows 4 to 7. A row has one bit for each texel, 1 above the stop.
struct EdgeThin {
    one: vec4<u32>,
    two: vec4<u32>,
    three: vec4<u32>,
    corner: vec4<u32>,
}

fn edge_thin(a: vec4<u32>, b: vec4<u32>) -> EdgeThin {
    let own = vec4<u32>(a.zw, b.xy);
    // The texels whose neighbor one step away is on the other side: along
    // the row, along the column, and along the diagonals.
    let up = own ^ vec4<u32>(a.yzw, b.x);
    let down = own ^ vec4<u32>(a.w, b.xyz);
    let right = own ^ (own >> vec4<u32>(1u));
    let left = own ^ (own << vec4<u32>(1u));
    let down_right = own ^ (vec4<u32>(a.w, b.xyz) >> vec4<u32>(1u));
    let down_left = own ^ (vec4<u32>(a.w, b.xyz) << vec4<u32>(1u));
    let up_right = own ^ (vec4<u32>(a.yzw, b.x) >> vec4<u32>(1u));
    let up_left = own ^ (vec4<u32>(a.yzw, b.x) << vec4<u32>(1u));
    // The same for two steps.
    let up2 = own ^ a;
    let down2 = own ^ b;
    let right2 = own ^ (own >> vec4<u32>(2u));
    let left2 = own ^ (own << vec4<u32>(2u));
    let down_right2 = own ^ (b >> vec4<u32>(2u));
    let down_left2 = own ^ (b << vec4<u32>(2u));
    let up_right2 = own ^ (a >> vec4<u32>(2u));
    let up_left2 = own ^ (a << vec4<u32>(2u));
    let one = (right & left) | (down & up) | (down_right & up_left) | (up_right & down_left);
    let two = (right & left2) | (right2 & left) | (down & up2) | (down2 & up)
        | (down_right & up_left2) | (down_right2 & up_left)
        | (up_right & down_left2) | (up_right2 & down_left);
    let three = (right2 & left2) | (down2 & up2) | (down_right2 & up_left2)
        | (up_right2 & down_left2);
    let corner = (right & down & ~down_right) | (right & up & ~up_right)
        | (left & down & ~down_left) | (left & up & ~up_left);
    return EdgeThin(one, two, three, corner & ~own);
}

// 1 for each texel of the rows at `limit` or above it.
fn edge_up(rows: mat4x4<f32>, limit: f32) -> mat4x4<f32> {
    let at = vec4<f32>(limit);
    return mat4x4<f32>(step(at, rows[0]), step(at, rows[1]), step(at, rows[2]), step(at, rows[3]));
}

// The product of each pair of texels of `a` and `b`.
fn edge_times(a: mat4x4<f32>, b: mat4x4<f32>) -> mat4x4<f32> {
    return mat4x4<f32>(a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]);
}

// The part of the variance of the heights that one side of a stop has.
fn edge_spread(side: vec3<f32>, variance: f32) -> f32 {
    let own = max(side.z - side.y * side.y / max(side.x, 1e-6), 0.0);
    return (own / variance + EDGE_PRIOR) / (max(side.x, 0.0) + EDGE_PRIOR);
}

// The weights of 8 texels in a row at `t`, and their derivatives by `t`.
struct WideWeights {
    a: vec4<f32>,
    b: vec4<f32>,
    da: vec4<f32>,
    db: vec4<f32>,
}

fn wide_weights(t: f32) -> WideWeights {
    let a = vec4<f32>(-3.0, -2.0, -1.0, 0.0) - t;
    let b = vec4<f32>(1.0, 2.0, 3.0, 4.0) - t;
    let wa = max(1.0 - a * a / 16.0, vec4<f32>(0.0));
    let wb = max(1.0 - b * b / 16.0, vec4<f32>(0.0));
    let k = 1.0 / (dot(wa, vec4<f32>(1.0)) + dot(wb, vec4<f32>(1.0)));
    return WideWeights(wa * k, wb * k, a * k / 8.0, b * k / 8.0);
}

// The stops between the heights of 4 by 4 texels: the first one, and the one
// after the last.
fn edge_stops_in(near: Rows, count: i32) -> vec2<i32> {
    let low4 = min(min(near.r0, near.r1), min(near.r2, near.r3));
    let high4 = max(max(near.r0, near.r1), max(near.r2, near.r3));
    let low = min(min(low4.x, low4.y), min(low4.z, low4.w)) + EDGE_TIE;
    let high = max(max(high4.x, high4.y), max(high4.z, high4.w)) + EDGE_TIE;
    return vec2<i32>(stops_up_to(low, count), stops_up_to(high, count));
}

// The weights of the 4 by 4 texels around a place, and their derivatives.
struct EdgeWeights {
    x: vec4<f32>,
    y: vec4<f32>,
    dx: vec4<f32>,
    dy: vec4<f32>,
}

fn edge_weights(t: vec2<f32>) -> EdgeWeights {
    return EdgeWeights(
        spline_weights(t.x), spline_weights(t.y), spline_slopes(t.x), spline_slopes(t.y),
    );
}

// The shape of the ground around a place.
struct EdgeShape {
    // The mean height, less the texel `near.r1.y`.
    mean: f32,
    // The slope of the ground across one texel.
    ground: vec2<f32>,
    // The part of the change that the shape allows. 0 is an even slope.
    rough: f32,
}

// The shape of the ground at the place `f` on a face of `m` texels, from the
// 4 by 4 texels around it. The weights of the spline have the middle at the
// place and a variance of 1/3, so the sums are a fit of a plane.
fn edge_shape(near: Rows, w: EdgeWeights, t: vec2<f32>, f: vec2<f32>, m: i32) -> EdgeShape {
    let steps = vec4<f32>(-1.0, 0.0, 1.0, 2.0);
    let base = near.r1.y;
    let d0 = near.r0 - base;
    let d1 = near.r1 - base;
    let d2 = near.r2 - base;
    let d3 = near.r3 - base;
    let means = vec4<f32>(dot(w.x, d0), dot(w.x, d1), dot(w.x, d2), dot(w.x, d3));
    let squares = vec4<f32>(
        dot(w.x, d0 * d0), dot(w.x, d1 * d1), dot(w.x, d2 * d2), dot(w.x, d3 * d3),
    );
    let ux = w.x * (steps - t.x);
    let along = vec4<f32>(dot(ux, d0), dot(ux, d1), dot(ux, d2), dot(ux, d3));
    let mean = dot(w.y, means);
    let ground = 3.0 * vec2<f32>(dot(w.y, along), dot(w.y * (steps - t.y), means));
    let total = dot(w.y, squares) - mean * mean;
    let flat = total < (0.2 / 65535.0) * (0.2 / 65535.0);
    let rest = select(1.0 - dot(ground, ground) / 3.0 / max(total, 1e-20), 1.0, flat);
    // At a cube corner, the 8 by 8 texels are not the same from each of the
    // three faces, so the change is 0 there.
    let past = min(f + 0.5, vec2<f32>(f32(m)) - 0.5 - f);
    let corner = smoothstep(2.0, 4.0, max(past.x, past.y));
    return EdgeShape(mean, ground, corner * smoothstep(0.02, 0.1, rest));
}

// The heights of the 8 by 8 texels around a place, less `base`: the first and
// the last 4 texels of the rows 0 to 3, and of the rows 4 to 7.
struct EdgeTexels {
    h00: mat4x4<f32>,
    h01: mat4x4<f32>,
    h10: mat4x4<f32>,
    h11: mat4x4<f32>,
}

// The 8 by 8 texels from `i` on.
fn edge_texels(face: i32, i: vec2<i32>, m: i32, level: u32, base: f32) -> EdgeTexels {
    let inside = all(i >= vec2<i32>(0)) && all(i + 7 < vec2<i32>(m));
    var out: EdgeTexels;
    for (var k = 0; k < 4; k++) {
        let at = i + vec2<i32>(k & 1, k >> 1u) * 4;
        var rows: Rows;
        if inside {
            rows = face_rows(face, at, level);
        } else {
            rows = edge_rows(face, at, m, level);
        }
        let part = mat4x4<f32>(rows.r0 - base, rows.r1 - base, rows.r2 - base, rows.r3 - base);
        switch k {
            case 0 {
                out.h00 = part;
            }
            case 1 {
                out.h01 = part;
            }
            case 2 {
                out.h10 = part;
            }
            default {
                out.h11 = part;
            }
        }
    }
    return out;
}

// The parts of the 8 by 8 texels that are the same for each stop.
struct EdgeSums {
    across: WideWeights,
    down: WideWeights,
    slopes: vec2<f32>,
    // The sum of the heights, and the sum of their squares.
    all: vec2<f32>,
    variance: f32,
}

// A vector times one of the matrices gives one number for each row.
fn edge_sums(h: EdgeTexels, t: vec2<f32>) -> EdgeSums {
    let across = wide_weights(t.x);
    let down = wide_weights(t.y);
    let one = vec4<f32>(1.0);
    let slopes = vec2<f32>(dot(across.da + across.db, one), dot(down.da + down.db, one));
    let all_sums = vec2<f32>(
        dot(down.a, across.a * h.h00 + across.b * h.h01)
            + dot(down.b, across.a * h.h10 + across.b * h.h11),
        dot(down.a, across.a * edge_times(h.h00, h.h00) + across.b * edge_times(h.h01, h.h01))
            + dot(down.b, across.a * edge_times(h.h10, h.h10) + across.b * edge_times(h.h11, h.h11)),
    );
    let variance = max(all_sums.y - all_sums.x * all_sums.x, 1e-20);
    return EdgeSums(across, down, slopes, all_sums, variance);
}

struct EdgeStop {
    // The edge value of the stop at the place, with its slope.
    value: vec3<f32>,
    // The part of the change, from 0 to 1.
    part: f32,
    // 1 where the place is at the edge, and 0 far from it.
    at_stop: f32,
}

// The edge value of one stop at a place. `limit` is the value of the stop less
// `base`, the height of the texel `near.r1.y`.
fn stop_edge(h: EdgeTexels, sums: EdgeSums, w: EdgeWeights, shape: EdgeShape, limit: f32) -> EdgeStop {
    let least = limit - EDGE_TIE;
    let u00 = edge_up(h.h00, least);
    let u01 = edge_up(h.h01, least);
    let u10 = edge_up(h.h10, least);
    let u11 = edge_up(h.h11, least);
    let ra = sums.across.a * u00 + sums.across.b * u01;
    let rb = sums.across.a * u10 + sums.across.b * u11;
    let part = dot(sums.down.a, ra) + dot(sums.down.b, rb);
    // The mean side of the 4 by 4 texels, and the weight of the thin
    // features.
    let low_bits = vec4<f32>(1.0, 2.0, 4.0, 8.0);
    let high_bits = vec4<f32>(16.0, 32.0, 64.0, 128.0);
    let bits_a = vec4<u32>(low_bits * u00 + high_bits * u01);
    let bits_b = vec4<u32>(low_bits * u10 + high_bits * u11);
    let own = vec4<u32>(bits_a.zw, bits_b.xy);
    let kinds = edge_thin(bits_a, bits_b);
    let any_kind = kinds.one | kinds.two | kinds.three | kinds.corner;
    var mid = vec3<f32>(0.0);
    var more = vec3<f32>(0.0);
    var thin = 0.0;
    // One column of the 4 by 4 texels at a time.
    for (var c = 0; c < 4; c++) {
        let place = vec4<u32>(4u << u32(c));
        let none = vec4<u32>(0u);
        let side = select(vec4<f32>(-1.0), vec4<f32>(1.0), (own & place) != none);
        var extra = select(vec4<f32>(0.0), vec4<f32>(EDGE_THIN.y), (kinds.two & place) != none);
        extra = select(extra, vec4<f32>(EDGE_THIN.x), (kinds.one & place) != none);
        extra = select(extra, vec4<f32>(EDGE_THIN.z), (kinds.corner & place) != none);
        let column = vec2<f32>(dot(w.y, side), dot(w.dy, side));
        let column_more = vec2<f32>(dot(w.y, side * extra), dot(w.dy, side * extra));
        mid += vec3<f32>(w.x[c] * column.x, w.dx[c] * column.x, w.x[c] * column.y);
        more += vec3<f32>(w.x[c] * column_more.x, w.dx[c] * column_more.x, w.x[c] * column_more.y);
        thin += w.x[c] * dot(w.y, select(vec4<f32>(0.0), vec4<f32>(1.0), (any_kind & place) != none));
    }
    let corners = EDGE_CORNERS * mid.x * mid.x * vec3<f32>(1.0, 3.0, 3.0) * mid;
    let is_thin = smoothstep(0.0, EDGE_FULL_THIN, thin);
    let sided = clamp(mix(2.0 * part - 1.0 + corners.x, mid.x + more.x, is_thin), -1.0, 1.0);
    let scale = EDGE_PER_TEXEL / max(length(shape.ground), 1e-9);
    let even = vec3<f32>(clamp(scale * (shape.mean - limit), -1.0, 1.0), scale * shape.ground);
    var value = even;
    // The weight, the sum, and the sum of the squares above the stop.
    let p00 = edge_times(u00, h.h00);
    let p01 = edge_times(u01, h.h01);
    let p10 = edge_times(u10, h.h10);
    let p11 = edge_times(u11, h.h11);
    let upper = vec3<f32>(
        part,
        dot(sums.down.a, sums.across.a * p00 + sums.across.b * p01)
            + dot(sums.down.b, sums.across.a * p10 + sums.across.b * p11),
        dot(sums.down.a, sums.across.a * edge_times(p00, h.h00) + sums.across.b * edge_times(p01, h.h01))
            + dot(sums.down.b, sums.across.a * edge_times(p10, h.h10) + sums.across.b * edge_times(p11, h.h11)),
    );
    let spread = min(
        edge_spread(upper, sums.variance),
        edge_spread(vec3<f32>(1.0, sums.all) - upper, sums.variance),
    );
    let step = shape.rough * (1.0 - smoothstep(EDGE_SPREAD.x, EDGE_SPREAD.y, spread));
    if step > 0.0 {
        let da = sums.across.da * u00 + sums.across.db * u01;
        let db = sums.across.da * u10 + sums.across.db * u11;
        let slopes = 2.0 * vec2<f32>(
            dot(sums.down.a, da) + dot(sums.down.b, db), dot(sums.down.da, ra) + dot(sums.down.db, rb),
        ) - sums.slopes;
        value = vec3<f32>(sided, mix(slopes + corners.yz, mid.yz + more.yz, is_thin));
        value = mix(even, value, step);
    }
    let at_stop = max(1.0 - 2.0 * abs(sided), 0.0);
    return EdgeStop(value, step, at_stop);
}

// The spline value `h` with its slope, changed so that it crosses each stop
// where the edge value of the stop is 0. `f` is the place on the face in
// texels of the level, less half a texel, and `near` has the 4 by 4 texels
// around it.
fn edged(
    h: vec3<f32>,
    near: Rows,
    face: i32,
    f: vec2<f32>,
    m: i32,
    level: u32,
) -> vec3<f32> {
    let count = band_stop_count();
    let strength = edge_strength(level);
    if count == 0 || strength <= 0.0 {
        return h;
    }
    let stops = edge_stops_in(near, count);
    if stops.x == stops.y {
        return h;
    }
    let t = f - floor(f);
    let w = edge_weights(t);
    let shape = edge_shape(near, w, t, f, m);
    if shape.rough <= 0.0 {
        return h;
    }
    let base = near.r1.y;
    let texels = edge_texels(face, vec2<i32>(floor(f)) - 3, m, level, base);
    let sums = edge_sums(texels, t);
    var found = edge_near();
    for (var j = stops.x; j < stops.y; j++) {
        let one = stop_edge(texels, sums, w, shape, band_stop(j) - base);
        if edge_add(&found, j, one.value, one.part, one.at_stop) {
            break;
        }
    }
    return edge_cross(h, found, strength, count);
}
