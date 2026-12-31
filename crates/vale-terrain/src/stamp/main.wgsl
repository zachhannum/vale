// The change of the level of a texel from one weather stamp. Each pair of
// texels that are side by side moves a whole number of levels from the higher
// texel to the lower one. The limits bound the move. The steps are those of
// `Heightmap::weather_face`.
fn weather(stamp: Stamp, at: vec2<i32>, old: f32) -> f32 {
    // The texel, then its four neighbors. One call of `amount_at` in the
    // source gives the same bits for a texel in each pass that reads it, so
    // the two texels of a pair get the same flux.
    var steps = array<vec2<i32>, 5>(
        vec2<i32>(0, 0),
        vec2<i32>(-1, 0),
        vec2<i32>(1, 0),
        vec2<i32>(0, -1),
        vec2<i32>(0, 1),
    );
    let low = f32(group.limits & 0xffffu);
    let high = f32(group.limits >> 16u);
    var own = 0.0;
    var change = 0.0;
    for (var i = 0; i < 5; i++) {
        let p = at + steps[i];
        let amount = amount_at(stamp, p);
        if i == 0 {
            own = amount;
            continue;
        }
        // A pair with a texel outside the rectangle has no weight. The
        // rectangle is inside the face.
        let weight = min(min(own, amount), 1.0);
        if weight <= 0.0 {
            continue;
        }
        let other = f32(tile_level(i32(group.face), p));
        let drop = old - other;
        let over = abs(drop) - stamp.talus;
        // The steps are those of `Limits::pair_room`.
        let held = min(old, other) >= low && max(old, other) <= high;
        if over > 0.0 && held {
            let down = max(old, other) - low;
            let up = high - min(old, other);
            let room = floor(min(down, up) * 0.25);
            change -= sign(drop) * min(floor(weight * over * 0.125), room);
        }
    }
    return change;
}

// Each kind of pass has its own entry point, named after its `StampKind`. A
// pipeline holds only the code that its entry point reaches, so an entry
// point must not reach the code of another kind.

fn texel_at(position: vec4<f32>) -> vec2<i32> {
    return vec2<i32>(floor(position.xy)) + group.origin;
}

// The level of a texel before the pass. The level after each stamp is a whole
// number, as it is in the texture between two passes.
fn level_at(at: vec2<i32>) -> f32 {
    return f32(tile_level(i32(group.face), at));
}

// The level of a texel at the start of the stroke.
fn start_at(at: vec2<i32>) -> f32 {
    return f32(tile_level_of(i32(group.face), at, tiles.levels));
}

// A copy moves each texel of the rectangle to the tiles, so a texel with no
// change returns its level.
fn texel(value: f32) -> vec4<u32> {
    return vec4<u32>(u32(value), 0u, 0u, 0u);
}

// The level after a change. A sum of the old level and a small change has too
// few digits after the point for the rounding step. The old level is a whole
// number, so the rounding of the change is enough. It rounds half up, as Rust
// `round` does for a positive number.
fn rounded(old: f32, change: f32) -> f32 {
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}

fn changed(old: f32, change: f32) -> f32 {
    return limited(old, rounded(old, change));
}

// The kinds with stamps. A stamp with no effect keeps the level.

@fragment
fn fs_raise(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, amount * stamp.strength);
    }
    return texel(value);
}

@fragment
fn fs_lower(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, -amount * stamp.strength);
    }
    return texel(value);
}

// The passes of a smooth stamp. The steps are those of `heightmap/blur.rs`.

// The node at a pixel of a target of nodes, from the first node.
fn node_at(position: vec4<f32>) -> vec2<i32> {
    return vec2<i32>(floor(position.xy));
}

fn node(at: vec2<i32>) -> f32 {
    return bitcast<f32>(textureLoad(smooth_levels, at, 0).r);
}

fn node_bits(value: f32) -> vec4<u32> {
    return vec4<u32>(bitcast<u32>(value), 0u, 0u, 0u);
}

// The same number as `FINE_STEP` in `heightmap/blur.rs`.
const FINE_STEP = 8;

// The same number as `BLOCK_STEP` in `heightmap/blur.rs`.
const BLOCK_STEP = 32;

// The number of fine nodes from one node to the next.
fn fine_count() -> i32 {
    return max(i32(group.smooth_step) / FINE_STEP, 1);
}

// The mean of the texels around a fine node. The sum holds only the
// differences from the level of the node, so it keeps its digits.
@fragment
fn fs_smooth_fine(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let count = fine_count();
    let step = i32(group.smooth_step) / count;
    let first = (group.smooth_nodes - group.smooth_taps) * count - (count - 1);
    let at = (first + node_at(position)) * step;
    let middle = level_before(at);
    var sum = 0.0;
    for (var j = 1 - step; j < step; j++) {
        var row = 0.0;
        for (var i = 1 - step; i < step; i++) {
            row += f32(step - abs(i)) * (level_before(at + vec2<i32>(i, j)) - middle);
        }
        sum += f32(step - abs(j)) * row;
    }
    return node_bits(middle + sum / f32(step * step * step * step));
}

// The sum of the differences from `middle` in a block of a chunk.
fn chunk_block_sum(chunk: texture_2d_array<u32>, p: vec2<i32>, layer: i32, middle: f32) -> f32 {
    var sum = 0.0;
    for (var j = 0; j < FINE_STEP; j++) {
        for (var i = 0; i < FINE_STEP; i++) {
            sum += f32(textureLoad(chunk, p + vec2<i32>(i, j), layer, 0).r) - middle;
        }
    }
    return sum;
}

// The same for a block that is in one tile, with one read of the table.
fn tile_block_sum(at: vec2<i32>, middle: f32) -> f32 {
    let side = i32(tiles.tile);
    let entry = textureLoad(tile_table, at / side, i32(group.face), 0).r;
    if entry == 0u {
        return (f32(tiles.base) - middle) * f32(FINE_STEP * FINE_STEP);
    }
    let place = entry - 1u;
    let tile = vec2<i32>(i32(place & 0xffu), i32((place >> 8u) & 0xffu));
    let layer = i32((place >> 16u) & 0xffu);
    let p = tile * side + at % side;
    switch place >> 24u {
        case 0u {
            return chunk_block_sum(tile_chunk_0, p, layer, middle);
        }
        case 1u {
            return chunk_block_sum(tile_chunk_1, p, layer, middle);
        }
        case 2u {
            return chunk_block_sum(tile_chunk_2, p, layer, middle);
        }
        case 3u {
            return chunk_block_sum(tile_chunk_3, p, layer, middle);
        }
        case 4u {
            return chunk_block_sum(tile_chunk_4, p, layer, middle);
        }
        case 5u {
            return chunk_block_sum(tile_chunk_5, p, layer, middle);
        }
        case 6u {
            return chunk_block_sum(tile_chunk_6, p, layer, middle);
        }
        default {
            return chunk_block_sum(tile_chunk_7, p, layer, middle);
        }
    }
}

// The mean of the block of texels that starts at a fine node.
@fragment
fn fs_smooth_block(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let count = fine_count();
    let first = (group.smooth_nodes - group.smooth_taps) * count - (count - 1);
    let at = (first + node_at(position)) * FINE_STEP;
    let middle = level_before(at);
    var sum = 0.0;
    let on_face = all(at >= vec2<i32>(0)) && all(at + FINE_STEP <= vec2<i32>(group.size));
    if on_face && all(at % i32(tiles.tile) + FINE_STEP <= vec2<i32>(i32(tiles.tile))) {
        sum = tile_block_sum(at, middle);
    } else {
        for (var j = 0; j < FINE_STEP; j++) {
            for (var i = 0; i < FINE_STEP; i++) {
                sum += level_before(at + vec2<i32>(i, j)) - middle;
            }
        }
    }
    return node_bits(middle + sum / f32(FINE_STEP * FINE_STEP));
}

// The mean of the fine nodes around a node.
@fragment
fn fs_smooth_mean(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let count = fine_count();
    let at = node_at(position) * count + count - 1;
    let middle = node(at);
    var sum = 0.0;
    for (var j = 1 - count; j < count; j++) {
        var row = 0.0;
        for (var i = 1 - count; i < count; i++) {
            row += f32(count - abs(i)) * (node(at + vec2<i32>(i, j)) - middle);
        }
        sum += f32(count - abs(j)) * (row / f32(count * count));
    }
    return node_bits(middle + sum / f32(count * count));
}

// The filter on the means.
@fragment
fn fs_smooth_blur(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = node_at(position);
    let taps = group.smooth_taps;
    let middle = node(at + taps);
    var sum = 0.0;
    var total = 0.0;
    for (var j = -taps; j <= taps; j++) {
        for (var i = -taps; i <= taps; i++) {
            let weight = exp(-0.5 * f32(i * i + j * j) / group.smooth_variance);
            sum += weight * (node(at + taps + vec2<i32>(i, j)) - middle);
            total += weight;
        }
    }
    return node_bits(middle + sum / total);
}

// The weights of the uniform cubic B-spline at a place between two nodes.
fn spline_weights(t: f32) -> vec4<f32> {
    let s = 1.0 - t;
    return vec4<f32>(
        s * s * s,
        4.0 - 6.0 * t * t + 3.0 * t * t * t,
        4.0 - 6.0 * s * s + 3.0 * s * s * s,
        t * t * t,
    ) / 6.0;
}

// The change of a smooth stamp.
fn smooth_change(at: vec2<i32>, old: f32, amount: f32) -> f32 {
    let step = i32(group.smooth_step);
    // The node of a block is at its middle. One more step keeps the place
    // positive.
    let middle = select(0, FINE_STEP - 1, step >= BLOCK_STEP);
    let place = 2 * (at + step) - middle;
    let first = place / (2 * step) - 2 - group.smooth_nodes;
    let part = vec2<f32>(place % (2 * step)) / f32(2 * step);
    let across = spline_weights(part.x);
    let down = spline_weights(part.y);
    var change = 0.0;
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            change += across[i] * down[j] * (node(first + vec2<i32>(i, j)) - old);
        }
    }
    return change * min(amount, 1.0);
}

@fragment
fn fs_smooth(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, smooth_change(at, value, amount));
    }
    return texel(value);
}

@fragment
fn fs_flatten(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, (stamp.level - value) * min(amount, 1.0));
    }
    return texel(value);
}

@fragment
fn fs_carve(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let lines = lines_at(at);
    let p = normalize(texel_dir(group.face, at));
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        let old = value;
        // With no channel near, the level stays.
        var change = 0.0;
        if lines.z > 0u {
            let rate = amount * stamp.strength;
            change = lowered(lines.x, lines.y, p, old, rate, stamp.strength) - old;
        }
        // Land does not go below sea level.
        value = max(rounded(old, change), min(old, f32(group.sea)));
        value = limited(old, value);
    }
    return texel(value);
}

@fragment
fn fs_weather(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        // The change is a whole number, and the new level is between the old
        // levels of the pair texels.
        value += weather(group.stamps[i], at, value);
    }
    return texel(value);
}

@fragment
fn fs_warp(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        value = limited(value, warp_level(group.stamps[i], at, value));
    }
    return texel(value);
}

@fragment
fn fs_ridge(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    // The distance to the river and its size. The window comes first. With
    // no river near, the size is 0.
    var river = vec2<f32>(0.0);
    let in_window = window_river_at(at);
    if in_window.z > 0.0 {
        river = in_window.xy;
    } else {
        river = river_at(at);
    }
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        // The sea floor stays. The distance is 32 times the byte of the
        // texel, and the largest byte is 255.
        var change = 0.0;
        if value >= f32(group.sea) {
            change = amount * stamp.strength * (river.x * 32.0 / 255.0);
        }
        value = changed(value, change);
    }
    return texel(value);
}

@fragment
fn fs_deposit(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    // The fill level. The window comes first.
    var fill = 0.0;
    let in_window = window_fill_at(at);
    if in_window.y > 0.0 {
        fill = in_window.x;
    } else {
        fill = fill_at(at);
    }
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        // The sea floor stays, and so does ground at or above the fill level.
        var change = 0.0;
        if value >= f32(group.sea) {
            change = max(fill - value, 0.0) * min(amount, 1.0);
        }
        value = changed(value, change);
    }
    return texel(value);
}

@fragment
fn fs_push(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        value = limited(value, push_level(group.stamps[i], at, value));
    }
    return texel(value);
}

// The change of a noise stamp.
fn noise_change(stamp: Stamp, at: vec2<i32>, old: f32, amount: f32) -> f32 {
    let p = normalize(texel_dir(group.face, at));
    let height = clamp((old - stamp.relief_base) / stamp.relief_span, 0.0, 1.0);
    let gain = 1.0 - stamp.relief + stamp.relief * height;
    let value = fractal(p, stamp);
    let size = select(stamp.lower, stamp.strength, value > 0.0);
    return amount * size * value * gain;
}

@fragment
fn fs_noise(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, noise_change(stamp, at, value, amount));
    }
    return texel(value);
}

// The change of a terrace stamp. The steps are those of `terrace_level`.
fn terrace_change(stamp: Stamp, old: f32, amount: f32) -> f32 {
    let sea = f32(group.sea);
    let step = max(stamp.level, 1.0);
    var nearest = sea + floor((old - sea) / step + 0.5) * step;
    if old < sea {
        nearest = min(nearest, sea - 1.0);
    }
    return (nearest - old) * min(amount, 1.0);
}

@fragment
fn fs_terrace(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, terrace_change(stamp, value, amount));
    }
    return texel(value);
}

// The change of a shape stamp, with the same samples and curve as
// `shape_level`. The strength is the bend.
fn shape_change(stamp: Stamp, at: vec2<i32>, old: f32, amount: f32) -> f32 {
    let r = group.reach;
    var low = old;
    var high = old;
    for (var j = -4; j <= 4; j++) {
        for (var i = -4; i <= 4; i++) {
            let level = level_before(at + vec2<i32>(i * r / 4, j * r / 4));
            low = min(low, level);
            high = max(high, level);
        }
    }
    let span = high - low;
    if span > 0.0 {
        let t = (old - low) / span;
        var curve = low + span * t / (t + stamp.strength * (1.0 - t));
        let sea = f32(group.sea);
        if old < sea {
            curve = min(curve, sea - 1.0);
        } else {
            curve = max(curve, sea);
        }
        return (curve - old) * min(amount, 1.0);
    }
    return 0.0;
}

@fragment
fn fs_shape(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, shape_change(stamp, at, value, amount));
    }
    return texel(value);
}

@fragment
fn fs_paint(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        // The texel moves toward its level at the start of the stroke plus
        // the opacity times the change to the target. The strength is the
        // opacity.
        let start = start_at(at);
        let cap = start + (stamp.level - start) * stamp.strength;
        value = changed(value, (cap - value) * min(amount, 1.0));
    }
    return texel(value);
}

// The tiles of the shore field, as in `ShoreTile`. A texel has two numbers of
// 16 bits in each part. Only a coastline pass has this buffer.
@group(0) @binding(15) var<storage, read> shore_texels: array<vec2<u32>>;

// The shore at a texel, as in `Shore`: the distance, the slope of the land,
// the slope of the sea floor, and the gap at a mouth. The distance is in
// radians and the slopes are in levels for each radian. A distance of 0 is no
// shore near the texel. The steps are those of `ShoreField::shore`.
fn shore_at(at: vec2<i32>) -> vec4<f32> {
    let table = group.inlet_tables.z;
    if table == NO_TABLE {
        return vec4<f32>(0.0);
    }
    let side = window_index[table + 4u];
    let texel = vec2<u32>(at);
    let place = texel / side - vec2<u32>(window_index[table], window_index[table + 1u]);
    let slot = window_index[table + SHORE_SLOTS + place.y * window_index[table + 2u] + place.x];
    if slot == NO_SHORE {
        return vec4<f32>(0.0);
    }
    let rest = texel % side;
    let parts = shore_texels[slot * side * side + rest.y * side + rest.x];
    let slope = 1.0 / (SLOPE_PARTS * group.texel);
    return vec4<f32>(
        (f32(parts.x & 0xffffu) - 32768.0) / SHORE_STEPS * group.shore.x,
        f32(parts.x >> 16u) * slope,
        f32(parts.y & 0xffffu) * slope,
        f32(parts.y >> 16u) / 65535.0,
    );
}

// The noise of the coastline mode, as in `coast_noise`. One loop gives the
// sum of all octaves and the sum of the first two.
fn coast_noise(at: vec3<f32>, stamp: Stamp) -> f32 {
    let size = stamp.scale;
    let warp = noise3(at / (COAST_WARP_SCALE * size), stamp.seed ^ COAST_WARP_SALT);
    let calm = noise3(at / (COAST_CALM_SCALE * size), stamp.seed ^ COAST_CALM_SALT).x;
    let rough = COAST_CALM + (1.0 - COAST_CALM) * smooth_between(-0.35, 0.25, calm);
    let p = at + warp * (COAST_WARP * size);
    // The relief of a coastline stamp is the weight of each octave.
    let gain = stamp.relief;
    var low = stamp;
    low.octaves = min(stamp.octaves, 2u);
    let broad = fractal_with(p, low, gain);
    let all = fractal_with(p, stamp, gain);
    var part = 1.0;
    if stamp.octaves > 2u {
        var last = 1.0;
        for (var i = 0u; i < stamp.octaves; i++) {
            last *= gain;
        }
        part = (1.0 - gain * gain) / (1.0 - last);
    }
    return broad * part + (all - broad * part) * rough;
}

// The level of a texel after the shore moves by `shift` radians, as in
// `coast_level`. `start` is the level at the start of the stroke.
fn coast_level(start: f32, shore: vec4<f32>, shift: f32) -> f32 {
    let old = shore.x;
    if old == 0.0 || shift == 0.0 {
        return start;
    }
    let sea = f32(group.sea);
    let new_distance = old + shift;
    let height = start - sea;
    let plain = new_distance * select(shore.z, shore.y, new_distance > 0.0);
    let near = height * (new_distance / old);
    var past = 0.0;
    var goal = plain;
    if shift > 0.0 {
        if old > 0.0 {
            past = old;
            goal = max(height, plain);
        } else if new_distance <= 0.0 {
            past = -new_distance;
            goal = near;
        }
    } else if old < 0.0 {
        past = -old;
        goal = min(height, plain);
    } else if new_distance > 0.0 {
        past = new_distance;
        goal = near;
    }
    let t = min(past / abs(shift), 1.0);
    let level = height + (goal - height) * (1.0 - t * t) * (1.0 - t * t);
    return sea + select(min(level, -1.0), max(level, 0.0), new_distance > 0.0);
}

// The level after the profile of the coast, as in `coast_profile`.
fn coast_profile(level: f32, shore: vec4<f32>, shift: f32, value: f32) -> f32 {
    let table = group.inlet_tables.z;
    if table == NO_TABLE || shore.x == 0.0 {
        return level;
    }
    let distance = shore.x + shift;
    let side = select(1u, 0u, distance > 0.0);
    let width = bitcast<f32>(window_index[table + SHORE_PROFILE + side]);
    if width <= 0.0 {
        return level;
    }
    let x = abs(distance) * (1.0 + PROFILE_NOISE * value) / width;
    if x >= 1.0 {
        return level;
    }
    let sea = f32(group.sea);
    let at = x * f32(PROFILE_PARTS);
    let i = min(u32(at), PROFILE_PARTS - 1u);
    let first = table + SHORE_PROFILE + 2u + side * (PROFILE_PARTS + 1u) + i;
    let a = bitcast<f32>(window_index[first]);
    let b = bitcast<f32>(window_index[first + 1u]);
    let old = abs(level - sea);
    var goal = a + (b - a) * (at - f32(i));
    goal += (min(goal, old) - goal) * smooth_between(PROFILE_FREE, PROFILE_FADE, x);
    let weight = 1.0 - smooth_between(PROFILE_FADE, 1.0, x);
    let height = old + (goal - old) * weight;
    return sea + select(-max(height, 1.0), height, side == 0u);
}

// The largest ratio between the slopes of the land and of the sea floor in
// `coast_step`.
const COAST_RATIO = 100.0;

// The level of a texel at `old` after a stamp takes `part` of the way to
// `goal`, as in `coast_step`.
fn coast_step(old: f32, goal: f32, shore: vec4<f32>, part: f32) -> f32 {
    let sea = f32(group.sea);
    var ratio = 1.0;
    if shore.y > 0.0 && shore.z > 0.0 {
        ratio = clamp(shore.y / shore.z, 1.0 / COAST_RATIO, COAST_RATIO);
    }
    let first = (old - sea) * select(1.0, ratio, old < sea);
    let last = (goal - sea) * select(1.0, ratio, goal < sea);
    let at = first + (last - first) * part;
    return sea + select(at, at / ratio, at < 0.0);
}

// The noise of the islands of a coast with fjords.
fn island_noise(p: vec3<f32>, stamp: Stamp, size: f32, salt: u32, octaves: u32) -> f32 {
    var noise = stamp;
    noise.scale = size * stamp.inlet_width;
    noise.seed = stamp.seed ^ salt;
    noise.octaves = octaves;
    noise.ridged = 0u;
    noise.grain = 0.0;
    return fractal_with(p, noise, COAST_GAIN);
}

// The level after the islands of a coast with fjords, as in `coast_islands`.
fn coast_islands(
    first: f32,
    shore: vec4<f32>,
    shift: f32,
    closed: f32,
    stamp: Stamp,
    p: vec3<f32>,
) -> f32 {
    if stamp.inlet != FJORD || shore.x == 0.0 {
        return first;
    }
    let distance = shore.x + shift;
    let x = abs(distance) / (ISLAND_BELT * stamp.inlet_width);
    if x >= 1.0 {
        return first;
    }
    let stretch = island_noise(p, stamp, ISLAND_PATCH_SCALE, ISLAND_PATCH_SALT, 1u);
    let islands = smooth_between(ISLAND_PATCH.x, ISLAND_PATCH.y, stretch);
    if islands <= 0.0 {
        return first;
    }
    let sea = f32(group.sea);
    var level = first;
    if distance <= 0.0 {
        let least = SKERRY_LEAST + SKERRY_FADE * x + SKERRY_PATCH * (1.0 - islands) + closed;
        let rise = island_noise(p, stamp, SKERRY_SCALE, SKERRY_SALT, SKERRY_OCTAVES) - least;
        level = max(level, sea + SKERRY_HEIGHT * stamp.inlet_depth * rise);
    }
    let line = min(
        abs(island_noise(p, stamp, STRAIT_SCALE, STRAIT_SALTS.x, STRAIT_OCTAVES)),
        abs(island_noise(p, stamp, STRAIT_SCALE, STRAIT_SALTS.y, STRAIT_OCTAVES)),
    );
    let fade = select(max(1.0 - 4.0 * x, STRAIT_SEA), (1.0 - x) * (1.0 - x), distance > 0.0);
    let wall = STRAIT_WIDTH * islands * (1.0 - x) * fade;
    let cut = (1.0 - smooth_between(0.4 * wall, wall, line)) * min(wall / STRAIT_FULL, 1.0);
    let bottom = sea - INLET_GAP * stamp.inlet_depth;
    return level - max(level - bottom, 0.0) * cut;
}

// The change of a coastline stamp. The target is that of `coast_target`, from
// the level at the start of the stroke. `lines` is the result of `lines_at`,
// `shore` is that of `shore_at`, and `p` is the direction of the texel.
fn coastline_change(
    stamp: Stamp,
    at: vec2<i32>,
    lines: vec3<u32>,
    shore: vec4<f32>,
    p: vec3<f32>,
    old: f32,
    amount: f32,
) -> f32 {
    let start = start_at(at);
    let noise = COAST_SPAN * coast_noise(p, stamp);
    let v = clamp(noise, -1.0, 1.0);
    var part = noise * pow(1.0 + abs(noise * noise * noise), -1.0 / 3.0);
    let size = select(stamp.lower, stamp.strength, part > 0.0);
    var goal: f32;
    if stamp.inlet != 0u && lines.z > 0u {
        var cut = inlet_cut(lines.x, lines.y, p, start, shore.x, stamp);
        if shore.x > 0.0 {
            let bottom = f32(group.sea) - INLET_GAP * stamp.inlet_depth;
            cut.x = min(cut.x, start - max(start - bottom, 0.0) * shore.w);
        }
        if part > 0.0 {
            part *= (1.0 - cut.y) * (1.0 - shore.w);
        }
        let level = coast_profile(coast_level(start, shore, size * part), shore, size * part, v);
        goal = min(level, max(level - (start - cut.x), cut.x));
        goal = coast_islands(goal, shore, size * part, max(cut.y, shore.w), stamp, p);
    } else {
        goal = coast_profile(coast_level(start, shore, size * part), shore, size * part, v);
        goal = coast_islands(goal, shore, size * part, 0.0, stamp, p);
    }
    return coast_step(old, goal, shore, min(amount, 1.0)) - old;
}

@fragment
fn fs_coastline(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let lines = lines_at(at);
    let shore = shore_at(at);
    let p = normalize(texel_dir(group.face, at));
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        value = changed(value, coastline_change(stamp, at, lines, shore, p, value, amount));
    }
    return texel(value);
}

// The steps are those of `LandPlan::level`.
@fragment
fn fs_land(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    let now = level_at(at);
    let start = start_at(at);
    let subtract = group.stamps[0].ridged == 1u;
    let one_side = group.sea == 0u || group.sea > 65535u;
    let keeps_side = (u32(start) >= group.sea) != subtract;
    if one_side {
        return texel(now);
    }
    let p = normalize(texel_dir(group.face, at));
    let field = land_at(p);
    if land_idle(field) {
        return texel(now);
    }
    // Far from the shore, the cells give the side.
    let near_km = ridge.segments[0].unused;
    var new_side = keeps_side || (u32(now) >= group.sea) != subtract || field.x > near_km;
    var has_bays = false;
    var bays: Bays;
    for (var i = 0u; i < group.count && !new_side && field.y <= near_km; i++) {
        let d = band_distance(group.stamps[i], p);
        if abs(d) < group.stamps[i].strength && !has_bays {
            bays = land_bays(group.stamps[i], p);
            has_bays = true;
        }
        new_side = land_inside(group.stamps[i], d, bays);
    }
    let level = limited(start, land_level(group.stamps[0], start, p, new_side, field));
    return texel(select(max(now, level), min(now, level), subtract));
}

// The constants of the outline in `heightmap/noise.rs`, with the same names.
const OUTLINE_SCALE = 1.1;
const OUTLINE_MOVE = 2.2;
const OUTLINE_MOST = 0.9;
const OUTLINE_INWARD = 0.05;
const OUTLINE_FADE = 0.65;
const OUTLINE_SALT = 0x4d1f83a7u;
const OUTLINE_LEAST = 1e-4;
const GAP_FROM = vec2<f32>(0.5, -0.08);
const GAP_SALT = 0x2b7e1516u;
const LONG_POINT = 1.0;
const FLAT_INWARD = 1.25;
const FLAT_MOST = 3.0;
const WIDTH_SCALE = 1.7;
const WIDTH_CHANGE = 0.9;
const WIDTH_SALT = 0x71c933b5u;

// The move of the outline of an uplift stamp at `p`, as in `UpliftRate::new`.
fn outline_move(stamp: Stamp, p: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    var size = OUTLINE_SCALE * stamp.radius;
    var weight = 1.0;
    for (var octave = 0u; octave < stamp.octaves; octave++) {
        let salt = OUTLINE_SALT ^ ((octave + 1u) * 0x6d2b79f5u);
        sum += weight * noise3(p / size, stamp.seed ^ salt);
        total += weight;
        size *= 0.5;
        weight *= 0.5;
    }
    let across = sum - p * dot(sum, p);
    let far = OUTLINE_MOVE * length(across) / total / OUTLINE_MOST;
    let by = OUTLINE_MOVE / total / sqrt(1.0 + far * far);
    return across * (by * stamp.irregularity * stamp.uplift_bend * stamp.radius);
}

// The part of the uplift that a gap leaves at `p`, as in `UpliftRate::new`.
fn outline_low(stamp: Stamp, p: vec3<f32>) -> f32 {
    let broken = stamp.uplift_open;
    if broken <= 0.0 {
        return 1.0;
    }
    var sum = 0.0;
    var total = 0.0;
    var size = stamp.uplift_piece * stamp.radius;
    var weight = 1.0;
    for (var octave = 0u; octave < stamp.octaves; octave++) {
        let salt = GAP_SALT ^ ((octave + 1u) * 0x6d2b79f5u);
        sum += weight * noise3(p / size, stamp.seed ^ salt).x;
        total += weight;
        size *= 0.5;
        weight *= 0.5;
    }
    let over = max(sum / total - mix(GAP_FROM.x, GAP_FROM.y, broken), 0.0);
    return 1.0 - (1.0 - stamp.uplift_floor) * smoothstep(0.0, 1.0, stamp.uplift_depth * over * over);
}

// The length of a long brush at `p` as a part of its width, as in
// `UpliftRate::new`.
fn outline_long(stamp: Stamp, p: vec3<f32>) -> f32 {
    if stamp.uplift_long <= 0.0 {
        return 1.0;
    }
    let wide = noise3(p / (WIDTH_SCALE * stamp.radius), stamp.seed ^ WIDTH_SALT).x;
    return max((1.0 + stamp.uplift_long) * exp(WIDTH_CHANGE * wide), 1.0);
}

// The effect of an irregular outline as a part of the effect of the brush
// circle, as in `UpliftRate::at`.
fn outline_part(stamp: Stamp, at: vec2<i32>, bend: vec3<f32>, long: f32) -> f32 {
    let angle = angle_at(stamp, at, vec2<f32>(0.0));
    let circle = weight_at(stamp, angle);
    if circle < OUTLINE_LEAST {
        return 0.0;
    }
    let axis = group.face / 2u;
    var center: vec3<f32>;
    center[axis] = 1.0 - 2.0 * f32(group.face % 2u);
    center[(axis + 1u) % 3u] = stamp.flat.x;
    center[(axis + 2u) % 3u] = stamp.flat.y;
    let chord = 2.0 * sin(0.5 * angle);
    let square = chord * chord - 2.0 * dot(normalize(center), bend) + dot(bend, bend);
    let inward = 1.0 - OUTLINE_INWARD * stamp.irregularity;
    let size = 1.0 / (inward * stamp.radius);
    let far = max(square, 0.0) * size * size;
    var bent = sqrt(far);
    var even = 1.0;
    if stamp.uplift_long > 0.0 || stamp.uplift_flat > 0.0 {
        let p = normalize(texel_dir(group.face, at));
        let side = dot(p + bend, stamp.grain_axis) * size;
        let across = side * side;
        if stamp.uplift_long > 0.0 {
            let along = max(far - across, 0.0);
            let wide = long * (1.0 + LONG_POINT * along);
            bent = sqrt(along + across * wide * wide);
        }
        if stamp.uplift_flat > 0.0 {
            even = 1.0 / sqrt(max(1.0 - across, 1.0 / (FLAT_MOST * FLAT_MOST)));
        }
    }
    if stamp.uplift_level != 0u {
        bent *= FLAT_INWARD;
    }
    if stamp.uplift_edge != 1.0 {
        bent = pow(bent, stamp.uplift_edge);
    }
    bent *= stamp.radius;
    let fade = 1.0 - smoothstep(OUTLINE_FADE, 1.0, angle / stamp.radius);
    return weight_at(stamp, bent) * even * fade / circle;
}

// Uplift stamps with a relief or an irregularity above 0. The steps are those
// of `UpliftRate`.
@fragment
fn fs_uplift(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    // The stamps of a stroke with one radius share the noise.
    var rough = 0.0;
    var bend = vec3<f32>(0.0);
    var low = 1.0;
    var long = 1.0;
    var rough_scale = 0.0;
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        if rough_scale != stamp.scale {
            let p = normalize(texel_dir(group.face, at));
            rough = fractal(p, stamp);
            long = outline_long(stamp, p);
            bend = outline_move(stamp, p);
            low = outline_low(stamp, p);
            rough_scale = stamp.scale;
        }
        var rate = stamp.uplift_rise * (1.0 + stamp.relief * rough);
        if stamp.uplift_plain == 0u {
            rate *= low * outline_part(stamp, at, bend, long);
        }
        value = changed(value, amount * stamp.strength * rate);
    }
    return texel(value);
}

// The kinds without stamps.

// One step of the erode brush, as `Heightmap::erode` does.
@fragment
fn fs_erode(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    // The levels stay in 0 to 65535. A texel does not go past the floor or
    // the ceiling, and a texel outside the limits stays.
    let change = drop_at(at);
    let drop = floor(max(change.x, channel_drop(at)) - change.y + 0.5);
    if drop != 0.0 {
        value = limited(value, clamp(value - drop, 0.0, 65535.0));
    }
    return texel(value);
}

// The ocean ridge of `ridge`, as `Heightmap::ridge` does.
@fragment
fn fs_ocean_ridge(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on {
        value = limited(value, ridge_level(point, ridge_noise(p), value));
    }
    return texel(value);
}

@fragment
fn fs_range(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on {
        value = limited(value, range_level(point, p, value));
    }
    return texel(value);
}

@fragment
fn fs_seamounts(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    return texel(seamounts_level(texel_at(position)));
}

// The pass lays the hills on the ground from before the stroke.
@fragment
fn fs_abyssal(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    let start = start_at(at);
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on && abyssal_keeps(point, p) {
        return texel(level_at(at));
    }
    var value = start;
    if point.on {
        value = limited(start, abyssal_level(point, p, start));
    }
    return texel(value);
}

// The stamp reads the ground from before the stroke, as a seamounts pass
// does.
@fragment
fn fs_margin(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    let value = level_at(at);
    let p = normalize(texel_dir(group.face, at));
    return texel(limited(value, margin_level(p, start_at(at), value)));
}

@fragment
fn fs_hotspot(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on {
        value = limited(value, hotspot_level(point, p, value));
    }
    return texel(value);
}

@fragment
fn fs_plateau(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    return texel(plateau_level(texel_at(position)));
}

@fragment
fn fs_trench(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    var value = level_at(at);
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on {
        value = limited(value, trench_level(point, p, value));
    }
    return texel(value);
}

// The pass lays the scarp on the ground from before the stroke.
@fragment
fn fs_scarp(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = texel_at(position);
    let start = start_at(at);
    var value = start;
    let p = normalize(texel_dir(group.face, at));
    let point = ridge_place(p);
    if point.on {
        value = limited(start, scarp_level(point, p, start));
    }
    return texel(value);
}
