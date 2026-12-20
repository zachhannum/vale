// The constants of `plateau.rs`, with a `PLATEAU_` prefix. The plan is in
// the volcano buffer: a header and the grid of distances to the edge.
const PLATEAU = 21u;
const PLATEAU_HEADER = 24u;
const PLATEAU_FLOOR_LEVEL = 0u;
const PLATEAU_TOP_LEVEL = 1u;
const PLATEAU_TOP_M = 2u;
const PLATEAU_WORLD_KM = 3u;
const PLATEAU_SEED_LOW = 4u;
const PLATEAU_SEED_HIGH = 5u;
const PLATEAU_WARP_KM = 6u;
const PLATEAU_TEXEL_KM = 7u;
const PLATEAU_SIZE = 8u;
const PLATEAU_CENTER = 12u;
const PLATEAU_EAST = 15u;
const PLATEAU_NORTH = 18u;
const PLATEAU_CELL = 21u;
const PLATEAU_FAR_KM = 22u;
const PLATEAU_WARP_TEXELS = 3.0;
const PLATEAU_SCARP = 8.0;
const PLATEAU_FOOT = 0.35;
const PLATEAU_RAMP = 24.0;
const PLATEAU_RAMP_WARP = 0.25;
const PLATEAU_FAULT_HEIGHT = vec3<f32>(0.45, 0.35, 0.2);
const PLATEAU_FAULT_LOW = vec3<f32>(0.0, 0.4, 0.8);
const PLATEAU_FAULT_HIGH = vec3<f32>(0.22, 0.58, 0.95);
const PLATEAU_FAULT_SHIFT = 0.25;
const PLATEAU_FAULT_KM = 60.0;
const PLATEAU_EDGE_KM = 160.0;
const PLATEAU_EDGE_GAIN = 0.5;
const PLATEAU_EDGE_REACH = 0.2;
const PLATEAU_RELIEF_M = vec3<f32>(300.0, 120.0, 40.0);
const PLATEAU_RELIEF_KM = vec3<f32>(250.0, 60.0, 15.0);
const PLATEAU_CEILING_M = -50.0;
const PLATEAU_CEILING_ROUND_M = 300.0;
const PLATEAU_SALT_FAULT = 0x5a171000u;
const PLATEAU_SALT_RELIEF = 0x5a174000u;
const PLATEAU_SALT_EDGE = 0x5a176000u;

fn plateau(slot: u32) -> f32 {
    return volcanoes[slot];
}

fn plateau_v3(slot: u32) -> vec3<f32> {
    return vec3<f32>(plateau(slot), plateau(slot + 1u), plateau(slot + 2u));
}

fn plateau_seed() -> u32 {
    return u32(plateau(PLATEAU_SEED_LOW)) | (u32(plateau(PLATEAU_SEED_HIGH)) << 16u);
}

// How far the fractal noise moves the edge out, in kilometers. The steps
// are those of `PlateauPlan::edge_noise`.
fn plateau_edge_noise(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    let last = PLATEAU_WARP_TEXELS * plateau(PLATEAU_TEXEL_KM);
    var wavelength = PLATEAU_EDGE_KM;
    var amplitude = PLATEAU_EDGE_REACH * (1.0 - PLATEAU_EDGE_GAIN) * plateau(PLATEAU_WARP_KM);
    var sum = 0.0;
    var k = 0u;
    while wavelength >= last && k < 12u {
        let n = noise3(p * (world / wavelength), plateau_seed() ^ (PLATEAU_SALT_EDGE + k));
        sum += amplitude * n.x;
        wavelength *= 0.5;
        amplitude *= PLATEAU_EDGE_GAIN;
        k += 1u;
    }
    return sum;
}

// The signed distance to the edge in kilometers, from the grid. The steps
// are those of `PlateauPlan::distance_at`.
fn plateau_distance(p: vec3<f32>) -> f32 {
    let far = plateau(PLATEAU_FAR_KM);
    let size = u32(plateau(PLATEAU_SIZE));
    let cell = plateau(PLATEAU_CELL);
    let up = dot(p, plateau_v3(PLATEAU_CENTER));
    if up <= 0.0 || size < 2u {
        return -far;
    }
    let middle = f32(size - 1u) * 0.5;
    let x = dot(p, plateau_v3(PLATEAU_EAST)) / up / cell + middle;
    let y = dot(p, plateau_v3(PLATEAU_NORTH)) / up / cell + middle;
    let top = f32(size - 1u);
    if x < 0.0 || x > top || y < 0.0 || y > top {
        return -far;
    }
    let i = min(u32(floor(x)), size - 2u);
    let j = min(u32(floor(y)), size - 2u);
    let tx = x - f32(i);
    let ty = y - f32(j);
    let a = plateau(PLATEAU_HEADER + j * size + i);
    let b = plateau(PLATEAU_HEADER + j * size + i + 1u);
    let c = plateau(PLATEAU_HEADER + (j + 1u) * size + i);
    let d = plateau(PLATEAU_HEADER + (j + 1u) * size + i + 1u);
    let low = a + (b - a) * tx;
    let high = c + (d - c) * tx;
    return low + (high - low) * ty;
}

// The part of the height of the plateau. The steps are those of
// `PlateauPlan::part`.
fn plateau_part(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    let d = plateau_distance(p) + plateau_edge_noise(p);
    let top_km = plateau(PLATEAU_TOP_M) / 1000.0;
    let u = d / (PLATEAU_SCARP * top_km);
    if u <= -PLATEAU_FAULT_SHIFT {
        return 0.0;
    }
    let n = noise3(p * (world / PLATEAU_FAULT_KM), plateau_seed() ^ PLATEAU_SALT_FAULT);
    var foot = 0.0;
    for (var k = 0u; k < 3u; k++) {
        let shift = PLATEAU_FAULT_SHIFT * (0.8 * n.x + 0.2 * n[k]);
        foot += PLATEAU_FAULT_HEIGHT[k]
            * smooth_between(PLATEAU_FAULT_LOW[k] + shift, PLATEAU_FAULT_HIGH[k] + shift, u);
    }
    let ramp = min(PLATEAU_RAMP * top_km, PLATEAU_RAMP_WARP * plateau(PLATEAU_WARP_KM));
    let rise = 1.0 - exp(-max(d, 0.0) / ramp);
    return PLATEAU_FOOT * foot + (1.0 - PLATEAU_FOOT) * rise * smooth_between(0.0, 1.0, u);
}

// The level of the top of the plateau. The steps are those of
// `PlateauPlan::target`.
fn plateau_target(p: vec3<f32>) -> f32 {
    let world = plateau(PLATEAU_WORLD_KM);
    var level = plateau(PLATEAU_FLOOR_LEVEL) + plateau(PLATEAU_TOP_LEVEL);
    for (var k = 0u; k < 3u; k++) {
        let n = noise3(p * (world / PLATEAU_RELIEF_KM[k]), plateau_seed() ^ (PLATEAU_SALT_RELIEF + k));
        level += levels_per_m() * PLATEAU_RELIEF_M[k] * n.x;
    }
    let ceiling = (PLATEAU_CEILING_M - elevation_low()) * levels_per_m();
    return smooth_min(level, ceiling, PLATEAU_CEILING_ROUND_M * levels_per_m());
}

// The level of a texel after a plateau pass, from its level from before
// the stroke. The steps are those of `PlateauPlan::level`.
fn plateau_level(at: vec2<i32>) -> f32 {
    let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
    let p = normalize(texel_dir(group.face, at));
    let f = plateau_part(p);
    if f <= 0.0 {
        return start;
    }
    let base = min(start, plateau(PLATEAU_FLOOR_LEVEL));
    let next = max(base + f * (plateau_target(p) - base), start);
    return limited(start, clamp(floor(next + 0.5), 0.0, 65535.0));
}

// The constants of `hotspot.rs`, with a `HOTSPOT_` prefix.
const HOTSPOT_JOIN_M = 800.0;
const HOTSPOT_FREE_M = 100.0;
const HOTSPOT_CAP_ROUND_M = 60.0;
const HOTSPOT_WAVE_BASE_M = 20.0;
const HOTSPOT_PLATFORM_M = 400.0;
const HOTSPOT_PLATFORM_RELIEF = 0.15;
const HOTSPOT_REEF_TOP_M = -1.0;
const HOTSPOT_REEF_WALL = 2.0;
const HOTSPOT_SWELL_SIZE = 3.0;
const HOTSPOT_SWELL_WIDTH = 0.3;
const HOTSPOT_SWELL_HEIGHT = 0.25;
const HOTSPOT_SWELL_SHIFT = 0.12;
const HOTSPOT_SALT_SWELL = 0x73776cu;

// The steps of `shaped` in `hotspot.rs`: the height of volcano `v` with the
// edifice `e` over the level `base`, with its top and its reef, and the part
// of the rounding of the join that it takes.
fn hotspot_shaped(v: u32, base: f32, e: f32) -> vec2<f32> {
    let z = base + e;
    let cap = volcano(v, V_CAP);
    var s = z;
    if cap < 65535.0 {
        let k = HOTSPOT_PLATFORM_RELIEF;
        let rise = (HOTSPOT_PLATFORM_M + HOTSPOT_WAVE_BASE_M) * levels_per_m();
        let edge = cap - k / (1.0 - k) * rise;
        s = smooth_min(z, edge + k * (z - edge), HOTSPOT_CAP_ROUND_M * levels_per_m());
    }
    let band = volcano(v, V_RIM);
    if band > 0.0 {
        let shore = volcano(v, V_SHORE);
        let top = (HOTSPOT_REEF_TOP_M - elevation_low()) * levels_per_m();
        let reef = min(top - HOTSPOT_REEF_WALL * (shore - band - z), top);
        let outer = max(s, reef);
        let lagoon = volcano(v, V_LAGOON);
        var inner = 0.0;
        if lagoon > 0.0 {
            inner = smooth_between(0.0, 0.15, (z - shore) / band);
        }
        let reefed = outer + (lagoon - outer) * inner;
        s += (reefed - s) * volcano(v, V_REEF);
    }
    var free = 0.0;
    if cap >= 65535.0 {
        free = max(1.0 - abs(s - z) / (HOTSPOT_FREE_M * levels_per_m()), 0.0);
    }
    return vec2<f32>(max(s - base, 0.0), free);
}

// The steps of `join` in `hotspot.rs`.
fn hotspot_join(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let free = min(a.y, b.y);
    let k = min(min(HOTSPOT_JOIN_M * levels_per_m() * free, a.x), b.x);
    if k <= 0.0 {
        return vec2<f32>(max(a.x, b.x), free);
    }
    let h = max(k - abs(a.x - b.x), 0.0) / k;
    return vec2<f32>(max(a.x, b.x) + 0.25 * k * h * h, free);
}

// The level of a texel of a hotspot track, from its level from before the
// stroke. The steps are those of `HotspotPlan::level_of`. The header has
// the depth of the floor at the end of the line as `crest`, the reset age as
// `offset`, the plate speed as `spread`, the seed of the chain as `seed`,
// and the age of a non-age-progressive chain as `range_height`, or -1.
fn hotspot_level(at: RidgePoint, p: vec3<f32>, start: f32) -> f32 {
    let to_end = (ridge.length.x - at.cell) * ridge.segment + (ridge.length.y - at.rest);
    var age = max(to_end, 0.0) / ridge.spread;
    if ridge.range_height >= 0.0 {
        age = ridge.range_height;
    }
    // The steps of `Chain::swell_part`.
    let w = line_wander(p, HOTSPOT_SWELL_SIZE * ridge.radius, ridge.seed ^ HOTSPOT_SALT_SWELL);
    let across = at.across / ridge.radius - HOTSPOT_SWELL_SHIFT * w.z;
    let past2 = at.past2 / (ridge.radius * ridge.radius);
    let d = sqrt(across * across + past2) / (1.0 + HOTSPOT_SWELL_WIDTH * w.x);
    let part = (1.0 + HOTSPOT_SWELL_HEIGHT * w.y) * bump(d);
    let swell = max(ridge.crest - ridge_depth(ridge.offset + age), 0.0) * part;
    var moat = 0.0;
    for (var v = 0u; v < group.count; v++) {
        moat += volcano(v, V_GROWTH) * volcano_moat(v, p);
    }
    let base = start + swell * levels_per_m() - moat;
    var top = vec2<f32>(0.0, 1.0);
    for (var v = 0u; v < group.count; v++) {
        let e = volcano(v, V_GROWTH) * volcano_edifice(v, p);
        if e > 0.0 {
            top = hotspot_join(top, hotspot_shaped(v, base, e));
        }
    }
    return clamp(floor(base + top.x + 0.5), 0.0, 65535.0);
}

