// The island chain pass. The steps are those of `IslandPlan::level_of` in
// `islands.rs`, and the numbers have the same names with an `ISLAND_`
// prefix. The source of `stamp.wgsl` comes before this file.
//
// The slot of the volcanoes holds the numbers of `IslandPlan::floats`. The
// header of the pass has the radius of the line as `radius` and `segment`,
// and the seed of the chain as `seed`.

const ISLANDS = 24u;

const ISLAND_HEADER = 8u;
const ISLAND_ITEM = 9u;

const ISLAND_SILL_M = vec2<f32>(-700.0, -2800.0);
const ISLAND_SILL_SIZE = 2.5;
const ISLAND_PEDESTAL_IN = 0.0;
const ISLAND_PEDESTAL_OUT = 1.15;
const ISLAND_SALT_SILL = 0x73696cu;
const ISLAND_SHORT_PAST = 0.6;
const ISLAND_BEND = 0.3;
const ISLAND_BEND_SIZE = 7.0;
const ISLAND_LOBE_AMOUNT = array<f32, 3>(0.35, 0.2, 0.06);
const ISLAND_LOBE_SIZE = array<f32, 3>(1.3, 0.5, 0.2);
const ISLAND_WARP = 0.07;
const ISLAND_WARP_SIZE = 0.3;
const ISLAND_SALT_BEND = 0x626e64u;
const ISLAND_SALT_LOBE = 0x6c6f62u;
const ISLAND_SALT_RELIEF = 0x726c66u;
const ISLAND_SALT_WARP = 0x777270u;
const ISLAND_SALT_OUTLINE = 0x6f746cu;
const ISLAND_LOWLAND_M = 180.0;
const ISLAND_SHORE_FROM = 0.6;
const ISLAND_SHORE_WIDE = 0.45;
const ISLAND_SHELF_SIZE = 0.3;
const ISLAND_GULLY_SIZE = 0.08;
const ISLAND_GULLY = 0.8;
const ISLAND_SALT_SHELF = 0x73686cu;
const ISLAND_SALT_CELLS = 0x636c6cu;
const ISLAND_CELL_SIZE = vec2<f32>(0.4, 0.14);
const ISLAND_CELL_EDGE = 0.08;
const ISLAND_LOWLAND_RISE = 0.35;
const ISLAND_FOOTHILLS = 1.8;
const ISLAND_RIDGE_SPACING = 0.16;
const ISLAND_GRAIN = 2.2;
const ISLAND_RIDGE_OCTAVES = 6u;
const ISLAND_ROUGH_SIZE = 1.2;
const ISLAND_ROUGH_FROM = 0.1;
const ISLAND_SALT_ROUGH = 0x726768u;
const ISLAND_OUTLINE_SIZE = 0.7;
const ISLAND_OUTLINE = 0.4;

// The sine and the cosine of the angle `0.9 + 1.3 k` of `turn`, for each
// octave `k` of `rough`. A builtin sine can be wrong in the fifth digit.
const ISLAND_TURN_SIN = array<f32, 6>(
    0.7833269096274834,
    0.8084964038195901,
    -0.35078322768961984,
    -0.9961646088358406,
    -0.18216250427209502,
    0.8987080958116269,
);
const ISLAND_TURN_COS = array<f32, 6>(
    0.6216099682706644,
    -0.5885011172553458,
    -0.9364566872907963,
    0.08749898343944727,
    0.9832684384425847,
    0.43854732757439036,
);

const ISLAND_DIRS = array<vec3<f32>, 12>(
    vec3<f32>(1.0, 1.0, 0.0),
    vec3<f32>(-1.0, 1.0, 0.0),
    vec3<f32>(1.0, -1.0, 0.0),
    vec3<f32>(-1.0, -1.0, 0.0),
    vec3<f32>(1.0, 0.0, 1.0),
    vec3<f32>(-1.0, 0.0, 1.0),
    vec3<f32>(1.0, 0.0, -1.0),
    vec3<f32>(-1.0, 0.0, -1.0),
    vec3<f32>(0.0, 1.0, 1.0),
    vec3<f32>(0.0, -1.0, 1.0),
    vec3<f32>(0.0, 1.0, -1.0),
    vec3<f32>(0.0, -1.0, -1.0),
);

// A number of the header.
fn island(i: u32) -> f32 {
    return volcanoes[i];
}

fn island_seed(at: u32) -> u32 {
    return u32(volcanoes[at]) | (u32(volcanoes[at + 1u]) << 16u);
}

// The first number of block `i` and of massif `i`.
fn island_block(i: u32) -> u32 {
    return ISLAND_HEADER + i * ISLAND_ITEM;
}

fn island_massif(i: u32) -> u32 {
    return ISLAND_HEADER + (u32(island(4u)) + i) * ISLAND_ITEM;
}

// `turn` in `islands.rs`.
fn island_turn(p: vec3<f32>, k: u32) -> vec3<f32> {
    let s = ISLAND_TURN_SIN[k];
    let c = ISLAND_TURN_COS[k];
    let n = vec3<f32>(0.5773502691896258);
    let d = dot(n, p);
    return p * c + cross(n, p) * s + n * d * (1.0 - c);
}

// `gradient` in `islands.rs`.
fn island_gradient(p: vec3<f32>, seed: u32) -> f32 {
    let cell = floor(p);
    let i = vec3<u32>(vec3<i32>(cell));
    let t = p - cell;
    let fade = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    var along_y = array<f32, 2>();
    for (var z = 0u; z < 2u; z++) {
        var along_x = array<f32, 2>();
        for (var y = 0u; y < 2u; y++) {
            var ends = array<f32, 2>();
            for (var x = 0u; x < 2u; x++) {
                let corner = vec3<u32>(x, y, z);
                let h = hash(i + corner, seed);
                ends[x] = dot(ISLAND_DIRS[h % 12u], t - vec3<f32>(corner));
            }
            along_x[y] = ends[0] + (ends[1] - ends[0]) * fade.x;
        }
        along_y[z] = along_x[0] + (along_x[1] - along_x[0]) * fade.y;
    }
    return along_y[0] + (along_y[1] - along_y[0]) * fade.z;
}

// `rough` in `islands.rs`.
fn island_rough(p: vec3<f32>, size_in: f32, seed: u32, octaves: u32, folded: bool) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amount = 1.0;
    var size = size_in;
    for (var i = 0u; i < octaves; i++) {
        let n = island_gradient(island_turn(p * (1.0 / size), i), seed + i);
        var v = n;
        if folded {
            v = 1.0 - 2.0 * abs(n);
        }
        sum += amount * v;
        total += amount;
        amount *= 0.62;
        size *= 0.47;
    }
    return sum / total;
}

// `cells` in `islands.rs`.
fn island_cells(p: vec3<f32>, size: f32, seed: u32) -> f32 {
    let q = p * (1.0 / size);
    let base = vec3<i32>(floor(q));
    var best = vec2<f32>(1e30, 0.0);
    var next = vec2<f32>(1e30, 0.0);
    for (var dz = -1; dz <= 1; dz++) {
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let c = base + vec3<i32>(dx, dy, dz);
                let h = hash(vec3<u32>(c), seed);
                let point = vec3<f32>(c) + vec3<f32>(
                    unit(h),
                    unit(hash(vec3<u32>(h, 1u, 0u), 0u)),
                    unit(hash(vec3<u32>(h, 2u, 0u), 0u)),
                );
                let d = length(q - point);
                let value = 2.0 * unit(hash(vec3<u32>(h, 3u, 0u), 0u)) - 1.0;
                if d < best.x {
                    next = best;
                    best = vec2<f32>(d, value);
                } else if d < next.x {
                    next = vec2<f32>(d, value);
                }
            }
        }
    }
    let edge = 0.5 * (next.x - best.x);
    let k = 0.5 * (1.0 - smooth_between(0.0, ISLAND_CELL_EDGE, edge));
    return best.y + (next.y - best.y) * k;
}

// `fractal_with` in `islands.rs`.
fn island_fractal(p: vec3<f32>, size_in: f32, seed: u32, octaves: u32, ridged: u32) -> f32 {
    var sum = 0.0;
    var amount = 0.5;
    var size = size_in;
    for (var i = 0u; i < octaves; i++) {
        let n = noise3(p * (1.0 / size), seed + i).x;
        var v = n;
        if i < ridged {
            v = 0.6 - 1.2 * abs(n);
        }
        sum += amount * v;
        amount *= 0.5;
        size *= 0.5;
    }
    return sum;
}

// `ridged` in `islands.rs`.
fn island_ridged(x_in: f32, y_in: f32, seed: u32) -> f32 {
    let w = noise3(vec3<f32>(0.5 * x_in, 0.5 * y_in, 0.37), seed ^ ISLAND_SALT_WARP);
    let x = x_in + 0.45 * w.x;
    let y = y_in + 0.45 * w.y;
    var sum = 0.0;
    var total = 0.0;
    var weight = 1.0;
    var f = 1.0;
    var amount = 1.0;
    for (var i = 0u; i < ISLAND_RIDGE_OCTAVES; i++) {
        let n = noise3(vec3<f32>(x * f, y * f, 0.71 * f32(i)), seed + i).x;
        let fold = 1.0 - abs(n);
        let signal = fold * fold * weight;
        weight = clamp(2.0 * signal, 0.0, 1.0);
        sum += signal * amount;
        total += amount;
        f *= 2.1;
        amount *= 0.55;
    }
    return sum / total * 1.6;
}

// `soft_max` in `islands.rs`.
fn island_soft_max(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return b * h + a * (1.0 - h) + k * h * (1.0 - h);
}

// `shore` in `islands.rs`.
fn island_shore(f: f32, wide: f32, gully: f32) -> f32 {
    let low = ISLAND_SHORE_FROM - ISLAND_SHORE_WIDE * wide;
    let x = smooth_between(low, 1.0, f);
    let band = 4.0 * x * (1.0 - x);
    return 0.35 * clamp(f, 0.0, 1.0) + 0.65 * x * x * (1.0 - ISLAND_GULLY * band * gully);
}

// Whether a unit direction is near the new part of the line, as `near` in
// `LinePlan::pick`.
fn island_near(p: vec3<f32>) -> bool {
    let reach = RIDGE_REACH * ridge.radius;
    for (var i = u32(island(6u)); i < u32(island(7u)); i++) {
        let s = ridge.segments[i];
        let side = dot(p, s.n);
        if abs(side) >= ridge.sin_reach {
            continue;
        }
        let a = normalize(cross(s.m0, s.n));
        let b = normalize(cross(s.m1, s.n));
        var nearest = abs(asin_small(side));
        if dot(p, cross(s.n, a)) < 0.0 {
            nearest = angle_to(p, a);
        } else if dot(p, cross(s.n, b)) > 0.0 {
            nearest = angle_to(p, b);
        }
        if nearest < reach {
            return true;
        }
    }
    return false;
}

// The first block whose start is at `least` or later.
fn island_first_block(least: f32) -> u32 {
    var lo = 0u;
    var hi = u32(island(4u));
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if volcanoes[island_block(mid)] < least {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

// The first massif whose place is at `least` or later.
fn island_first_massif(least: f32) -> u32 {
    var lo = 0u;
    var hi = u32(island(5u));
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if volcanoes[island_massif(mid)] < least {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

// The distance past the end of the line of a texel at unit direction `p`
// with place `at`. At a round cap, `ridge_place` takes it from the
// difference of the squares of two distances, which has few digits near the
// end of the line. Here the right triangle of the across distance `a` and
// the distance `b` along the line past the cap gives it with all digits:
// sin²(d/2) - sin²(a/2) = sin²(b/2) cos a, so d - a is
// 2 asin(sin²(b/2) cos a / sin((d + a)/2)).
fn island_past(at: RidgePoint, p: vec3<f32>) -> f32 {
    let s = ridge.segments[at.segment];
    let caps = u32(s.caps);
    var sin_b = 0.0;
    if (caps & 1u) != 0u && dot(p, s.m0) < 0.0 {
        sin_b = -dot(p, s.m0);
    } else if (caps & 2u) != 0u && dot(p, s.m1) > 0.0 {
        sin_b = dot(p, s.m1);
    } else {
        return sqrt(at.past2);
    }
    // The leg `b` runs along the line from the cap, so the sine of `b` is
    // the distance past the plane of the cap over the cosine of `a`.
    let a = abs(at.across);
    let half_a = sin_series(vec2<f32>(0.5 * a)).x;
    let cos_a = 1.0 - 2.0 * half_a * half_a;
    let b = asin_small(min(sin_b / cos_a, 0.29));
    let half = vec2<f32>(half_a, sin_series(vec2<f32>(0.5 * b)).x);
    let rise = half.y * half.y * cos_a;
    if rise <= 0.0 {
        return 0.0;
    }
    let d = 2.0 * asin_small(min(sqrt(half.x * half.x + rise), 0.29));
    let gap = 2.0 * asin_small(min(rise / sin_series(vec2<f32>(0.5 * (d + a))).x, 0.29));
    return sqrt(gap * (d + a));
}

// `Chain::axis` in `islands.rs`.
fn island_axis(u: f32, r: f32) -> f32 {
    let a = noise1(u / (ISLAND_BEND_SIZE * r), ISLAND_SALT_BEND, 0u, ridge.seed).x;
    let b = noise1(u / (0.4 * ISLAND_BEND_SIZE * r), ISLAND_SALT_BEND, 1u, ridge.seed).x;
    return ISLAND_BEND * r * (0.7 * a + 0.3 * b);
}

// The rise in meters of a texel at unit direction `p` and place `at` on the
// line over the ground `old_m` from before the stroke, as the steps of
// `Chain::height_m` give it.
fn island_rise_m(at: RidgePoint, p: vec3<f32>, old_m: f32) -> f32 {
    let r = ridge.radius;
    let seed = ridge.seed;
    let short_part = island(0u);
    let reach = island(1u);
    let massif_reach = island(2u);
    let height = island(3u);
    let line_length = ridge.length.x * ridge.segment + ridge.length.y;
    let at_u = at.cell * ridge.segment + at.rest;
    let past = island_past(at, p);

    let rough_patch = island_rough(p, ISLAND_ROUGH_SIZE * r, seed ^ ISLAND_SALT_ROUGH, 2u, false);
    let rough_part = smooth_between(ISLAND_ROUGH_FROM, ISLAND_ROUGH_FROM + 0.35, rough_patch);
    let w = noise3(p * (1.0 / (ISLAND_WARP_SIZE * r)), seed ^ ISLAND_SALT_WARP);
    let w2 = noise3(p * (1.0 / (0.3 * ISLAND_WARP_SIZE * r)), seed ^ ISLAND_SALT_WARP ^ 1u);
    let small_part = 0.5 * rough_part;
    let ext = short_part * ISLAND_SHORT_PAST * r;
    var beyond = past;
    if at_u < 0.5 * line_length {
        beyond = -past;
    }
    let u = at_u + beyond * short_part + ISLAND_WARP * r * (w.x + small_part * w2.x);
    let across = at.across + ISLAND_WARP * r * (w.y + small_part * w2.y) - island_axis(at_u, r);
    let end_part = smooth_between(-ext, 0.6 * r, at.end)
        * (1.0 - smooth_between(ext, ext + 0.5 * r, past));

    // The pedestal.
    var out_part = abs(across) / r;
    let along = noise1(at_u / (ISLAND_SILL_SIZE * r), ISLAND_SALT_SILL, 0u, seed).x;
    let patches = island_rough(p, 0.6 * r, seed ^ ISLAND_SALT_SILL ^ 2u, 3u, false);
    let sill = ISLAND_SILL_M.x
        + (ISLAND_SILL_M.y - ISLAND_SILL_M.x) * smooth_between(-0.6, 0.6, 0.6 * along + 1.2 * patches);
    let wide_out = 1.0 + 0.35 * noise1(at_u / (1.7 * r), ISLAND_SALT_SILL, 1u, seed).x;
    out_part /= wide_out;
    let x_out = clamp((out_part - ISLAND_PEDESTAL_IN) / (ISLAND_PEDESTAL_OUT - ISLAND_PEDESTAL_IN), 0.0, 1.0);
    let edge = 1.0 - smooth_between(ISLAND_PEDESTAL_OUT, RIDGE_REACH - 0.05, abs(at.across) / r);
    let part = pow_precise(1.0 - x_out, 2.2) * end_part * edge;
    var pedestal = max(old_m, old_m + (sill - old_m) * part);
    let rise = pedestal - old_m;
    if rise > 0.0 {
        pedestal += 0.25 * rise * island_fractal(p, 0.35 * r, seed ^ ISLAND_SALT_SILL, 4u, 1u);
    }

    // The footprint of the islands.
    var f = 0.0;
    let blocks = u32(island(4u));
    for (var i = island_first_block(u - reach); i < blocks; i++) {
        let k = island_block(i);
        let start = volcanoes[k];
        if start > u + 0.2 * reach {
            break;
        }
        let b_length = volcanoes[k + 1u];
        let t = (u - start) / b_length;
        if t < -0.2 || t > 1.2 {
            continue;
        }
        let across0 = volcanoes[k + 2u];
        let center = across0 + (volcanoes[k + 3u] - across0) * t;
        let b_seed = island_seed(k + 7u);
        var side = 0u;
        if across > center {
            side = 8u;
        }
        var lobes = 0.0;
        for (var j = 0u; j < 3u; j++) {
            lobes += ISLAND_LOBE_AMOUNT[j]
                * noise1(u / (ISLAND_LOBE_SIZE[j] * r), ISLAND_SALT_LOBE, j + side, b_seed).x;
        }
        lobes = max(lobes, -0.85);
        let taper = smooth_between(-0.2, 0.25, min(t, 1.0 - t)) * end_part;
        let width = volcanoes[k + 4u] * (1.0 + lobes) * (0.3 + 0.7 * sqrt(taper));
        var x = (across - center) / max(width, 1e-9);
        let tilt = volcanoes[k + 6u];
        if x > 0.0 {
            x *= 1.0 + tilt;
        } else {
            x *= 1.0 - tilt;
        }
        let shape = sqrt(bump(x)) * sqrt(taper);
        f = island_soft_max(f, volcanoes[k + 5u] * shape, 0.08);
    }
    if f > 0.05 {
        let large = 0.25 * island_rough(p, ISLAND_OUTLINE_SIZE * r, seed ^ ISLAND_SALT_OUTLINE, 1u, false)
            + 0.55 * island_cells(p, ISLAND_CELL_SIZE.x * r, seed ^ ISLAND_SALT_CELLS)
            + 0.3 * island_cells(p, ISLAND_CELL_SIZE.y * r, seed ^ ISLAND_SALT_CELLS ^ 1u);
        let fine = island_rough(
            p,
            0.25 * ISLAND_OUTLINE_SIZE * r,
            seed ^ ISLAND_SALT_OUTLINE ^ 9u,
            6u,
            false,
        );
        let n = large + 0.75 * rough_part * fine;
        f += ISLAND_OUTLINE * n * smooth_between(0.05, 0.6, f);
    }

    // The massifs.
    var mountains = 0.0;
    let massifs = u32(island(5u));
    for (var i = island_first_massif(u - massif_reach); i < massifs; i++) {
        let k = island_massif(i);
        let m_u = volcanoes[k];
        if m_u > u + massif_reach {
            break;
        }
        let du = u - m_u;
        let da = across - volcanoes[k + 1u];
        let cos_m = volcanoes[k + 2u];
        let sin_m = volcanoes[k + 3u];
        let m_along = du * cos_m + da * sin_m;
        let m_side = da * cos_m - du * sin_m;
        let a = m_along / volcanoes[k + 4u];
        let s = m_side / volcanoes[k + 5u];
        let q = sqrt(a * a + s * s);
        if q >= ISLAND_FOOTHILLS {
            continue;
        }
        let m_reach = 0.8 * pow_precise(bump(q), 0.6) + 0.2 * bump(q / ISLAND_FOOTHILLS);
        let spacing = ISLAND_RIDGE_SPACING * r;
        let crests = island_ridged(m_along / (ISLAND_GRAIN * spacing), m_side / spacing, island_seed(k + 7u));
        let e = volcanoes[k + 6u] * m_reach * (0.2 + crests);
        mountains = island_soft_max(mountains, e, 0.03 * height);
    }
    mountains *= smooth_between(0.85, 1.08, f);

    // The shallow water and the land.
    let wide = clamp(1.6 * island_rough(p, ISLAND_SHELF_SIZE * r, seed ^ ISLAND_SALT_SHELF, 3u, false), -1.0, 1.0);
    let gully = smooth_between(
        0.45,
        0.85,
        island_rough(p, ISLAND_GULLY_SIZE * r, seed ^ ISLAND_SALT_SHELF ^ 1u, 3u, true),
    );
    let sea = pedestal + (-2.0 - pedestal) * island_shore(f, wide, gully);
    var top = sea;
    if f >= 1.0 || mountains > 0.0 {
        let plain = 3.0 + (ISLAND_LOWLAND_M - 3.0)
            * pow_precise(clamp((f - 1.0) / ISLAND_LOWLAND_RISE, 0.0, 1.0), 1.3);
        let lumps = 0.25 * ISLAND_LOWLAND_M
            * island_fractal(p, 0.12 * r, seed ^ ISLAND_SALT_RELIEF ^ 7u, 4u, 0u);
        let land = plain + max(lumps, -0.5 * plain) * smooth_between(1.05, 1.35, f);
        if f >= 1.0 {
            top = land + mountains;
        } else {
            top = max(sea, sea + mountains);
        }
    }
    return max(top - old_m, 0.0) * edge;
}

// The level of a texel of an island chain, from its level `start` from
// before the stroke.
fn island_level(at: RidgePoint, p: vec3<f32>, start: f32) -> f32 {
    let old_m = elevation_low() + start / levels_per_m();
    let rise = island_rise_m(at, p, old_m);
    let level = clamp(floor(start + rise * levels_per_m() + 0.5), 0.0, 65535.0);
    return limited(start, level);
}
