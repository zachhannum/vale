// The smooth display of a raster layer. Put `TILES_WGSL` before this file.
// `pyramid.rs` fills group 2. `smooth.rs` has the same functions on the CPU.
//
// `n` is the face size of level 0, and level `k` has `max(1, n >> k)` texels
// along one side. A value is from 0 to 1. The levels below `tiles.levels`
// come from the tiles, and the higher levels from the pyramid.
//
// - `field(d, n, lod, max_level)`: the value at a world direction with a
//   blend of levels, and its slope across one texel of level 0.
// - `shown_field(d, n, land_lod, sea_lod, max_level, sea, depth)`: `field`
//   at `land_lod` above sea level, with a blend to `field` at `sea_lod`
//   below it.
// - `height(d, n, level)`: the value at one level, and its slope across one
//   texel of that level. The value is the uniform cubic B-spline of 4 by 4
//   texels, so a band edge is a smooth curve across the texels.
// - `edge_rows(face, i, m, level)`: the 4 by 4 texels of a read near a face
//   edge. A texel one or two steps past the face comes from the next face.
// - `place(d)`: the face of a direction, and the place on that face.

// The levels from 1 up. Mip level `k - 1` holds level `k`.
@group(2) @binding(0) var pyramid: texture_2d_array<u32>;

const FIELD_QUARTER_PI: f32 = 0.7853981633974483;

// The value of a texel at a level. The texel is on the face. A level below
// `tiles.levels` comes from the tiles.
fn level_load(face: i32, x: i32, y: i32, level: u32) -> f32 {
    if level < tiles.levels {
        return f32(tile_level_of(face, vec2<i32>(x, y), level)) / 65535.0;
    }
    return f32(textureLoad(pyramid, vec2<i32>(x, y), face, i32(level) - 1).r) / 65535.0;
}

// The arc tangent of numbers from -1 to 1. The error of `atan` can move the
// place by a part of a texel. The first step halves the angle.
fn field_atan(t: vec2<f32>) -> vec2<f32> {
    let h = t / (1.0 + sqrt(1.0 + t * t));
    let q = h * h;
    return 2.0 * h * (1.0 + q * (-1.0 / 3.0 + q * (1.0 / 5.0 + q * (-1.0 / 7.0
        + q * (1.0 / 9.0 + q * (-1.0 / 11.0 + q * (1.0 / 13.0 + q * (-1.0 / 15.0))))))));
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
    let s = field_atan(f) / FIELD_QUARTER_PI;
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
    let a = abs(d);
    var axis = 2;
    if a.x >= a.y && a.x >= a.z {
        axis = 0;
    } else if a.y >= a.z {
        axis = 1;
    }
    var face = axis * 2;
    if d[axis] < 0.0 {
        face += 1;
    }
    let flat = vec2<f32>(d[(axis + 1) % 3], d[(axis + 2) % 3]) / a[axis];
    let s = field_atan(flat) / FIELD_QUARTER_PI;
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

// The value at a world direction at one level, from 4 by 4 texels. The y
// and z parts are the change of the value across one texel of that level,
// from the derivative of the same spline.
fn height(d: vec3<f32>, n: u32, level: u32) -> vec3<f32> {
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
    return vec3<f32>(base + h.x, h.yz);
}

// `height` at a level, with the slope across one texel of level 0.
fn level_height(d: vec3<f32>, n: u32, level: u32) -> vec3<f32> {
    let h = height(d, n, level);
    return vec3<f32>(h.x, h.yz / f32(1u << level));
}

// The value at a world direction at a fractional level `lod`, and its slope
// across one texel of level 0. A `lod` of 0 or less reads level 0 alone.
// Between two whole levels, the result is the blend of both. `max_level` is
// the coarsest level in the pyramid.
fn field(d: vec3<f32>, n: u32, lod: f32, max_level: u32) -> vec3<f32> {
    if !(lod > 0.0) || max_level == 0u {
        return height(d, n, 0u);
    }
    let l = min(lod, f32(max_level));
    let k = u32(floor(l));
    if k >= max_level {
        return level_height(d, n, max_level);
    }
    // A whole level is that level alone.
    if l == f32(k) {
        return level_height(d, n, k);
    }
    let a = level_height(d, n, k);
    let b = level_height(d, n, k + 1u);
    return mix(a, b, l - f32(k));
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
) -> vec3<f32> {
    let land = field(d, n, land_lod, max_level);
    if depth < 0.0 || land_lod == sea_lod {
        return land;
    }
    let below = land.x - sea;
    if !(below < 0.0) {
        return land;
    }
    // The blend `a` and its derivative `da` by the land value.
    var a = 1.0;
    var da = 0.0;
    if depth > 0.0 {
        let t = min(-below / depth, 1.0);
        a = t * t * (3.0 - 2.0 * t);
        da = -6.0 * t * (1.0 - t) / depth;
    }
    if !(a > 0.0) {
        return land;
    }
    let c = field(d, n, sea_lod, max_level);
    let step = 1.0 / 65535.0;
    let deep = c.x - sea;
    let clamped = deep < -step;
    let m = select(-step, deep, clamped);
    let sea_slope = select(vec2<f32>(0.0), c.yz, clamped);
    let slope = (1.0 - a) * land.yz + a * sea_slope + da * (m - below) * land.yz;
    return vec3<f32>(sea + (1.0 - a) * below + a * m, slope);
}
