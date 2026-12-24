// The smooth display of a raster layer. Put `TILES_WGSL` before this file.
// `pyramid.rs` fills group 2. `smooth.rs` has the same functions on the CPU.
//
// `n` is the face size of level 0, and level `k` has `max(1, n >> k)` texels
// along one side. A value is from 0 to 1. The levels below `tiles.levels`
// come from the tiles, and the higher levels from the pyramid.
//
// - `field(d, n, lod, max_level, edges)`: the value at a world direction with a
//   blend of levels, and its slope across one texel of level 0.
// - `shown_field(d, n, land_lod, sea_lod, max_level, sea, depth, edges)`:
//   `field` at `land_lod` above sea level, with a blend to `field` at `sea_lod`
//   below it.
// - `height(d, n, level, edges)`: the value at one level, and its slope across one
//   texel of that level. The value is the uniform cubic B-spline of 4 by 4
//   texels, and `edged` changes it at the edges of the bands.
// - `edge_rows(face, i, m, level)`: the 4 by 4 texels of a read near a face
//   edge. A texel one or two steps past the face comes from the next face.
// - `place(d)`: the face of a direction, and the place on that face.

// The levels from 1 up. Mip level `k - 1` holds level `k`.
@group(2) @binding(0) var pyramid: texture_2d_array<u32>;

// True for a draw of only the places away from the edges of the bands. At
// each other place, `field` then sets `edge_due`, its value is not the final
// one, and a second draw with this constant false gives the pixel.
override EDGES_LATER: bool = false;
var<private> edge_due: bool;

const FIELD_QUARTER_PI: f32 = 0.7853981633974483;

// The value of a texel at a level. The texel is on the face. A level below
// `tiles.levels` comes from the tiles.
fn level_load(face: i32, x: i32, y: i32, level: u32) -> f32 {
    if level < tiles.levels {
        return f32(tile_level_of(face, vec2<i32>(x, y), level)) / 65535.0;
    }
    return f32(textureLoad(pyramid, vec2<i32>(x, y), face, i32(level) - 1).r) / 65535.0;
}

// The flat face coordinate at the center of a texel on a face of `m` texels.
// A texel past the face gives the face edge.
fn flat_at(i: i32, m: f32) -> f32 {
    let s = (f32(i) + 0.5) / m * 2.0 - 1.0;
    return tan(clamp(s, -1.0, 1.0) * FIELD_QUARTER_PI);
}

// The texel of the next face at a texel past a face edge, as the face and
// the texel on it. `x` or `y` is one or two texels past the face. The texel
// one step past the face is the texel of the next face that touches the
// edge there, and the texel two steps past is the texel after it, away from
// the edge.
fn across(face: i32, x: i32, y: i32, m: i32) -> vec3<i32> {
    let axis = face / 2;
    // The point on the edge, next to the two texels.
    var p: vec3<f32>;
    p[axis] = 1.0 - 2.0 * f32(face % 2);
    p[(axis + 1) % 3] = flat_at(x, f32(m));
    p[(axis + 2) % 3] = flat_at(y, f32(m));
    var next = (axis + 1) % 3;
    var past = x;
    if y < 0 || y >= m {
        next = (axis + 2) % 3;
        past = y;
    }
    // The number of steps past the face, after the first.
    let extra = select(past - m, -past - 1, past < 0);
    var to = next * 2;
    if p[next] < 0.0 {
        to += 1;
    }
    let f = vec2<f32>(p[(next + 1) % 3], p[(next + 2) % 3]) / abs(p[next]);
    let s = atan(f) / FIELD_QUARTER_PI;
    let i = vec2<i32>(floor((s * 0.5 + 0.5) * f32(m)));
    var c = clamp(i, vec2<i32>(0), vec2<i32>(m - 1));
    // The axis of this face goes away from the edge on the next face.
    let step = extra * i32(p[axis]);
    if (next + 1) % 3 == axis {
        c.x = clamp(c.x - step, 0, m - 1);
    } else {
        c.y = clamp(c.y - step, 0, m - 1);
    }
    return vec3<i32>(to, c);
}

// 4 rows of 4 values, as `TileRows`.
struct Rows {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    r3: vec4<f32>,
}

// The 4 texels of a pyramid level from `q` on along a row.
fn pyramid_row(face: i32, q: vec2<i32>, layer: i32) -> vec4<f32> {
    return vec4<f32>(vec4<u32>(
        textureLoad(pyramid, q, face, layer).r,
        textureLoad(pyramid, q + vec2<i32>(1, 0), face, layer).r,
        textureLoad(pyramid, q + vec2<i32>(2, 0), face, layer).r,
        textureLoad(pyramid, q + vec2<i32>(3, 0), face, layer).r,
    )) / 65535.0;
}

// The 4 by 4 texels of a face at a level from `i` on. All 16 texels are on
// the face.
fn face_rows(face: i32, i: vec2<i32>, level: u32) -> Rows {
    if level >= tiles.levels {
        let layer = i32(level) - 1;
        return Rows(
            pyramid_row(face, i, layer),
            pyramid_row(face, i + vec2<i32>(0, 1), layer),
            pyramid_row(face, i + vec2<i32>(0, 2), layer),
            pyramid_row(face, i + vec2<i32>(0, 3), layer),
        );
    }
    let block = tile_block_of(face, i, level);
    return Rows(
        vec4<f32>(block.r0) / 65535.0,
        vec4<f32>(block.r1) / 65535.0,
        vec4<f32>(block.r2) / 65535.0,
        vec4<f32>(block.r3) / 65535.0,
    );
}

// The texel to read for a texel past a face, as the face and the texel on
// it. Past a cube corner, three faces meet, so no texel is there. A texel
// `kx` and `ky` steps past the corner is the mean of three texels: `part` 0
// is the texel `kx` and `ky` steps in from the corner, and `part` 1 and 2
// are that texel turned a quarter turn each way. So each face finds the same
// values near the corner. Past one face edge, `part` is 0.
fn edge_texel(face: i32, x: i32, y: i32, m: i32, part: i32) -> vec3<i32> {
    let last = m - 1;
    let cx = clamp(x, 0, last);
    let cy = clamp(y, 0, last);
    if x == cx || y == cy {
        return across(face, x, y, m);
    }
    let kx = select(x - last, -x, x < 0);
    let ky = select(y - last, -y, y < 0);
    if part == 0 {
        let in_x = clamp(select(m - kx, kx - 1, x < 0), 0, last);
        let in_y = clamp(select(m - ky, ky - 1, y < 0), 0, last);
        return vec3<i32>(face, in_x, in_y);
    }
    if part == 1 {
        let turn_x = clamp(select(m - ky, ky - 1, x < 0), 0, last);
        let past_y = select(last + kx, -kx, y < 0);
        return across(face, turn_x, past_y, m);
    }
    let past_x = select(last + ky, -ky, x < 0);
    let turn_y = clamp(select(m - kx, kx - 1, y < 0), 0, last);
    return across(face, past_x, turn_y, m);
}

// The 4 by 4 texels at a level from `i` on, where some texels are past the
// face. A texel one or two steps past the face comes from the next face, so
// the filter has no seam.
fn edge_rows(face: i32, i: vec2<i32>, m: i32, level: u32) -> Rows {
    let last = m - 1;
    let lanes = vec4<i32>(0, 1, 2, 3);
    var rows: Rows;
    for (var k = 0; k < 16; k++) {
        let x = i.x + k % 4;
        let y = i.y + k / 4;
        let on = x == clamp(x, 0, last) && y == clamp(y, 0, last);
        let corner = x != clamp(x, 0, last) && y != clamp(y, 0, last);
        let parts = select(1, 3, corner);
        // One read in a loop, so the shader holds few copies of it.
        var sum = 0.0;
        for (var part = 0; part < parts; part++) {
            var at = vec3<i32>(face, x, y);
            if !on {
                at = edge_texel(face, x, y, m, part);
            }
            sum += level_load(at.x, at.y, at.z, level);
        }
        let value = vec4<f32>(sum / f32(parts));
        let column = lanes == vec4<i32>(k % 4);
        let row = k / 4;
        rows.r0 = select(rows.r0, value, column & vec4<bool>(row == 0));
        rows.r1 = select(rows.r1, value, column & vec4<bool>(row == 1));
        rows.r2 = select(rows.r2, value, column & vec4<bool>(row == 2));
        rows.r3 = select(rows.r3, value, column & vec4<bool>(row == 3));
    }
    return rows;
}

struct Place {
    face: i32,
    // The place on the face, from 0 to 1 along each axis.
    at: vec2<f32>,
}

// The place of a world direction on its cube face.
fn place(d: vec3<f32>) -> Place {
    // With an index that is not constant, a GPU can move the vector to its
    // stack, which is slow. So each axis has its own branch.
    let a = abs(d);
    var axis = 2;
    var depth = d.z;
    var sides = d.xy;
    if a.x >= a.y && a.x >= a.z {
        axis = 0;
        depth = d.x;
        sides = d.yz;
    } else if a.y >= a.z {
        axis = 1;
        depth = d.y;
        sides = d.zx;
    }
    var face = axis * 2;
    if depth < 0.0 {
        face += 1;
    }
    let flat = sides / abs(depth);
    let s = atan(flat) / FIELD_QUARTER_PI;
    return Place(face, s * 0.5 + 0.5);
}

// The weights of the uniform cubic B-spline at `t` from 0 to 1, for the
// texels at -1, 0, 1, and 2.
fn spline_weights(t: f32) -> vec4<f32> {
    let s = 1.0 - t;
    let t2 = t * t;
    let t3 = t2 * t;
    return vec4<f32>(s * s * s, 3.0 * t3 - 6.0 * t2 + 4.0, 3.0 * (t + t2 - t3) + 1.0, t3) / 6.0;
}

// The derivatives of `spline_weights` by `t`.
fn spline_slopes(t: f32) -> vec4<f32> {
    let s = 1.0 - t;
    let t2 = t * t;
    return vec4<f32>(-s * s, 3.0 * t2 - 4.0 * t, 1.0 + 2.0 * t - 3.0 * t2, t2) * 0.5;
}

// The edges of the bands, as in `band_edge.rs`, with the same constants.
// The shader that includes this file gives the stops:
//
// - `band_stop_count()`: the number of stops.
// - `band_stop(i)`: the value of a stop, from 0 to 1, in order.
// - `band_texel_points()`: the size of a texel of level 0 in points.

const EDGE_PER_TEXEL: f32 = 0.375;
const EDGE_TIE: f32 = 0.01 / 65535.0;
const EDGE_SPREAD: vec2<f32> = vec2<f32>(0.12, 0.25);
const EDGE_PRIOR: f32 = 0.02;
const EDGE_CORNERS: f32 = 0.5;
const EDGE_THIN: vec3<f32> = vec3<f32>(1.0, 0.2, 1.3);
const EDGE_FULL_THIN: f32 = 0.4;
const EDGE_ZONE: f32 = 0.05;
const EDGE_RISE: f32 = 1e-4;

// The number of stops at `v` or below it.
fn stops_up_to(v: f32, count: i32) -> i32 {
    var low = 0;
    var high = count;
    while low < high {
        let mid = (low + high) / 2;
        if v >= band_stop(mid) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    return low;
}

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
    let strength = smoothstep(1.0, 2.0, band_texel_points() * f32(1u << level));
    if count == 0 || strength <= 0.0 {
        return h;
    }
    // The stops between the 4 by 4 heights.
    let low4 = min(min(near.r0, near.r1), min(near.r2, near.r3));
    let high4 = max(max(near.r0, near.r1), max(near.r2, near.r3));
    let low = min(min(low4.x, low4.y), min(low4.z, low4.w)) + EDGE_TIE;
    let high = max(max(high4.x, high4.y), max(high4.z, high4.w)) + EDGE_TIE;
    let first = stops_up_to(low, count);
    // Most places have no stop between the heights.
    if first == count || high < band_stop(first) {
        return h;
    }
    let last = stops_up_to(high, count);

    // The shape of the ground at the place. The weights of the spline have
    // the middle at the place and a variance of 1/3, so the sums are a fit
    // of a plane.
    let t = f - floor(f);
    let wx = spline_weights(t.x);
    let wy = spline_weights(t.y);
    let steps = vec4<f32>(-1.0, 0.0, 1.0, 2.0);
    let base = near.r1.y;
    let d0 = near.r0 - base;
    let d1 = near.r1 - base;
    let d2 = near.r2 - base;
    let d3 = near.r3 - base;
    let means = vec4<f32>(dot(wx, d0), dot(wx, d1), dot(wx, d2), dot(wx, d3));
    let squares = vec4<f32>(dot(wx, d0 * d0), dot(wx, d1 * d1), dot(wx, d2 * d2), dot(wx, d3 * d3));
    let ux = wx * (steps - t.x);
    let along = vec4<f32>(dot(ux, d0), dot(ux, d1), dot(ux, d2), dot(ux, d3));
    let mean = dot(wy, means);
    let ground = 3.0 * vec2<f32>(dot(wy, along), dot(wy * (steps - t.y), means));
    let total = dot(wy, squares) - mean * mean;
    let flat = total < (0.2 / 65535.0) * (0.2 / 65535.0);
    let rest = select(1.0 - dot(ground, ground) / 3.0 / max(total, 1e-20), 1.0, flat);
    // At a cube corner, the 8 by 8 texels are not the same from each of the
    // three faces, so the change is 0 there.
    let past = min(f + 0.5, vec2<f32>(f32(m)) - 0.5 - f);
    let corner = smoothstep(2.0, 4.0, max(past.x, past.y));
    let rough = corner * smoothstep(0.02, 0.1, rest);
    if rough <= 0.0 {
        return h;
    }
    if EDGES_LATER {
        edge_due = true;
        return h;
    }
    let scale = EDGE_PER_TEXEL / max(length(ground), 1e-9);

    // The 8 by 8 texels around the place.
    let i = vec2<i32>(floor(f)) - 3;
    let inside = all(i >= vec2<i32>(0)) && all(i + 7 < vec2<i32>(m));
    // The heights less `base`: the first and the last 4 texels of the rows 0
    // to 3, and of the rows 4 to 7.
    var h00: mat4x4<f32>;
    var h01: mat4x4<f32>;
    var h10: mat4x4<f32>;
    var h11: mat4x4<f32>;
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
                h00 = part;
            }
            case 1 {
                h01 = part;
            }
            case 2 {
                h10 = part;
            }
            default {
                h11 = part;
            }
        }
    }

    // A vector times one of these matrices gives one number for each row.
    let dx = spline_slopes(t.x);
    let dy = spline_slopes(t.y);
    let across = wide_weights(t.x);
    let down = wide_weights(t.y);
    let one = vec4<f32>(1.0);
    let slope_sum = vec2<f32>(dot(across.da + across.db, one), dot(down.da + down.db, one));
    // The sum of the 8 by 8 heights, and the sum of their squares.
    let all_sums = vec2<f32>(
        dot(down.a, across.a * h00 + across.b * h01) + dot(down.b, across.a * h10 + across.b * h11),
        dot(down.a, across.a * edge_times(h00, h00) + across.b * edge_times(h01, h01))
            + dot(down.b, across.a * edge_times(h10, h10) + across.b * edge_times(h11, h11)),
    );
    let variance = max(all_sums.y - all_sums.x * all_sums.x, 1e-20);
    // The nearest stop below the place and the nearest stop above it, each
    // with its edge value, the slope, and its number, and the edge values of
    // the stops next to them. A stop past the ends is far away.
    var below = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var above = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    // The part of the change for the stops below and above the place.
    var parts = vec2<f32>(0.0);
    var before = 2.0;
    var after = -2.0;
    var least = 2.0;
    // The number of stops before, whose edges are at the same place.
    var crowd = 0.0;
    for (var j = first; j < last; j++) {
        let stop = band_stop(j);
        // The mean side of the 8 by 8 texels, with its slope.
        let limit = stop - EDGE_TIE - base;
        let u00 = edge_up(h00, limit);
        let u01 = edge_up(h01, limit);
        let u10 = edge_up(h10, limit);
        let u11 = edge_up(h11, limit);
        let ra = across.a * u00 + across.b * u01;
        let rb = across.a * u10 + across.b * u11;
        let part = dot(down.a, ra) + dot(down.b, rb);
        let even = vec3<f32>(clamp(scale * (base + mean - stop), -1.0, 1.0), scale * ground);
        var value = even;
        var at_stop = 0.0;
        // The weight, the sum, and the sum of the squares above the stop.
        let p00 = edge_times(u00, h00);
        let p01 = edge_times(u01, h01);
        let p10 = edge_times(u10, h10);
        let p11 = edge_times(u11, h11);
        let upper = vec3<f32>(
            part,
            dot(down.a, across.a * p00 + across.b * p01)
                + dot(down.b, across.a * p10 + across.b * p11),
            dot(down.a, across.a * edge_times(p00, h00) + across.b * edge_times(p01, h01))
                + dot(down.b, across.a * edge_times(p10, h10) + across.b * edge_times(p11, h11)),
        );
        let spread = min(
            edge_spread(upper, variance),
            edge_spread(vec3<f32>(1.0, all_sums) - upper, variance),
        );
        let step = rough * (1.0 - smoothstep(EDGE_SPREAD.x, EDGE_SPREAD.y, spread));
        if step > 0.0 {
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
                let column = vec2<f32>(dot(wy, side), dot(dy, side));
                let column_more = vec2<f32>(dot(wy, side * extra), dot(dy, side * extra));
                mid += vec3<f32>(wx[c] * column.x, dx[c] * column.x, wx[c] * column.y);
                more += vec3<f32>(wx[c] * column_more.x, dx[c] * column_more.x, wx[c] * column_more.y);
                thin += wx[c] * dot(wy, select(vec4<f32>(0.0), one, (any_kind & place) != none));
            }
            let corners = EDGE_CORNERS * mid.x * mid.x * vec3<f32>(1.0, 3.0, 3.0) * mid;
            let is_thin = smoothstep(0.0, EDGE_FULL_THIN, thin);
            let sided = clamp(mix(2.0 * part - 1.0 + corners.x, mid.x + more.x, is_thin), -1.0, 1.0);
            let da = across.da * u00 + across.db * u01;
            let db = across.da * u10 + across.db * u11;
            let slopes = 2.0 * vec2<f32>(
                dot(down.a, da) + dot(down.b, db), dot(down.da, ra) + dot(down.db, rb),
            ) - slope_sum;
            value = vec3<f32>(sided, mix(slopes + corners.yz, mid.yz + more.yz, is_thin));
            value = mix(even, value, step);
            at_stop = max(1.0 - 2.0 * abs(sided), 0.0);
        }
        least = min(least, value.x - step * 0.3 * crowd / (crowd + 2.0));
        value.x = least;
        crowd += step * at_stop;

        let g = vec4<f32>(value, f32(j));
        if above.w >= 0.0 {
            after = g.x;
            break;
        }
        if g.x >= 0.0 {
            if below.w >= 0.0 {
                before = below.x;
            }
            below = g;
            parts.x = step;
        } else {
            above = g;
            parts.y = step;
        }
    }
    parts = smoothstep(vec2<f32>(0.0), vec2<f32>(0.2), parts) * strength;
    let gap_at = select(1.0, below.x - above.x, below.w >= 0.0 && above.w >= 0.0);
    let gap_below = select(1.0, before - below.x, before < 1.5);
    let gap_above = select(1.0, above.x - after, after > -1.5);

    var out = h;
    for (var k = 0; k < 2; k++) {
        let g = select(above, below, k == 0);
        if g.w < 0.0 {
            continue;
        }
        let sign = select(-1.0, 1.0, k == 0);
        let zone = clamp(0.5 * min(gap_at, select(gap_above, gap_below, k == 0)), 1e-4, EDGE_ZONE);
        let stop = band_stop(i32(g.w));
        let rise = edge_rise(i32(g.w), count);
        let limit = stop + sign * rise;
        var next = out;
        if (next.x - limit) * sign < 0.0 {
            next = vec3<f32>(limit, 0.0, 0.0);
        }
        let d = sign * g.x / zone;
        if d < 2.0 {
            let start = stop + sign * rise * min(d, 1.0);
            let u = max(d - 1.0, 0.0);
            next.x = mix(start, next.x, u * u * (3.0 - 2.0 * u));
        }
        // The slope gives the distance to the edge that the edge value has.
        // A steeper slope gives a soft pixel far from the edge.
        let per_value = (next.x - stop) / (g.x + sign * 1e-9);
        let most = per_value * length(g.yz);
        let old = length(next.yz);
        if d < 2.0 {
            next = vec3<f32>(next.x, per_value * g.yz);
        } else if old > most {
            next = vec3<f32>(next.x, next.yz * most / old);
        }
        out = mix(out, next, parts[k]);
    }
    return out;
}

// The change of the height in the zone at a stop.
fn edge_rise(j: i32, count: i32) -> f32 {
    var below = 0.0;
    if j > 0 {
        below = band_stop(j - 1);
    }
    var above = 1.0;
    if j + 1 < count {
        above = band_stop(j + 1);
    }
    let at = band_stop(j);
    return min(EDGE_RISE, 0.25 * min(at - below, above - at));
}

// The last results of `height` and of `field` with no edges of the bands. A
// caller that needs both fields then does not read the texels again.
var<private> plain_height: vec3<f32>;
var<private> plain_field: vec3<f32>;

// The value at a world direction at one level, from 4 by 4 texels. The y
// and z parts are the change of the value across one texel of that level,
// from the derivative of the same spline. With `edges`, it has the edges of
// the bands.
fn height(d: vec3<f32>, n: u32, level: u32, edges: bool) -> vec3<f32> {
    let m = i32(max(1u, n >> level));
    let p = place(d);
    let face = p.face;
    let f = p.at * f32(m) - 0.5;
    let i = vec2<i32>(floor(f)) - 1;
    let t = f - floor(f);
    let wx = spline_weights(t.x);
    let sx = spline_slopes(t.x);
    let wy = spline_weights(t.y);
    let sy = spline_slopes(t.y);
    // Most reads have all 16 texels on the face.
    let inside = all(i >= vec2<i32>(0)) && all(i + 3 < vec2<i32>(m));
    var rows: Rows;
    if inside {
        rows = face_rows(face, i, level);
    } else {
        rows = edge_rows(face, i, m, level);
    }
    // The sum is of the differences from one texel, so flat ground keeps
    // its exact value.
    let base = rows.r1.y;
    let d0 = rows.r0 - base;
    let d1 = rows.r1 - base;
    let d2 = rows.r2 - base;
    let d3 = rows.r3 - base;
    let v = vec4<f32>(dot(wx, d0), dot(wx, d1), dot(wx, d2), dot(wx, d3));
    let s = vec4<f32>(dot(sx, d0), dot(sx, d1), dot(sx, d2), dot(sx, d3));
    let h = vec3<f32>(dot(wy, v), dot(wy, s), dot(sy, v));
    let value = vec3<f32>(base + h.x, h.yz);
    plain_height = value;
    if !edges {
        return value;
    }
    return edged(value, rows, face, f, m, level);
}

// The value at a world direction at a fractional level `lod`, and its slope
// across one texel of level 0. A `lod` of 0 or less reads level 0 alone.
// Between two whole levels, the result is the blend of both. `max_level` is
// the coarsest level in the pyramid. The read is in a loop, so the shader
// holds one copy of it.
fn field(d: vec3<f32>, n: u32, lod: f32, max_level: u32, edges: bool) -> vec3<f32> {
    var k = 0u;
    var part = 0.0;
    if lod > 0.0 {
        let l = min(lod, f32(max_level));
        k = u32(floor(l));
        part = l - f32(k);
    }
    var out = vec3<f32>(0.0);
    for (var i = 0u; i < 2u; i++) {
        // A whole level is that level alone.
        if i == 1u && part == 0.0 {
            break;
        }
        let h = height(d, n, k + i, edges);
        let value = vec3<f32>(h.x, h.yz / f32(1u << (k + i)));
        out = select(mix(out, value, part), value, i == 0u);
        let plain = vec3<f32>(plain_height.x, plain_height.yz / f32(1u << (k + i)));
        plain_field = select(mix(plain_field, plain, part), plain, i == 0u);
    }
    return out;
}

// The value that the display of a height layer shows at a world direction,
// and its slope across one texel of level 0. At or above the sea level
// `sea`, it is `field` at `land_lod`. Below it, it goes from that field at
// the coast to `field` at `sea_lod` at `depth` below sea level, along a
// smoothstep of the depth. The sea field is held at least one value step
// below sea level, so the result stays below sea level. A `depth` below 0
// means no sea. `combine_sea` in `smooth.rs` is the same on the CPU.
fn shown_field(
    d: vec3<f32>,
    n: u32,
    land_lod: f32,
    sea_lod: f32,
    max_level: u32,
    sea: f32,
    depth: f32,
    edges: bool,
) -> vec3<f32> {
    var land = vec3<f32>(0.0);
    // The height of the land field above sea level, the blend `a`, and its
    // derivative `da` by the land value.
    var below = 0.0;
    var a = 1.0;
    var da = 0.0;
    var c = vec3<f32>(0.0);
    // The read is in a loop, so the shader holds one copy of it.
    for (var i = 0; i < 2; i++) {
        c = field(d, n, select(land_lod, sea_lod, i == 1), max_level, edges);
        if i == 1 {
            break;
        }
        land = c;
        below = land.x - sea;
        if depth < 0.0 || land_lod == sea_lod || !(below < 0.0) {
            return land;
        }
        if depth > 0.0 {
            let t = min(-below / depth, 1.0);
            a = t * t * (3.0 - 2.0 * t);
            da = -6.0 * t * (1.0 - t) / depth;
        }
        if !(a > 0.0) {
            return land;
        }
    }
    let step = 1.0 / 65535.0;
    let deep = c.x - sea;
    let clamped = deep < -step;
    let m = select(-step, deep, clamped);
    let sea_slope = select(vec2<f32>(0.0), c.yz, clamped);
    let slope = (1.0 - a) * land.yz + a * sea_slope + da * (m - below) * land.yz;
    return vec3<f32>(sea + (1.0 - a) * below + a * m, slope);
}
