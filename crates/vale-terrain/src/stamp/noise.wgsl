// A hash of a lattice point. The steps are those of `hash` in
// `heightmap/noise.rs`, and the bits are the same.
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
// `heightmap/noise.rs`.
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
// `coast_change` in `heightmap/noise.rs`.
fn coast_change(level: f32, sea: f32, shift: f32) -> f32 {
    let off = level - (sea - shift);
    let spread = select(COAST_EDGE, COAST_SPREAD, off * shift > 0.0);
    let t = min(abs(off) / max(spread * abs(shift), 1.0), 1.0);
    return shift * (1.0 - t * t) * (1.0 - t * t);
}

// The fractal noise of a noise stamp at a unit direction. The steps are
// those of `fractal` in `heightmap/noise.rs`.
fn fractal(at: vec3<f32>, stamp: Stamp) -> f32 {
    return fractal_with(at, stamp, 0.5);
}

// The numbers of a stamp that its fractal noise needs. DXC or WARP, the
// software adapter of DX12, compiles the noise wrongly if the function gets a
// whole stamp: each level is then 0.
struct Fractal {
    scale: f32,
    octaves: u32,
    seed: u32,
    ridged: u32,
    grain_axis: vec3<f32>,
    grain: f32,
}

// The fractal noise of `fractal`, where the weight of each octave is `gain`
// times the weight of the one before it, as `fractal_with` in
// `heightmap/noise.rs`.
fn fractal_with(at: vec3<f32>, stamp: Stamp, gain: f32) -> f32 {
    let noise = Fractal(
        stamp.scale, stamp.octaves, stamp.seed, stamp.ridged, stamp.grain_axis, stamp.grain,
    );
    return fractal_sum(at, noise, gain);
}

fn fractal_sum(at: vec3<f32>, noise: Fractal, gain: f32) -> f32 {
    var p = at;
    if noise.grain > 0.0 {
        let g = 1.0 + noise.grain;
        p = at / g + noise.grain_axis * ((1.0 - 1.0 / g) * dot(at, noise.grain_axis));
    }
    var sum = 0.0;
    var total = 0.0;
    var size = noise.scale;
    var weight = 1.0;
    for (var octave = 0u; octave < noise.octaves; octave++) {
        let seed = noise.seed ^ ((octave + 1u) * 0x6d2b79f5u);
        var v = noise3(p / size, seed).x;
        if noise.ridged != 0u {
            v = 1.0 - 2.0 * abs(v);
        }
        sum += weight * v;
        total += weight;
        size *= 0.5;
        weight *= gain;
    }
    if noise.ridged == 2u {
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

