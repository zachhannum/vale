// The edges of the bands from the cache, for `field.wgsl`. Put this file
// after it. `build.wgsl` fills the cache.

// The slot of each tile, plus 1. The first 16 numbers are the places of the
// tables of the levels. A 0 is a level with no table, or a tile that is not
// in the cache. It then shows the field with no edges.
@group(2) @binding(1) var<storage, read> edge_pages: array<u32>;
@group(2) @binding(2) var<storage, read> edge_heads: array<u32>;
@group(2) @binding(3) var<storage, read> edge_pool: array<vec4<u32>>;

// The weights of a cubic through the values at 0, 1/3, 2/3, and 1.
fn four_weights(t: f32) -> vec4<f32> {
    let b = 3.0 * t - 1.0;
    let c = 3.0 * t - 2.0;
    let d = t - 1.0;
    return vec4<f32>(-0.5 * b * c * d, 4.5 * t * c * d, -4.5 * t * b * d, 0.5 * t * b * c);
}

// The derivatives of `four_weights` by `t`.
fn four_slopes(t: f32) -> vec4<f32> {
    let t2 = t * t;
    return vec4<f32>(
        -13.5 * t2 + 18.0 * t - 5.5,
        40.5 * t2 - 45.0 * t + 9.0,
        -40.5 * t2 + 36.0 * t - 4.5,
        13.5 * t2 - 9.0 * t + 1.0,
    );
}

// The same as in `field_edges.wgsl`, from the cache.
fn edged(
    h: vec3<f32>,
    near: Rows,
    face: i32,
    f: vec2<f32>,
    m: i32,
    level: u32,
) -> vec3<f32> {
    let strength = edge_strength(level);
    if strength <= 0.0 || level >= 16u {
        return h;
    }
    let table = edge_pages[level];
    if table == 0u {
        return h;
    }
    let cell = vec2<u32>(clamp(vec2<i32>(floor(f)) + 1, vec2<i32>(0), vec2<i32>(m)));
    let side = u32(m) / CACHE_TILE + 1u;
    let tile = cell / CACHE_TILE;
    let slot = edge_pages[table + (u32(face) * side + tile.y) * side + tile.x];
    if slot == 0u {
        return h;
    }
    let start = (slot - 1u) * CACHE_SLOT;
    let block = (cell % CACHE_TILE) / CACHE_BLOCK;
    let at = cell % CACHE_BLOCK;
    let blocks = block.y * CACHE_BLOCK + block.x;
    let head = edge_heads[start + blocks * 64u + at.y * CACHE_BLOCK + at.x];
    if head == 0u {
        return h;
    }
    let t = f - floor(f);
    let shape = edge_shape(near, edge_weights(t), t, f, m);
    if shape.rough <= 0.0 {
        return h;
    }
    let base = near.r1.y;
    let count = band_stop_count();
    let first = head & 2047u;
    let records = (head >> 11u) & 63u;
    let stop = i32(head >> 17u);
    let wx = four_weights(t.x);
    let wy = four_weights(t.y);
    let dx = four_slopes(t.x);
    let dy = four_slopes(t.y);
    var found = edge_near();
    for (var k = 0u; k < records; k++) {
        let record = first + k;
        let chunk = edge_heads[start + CACHE_HEADS + blocks * CACHE_CHUNKS + record / CACHE_CHUNK];
        if chunk == 0u {
            break;
        }
        let place = (chunk - 1u) * CACHE_CHUNK_VECTORS;
        let i = record % CACHE_CHUNK;
        let r = edge_pool[place + i];
        let v = mat4x4<f32>(
            unpack4x8snorm(r.x), unpack4x8snorm(r.y), unpack4x8snorm(r.z), unpack4x8snorm(r.w),
        );
        let row = wx * v;
        let sided = vec3<f32>(dot(wy, row), dot(wy, dx * v), dot(dy, row));
        let parts = unpack4x8unorm(edge_pool[place + CACHE_CHUNK + i / 4u][i % 4u]);
        let sides = mix(parts.xy, parts.zw, t.y);
        let part = shape.rough * mix(sides.x, sides.y, t.x);
        let at_stop = max(1.0 - 2.0 * abs(sided.x), 0.0);
        let j = stop + i32(k);
        let value = mix(edge_even(shape, band_stop(j) - base), sided, part);
        if edge_add(&found, j, value, part, at_stop) {
            break;
        }
    }
    return edge_cross(h, found, strength, count);
}
