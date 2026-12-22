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
        // Most segments of a long line end here, before the slow steps.
        let da = dot(p, s.m0);
        let db = -dot(p, s.m1);
        let caps = u32(s.caps);
        let before = (caps & 1u) != 0u && da < 0.0;
        let after = (caps & 2u) != 0u && db < 0.0;
        if !before && !after && (da < 0.0 || db < 0.0) {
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
        var along = 0.0;
        var distance = nearest;
        if before {
            along = 0.0;
        } else if after {
            along = 1.0;
        } else {
            if da + db > 0.0 {
                along = da / (da + db);
            }
            distance = max(abs(across), nearest * nearest / reach);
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

