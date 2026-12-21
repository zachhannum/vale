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
// The numbers before the nodes of a moat patch.
const MOAT_HEADER = 8;
const BIN_TEXELS = 16;
const MOAT_SIDE = 192;
// The numbers at the end of a slot that hold the checks of a seamount pass.
const CHECK_FLOATS = 16u;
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
    // The chord keeps its precision at a small extent, and the cosine does
    // not.
    let chord = 2.0 * sin_series(vec2<f32>(0.5 * volcano(v, V_EXTENT))).x;
    let off = p - c;
    if dot(off, off) >= chord * chord {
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

// The weights of the 4 nodes of a Catmull-Rom curve at `t` from 0 to 1
// between the middle two.
fn catmull_rom(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return vec4<f32>(
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    );
}

// Writes a failed check of a seamount pass at a texel to the end of the
// slot: 1, the check, the volcano count, the 8 numbers of the moat header,
// two values of the check, the texel, and the face. A pass with data that
// does not fit its plan fails a check.
fn seamount_fault(code: u32, at: vec2<i32>, first: f32, last: f32) {
    let end = arrayLength(&volcanoes) - CHECK_FLOATS;
    let base = group.count * VOLCANO_FLOATS;
    volcanoes[end] = 1.0;
    volcanoes[end + 1u] = f32(code);
    volcanoes[end + 2u] = f32(group.count);
    for (var k = 0u; k < 8u; k++) {
        volcanoes[end + 3u + k] = select(-1.0, volcanoes[base + k], base + 8u <= end);
    }
    volcanoes[end + 11u] = first;
    volcanoes[end + 12u] = last;
    volcanoes[end + 13u] = f32(at.x);
    volcanoes[end + 14u] = f32(at.y);
    volcanoes[end + 15u] = f32(group.face);
}

// The moat of a seamount plan at a texel, from the moat patch after the
// volcanoes of the plan. The steps are those of `MoatPatch::sample`.
fn seamount_moat(at: vec2<i32>) -> f32 {
    let base = group.count * VOLCANO_FLOATS;
    let x0 = i32(volcanoes[base]);
    let y0 = i32(volcanoes[base + 1u]);
    let w = i32(volcanoes[base + 2u]);
    let h = i32(volcanoes[base + 3u]);
    let s = i32(volcanoes[base + 4u]);
    if w == 0 {
        return 0.0;
    }
    let i = at.x / max(s, 1);
    let j = at.y / max(s, 1);
    if s < 1 || i - 1 - x0 < 0 || i + 2 - x0 >= w || j - 1 - y0 < 0 || j + 2 - y0 >= h {
        seamount_fault(6u, at, f32(i), f32(j));
        return 0.0;
    }
    let wx = catmull_rom(f32(at.x - i * s) / f32(s));
    let wy = catmull_rom(f32(at.y - j * s) / f32(s));
    let first = base + u32(MOAT_HEADER);
    var sum = 0.0;
    for (var b = 0; b < 4; b++) {
        let row = first + u32((j - 1 + b - y0) * w + (i - 1 - x0));
        let across = wx.x * volcanoes[row] + wx.y * volcanoes[row + 1u]
            + wx.z * volcanoes[row + 2u] + wx.w * volcanoes[row + 3u];
        sum += wy[b] * across;
    }
    return sum;
}

// The level of a texel after a seamount pass, from its level from before
// the stroke. The steps are those of `SeamountPlan::level`. A pass with data
// that does not fit its plan writes a fault and skips the volcanoes.
fn seamounts_level(at: vec2<i32>) -> f32 {
    let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
    let p = normalize(texel_dir(group.face, at));
    // The volcanoes of the bin of the texel, from the bins after the moat
    // patch. The steps are those of `PlanBins`.
    let end = arrayLength(&volcanoes) - CHECK_FLOATS;
    let base = group.count * VOLCANO_FLOATS;
    if base + u32(MOAT_HEADER) > end {
        seamount_fault(1u, at, 0.0, 0.0);
        return start;
    }
    let mw = volcanoes[base + 2u];
    let mh = volcanoes[base + 3u];
    if !(mw >= 0.0 && mh >= 0.0 && mw * mh <= f32(MOAT_SIDE * MOAT_SIDE)) {
        seamount_fault(2u, at, mw, mh);
        return start;
    }
    let bins = base + u32(MOAT_HEADER) + u32(mw * mh);
    let bin_x = at.x / BIN_TEXELS - i32(volcanoes[base + 5u]);
    let bin_y = at.y / BIN_TEXELS - i32(volcanoes[base + 6u]);
    let bin_w = i32(volcanoes[base + 7u]);
    if bin_x < 0 || bin_y < 0 || bin_x >= bin_w || bins + u32(bin_y * bin_w + bin_x) + 1u >= end {
        seamount_fault(3u, at, f32(bin_x), f32(bin_y));
        return start;
    }
    let bin = bins + u32(bin_y * bin_w + bin_x);
    let a = volcanoes[bin];
    let b = volcanoes[bin + 1u];
    if !(a >= 0.0 && b >= a && b - a <= f32(group.count) && f32(bins) + b <= f32(end)) {
        seamount_fault(4u, at, a, b);
        return start;
    }
    let first = bins + u32(a);
    let last = bins + u32(b);
    var sum = 0.0;
    for (var k = first; k < last; k++) {
        let v = volcanoes[k];
        if !(v >= 0.0 && v < f32(group.count)) {
            seamount_fault(5u, at, f32(k - first), v);
            break;
        }
        sum += volcano(u32(v), V_GROWTH) * volcano_edifice(u32(v), p);
    }
    return limited(start, clamp(floor(start + sum - seamount_moat(at) + 0.5), 0.0, 65535.0));
}

