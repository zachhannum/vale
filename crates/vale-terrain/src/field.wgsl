// The smooth display of a raster layer. Put `TILES_WGSL` before this file.
// `pyramid.rs` fills group 2. `smooth.rs` has the same functions on the CPU.
//
// `n` is the face size of level 0, and level `k` has `max(1, n >> k)` texels
// along one side. A value is from 0 to 1. The levels below `tiles.levels`
// come from the tiles, and the higher levels from the pyramid.
//
// - `field(d, n, lod, max_level, shade)`: the value at a world direction with a
//   blend of levels, and its slope across one texel of level 0.
// - `shown_field(d, n, land_lod, sea_lod, max_level, sea, depth, shade)`:
//   `field` at `land_lod` above sea level, with a blend to `field` at `sea_lod`
//   below it.
// - `height(d, n, level, shade)`: the value at one level, and its slope across one
//   texel of that level. The value is the uniform cubic B-spline of 4 by 4
//   texels, and `edged` changes it at the edges of the bands.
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
// - `band_stop_count()`: the number of stops, 34 or less.
// - `band_stop(i)`: the value of a stop, from 0 to 1, in order.
// - `band_texel_points()`: the size of a texel of level 0 in points.

const EDGE_KERNEL: vec4<f32> = vec4<f32>(0.18968, 0.1751, 0.13773, 0.09233);
const EDGE_PER_TEXEL: f32 = 0.38;
const EDGE_TIE: f32 = 0.01 / 65535.0;
const EDGE_INSIDE: f32 = 0.3;
const EDGE_THIN: vec3<f32> = vec3<f32>(1.0, 0.6, 0.4);
const EDGE_LAND: f32 = 0.9;
const EDGE_ZONE: f32 = 0.05;
const EDGE_RISE: f32 = 1e-3;

// The least edge value of the texel `x`, `y` from the shape of its feature,
// or -1. A row has one bit for each texel, 1 above the stop.
fn edge_least(rows: ptr<function, array<u32, 8>>, x: u32, y: u32) -> f32 {
    // The 5 by 5 texels around the texel, 1 on the other side of the stop.
    let own = ((*rows)[y] >> x) & 1u;
    let flip = own * 31u;
    let r0 = (((*rows)[y - 2u] >> (x - 2u)) & 31u) ^ flip;
    let r1 = (((*rows)[y - 1u] >> (x - 2u)) & 31u) ^ flip;
    let r2 = (((*rows)[y] >> (x - 2u)) & 31u) ^ flip;
    let r3 = (((*rows)[y + 1u] >> (x - 2u)) & 31u) ^ flip;
    let r4 = (((*rows)[y + 2u] >> (x - 2u)) & 31u) ^ flip;
    // The texels one and two steps along the 4 directions, both ways.
    let a1 = vec4<u32>(r2 >> 3u, r3 >> 2u, r3 >> 3u, r1 >> 3u) & vec4<u32>(1u);
    let b1 = vec4<u32>(r2 >> 1u, r1 >> 2u, r1 >> 1u, r3 >> 1u) & vec4<u32>(1u);
    let a2 = vec4<u32>(r2 >> 4u, r4 >> 2u, r4 >> 4u, r0 >> 4u) & vec4<u32>(1u);
    let b2 = vec4<u32>(r2, r0 >> 2u, r0, r4) & vec4<u32>(1u);
    // A channel that goes on across a corner of a texel stays connected.
    let across = vec4<u32>(a1.x & a1.y, a1.x & b1.y, b1.x & a1.y, b1.x & b1.y);
    let corner = across & (vec4<u32>(a1.z, a1.w, b1.w, b1.z) ^ vec4<u32>(1u));
    if own == 0u && any(corner != vec4<u32>(0u)) {
        return EDGE_THIN.x;
    }
    if any((a1 & b1) != vec4<u32>(0u)) {
        return EDGE_THIN.x;
    }
    if any(((a1 & b2) | (a2 & b1)) != vec4<u32>(0u)) {
        return EDGE_THIN.y;
    }
    if any((a2 & b2) != vec4<u32>(0u)) {
        return EDGE_THIN.z;
    }
    let inside = all((a1 | b1) == vec4<u32>(0u));
    return select(-1.0, EDGE_INSIDE, inside);
}

// The spline value `h` with its slope, changed so that it crosses each stop
// where the edge value of the stop is 0. `f` is the place on the face in
// texels of the level, less half a texel, and `near` has the 4 by 4 texels
// around it. With `shade`, the slope is the slope of the ground for the
// hillshade: the slope of `h`, and 0 where `h` is on the other side of an
// edge.
fn edged(h: vec3<f32>, near: Rows, face: i32, f: vec2<f32>, m: i32, level: u32, shade: bool) -> vec3<f32> {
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
    var first = 0;
    while first < count && low >= band_stop(first) {
        first++;
    }
    var last = first;
    while last < count && high >= band_stop(last) {
        last++;
    }
    if first == last {
        return h;
    }

    // The 8 by 8 texels around the place, 2 vectors for each row.
    let i = vec2<i32>(floor(f)) - 3;
    let inside = all(i >= vec2<i32>(0)) && all(i + 7 < vec2<i32>(m));
    var v: array<vec4<f32>, 16>;
    for (var k = 0; k < 4; k++) {
        let at = i + vec2<i32>(k & 1, k >> 1u) * 4;
        var rows: Rows;
        if inside {
            rows = face_rows(face, at, level);
        } else {
            rows = edge_rows(face, at, m, level);
        }
        let o = (k >> 1u) * 8 + (k & 1);
        v[o] = rows.r0;
        v[o + 2] = rows.r1;
        v[o + 4] = rows.r2;
        v[o + 6] = rows.r3;
    }

    // Each vector below has a value for each of the 4 texels around the
    // place: (3, 3), (4, 3), (3, 4), and (4, 4).
    let own = vec4<f32>(v[6].w, v[7].x, v[8].w, v[9].x);
    // The lowest and the highest of the 7 by 7 texels around each.
    var lows = vec4<f32>(2.0);
    var highs = vec4<f32>(-1.0);
    for (var r = 0; r < 8; r++) {
        let a = v[2 * r];
        let b = v[2 * r + 1];
        let lo = min(min(a.y, min(a.z, a.w)), min(b.x, min(b.y, b.z)));
        let hi = max(max(a.y, max(a.z, a.w)), max(b.x, max(b.y, b.z)));
        let lo2 = min(vec2<f32>(lo), vec2<f32>(a.x, b.w));
        let hi2 = max(vec2<f32>(hi), vec2<f32>(a.x, b.w));
        let top = r != 7;
        let bottom = r != 0;
        let on = vec4<bool>(top, top, bottom, bottom);
        lows = select(lows, min(lows, lo2.xyxy), on);
        highs = select(highs, max(highs, hi2.xyxy), on);
    }
    // The shape of the ground at each texel.
    var rough: vec4<f32>;
    var spline: vec4<f32>;
    var slope: vec4<f32>;
    for (var k = 0; k < 4; k++) {
        let x = 2 + (k & 1);
        let y = 2 + (k >> 1u);
        let base = own[k];
        var a: array<vec3<f32>, 3>;
        for (var r = 0; r < 3; r++) {
            let p = v[2 * (y + r)];
            let q = v[2 * (y + r) + 1];
            a[r] = select(vec3<f32>(p.w, q.xy), vec3<f32>(p.zw, q.x), x == 2) - base;
        }
        let w = vec3<f32>(1.0, 4.0, 1.0) / 6.0;
        spline[k] = base + dot(w, vec3<f32>(dot(w, a[0]), dot(w, a[1]), dot(w, a[2])));
        let sums = a[0] + a[1] + a[2];
        let sum = sums.x + sums.y + sums.z;
        let squares = dot(a[0], a[0]) + dot(a[1], a[1]) + dot(a[2], a[2]);
        let s = vec2<f32>(sums.z - sums.x, dot(a[2] - a[0], vec3<f32>(1.0))) / 6.0;
        let total = squares - sum * sum / 9.0;
        let flat = total < (0.5 / 65535.0) * (0.5 / 65535.0);
        rough[k] = select(1.0 - 6.0 * dot(s, s) / max(total, 1e-20), 1.0, flat);
        slope[k] = max(length(s), 1e-9);
    }
    rough = smoothstep(vec4<f32>(0.02), vec4<f32>(0.1), rough);

    // The stops between the 8 by 8 heights.
    let lowest = min(min(lows.x, lows.y), min(lows.z, lows.w)) + EDGE_TIE;
    let highest = max(max(highs.x, highs.y), max(highs.z, highs.w)) + EDGE_TIE;
    var from_stop = first;
    while from_stop > 0 && lowest < band_stop(from_stop - 1) {
        from_stop--;
    }
    var to_stop = last;
    while to_stop < count && highest >= band_stop(to_stop) {
        to_stop++;
    }
    // The edge value of each texel from the sides of the texels around it.
    var sides: array<vec4<f32>, 34>;
    // The first stop between the 7 by 7 heights of each texel, and the
    // number of them.
    var start = vec4<f32>(f32(from_stop));
    var number = vec4<f32>(0.0);
    for (var j = from_stop; j < to_stop; j++) {
        let at = band_stop(j) - EDGE_TIE;
        var bits: array<u32, 8>;
        var mean = vec4<f32>(0.0);
        for (var r = 0; r < 8; r++) {
            let a = v[2 * r] >= vec4<f32>(at);
            let b = v[2 * r + 1] >= vec4<f32>(at);
            let place = vec4<u32>(1u, 2u, 4u, 8u);
            bits[r] = dot(select(vec4<u32>(0u), place, a), vec4<u32>(1u))
                | (dot(select(vec4<u32>(0u), place, b), vec4<u32>(1u)) << 4u);
            let ma = select(vec4<f32>(-1.0), vec4<f32>(1.0), a);
            let mb = select(vec4<f32>(-1.0), vec4<f32>(1.0), b);
            let k = EDGE_KERNEL;
            let across = vec2<f32>(
                dot(ma, k.wzyx) + dot(mb, vec4<f32>(k.yzw, 0.0)),
                dot(ma, vec4<f32>(0.0, k.wzy)) + dot(mb, k),
            );
            let y0 = select(k[u32(abs(r - 3)) & 3u], 0.0, r == 7);
            let y1 = select(k[u32(abs(r - 4)) & 3u], 0.0, r == 0);
            mean += across.xyxy * vec4<f32>(y0, y0, y1, y1);
        }
        let least = vec4<f32>(
            edge_least(&bits, 3u, 3u),
            edge_least(&bits, 4u, 3u),
            edge_least(&bits, 3u, 4u),
            edge_least(&bits, 4u, 4u),
        );
        let above = own >= vec4<f32>(at);
        let below_all = lows >= vec4<f32>(at);
        let over_all = highs < vec4<f32>(at);
        var value = select(min(mean, -least), max(mean, EDGE_LAND * least), above);
        value = select(value, vec4<f32>(1.0), below_all);
        value = select(value, vec4<f32>(-1.0), over_all);
        // A thin feature at one stop keeps its side at the other stops.
        if j > from_stop {
            value = select(min(value, sides[j - 1]), value, above);
        }
        sides[j] = value;
        start += select(vec4<f32>(0.0), vec4<f32>(1.0), below_all);
        number += select(vec4<f32>(1.0), vec4<f32>(0.0), below_all | over_all);
    }
    for (var j = to_stop - 2; j >= from_stop; j--) {
        // The next stop is below the texel too.
        let above = own >= vec4<f32>(band_stop(j + 1) - EDGE_TIE);
        sides[j] = select(sides[j], max(sides[j], sides[j + 1]), above);
    }
    let gap = select(
        vec4<f32>(0.0),
        min(vec4<f32>(0.1), 0.25 / max(number - 1.0, vec4<f32>(1.0))),
        number > vec4<f32>(1.0),
    );

    // The edge value of each stop at the place, with its slope.
    let t = f - floor(f);
    let s = 1.0 - t;
    let weights = vec4<f32>(s.x * s.y, t.x * s.y, s.x * t.y, t.x * t.y);
    let weights_x = vec4<f32>(-s.y, s.y, -t.y, t.y);
    let weights_y = vec4<f32>(-s.x, -t.x, s.x, t.x);
    let part = smoothstep(0.0, 0.2, dot(weights, rough)) * strength;
    if part <= 0.0 {
        return h;
    }
    // The nearest stop below the place, the nearest stop above it, and the
    // stops next to them. A stop past the ends is far away.
    var below = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var above = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var before = 2.0;
    var after = -2.0;
    for (var j = first; j < last; j++) {
        let even = clamp(EDGE_PER_TEXEL * (spline - band_stop(j)) / slope, vec4<f32>(-1.0), vec4<f32>(1.0));
        let rank = clamp(vec4<f32>(f32(j)) - start, vec4<f32>(0.0), number);
        let value = mix(even, sides[j] - gap * rank, rough);
        let g = vec4<f32>(dot(weights, value), dot(weights_x, value), dot(weights_y, value), f32(j));
        if g.x >= 0.0 && above.w < 0.0 {
            if below.w >= 0.0 {
                before = below.x;
            }
            below = g;
        } else if above.w < 0.0 {
            above = g;
        } else {
            after = g.x;
            break;
        }
    }
    let gap_at = select(1.0, below.x - above.x, below.w >= 0.0 && above.w >= 0.0);
    let gap_below = select(1.0, before - below.x, before < 1.5);
    let gap_above = select(1.0, above.x - after, after > -1.5);

    var out = h;
    // The part of the slope of the ground that the hillshade keeps.
    var keep = 1.0;
    for (var k = 0; k < 2; k++) {
        let g = select(above, below, k == 0);
        if g.w < 0.0 {
            continue;
        }
        let sign = select(-1.0, 1.0, k == 0);
        let limit = band_stop(i32(g.w)) + sign * edge_rise(i32(g.w), count);
        if (h.x - limit) * sign < 0.0 {
            keep = 1.0 - smoothstep(0.0, 0.15, abs(g.x));
        }
        if (out.x - limit) * sign < 0.0 {
            out = vec3<f32>(limit, 0.0, 0.0);
        }
    }
    for (var k = 0; k < 2; k++) {
        let g = select(above, below, k == 0);
        if g.w < 0.0 {
            continue;
        }
        let sign = select(-1.0, 1.0, k == 0);
        let zone = clamp(0.5 * min(gap_at, select(gap_above, gap_below, k == 0)), 1e-4, EDGE_ZONE);
        let d = sign * g.x / zone;
        if d >= 2.0 {
            continue;
        }
        let rise = edge_rise(i32(g.w), count);
        let base = band_stop(i32(g.w)) + sign * rise * min(d, 1.0);
        let base_slope = select(0.0, rise / zone, d < 1.0);
        let u = max(d - 1.0, 0.0);
        let q = u * u * (3.0 - 2.0 * u);
        let dq = 6.0 * u * (1.0 - u) * sign / zone * (out.x - base);
        out = vec3<f32>(
            base + (out.x - base) * q,
            (base_slope * (1.0 - q) + dq) * g.yz + out.yz * q,
        );
    }
    if shade {
        return vec3<f32>(mix(h.x, out.x, part), h.yz * mix(1.0, keep, part));
    }
    return mix(h, out, part);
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

// The value at a world direction at one level, from 4 by 4 texels. The y
// and z parts are the change of the value across one texel of that level,
// from the derivative of the same spline.
fn height(d: vec3<f32>, n: u32, level: u32, shade: bool) -> vec3<f32> {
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
    return edged(value, rows, face, f, m, level, shade);
}

// `height` at a level, with the slope across one texel of level 0.
fn level_height(d: vec3<f32>, n: u32, level: u32, shade: bool) -> vec3<f32> {
    let h = height(d, n, level, shade);
    return vec3<f32>(h.x, h.yz / f32(1u << level));
}

// The value at a world direction at a fractional level `lod`, and its slope
// across one texel of level 0. A `lod` of 0 or less reads level 0 alone.
// Between two whole levels, the result is the blend of both. `max_level` is
// the coarsest level in the pyramid.
fn field(d: vec3<f32>, n: u32, lod: f32, max_level: u32, shade: bool) -> vec3<f32> {
    if !(lod > 0.0) || max_level == 0u {
        return height(d, n, 0u, shade);
    }
    let l = min(lod, f32(max_level));
    let k = u32(floor(l));
    if k >= max_level {
        return level_height(d, n, max_level, shade);
    }
    // A whole level is that level alone.
    if l == f32(k) {
        return level_height(d, n, k, shade);
    }
    let a = level_height(d, n, k, shade);
    let b = level_height(d, n, k + 1u, shade);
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
    shade: bool,
) -> vec3<f32> {
    let land = field(d, n, land_lod, max_level, shade);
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
    let c = field(d, n, sea_lod, max_level, shade);
    let step = 1.0 / 65535.0;
    let deep = c.x - sea;
    let clamped = deep < -step;
    let m = select(-step, deep, clamped);
    let sea_slope = select(vec2<f32>(0.0), c.yz, clamped);
    let slope = (1.0 - a) * land.yz + a * sea_slope + da * (m - below) * land.yz;
    return vec3<f32>(sea + (1.0 - a) * below + a * m, slope);
}
