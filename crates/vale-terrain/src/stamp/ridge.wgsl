// The shader keeps each distance along the line as a distance from the
// start of crest cell `cell`: the place `cell * ridge.segment` with no
// bend. Thus the numbers stay small.

// `RidgePlan::boundary`, from the start of crest cell `cell`.
fn ridge_boundary(j: i32, cell: i32) -> f32 {
    let jitter = 2.0 * unit(ridge_hash(j, 0u, 0u, ridge.seed)) - 1.0;
    return (f32(j - cell) + JITTER * jitter) * ridge.segment;
}

// `RidgePlan::seeded_start`.
fn ridge_seeded_start(c: i32) -> i32 {
    let choices = u32(ridge.group / 2 + 1);
    let h = ridge_hash(c, 1u, 0u, ridge.seed);
    return c * ridge.group + i32(h % choices);
}

// `RidgePlan::seeded_group`. The division rounds down, as `div_euclid` does.
fn ridge_seeded_group(k: i32) -> i32 {
    var c = k / ridge.group;
    if c * ridge.group > k {
        c -= 1;
    }
    if k >= ridge_seeded_start(c) {
        return c;
    }
    return c - 1;
}

// `RidgePlan::seeded_transform`.
fn ridge_seeded_transform(j: i32) -> bool {
    return j == ridge_seeded_start(ridge_seeded_group(j));
}

// Boundary `j` is in the list of the seeded transform faults that are plain
// offsets.
fn ridge_excluded(j: i32) -> bool {
    for (var i = 0u; i < ridge.excluded_count; i++) {
        if ridge.excluded[i / 4u][i % 4u] == j {
            return true;
        }
    }
    return false;
}

// Group `c` is the group of a guide.
fn ridge_guided(c: i32) -> bool {
    return ridge.guide_count > 0u && c >= GUIDE_GROUP && c - GUIDE_GROUP < i32(ridge.guide_count);
}

// `RidgePlan::group_start`.
fn ridge_group_start(c: i32) -> i32 {
    if ridge_guided(c) {
        return ridge.guides[c - GUIDE_GROUP].j;
    }
    return ridge_seeded_start(c);
}

// `RidgePlan::group`.
fn ridge_group(k: i32) -> i32 {
    var c = ridge_seeded_group(k);
    if ridge.guide_count == 0u {
        return c;
    }
    for (var n = 0; n < GUIDE_JOINS; n++) {
        if !ridge_excluded(ridge_seeded_start(c)) {
            break;
        }
        c -= 1;
    }
    var start = ridge_seeded_start(c);
    var id = c;
    for (var g = 0u; g < ridge.guide_count; g++) {
        let j = ridge.guides[g].j;
        if j <= k && j > start {
            start = j;
            id = GUIDE_GROUP + i32(g);
        }
    }
    return id;
}

// `RidgePlan::transform`.
fn ridge_transform(j: i32) -> bool {
    if ridge.guide_count == 0u {
        return ridge_seeded_transform(j);
    }
    for (var g = 0u; g < ridge.guide_count; g++) {
        if ridge.guides[g].j == j {
            return true;
        }
    }
    return ridge_seeded_transform(j) && !ridge_excluded(j);
}

// `RidgePlan::group_shift`.
fn ridge_group_shift(c: i32) -> f32 {
    var part = 2.0 * unit(ridge_hash(c, 3u, 0u, ridge.seed)) - 1.0;
    if ridge_guided(c) {
        part = ridge.guides[c - GUIDE_GROUP].part;
    }
    return ridge.offset * GROUP_SHIFT * part;
}

// Sample `i` of side `side` of guide `g`.
fn ridge_guide_sample(g: u32, side: u32, i: u32) -> f32 {
    let n = side * u32(GUIDE_SAMPLES) + i;
    return ridge.guides[g].samples[n / 4u][n % 4u];
}

// `Guide::at`: the move of the trace of guide `g` at `across`, and its
// change with `across`.
fn ridge_guide_at(g: u32, across: f32) -> vec2<f32> {
    let side = select(0u, 1u, across < 0.0);
    let step = RIDGE_REACH * ridge.radius / f32(GUIDE_SAMPLES - 1);
    let last = f32(GUIDE_SAMPLES - 1);
    let x = min(abs(across) / step, last);
    let k = min(u32(floor(x)), u32(GUIDE_SAMPLES - 2));
    let t = x - f32(k);
    let p0 = ridge_guide_sample(g, side, k);
    let p1 = ridge_guide_sample(g, side, k + 1u);
    var d0 = p1 - p0;
    if k > 0u {
        d0 = 0.5 * (p1 - ridge_guide_sample(g, side, k - 1u));
    }
    var d1 = p1 - p0;
    if k + 1u < u32(GUIDE_SAMPLES - 1) {
        d1 = 0.5 * (ridge_guide_sample(g, side, k + 2u) - p0);
    }
    let t2 = t * t;
    let t3 = t2 * t;
    let value = (2.0 * t3 - 3.0 * t2 + 1.0) * p0
        + (t3 - 2.0 * t2 + t) * d0
        + (3.0 * t2 - 2.0 * t3) * p1
        + (t3 - t2) * d1;
    if x >= last {
        return vec2<f32>(value, 0.0);
    }
    let slope = ((6.0 * t2 - 6.0 * t) * (p0 - p1)
        + (3.0 * t2 - 4.0 * t + 1.0) * d0
        + (3.0 * t2 - 2.0 * t) * d1) / step;
    return vec2<f32>(value, select(slope, -slope, across < 0.0));
}

// The place of guide `g` at the crest, from the start of crest cell `cell`.
fn ridge_guide_start(g: u32, cell: i32) -> f32 {
    return f32(ridge.guides[g].j - cell) * ridge.segment + ridge.guides[g].rest;
}

// `Guides::turn`, with `b` from the start of crest cell `cell`.
fn ridge_guide_turn(b: f32, cell: i32, across: f32) -> vec2<f32> {
    let count = ridge.guide_count;
    var n = 0u;
    while n < count && ridge_guide_start(n, cell) <= b {
        n++;
    }
    if n == 0u {
        return ridge_guide_at(0u, across);
    }
    if n == count {
        return ridge_guide_at(count - 1u, across);
    }
    let a0 = ridge_guide_start(n - 1u, cell);
    let a1 = ridge_guide_start(n, cell);
    let t = (b - a0) / (a1 - a0);
    let m0 = ridge_guide_at(n - 1u, across);
    let m1 = ridge_guide_at(n, across);
    return m0 + t * (m1 - m0);
}

// `Guides::base`, with `u` and the result from the start of crest cell
// `cell`.
fn ridge_guide_base(u: f32, cell: i32, across: f32) -> f32 {
    let count = ridge.guide_count;
    var n = 0u;
    while n < count && ridge_guide_start(n, cell) + ridge_guide_at(n, across).x <= u {
        n++;
    }
    if n == 0u {
        return u - ridge_guide_at(0u, across).x;
    }
    if n == count {
        return u - ridge_guide_at(count - 1u, across).x;
    }
    let a0 = ridge_guide_start(n - 1u, cell);
    let a1 = ridge_guide_start(n, cell);
    let p0 = a0 + ridge_guide_at(n - 1u, across).x;
    let p1 = a1 + ridge_guide_at(n, across).x;
    return a0 + (u - p0) / (p1 - p0) * (a1 - a0);
}

// `RidgePlan::shift`.
fn ridge_shift(k: i32) -> f32 {
    let own = 2.0 * unit(ridge_hash(k, 4u, 0u, ridge.seed)) - 1.0;
    return ridge_group_shift(ridge_group(k)) + ridge.offset * (1.0 - GROUP_SHIFT) * own;
}

// `RidgePlan::turn`: the move and its change.
fn ridge_turn(tau: f32) -> vec2<f32> {
    let seed = ridge.seed ^ SALT_TURN;
    let x = tau / ridge.turn_cell;
    let nf = floor(x);
    let s = x - nf;
    let n = i32(nf);
    var sum = 0.0;
    var last = TAN_TURN * (2.0 * unit(ridge_hash(min(n, 0), 5u, 0u, seed)) - 1.0);
    for (var c = min(n, 0); c < max(n, 0); c++) {
        let next = TAN_TURN * (2.0 * unit(ridge_hash(c + 1, 5u, 0u, seed)) - 1.0);
        sum += 0.5 * (last + next);
        last = next;
    }
    if n < 0 {
        sum = -sum;
    }
    let h0 = TAN_TURN * (2.0 * unit(ridge_hash(n, 5u, 0u, seed)) - 1.0);
    let h1 = TAN_TURN * (2.0 * unit(ridge_hash(n + 1, 5u, 0u, seed)) - 1.0);
    sum += h0 * s + (h1 - h0) * s * s * s * (1.0 - 0.5 * s);
    let slope = h0 + (h1 - h0) * s * s * (3.0 - 2.0 * s);
    return vec2<f32>(ridge.spread * ridge.turn_cell * sum, slope);
}

// `RidgePlan::migration`.
fn ridge_migration(j: i32, tau: f32) -> vec2<f32> {
    let seed = ridge.seed ^ SALT_MIGRATE;
    let wander = WANDER_KM / ridge.world_km;
    let room = min(
        ridge_boundary(j, 0) - ridge_boundary(j - 1, 0),
        ridge_boundary(j + 1, 0) - ridge_boundary(j, 0),
    );
    var migrate = MIGRATE * room;
    if ridge_transform(j) {
        migrate = 0.0;
    }
    let a = bitcast<u32>(j);
    let slow = noise1(tau / MIGRATE_MYR, a, 0u, seed);
    let slow_zero = noise1(0.0, a, 0u, seed).x;
    let small = noise1(tau / WANDER_MYR, a, 1u, seed);
    let small_zero = noise1(0.0, a, 1u, seed).x;
    var sum = vec2<f32>(0.0);
    sum.x += 0.5 * migrate * (slow.x - slow_zero);
    sum.y += 0.5 * migrate * slow.y / MIGRATE_MYR;
    sum.x += 0.5 * wander * (small.x - small_zero);
    sum.y += 0.5 * wander * small.y / WANDER_MYR;
    if migrate > 0.0 {
        let t = clamp(tau / KINK_OLD_MYR, 0.0, 1.0);
        let grow = t * t * (3.0 - 2.0 * t);
        let change = 6.0 * t * (1.0 - t) / KINK_OLD_MYR;
        let size = 0.5 * KINK * ridge.segment;
        let kink = kink1(tau / KINK_MYR, a, 3u, seed);
        let kink_zero = kink1(0.0, a, 3u, seed).x;
        sum.x += size * grow * (kink.x - kink_zero);
        sum.y += size * (change * (kink.x - kink_zero) + grow * kink.y / KINK_MYR);
    }
    return sum;
}

// `RidgePlan::warp`, the move at one age.
fn ridge_warp_at(along: f32, tau: f32, side: f32) -> f32 {
    let seed = ridge.seed ^ SALT_TRACE_WARP;
    let t = clamp(tau / TRACE_WARP_OLD_MYR, 0.0, 1.0);
    let grow = t * t * (3.0 - 2.0 * t);
    let first = noise3(vec3<f32>(along / 200.0, tau / 10.0, side), seed).x;
    let second = noise3(vec3<f32>(along / 90.0, tau / 4.0, side + 3.0), seed).x;
    return TRACE_WARP_KM / ridge.world_km * grow * (first + 0.45 * second);
}

// `RidgePlan::warp`: the move and its change with the age.
fn ridge_warp(j: i32, tau: f32, right: bool) -> vec2<f32> {
    let along = f32(j) * ridge.segment * ridge.world_km;
    var side = 0.5;
    if right {
        side = 8.5;
    }
    let h = TRACE_WARP_STEP_MYR;
    let ahead = ridge_warp_at(along, tau + h, side);
    let behind = ridge_warp_at(along, tau - h, side);
    return vec2<f32>(ridge_warp_at(along, tau, side), (ahead - behind) / (2.0 * h));
}

// `RidgePlan::trace`: the place along the line from the start of crest cell
// `cell`, its change with the distance across the line, and the age.
// `RidgePlan::oblique`.
fn ridge_oblique() -> f32 {
    if ridge.guide_count > 0u || ridge.offset <= 0.0 {
        return 0.0;
    }
    let seed = ridge.seed ^ SALT_OBLIQUE;
    let size = ridge_mix(OBLIQUE.x, OBLIQUE.y, unit(hash(vec3<u32>(0u, 0u, 0u), seed)));
    return select(-size, size, (hash(vec3<u32>(0u, 1u, 0u), seed) & 1u) == 0u);
}

// `RidgePlan::crest_at`, with `u` from the start of crest cell `cell`.
fn ridge_crest_at(k: i32, cell: i32, u: f32) -> f32 {
    let middle = 0.5 * (ridge_boundary(k, cell) + ridge_boundary(k + 1, cell));
    return ridge_shift(k) - ridge_oblique() * (u - middle);
}

// `RidgePlan::crests_at`.
fn ridge_crests_at(j: i32, cell: i32) -> vec2<f32> {
    let b = ridge_boundary(j, cell);
    return vec2<f32>(ridge_crest_at(j - 1, cell, b), ridge_crest_at(j, cell, b));
}

fn ridge_trace(j: i32, cell: i32, across: f32, turn: vec2<f32>) -> vec3<f32> {
    let v = ridge.spread;
    let crests = ridge_crests_at(j, cell);
    let middle = 0.5 * (crests.x + crests.y);
    let oblique = ridge_oblique();
    let off = across - middle;
    let tau_off = off / v;
    let tau = sqrt(tau_off * tau_off + MIGRATE_ROUND * MIGRATE_ROUND) - MIGRATE_ROUND;
    let moved = ridge_migration(j, tau);
    let warp = ridge_warp(j, tau, off < 0.0);
    let to_tau = off / v / (tau + MIGRATE_ROUND);
    return vec3<f32>(
        ridge_boundary(j, cell) + turn.x + moved.x + warp.x + oblique * off,
        turn.y + (moved.y + warp.y) * to_tau / v + oblique,
        tau,
    );
}

// `RidgePlan::fracture`: the depth, the half width, the height of the
// transverse ridge, and its side.
fn ridge_fracture(j: i32, offset_km: f32, is_transform: bool, age: f32, vary: vec3<f32>) -> vec4<f32> {
    let seed = ridge.seed ^ SALT_FRACTURE;
    let size = offset_km / TROUGH_OFFSET_KM;
    let strength = ridge_mix(STRENGTH.x, STRENGTH.y, unit(ridge_hash(j, 0u, 0u, seed)));
    let full_rate = 2.0 * ridge.spread * ridge.world_km;
    var kind = OFFSET_TROUGH
        * ridge_mix(1.0, OFFSET_FAST, smooth_between(OFFSET_RATE.x, OFFSET_RATE.y, full_rate));
    if is_transform {
        kind = 1.0;
    }
    let leave = 0.5 * offset_km / (ridge.spread * ridge.world_km);
    let fresh = 1.0 + ACTIVE * (1.0 - smooth_between(leave, leave + ACTIVE_MYR, age));
    var keep = 1.0;
    if is_transform {
        let patches = noise1(age / PATCH_MYR, bitcast<u32>(j), 1u, seed).x;
        let patchy = PATCH * smooth_between(0.0, PATCH_OLD_MYR, age);
        keep = 1.0 - patchy * (1.0 - smooth_between(-0.5, 0.5, patches));
    } else {
        let pieces = noise1(age / GAP_MYR, bitcast<u32>(j), 1u, seed).x;
        let broken = smooth_between(0.0, PATCH_OLD_MYR, age);
        keep = 1.0 - broken * (1.0 - smooth_between(-GAP_EDGE, GAP_EDGE, pieces - GAP_SHARE));
    }
    if unit(ridge_hash(j, 4u, 0u, seed)) < FADE_SHARE {
        let fade_at = ridge_mix(FADE_MYR.x, FADE_MYR.y, unit(ridge_hash(j, 5u, 0u, seed)))
            + FADE_WANDER_MYR * vary.x;
        keep *= 1.0 - smooth_between(fade_at, fade_at + FADE_SOFT_MYR, age);
    }
    let filled = 1.0 - TROUGH_FILL * smooth_between(0.0, TROUGH_MYR, age);
    let least = TROUGH_LEAST * smooth_between(0.0, TROUGH_LEAST_KM, offset_km);
    let full = max(TROUGH_DEPTH * pow_precise(size, TROUGH_POWER), least) * strength * kind * fresh;
    var half_len = clamp(
        TROUGH_KM * (1.0 + FRACTURE_WIDTH_VARY * vary.z)
            * pow_precise(size * strength * kind, TROUGH_WIDENS),
        TROUGH_KM_RANGE.x,
        TROUGH_KM_RANGE.y,
    );
    if !is_transform {
        half_len = max(half_len, OFFSET_HALF_KM);
    }
    let depth = min(full, TROUGH_MAX) * keep * filled * (1.0 + FRACTURE_DEPTH_VARY * vary.y);
    var height = 0.0;
    if is_transform && unit(ridge_hash(j, 2u, 0u, seed)) < TRANSVERSE_SHARE {
        height = TRANSVERSE * depth;
    }
    var side = 1.0;
    if unit(ridge_hash(j, 3u, 0u, seed)) < 0.5 {
        side = -1.0;
    }
    return vec4<f32>(depth, half_len, height, side);
}

// One segment of `RidgePlan::linked`: segment `m` at `r` segments from
// its start.
fn ridge_link(base: u32, fault: u32, m: i32, r: f32) -> vec2<f32> {
    let seed = base ^ SALT_LINK;
    let half_relay = 0.5 * RELAY;
    let ramp = smooth_between(-half_relay, half_relay, r)
        * (1.0 - smooth_between(1.0 - half_relay, 1.0 + half_relay, r));
    if ramp <= 0.0 {
        return vec2<f32>(0.0);
    }
    let u = unit(hash(vec3<u32>(bitcast<u32>(m), fault, 0u), seed));
    let link_throw = smooth_between(LINK_GAP, LINK_GAP + 0.3, u) * (0.5 + u);
    let place = 2.0 * unit(hash(vec3<u32>(bitcast<u32>(m), fault, 1u), seed)) - 1.0;
    return vec2<f32>(link_throw * ramp, place);
}

// `noise1` with the weight `w`, or zero without the noise if `w` is zero.
fn fine_noise(w: f32, x: f32, a: u32, b: u32, seed: u32) -> f32 {
    if w <= 0.0 {
        return 0.0;
    }
    return w * noise1(x, a, b, seed).x;
}

// The face of a scarp of `RidgePlan::hill_sum`.
fn ridge_face(y: f32, scarp: f32, back: f32, blur: f32, gully: f32) -> f32 {
    let on_face = bump((y + 0.5 * scarp) / (scarp + blur));
    return block(y, scarp, back, blur) * (1.0 + gully * on_face);
}

// `RidgePlan::hills`, with the seed `base`.
fn ridge_hills(base: u32, band_group: i32, side: u32, along_in: f32, across_fit: f32, area: vec2<f32>) -> f32 {
    let along = along_in / ridge.fit;
    let across_in = across_fit / ridge.fit;
    let seed = base ^ SALT_HILL ^ (bitcast<u32>(band_group) * 0x9e3779b9u);
    let sp = ridge.spacing;
    let s = ridge.hill_scale;
    let bend = noise3(
        vec3<f32>(along / (HILL_WARP.x * s), across_in / (HILL_WARP.y * s), f32(side)),
        seed ^ SALT_WARP,
    );
    let across = across_in + HILL_WARP_KM * s * bend.x;
    let cell_along = HILL_CELL.x * s;
    let cell_across = HILL_CELL.y * sp;
    let blur = ridge.half_texel / ridge.fit;
    let fine_vary = VARY.y * smooth_between(2.0 * blur, 4.0 * blur, VARY_KM.y * s);
    let fine_face = smooth_between(2.0 * blur, 4.0 * blur, FACE_KM);
    let fine_rough = ROUGH_KM * smooth_between(2.0 * blur, 4.0 * blur, ROUGH_ALONG);
    let fine_gully = GULLY * smooth_between(2.0 * blur, 4.0 * blur, GULLY_KM);
    let fine_grain = GRAIN * smooth_between(2.0 * blur, 4.0 * blur, GRAIN_KM * s);
    let reach_along = 0.5 * length(vec2<f32>(FAULT_LENGTH.y * s, blur));
    let reach_across = 0.5 * GRABEN.y + SCARP_KM + BACK_TILT.y * s + blur
        + HILL_TILT * reach_along + STEP_KM * s + ROUGH_KM + FACE_ROUGH_KM + SCARP_KM * SHARP
        + 0.5 * GRABEN.y * VARY.x + BACK_TILT.y * s * VARY.x;
    let ratio = FAULT_LENGTH.y / FAULT_LENGTH.x;
    var sum = 0.0;
    for (var i = i32(floor((along - reach_along) / cell_along));
        i <= i32(floor((along + reach_along) / cell_along)); i++) {
        for (var j = i32(floor((across - reach_across) / cell_across));
            j <= i32(floor((across + reach_across) / cell_across)); j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            for (var n = 0u; n < HILLS; n++) {
                let key = side * 64u + n * 16u;
                let middle = (f32(i) + unit(hash(vec3<u32>(at, key), seed))) * cell_along;
                let t = along - middle;
                // A fault is at most `reach_along` long on each side.
                if abs(t) >= reach_along * 1.001 {
                    continue;
                }
                let place = (f32(j) + unit(hash(vec3<u32>(at, key + 1u), seed))) * cell_across;
                // The faces of the fault are zero past these distances across.
                let kind = unit(hash(vec3<u32>(at, key + 7u), seed));
                let tilt = HILL_TILT * (2.0 * unit(hash(vec3<u32>(at, key + 6u), seed)) - 1.0);
                let back_base = ridge_mix(BACK_TILT.x, BACK_TILT.y, unit(hash(vec3<u32>(at, key + 5u), seed))) * s;
                let back_most = back_base * (1.0 + VARY.x);
                let loose = STEP_KM * s + ROUGH_KM + FACE_ROUGH_KM + blur + 1e-3;
                let y_mid = across - place - tilt * t;
                var y_low = -SCARP_KM * (1.0 + SHARP) - loose;
                var y_high = back_most + loose;
                if kind < GRABENS {
                    y_high += 0.5 * ridge_mix(GRABEN.x, GRABEN.y, kind / GRABENS) * (1.0 + VARY.x);
                    y_low = -y_high;
                } else if kind >= GRABENS + INWARD * (1.0 - GRABENS) {
                    let low = -y_high;
                    y_high = -y_low;
                    y_low = low;
                }
                if y_mid <= y_low || y_mid >= y_high {
                    continue;
                }
                let shown = smooth_between(
                    -SHOW_SOFT,
                    SHOW_SOFT,
                    area.y - unit(hash(vec3<u32>(at, key + 8u), seed)),
                );
                if shown <= 0.0 {
                    continue;
                }
                let longer = max(
                    unit(hash(vec3<u32>(at, key + 2u), seed)),
                    unit(hash(vec3<u32>(at, key + 3u), seed)),
                );
                let fault_length = FAULT_LENGTH.x * s * pow_precise(ratio, longer);
                let long = length(vec2<f32>(fault_length, blur));
                let q = 2.0 * t / long;
                if abs(q) >= 1.0 {
                    continue;
                }
                let tall = THROW_MIN + (1.0 - THROW_MIN)
                    * min(-ln_precise(1.0 - unit(hash(vec3<u32>(at, key + 4u), seed))), THROW_MAX);
                let fault = hash(vec3<u32>(at, key + 9u), seed);
                let z = t / (LINK_KM * s) + unit(hash(vec3<u32>(at, key + 10u), seed));
                let zk = floor(z);
                let rest = z - zk;
                let k = i32(zk);
                let vary = 1.0
                    + VARY.x * noise1(t / (VARY_KM.x * s), fault, 3u, seed).x
                    + fine_noise(fine_vary, t / (VARY_KM.y * s), fault, 4u, seed);
                let units = area.x * tall * (fault_length / long) * (1.0 - q * q) * vary;
                let back = back_base
                    * (1.0 + VARY.x * noise1(t / (VARY_KM.x * s), fault, 5u, seed).x);
                let scarp = SCARP_KM * (1.0 + fine_noise(SHARP * fine_face, t / FACE_KM, fault, 6u, seed));
                let rough = fine_noise(fine_rough, t / ROUGH_ALONG, fault, 2u, seed)
                    + fine_noise(FACE_ROUGH_KM * fine_face, t / FACE_KM, fault, 7u, seed);
                let y0 = across - place - tilt * t - rough;
                let gully = fine_noise(fine_gully, t / GULLY_KM, fault, 8u, seed);
                let half_gap = 0.5 * ridge_mix(GRABEN.x, GRABEN.y, kind / GRABENS)
                    * (1.0 + VARY.x * noise1(t / (VARY_KM.x * s), fault, 9u, seed).x);
                var shape = 0.0;
                for (var m = 0; m < 3; m++) {
                    let link = ridge_link(base, fault, k + m - 1, rest + 1.0 - f32(m));
                    if link.x <= 0.0 {
                        continue;
                    }
                    let y = y0 - STEP_KM * s * link.y;
                    var one = 0.0;
                    if kind < GRABENS {
                        one = ridge_face(y - half_gap, scarp, back, blur, gully)
                            + ridge_face(-y - half_gap, scarp, back, blur, gully);
                    } else if kind < GRABENS + INWARD * (1.0 - GRABENS) {
                        one = ridge_face(y, scarp, back, blur, gully);
                    } else {
                        one = ridge_face(-y, scarp, back, blur, gully);
                    }
                    shape += THROW_CAP * tanh_precise(units * link.x / THROW_CAP) * one;
                }
                sum += ridge.hill_height * shown * shape;
            }
        }
    }
    let gs = sin(GRAIN_TURN);
    let gc = cos(GRAIN_TURN);
    let grain = noise3(
        vec3<f32>(
            (along * gc - across * gs) / (GRAIN_KM * s),
            (along * gs + across * gc) / (GRAIN_KM * s),
            f32(side),
        ),
        seed ^ SALT_GRAIN,
    );
    return sum * (1.0 + fine_grain * grain.x);
}

// `RidgePlan::texture`, with the seed `base`.
fn ridge_texture(base: u32, band_group: i32, side: u32, along_in: f32, across_in: f32, scale: f32) -> f32 {
    let grow = sqrt(ridge.fit);
    let along = along_in / grow;
    let across = across_in / grow;
    let seed = base ^ SALT_GABOR ^ (bitcast<u32>(band_group) * 0x9e3779b9u);
    let s = ridge.hill_scale;
    let cell = GABOR_CELL * s;
    let x = across / cell;
    let y = along / (GABOR_ASPECT * cell);
    let ix = i32(floor(x));
    let iy = i32(floor(y));
    let texel = 2.0 * ridge.half_texel / grow;
    let corner = 8.0 * PI_4 * GABOR_WIDTH * s;
    var sum = 0.0;
    for (var i = ix - 1; i <= ix + 1; i++) {
        for (var j = iy - 1; j <= iy + 1; j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            for (var n = 0u; n < GABOR_KERNELS; n++) {
                let key = side * 64u + n * 8u;
                let dx = x - f32(i) - unit(hash(vec3<u32>(at, key), seed));
                let dy = y - f32(j) - unit(hash(vec3<u32>(at, key + 1u), seed));
                let r2 = dx * dx + dy * dy;
                if r2 >= 1.0 {
                    continue;
                }
                let octave = ridge_mix(GABOR_OCTAVES.x, GABOR_OCTAVES.y, unit(hash(vec3<u32>(at, key + 2u), seed)));
                let q = exp2(octave);
                let wavelength = corner / q;
                let keep = smooth_between(2.0 * texel, 4.0 * texel, wavelength);
                if keep <= 0.0 {
                    continue;
                }
                let weight = q / pow_precise(1.0 + q * q, 0.5 * (HURST + 1.0));
                let part = (octave - GABOR_OCTAVES.x) / (GABOR_OCTAVES.y - GABOR_OCTAVES.x);
                let stretch = ridge_mix(GABOR_STRETCH.x, GABOR_STRETCH.y, part);
                let angle = 8.0 * PI_4 * unit(hash(vec3<u32>(at, key + 3u), seed));
                let ax = dx * cell;
                let ay = dy * GABOR_ASPECT * cell;
                let phase = (ax * cos(angle) + ay * sin(angle) / stretch) / wavelength
                    + unit(hash(vec3<u32>(at, key + 4u), seed));
                let window = (1.0 - r2) * (1.0 - r2);
                sum += keep * weight * window * cos_turn(phase);
            }
        }
    }
    return sum * ridge.texture_height * scale;
}

// `RidgePlan::walls`.
fn ridge_walls(band_group: i32, side: u32, along: f32, x: f32, floor_half: f32, wall: f32) -> f32 {
    // The last fault is less than `wall` past the floor.
    if x >= floor_half + wall + MOUNT_KM + ridge.half_texel {
        return 0.0;
    }
    let seed = ridge.seed ^ SALT_WALL;
    let key = (bitcast<u32>(band_group) * 2u + side) * 8u;
    let row = wall / f32(WALL_FAULTS);
    var sum = 0.0;
    for (var n = 0; n < WALL_FAULTS; n++) {
        let fault = bitcast<u32>(n);
        let piece = ridge_mix(
            WALL_PIECE.x,
            WALL_PIECE.y,
            unit(hash(vec3<u32>(fault, 0xffffffffu, key), seed)),
        );
        let phase = unit(hash(vec3<u32>(fault, 0xffffffffu, key + 1u), seed));
        let cell = i32(floor(along / piece + phase));
        for (var j = cell - 1; j <= cell + 1; j++) {
            let at = vec2<u32>(fault, bitcast<u32>(j));
            let middle = f32(j) + 0.5 - phase
                + PIECE_JITTER * (2.0 * unit(hash(vec3<u32>(at, key + 2u), seed)) - 1.0);
            let half_len = 0.5 * (1.0 + OVERLAP * unit(hash(vec3<u32>(at, key + 3u), seed)));
            let soft_end = min(ridge.half_texel, MAX_SMOOTH * piece);
            let start = (middle - half_len) * piece;
            let end = (middle + half_len) * piece;
            if along <= start - soft_end || along >= end + soft_end {
                continue;
            }
            let q = (2.0 * along - start - end) / (end - start);
            let taper = ellipse(q, 2.0 * soft_end / (end - start));
            let fault_throw = (0.5 + unit(hash(vec3<u32>(at, key + 4u), seed))) / f32(WALL_FAULTS);
            let jitter = WALL_JITTER * (2.0 * unit(hash(vec3<u32>(at, key + 5u), seed)) - 1.0);
            let place = floor_half + row * (f32(n) + 0.5 + jitter);
            let scarp = max(fault_throw * row / DIP_TAN, 1e-3);
            sum += fault_throw * taper * block(x - place, scarp, MOUNT_KM, ridge.half_texel);
        }
    }
    return sum;
}

// `RidgePlan::lumps`.
fn ridge_lumps(band_group: i32, along: f32, across: f32, cell: f32) -> f32 {
    let seed = ridge.seed ^ SALT_LUMP;
    let a = along / cell;
    let c = across / cell;
    let ia = i32(floor(a));
    let ic = i32(floor(c));
    let key = bitcast<u32>(band_group) * 4u;
    var sum = 0.0;
    for (var i = ia - 1; i <= ia + 1; i++) {
        for (var j = ic - 1; j <= ic + 1; j++) {
            let at = vec2<u32>(bitcast<u32>(i), bitcast<u32>(j));
            let pa = f32(i) + unit(hash(vec3<u32>(at, key), seed));
            let pc = f32(j) + unit(hash(vec3<u32>(at, key + 1u), seed));
            let radius = ridge_mix(LUMP_SIZE, 1.0, unit(hash(vec3<u32>(at, key + 2u), seed)));
            let tall = unit(hash(vec3<u32>(at, key + 3u), seed));
            let da = a - pa;
            let dc = c - pc;
            sum += tall * tall * bump(sqrt(da * da + dc * dc) / radius);
        }
    }
    return sum;
}

// The numbers of a texel that `ridge_crest_segment` takes.
struct RidgeTexel {
    // The distance along the line with the bend, from the start of crest
    // cell `cell`.
    u: f32,
    cell: i32,
    across: f32,
    past2: f32,
    lift: f32,
    low: f32,
    lens: f32,
    taper: f32,
    fade: f32,
    // The noise of the swell, and the sag, of `RidgePlan::level_in`.
    swell: f32,
    sag: f32,
    // The patch noise of `RidgeNoise`.
    area: f32,
    // The fractal relief of `RidgePlan::level_in`.
    bumps: f32,
    // The band field and the piece field of `RidgeNoise`.
    band: vec3<f32>,
    piece: vec3<f32>,
}

// The age of the sea floor at a distance from the crest, as `age` in
// `RidgePlan::level_in`.
fn ridge_age(d: f32) -> f32 {
    let a = d / ridge.spread;
    return sqrt(a * a + ridge.round * ridge.round) - ridge.round;
}

// The abyssal hills and the texture of a crest segment at a texel. The
// part of the blocks of the segment that they give is
// `scale * (pond(grow * hills, fill) + grow * texture * buried)`.
struct RidgeHillCall {
    side: u32,
    along: f32,
    across: f32,
    area: vec2<f32>,
    scale: f32,
    grow: f32,
    fill: f32,
    buried: f32,
}

// The parts of a crest segment without its hills and texture, and the call
// that gives them. Outside the loop over the segments, the hills need fewer
// registers.
struct RidgeCrestPart {
    parts: vec3<f32>,
    hill: RidgeHillCall,
}

// The rise, the blocks, and the axial high of crest segment `k`, from the
// trace `lower` at its start to the trace `upper` at its end. The steps are
// those of `segment` in `RidgePlan::level_in`.
fn ridge_crest_segment(at: RidgeTexel, k: i32, lower: f32, upper: f32, overlap: vec2<f32>) -> RidgeCrestPart {
    let km = ridge.world_km;
    let v = ridge.spread;
    let level = ridge.level;
    let u = at.u;
    let across = at.across;
    let magma_seed = ridge.seed ^ SALT_MAGMA;
    let crest = ridge_crest_at(k, at.cell, u);
    let off = across - crest;
    let from_crest = sqrt(off * off + at.past2);
    let len = max(upper - lower, SHORTEST_PART * ridge.segment);
    let place = clamp((u - lower) / len, 0.0, 1.0);
    let ends = 0.5 * (1.0 + cos_turn(place));
    let tau = from_crest / v;
    let end = select(k + 1, k, place < 0.5);
    let end_crests = ridge_crests_at(end, at.cell);
    let middle = 0.5 * (end_crests.x + end_crests.y);
    let deeper_noise = noise1(
        (across - middle) / v / SEGMENT_MYR,
        bitcast<u32>(end),
        4u,
        magma_seed,
    ).x;
    let deeper = (1.0 - SEGMENT_CHANGE * (1.0 - deeper_noise)) * (1.0 + SUNK_WANDER * at.band.y);
    let sunk = ridge.segment_depth * clamp(len / ridge.segment, 0.5, 1.5)
        * level * ends * ends * deeper;
    var near = 1.0 - place;
    var next = k + 1;
    if place < 0.5 {
        near = place;
        next = k - 1;
    }
    let hook = max(1.0 - near / HOOK_PART, 0.0);
    let is_transform = ridge_transform(end);
    var fade_out = 0.0;
    var beyond = u - lower - len;
    var overlap_end = overlap.y;
    if place < 0.5 {
        beyond = lower - u;
        overlap_end = overlap.x;
    }
    var jog = 0.5 * smooth_between(-JOG * len, overlap_end, beyond);
    if is_transform {
        fade_out = smooth_between(0.0, 1.0, hook);
        jog = 0.0;
    }
    let next_shift = ridge_crest_at(next, at.cell, u);
    let valley_axis = crest + (next_shift - crest) * jog;
    let valley_off = across - valley_axis;
    let wall_off = valley_off + RAGGED_KM / km * at.piece.y;
    let from_axis = sqrt(wall_off * wall_off + at.past2) * km;
    let wider = 1.0 + WIDTH_BREAK * at.piece.x;
    let floor_half = ridge_mix(FLOOR_HALF.x, FLOOR_HALF.y, ends) * wider;
    let wall = ridge_mix(WALL_WIDTH.x, WALL_WIDTH.y, ends) * wider;
    let grow_end = floor_half + GROW * ridge.spacing + ridge.texel * km;
    let floor_grow = GROW_FLOOR
        * smooth_between(0.0, floor_half, sqrt(valley_off * valley_off + at.past2) * km);
    let grow = floor_grow
        + (1.0 - floor_grow) * smooth_between(0.5 * floor_half, grow_end, min(from_axis, from_crest * km));
    let area = patch_of(RIDGE_PATCH * at.area);
    let local = area.x * area.y;
    let flat_part = grow * (ridge.mean * local + MAGMA_MEAN * MAGMA_RELIEF * level);
    let near_axis = 1.0
        - ridge.valley_part * (1.0 - smooth_between(0.0, RISE_BEND_KM, from_crest * km));
    let from_rise = max(ridge_mix(from_axis / km, from_crest, near_axis), ridge.flat_floor)
        / at.lens;
    let top = ridge.top;
    let foot = ridge.foot;
    let w0 = clamp((foot - ridge_depth(ridge_age(from_rise))) / (foot - top), 0.0, 1.0);
    let curve = w0 * w0 * (1.0 + FOOT) / (w0 + FOOT);
    let w = pow_precise(curve, exp_precise(-SWELL * at.swell)) * (1.0 - at.sag);
    let rise = at.taper * max(w * (at.lift - at.low * flat_part) - at.low * sunk * w * (2.0 - w), 0.0);
    let band_group = ridge_group(k);
    let center = ridge_group_shift(band_group) + (crest - ridge_shift(k));
    let origin = ridge_boundary(ridge_group_start(band_group), at.cell);
    let group_along = (u - origin) * km;
    let wave = noise1(group_along / WAVE_KM, bitcast<u32>(band_group), 2u, magma_seed).x;
    let band = noise1_round(
        ((across - center) / v + WAVE_MYR * wave + BAND_WANDER_MYR * at.band.x) / MAGMA_MYR,
        bitcast<u32>(band_group),
        0u,
        magma_seed,
    );
    let rate = 1.0 + MAGMA_BAND * band.y;
    let grown = pow_precise(rate, -THROW_SPACING);
    let toward = select(1.0, -1.0, (next_shift - crest) * off > 0.0);
    let hill_side = select(0u, 1u, valley_off < 0.0);
    let hill_across_km = sqrt(valley_off * valley_off + at.past2) * km;
    let hill_at = hill_place(
        f32(at.cell) * ridge.segment_km + u * km,
        hill_across_km,
        select(hill_across_km, -hill_across_km, valley_off < 0.0),
    );
    let line_along = hill_at.x;
    let hill_across = max(hill_at.y, 0.0);
    let held = ridge.hill_mean * local * grow * grown;
    let fill = max(2.0 * SEDIMENT_RATE * tau - HILL_LOW * held, 0.0);
    let buried = ridge.hill_height / max(ridge.hill_height + fill, 1e-9);
    let blocks = -(pond(held, fill) - held)
        + grow * grown * (at.bumps * area.x * ridge_mix(1.0, BUMP_OLD, smooth_between(0.0, BUMP_MYR, tau))) * buried
        + grow * MAGMA_RELIEF * 0.5 * (1.0 + band.x);
    let valley = ridge.valley * (1.0 + VALLEY_ALONG * (2.0 * ends - 1.0));
    let down = DOWN * valley * (1.0 - VALLEY_END * fade_out) * bump(from_axis / DOWN_KM)
        * max(1.0 + VALLEY_BREAK * at.piece.z, VALLEY_LEAST);
    var inside = 0.0;
    if toward < 0.0 {
        inside = INSIDE_CORNER;
    }
    let valley_side = select(0u, 1u, wall_off < 0.0);
    let stairs = STAIR * valley * (1.0 + (inside - 1.0) * fade_out)
        * ridge_walls(band_group, valley_side, group_along, from_axis, floor_half, wall);
    let on_floor = 1.0 - smooth_between(floor_half, floor_half + 0.5 * wall, from_axis);
    let cell = max(LUMP_KM, 2.0 * LUMP_TEXELS * ridge.half_texel);
    var lumps = 0.0;
    if on_floor > 0.0 {
        lumps = ridge_lumps(band_group, group_along, valley_off * km, cell);
    }
    let gaps = noise1(group_along / AVR_PIECE_KM, bitcast<u32>(k), 9u, magma_seed).x;
    let ridge_top = smooth_between(AVR_END, 0.5, near) * smooth_between(-AVR_GAPS, AVR_GAPS, gaps);
    let axial_ridge = AVR_HEIGHT * ridge_top * bump(from_axis / AVR_KM);
    let floor_height = LUMP_HEIGHT * lumps * on_floor + axial_ridge;
    let past_walls = smooth_between(floor_half, floor_half + wall, from_axis);
    let young = BAND * valley * past_walls * bump(from_axis / ridge.band_km);
    let relief = stairs - down + young + floor_height * (1.0 - fade_out);
    let axis = level * at.low * at.taper;
    let scale = level * at.low * at.taper * at.fade;
    return RidgeCrestPart(
        vec3<f32>(rise, blocks * scale + relief * axis, ridge.high * bump(from_axis / HIGH_KM) * axis),
        RidgeHillCall(hill_side, line_along, hill_across, area, scale, grow * grown, fill, buried),
    );
}

// The level of a texel on the ridge. `old` is its level from before the
// stroke. The steps are those of `RidgePlan::level`, without the limits.
fn ridge_level(at: RidgePoint, noise: RidgeNoise, old: f32) -> f32 {
    let r = ridge.radius;
    let km = ridge.world_km;
    let v = ridge.spread;
    let level = ridge.level;
    let cell_len = ridge.segment;
    let from_line = sqrt(at.across * at.across + at.past2);
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let lens = TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper;
    let far = from_line / (r * lens);
    let hold = 1.0 - smooth_between(r, RIDGE_REACH * r, from_line);
    // `RidgePlan::bent`.
    let far_line = from_line / (RIDGE_REACH * r);
    let curve = 0.5 * (noise.slow.y - noise.slow.z);
    let along = noise.line.y * smooth_between(0.0, ALONG_FROM * r, from_line);
    let bent = at.rest + along + r * CURVE * curve * far_line * far_line
        + SEAM_KM * ridge.fit / km * noise.seam;
    let cells = floor(bent / cell_len + 0.5);
    let cell = i32(at.cell + cells);
    let u = bent - cells * cell_len;
    let across = at.across + hold * noise.line.x;
    let lift = max(ridge.crest - old, 0.0);
    let low = min(lift / (HILL_TOP * ridge.hill_height / ridge.lift * ridge.level + 1.0), 1.0);
    let fade = 1.0 - smooth_between(HILL_FADE, RIDGE_REACH, far);
    let sag = SAG * clamp(noise.slow.x, 0.0, 1.0);
    let texel_km = 2.0 * ridge.half_texel;
    let line_km = f32(cell) * ridge.segment_km + u * km;
    var bumps = 0.0;
    var total = 0.0;
    var weight = 1.0;
    for (var o = 0u; o < 4u; o++) {
        let size = BUMP_KM * ridge.fit * exp2(-f32(o));
        let turn = BUMP_TURN * f32(o);
        let s = sin_any(turn);
        let c = cos_any(turn);
        let a = line_km / (BUMP_ASPECT * size);
        let b = across * km / size;
        let place = vec3<f32>(c * a - s * b, s * a + c * b, 0.5 + f32(o));
        let keep = smooth_between(2.0 * texel_km, 4.0 * texel_km, size);
        if keep > 0.0 {
            bumps += weight * keep * noise3(place, ridge.seed ^ (SALT_BUMP + o)).x;
        }
        total += weight;
        weight *= BUMP_GAIN;
    }
    let fast = smooth_between(OFFSET_RATE.x, OFFSET_RATE.y, 2.0 * v * km);
    bumps = BUMPS * ridge_mix(1.0, BUMP_FAST, fast) * ridge.hill_height * bumps / total;
    let texel = RidgeTexel(
        u, cell, across, at.past2, lift, low, lens, taper, fade, noise.bend.z, sag, noise.area, bumps,
        noise.band,
        noise.piece,
    );
    let blend_width = ridge.blend;
    // With guides, the turn is that of the guides at each boundary, and the
    // search has one more boundary on each side.
    var turn = vec2<f32>(0.0);
    var i = 0;
    var wide = 1;
    if ridge.guide_count == 0u {
        turn = ridge_turn(across / v);
        i = cell + i32(floor((u - turn.x - ridge_oblique() * across) / cell_len));
    } else {
        i = cell + i32(floor(ridge_guide_base(u, cell, across) / cell_len));
        wide = 2;
    }
    var rise = 0.0;
    var hills = 0.0;
    var deep = 0.0;
    var above = 0.0;
    var ridges = 0.0;
    var below = 0.0;
    var before = 0.0;
    var overlap_below = 0.0;
    // One call for each segment with a weight, at most one less than the
    // boundaries of the search.
    var calls: array<RidgeHillCall, 7>;
    var count = 0u;
    for (var j = i - 1 - wide; j <= i + 2 + wide; j++) {
        var turn_j = turn;
        if ridge.guide_count > 0u {
            turn_j = ridge_guide_turn(ridge_boundary(j, cell), cell, across);
        }
        let trace = ridge_trace(j, cell, across, turn_j);
        let crests = ridge_crests_at(j, cell);
        let shift_before = crests.x;
        let shift_after = crests.y;
        let is_transform = ridge_transform(j);
        var overlap = 0.0;
        if !is_transform {
            let gap_before = ridge_boundary(j, cell) - ridge_boundary(j - 1, cell);
            let gap_after = ridge_boundary(j + 1, cell) - ridge_boundary(j, cell);
            overlap = min(
                OVERLAP_STEP * abs(shift_after - shift_before),
                OVERLAP_GAP * min(gap_before, gap_after),
            );
        }
        let off = (u - trace.x) / sqrt(trace.y * trace.y + 1.0);
        let blend = blend_width + overlap;
        let past = smooth_between(-blend, blend, u - trace.x);
        if j > i - 1 - wide {
            let weight = before - past;
            if weight > 0.0 {
                let segment = ridge_crest_segment(
                    texel,
                    j - 1,
                    below,
                    trace.x,
                    vec2<f32>(overlap_below, overlap),
                );
                let parts = segment.parts;
                rise += weight * parts.x;
                hills += weight * parts.y;
                above += weight * parts.z;
                if segment.hill.scale != 0.0 {
                    calls[count] = segment.hill;
                    calls[count].scale *= weight;
                    count++;
                }
            }
        }
        below = trace.x;
        before = past;
        overlap_below = overlap;
        let offset_km = abs(shift_after - shift_before) * km;
        // The trough and its ridge are at most `width_most` wide.
        let width_most = 0.5 * blend_width + TROUGH_KM_RANGE.y / km;
        let ragged_most = RAGGED_KM / km * abs(noise.piece.y);
        if abs(off) < (TRANSVERSE_AT + TRANSVERSE_WIDTH) * width_most * 1.001 + ragged_most {
            let fz = ridge_fracture(j, offset_km, is_transform, trace.z, noise.fracture);
            let width = 0.5 * blend_width + fz.y / km;
            let ragged = off + RAGGED_KM / km * noise.piece.y;
            let whole = smooth_between(-PIECE_EDGE, PIECE_EDGE, noise.piece.x + PIECE_KEEP);
            deep += fz.x * whole * (1.0 - smooth_between(TROUGH_FLOOR, 1.0, abs(ragged / width)));
            let ridge_at = off - fz.w * TRANSVERSE_AT * width;
            ridges += fz.z * bump(ridge_at / (TRANSVERSE_WIDTH * width));
        }
        if is_transform {
            let nodal = min(NODAL_DEPTH * offset_km, NODAL_MAX);
            let size = blend_width + NODAL_KM / km;
            let long_size = blend_width + NODAL_ALONG_KM / km;
            for (var end = 0; end < 2; end++) {
                var crest = shift_before;
                var other = shift_after;
                if end == 1 {
                    crest = shift_after;
                    other = shift_before;
                }
                // `signum` in Rust is 1 for zero.
                let toward = select(-1.0, 1.0, other - crest >= 0.0);
                let middle = crest + toward * NODAL_IN * long_size;
                let a = off / size;
                let b = (across - middle) / long_size;
                deep += nodal * bump(sqrt(a * a + b * b));
            }
        }
    }
    for (var c = 0u; c < count; c++) {
        let call = calls[c];
        let blocks = call.grow * ridge_hills(ridge.seed, 0, call.side, call.along, call.across, call.area);
        let texture = ridge_texture(ridge.seed, 0, call.side, call.along, call.across, call.area.x);
        hills += call.scale * (pond(blocks, call.fill) + call.grow * texture * call.buried);
    }
    let axis = level * low * taper;
    let room = ABOVE_CREST * ridge.valley * axis;
    let capped = soft_cap(hills + ridges * axis * fade, max(lift - rise, 0.0) + room);
    let up = min(rise + capped, lift + room) - deep * axis * fade + above;
    let change = at.flow * up;
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}

