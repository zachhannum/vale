// Whether a texel has the level of its place from an earlier pass of the
// stroke. That is so when its segment is before the tail of the plan, and
// the joint was not nearer before the new points changed its end. The pass
// has the start of the tail in `range_spacing` and the joint in
// `range_piece`.
fn abyssal_keeps(at: RidgePoint, p: vec3<f32>) -> bool {
    if f32(at.segment) >= ridge.range_spacing {
        return false;
    }
    if ridge.range_piece < 0.0 {
        return true;
    }
    let s = ridge.segments[u32(ridge.range_piece)];
    let side = dot(p, s.n);
    if abs(side) >= ridge.sin_reach {
        return true;
    }
    let a = normalize(cross(s.m0, s.n));
    let b = normalize(cross(s.m1, s.n));
    var nearest = abs(asin_small(side));
    if dot(p, cross(s.n, a)) < 0.0 {
        nearest = angle_to(p, a);
    } else if dot(p, cross(s.n, b)) > 0.0 {
        nearest = angle_to(p, b);
    }
    // The distance of a place on the joint is at least the square of
    // `nearest` over the reach. The factor is room for the rounding.
    let distance = sqrt(at.across * at.across + at.past2);
    return nearest * nearest > 1.05 * RIDGE_REACH * ridge.radius * distance;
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
        // The series are for an angle of less than 1 radian.
        let near = abs(a) < 1.0;
        let c = select(cos(a), cos_series(vec2<f32>(a)).x, near);
        let s = select(sin(a), sin_series(vec2<f32>(a)).x, near);
        edge = normalize(p * c - tangent * (s / size));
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
    let deg = clamp(MARGIN_SLOPE_DEG * exp_precise(2.0 * 0.6931471805599453 * n_angle), MARGIN_SLOPE_LOW, MARGIN_SLOPE_HIGH);
    let tan_slope = tan_series(radians(deg));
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
    // Half of the angle has this sine. The error of `asin` is too large for a
    // small brush on DX12 and on OpenGL.
    let half = 0.5 * length(p - m.stamp);
    let tangent = half / sqrt(max(1.0 - half * half, 1e-6));
    if tangent >= MAX_TANGENT {
        return now;
    }
    let k = 2.0 * atan_series(tangent) / m.radius;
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

