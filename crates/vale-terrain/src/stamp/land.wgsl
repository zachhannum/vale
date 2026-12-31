// The land mode. The functions and the numbers are those of `land.rs`, and
// the profile of the shore is that of `coast.rs`.
//
// The stamps of the group are the bands of a `LandPlan`: `motion` is the
// direction of the band at its last place, and `grain_axis` is the direction
// to its side. The center is the cross product of the two. `flow` and `grain`
// are the half-widths at the two ends of the band, and `inlet_width` is the
// tangent of the length of the band.
//
// The other numbers are the same for all bands. `radius` is the radius of the
// brush, `strength` is the largest move of the shore, `scale` is the radius of
// the world in kilometers, and `ridged` is 1 for Subtract. `lower` is the
// noise of the shelf, and `inlet` is the number of its octaves.
//
// The first segment of the ridge uniforms has the geometry of the field, and
// `margin_field` has its cells.

const LAND_BAY_IN = 0.6;
const LAND_BAY_SIZE = 0.9;
const LAND_BAY_BEND = 0.35;
const LAND_STRETCH_SIZE = 2.2;
const LAND_GAIN = 0.62;
const LAND_GAIN_CHANGE = 0.2;
const LAND_INLET_SIZE = 0.7;
const LAND_INLET_WIDTH = 0.12;
const LAND_INLET_DEPTH = 0.55;
const LAND_PLAIN_M = 25.0;
const LAND_SWELL_M = 18.0;
const LAND_SWELL_KM = 140.0;
const LAND_WIDE = 0.6;
const LAND_WIDE_KM = 260.0;
const LAND_SHELF_SIZE = 2.0;
const LAND_EDGE_GAIN = 0.5;
const LAND_BANK_GAIN = 0.55;
const LAND_SHELF_EDGE = 0.9;
const LAND_SHELF_DEPTH = 0.7;
const LAND_SHELF_LEAST = 0.15;
const LAND_SALT_EDGE = 0x4a0bc6e1u;
const LAND_SALT_BANK = 0x0d5739f3u;
const LAND_SALT_BAY = 0x51a7c0a5u;
const LAND_SALT_BEND = 0x3d9570e1u;
const LAND_SALT_INLET = 0x64f20b8du;
const LAND_SALT_STRETCH = 0x2f0e91d3u;
const LAND_SALT_SWELL = 0x7c3318ebu;
const LAND_SALT_WIDE = 0x1b86d42fu;

const COAST_SHORE_M = 2.0;
const COAST_PLAIN = 0.75;
const COAST_PAINT_EDGE = 0.35;
const COAST_SHELF_KM = 80.0;
const COAST_SHELF_M = 130.0;
const COAST_KEEP_M = 300.0;
const COAST_GULF_KM = 100.0;
const COAST_GULF = 1.15;
const COAST_SLOPE = 70.0;
const COAST_RISE = 80.0;
const COAST_BEND_KM = 8.0;
const COAST_BLEND = 0.25;

fn land_noise(p: vec3<f32>, seed: u32) -> f32 {
    return noise3(p, seed).x;
}

fn land_turned(p: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.36 * p.x + 0.48 * p.y - 0.8 * p.z,
        -0.8 * p.x + 0.6 * p.y,
        0.48 * p.x + 0.64 * p.y + 0.6 * p.z,
    );
}

fn octave_salt(octave: u32) -> u32 {
    return (octave + 1u) * 0x6d2b79f5u;
}

// The distance of a place to the edge of the band of a stamp, in radians. It
// is positive inside, and it is -4 far from the band.
fn band_distance(stamp: Stamp, p: vec3<f32>) -> f32 {
    // On the plane that touches the sphere at the center, the middle of the
    // band is a straight line.
    let c = dot(p, cross(stamp.motion, stamp.grain_axis));
    if c < 0.3 {
        return -4.0;
    }
    let u = dot(p, stamp.motion) / c;
    let v = dot(p, stamp.grain_axis) / c;
    let foot = clamp(u, -stamp.inlet_width, 0.0);
    let off = u - foot;
    let across = sqrt(off * off + v * v * (1.0 + foot * foot));
    let along = 1.0 + u * foot;
    if across >= along {
        return -4.0;
    }
    var part = 0.0;
    if stamp.inlet_width > 0.0 {
        part = -foot / stamp.inlet_width;
    }
    return stamp.flow + (stamp.grain - stamp.flow) * part - atan_unit(across / along);
}

struct Bays {
    all: f32,
    line: f32,
    wide: f32,
}

fn land_bays(stamp: Stamp, p: vec3<f32>) -> Bays {
    let q0 = p / stamp.radius;
    let stretch = land_noise(q0 / LAND_STRETCH_SIZE, stamp.seed ^ LAND_SALT_STRETCH);
    let bend = noise3(q0 / LAND_BAY_SIZE, stamp.seed ^ LAND_SALT_BEND);
    var q = land_turned(q0 / LAND_BAY_SIZE + bend * LAND_BAY_BEND);
    var sum = 0.0;
    var total = 0.0;
    var weight = 1.0;
    for (var octave = 0u; octave < stamp.octaves; octave++) {
        sum += weight * land_noise(q, stamp.seed ^ LAND_SALT_BAY ^ octave_salt(octave));
        total += weight;
        q = 2.0 * land_turned(q);
        weight *= LAND_GAIN + LAND_GAIN_CHANGE * stretch;
    }
    let size = (0.75 + 0.35 * stretch) * 1.6 / total;
    let small = noise3(5.0 * land_turned(q0 / LAND_BAY_SIZE), stamp.seed ^ LAND_SALT_BEND);
    let bent = q0 + 0.12 * bend + 0.05 * small;
    let line = land_noise(land_turned(bent) / LAND_INLET_SIZE, stamp.seed ^ LAND_SALT_INLET);
    let some = land_noise(q0 / 1.3, stamp.seed ^ LAND_SALT_INLET ^ 1u);
    return Bays(
        size * sum,
        abs(line),
        LAND_INLET_WIDTH * smooth_between(0.0, 0.6, some),
    );
}

// True if a place at the distance `d` to a band is inside the new shore.
fn land_inside(stamp: Stamp, d: f32, bays: Bays) -> bool {
    let most = stamp.strength;
    if most <= 0.0 || abs(d) >= most {
        return d > 0.0;
    }
    let x = d / most;
    let sea = select(-1.0, 1.0, stamp.ridged == 1u);
    let wide = bays.wide * clamp(0.7 + sea * x, 0.0, 1.0);
    var inlet = 0.0;
    if wide > 0.0 {
        let texels = wide * LAND_INLET_SIZE * stamp.radius / group.texel;
        inlet = smooth_between(0.5, 2.5, texels) * sqrt(max(1.0 - bays.line / wide, 0.0));
    }
    let by = clamp(bays.all + sea * LAND_INLET_DEPTH * inlet, -1.0, 1.0);
    return d + most * (1.0 - x * x * x * x) * select(by, by * LAND_BAY_IN, by < 0.0) > 0.0;
}

fn land_cell(k: u32) -> vec4<f32> {
    return vec4<f32>(
        margin_field[4u * k],
        margin_field[4u * k + 1u],
        margin_field[4u * k + 2u],
        margin_field[4u * k + 3u],
    );
}

const LAND_BLOCK = 8u;
const LAND_IDLE = 0.999;

// The numbers of the field at a place, in the order of `Channel`. In a block
// that the plan does not change, they are those of a place far from the
// shore.
fn land_at(p: vec3<f32>) -> vec4<f32> {
    let field = ridge.segments[0];
    let size = u32(field.q0);
    let flat = vec2<f32>(dot(p, field.m0), dot(p, field.m1));
    let s = length(flat);
    var place = vec2<f32>(0.0);
    if s > 0.0 {
        place = flat * (atan2(s, dot(p, field.n)) / s);
    }
    place = clamp(
        place / field.q1 - vec2<f32>(field.rest, field.len),
        vec2<f32>(0.0),
        vec2<f32>(field.q0, field.caps) - 1.001,
    );
    let cell = vec2<u32>(place);
    let block = cell / LAND_BLOCK;
    if margin_field[4u * size * u32(field.caps) + block.y * (size / LAND_BLOCK) + block.x] == 0.0 {
        return vec4<f32>(0.0, field.cell, 0.0, 0.0);
    }
    let t = place - vec2<f32>(cell);
    let k = cell.y * size + cell.x;
    let low = mix(land_cell(k), land_cell(k + 1u), t.x);
    let high = mix(land_cell(k + size), land_cell(k + size + 1u), t.x);
    return mix(low, high, t.y);
}

// True if the ground at a place with these numbers does not change.
fn land_idle(field: vec4<f32>) -> bool {
    return field.y >= LAND_IDLE * ridge.segments[0].cell && field.z <= 0.0;
}

fn shelf_sum(stamp: Stamp, start: vec3<f32>, salt: u32, gain: f32) -> f32 {
    var q = start;
    var sum = 0.0;
    var total = 0.0;
    var weight = 1.0;
    for (var octave = 0u; octave < stamp.inlet; octave++) {
        sum += weight * land_noise(q, stamp.seed ^ salt ^ octave_salt(octave));
        total += weight;
        q = 2.0 * land_turned(q);
        weight *= gain;
    }
    return clamp(1.6 * sum / total, -1.0, 1.0) * stamp.lower;
}

// The width (x) and the depth (y) of the shelf relative to the profile.
fn land_shelf(stamp: Stamp, p: vec3<f32>, shelf_km: f32) -> vec2<f32> {
    let q = p * (stamp.scale / LAND_WIDE_KM);
    let seed = stamp.seed ^ LAND_SALT_WIDE;
    let noise = land_noise(q, seed) + 0.4 * land_noise(q / 0.3, seed);
    var edge = 0.0;
    var bank = 0.0;
    if stamp.lower > 0.0 {
        let start = land_turned(p * (stamp.scale / (LAND_SHELF_SIZE * shelf_km)));
        edge = LAND_SHELF_EDGE * shelf_sum(stamp, start, LAND_SALT_EDGE, LAND_EDGE_GAIN);
        bank = LAND_SHELF_DEPTH * shelf_sum(stamp, start, LAND_SALT_BANK, LAND_BANK_GAIN);
    }
    return vec2<f32>(max(1.0 + LAND_WIDE * noise / 1.4 + edge, LAND_SHELF_LEAST), 1.0 + bank);
}

fn coast_bend(x: f32) -> f32 {
    let y = max(x, 0.0);
    return y * y / (y + COAST_BEND_KM);
}

fn coast_higher(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0);
    return max(a, b) + select(0.0, h * h / (4.0 * max(k, 1e-6)), k > 0.0);
}

// The level of a texel at `p`, from its level at the start of the stroke.
// `new_side` is true inside the new shore, and `field` has the numbers of the
// field there.
fn land_level(
    stamp: Stamp,
    start: f32,
    p: vec3<f32>,
    new_side: bool,
    field: vec4<f32>,
) -> f32 {
    let far = select(field.y, field.x, new_side);
    let subtract = stamp.ridged == 1u;
    let km = stamp.scale;
    let shelf_km = clamp(0.5 * stamp.radius * km, 1.0, COAST_SHELF_KM);
    let share = max(sqrt(shelf_km / COAST_SHELF_KM), 0.2);
    let edge_m = COAST_SHORE_M * clamp(far / (group.texel * km), 0.0, 1.0);
    let range = group.elevation.y - group.elevation.x;
    let old_m = group.elevation.x + start / 65535.0 * range;
    var m = 0.0;
    if new_side == subtract {
        // The sea: the shelf, and the slope below it down to the deep floor.
        let shelf = land_shelf(stamp, p, shelf_km);
        let t = min(far / (shelf_km * shelf.x), 1.0);
        m = -edge_m
            - (COAST_SHELF_M - COAST_SHORE_M) * t * (1.5 - 0.5 * t) * share * shelf.y;
        let shelf_m = m;
        var from_km = shelf_km * shelf.x;
        if subtract {
            // A narrow gulf stays shallow.
            let gulf_km = COAST_GULF * min(stamp.radius * km, COAST_GULF_KM);
            from_km = max(from_km, gulf_km * (1.0 + 0.3 * max(shelf.x - 1.0, 0.0)));
        }
        m -= COAST_SLOPE / share * coast_bend(far - from_km);
        var deep = old_m;
        if subtract {
            let low = field.w - 0.5 * COAST_KEEP_M;
            deep = low + COAST_KEEP_M * (1.0 - exp(-max(old_m - low, 0.0) / COAST_KEEP_M));
        }
        m = max(min(coast_higher(deep, m, COAST_BLEND * abs(deep)), -edge_m), deep);
        if subtract {
            // The steps are those of `CoastProfile::cleared_m`.
            let near = 1.0 - smooth_between(0.0, shelf_km * shelf.x, field.y);
            let old_sea = min(old_m, 0.0);
            let settled = old_sea + near * min(shelf_m - old_sea, 0.0);
            let drop = COAST_SHELF_M * share * smooth_between(0.0, COAST_PAINT_EDGE * shelf_km, field.z)
                + COAST_SLOPE / share * coast_bend(field.z - 0.5 * COAST_PAINT_EDGE * shelf_km);
            m = min(max(m, settled - drop), -edge_m);
        }
    } else if new_side {
        let q = p * (km / LAND_SWELL_KM);
        let seed = stamp.seed ^ LAND_SALT_SWELL;
        let swell = land_noise(q, seed) + 0.4 * land_noise(q / 0.4, seed);
        let top = max(LAND_PLAIN_M + LAND_SWELL_M * swell, 0.0);
        let plain_km = COAST_PLAIN * shelf_km;
        m = edge_m + top * (1.0 - exp(-far / plain_km));
        if u32(start) >= group.sea {
            // The strip of low ground at the old shore goes up.
            let near = 1.0 - smooth_between(0.0, 2.0 * plain_km, field.y);
            m = old_m + near * max(m - old_m, 0.0);
        }
    } else {
        let top = edge_m
            + 4.0 * min(far, COAST_BEND_KM)
            + COAST_RISE / share * coast_bend(far);
        m = -max(min(coast_higher(-old_m, -top, COAST_BLEND * abs(old_m)), -edge_m), -old_m);
    }
    let level = floor(clamp((m - group.elevation.x) / range, 0.0, 1.0) * 65535.0 + 0.5);
    let sea = f32(group.sea);
    if new_side != subtract {
        return max(level, sea);
    }
    return min(level, sea - 1.0);
}
