// Fills the cache of the band edges. `TILES_WGSL`, `field.wgsl`, and
// `field_edges.wgsl` come before this file.
//
// A slot holds one tile of cells. A cell is the ground between 4 texels. The
// head of a cell gives its records: 11 bits for the first record in the block,
// 6 bits for the count, and 6 bits for the number of the first stop. A record
// has the edge value of one stop at 4 by 4 places, and the part of the change
// at the corners of the cell. The records of a block are in chunks of the
// pool.
//
// The passes run in this order: `cs_free` gives the chunks of the changed
// blocks back, `cs_open` and `cs_close` keep the count of the free chunks,
// and `cs_build` between them makes the blocks.

struct Build {
    stops: array<vec4<f32>, 9>,
    // The number of the stops, the size of a face, the number of the blocks
    // to free, and the number of the blocks to make.
    info: vec4<u32>,
    // A number that `cs_close` copies.
    serial: vec4<u32>,
}

struct Chunks {
    // The number of the free chunks. It is below 0 after a block found too
    // few.
    count: atomic<i32>,
    // The least count after a block took its chunks.
    least: atomic<i32>,
    // The number of the blocks with no chunks, and of the cells that keep
    // only a part of their stops.
    failed: atomic<u32>,
    cut: atomic<u32>,
    serial: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    ids: array<u32>,
}

@group(0) @binding(0) var<uniform> build: Build;
// The slot times 64 plus the block, the level plus 256 times the face, and
// the first cell of the block. The blocks to make come after the blocks to
// free.
@group(0) @binding(1) var<storage, read> jobs: array<vec4<u32>>;
@group(3) @binding(0) var<storage, read_write> heads: array<u32>;
@group(3) @binding(1) var<storage, read_write> pool: array<u32>;
@group(3) @binding(2) var<storage, read_write> chunks: Chunks;

const MOST_STOPS: u32 = 36u;
const MOST_RECORDS: u32 = CACHE_CHUNK * CACHE_CHUNKS;

fn band_stop_count() -> i32 {
    return i32(build.info.x);
}

fn band_stop(i: i32) -> f32 {
    return build.stops[i / 4][i % 4];
}

// The strength of the edges comes from the draw.
fn band_texel_points() -> f32 {
    return 2.0;
}

fn chunk_place(place: u32) -> u32 {
    return (place / 64u) * CACHE_SLOT + CACHE_HEADS + (place % 64u) * CACHE_CHUNKS;
}

@compute @workgroup_size(16)
fn cs_free(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) i: u32,
) {
    let job = group.y * CACHE_ROW + group.x;
    if job >= build.info.z {
        return;
    }
    let at = chunk_place(jobs[job].x) + i;
    let id = heads[at];
    if id != 0u {
        heads[at] = 0u;
        let place = atomicAdd(&chunks.count, 1);
        chunks.ids[u32(place)] = id;
    }
}

@compute @workgroup_size(1)
fn cs_open() {
    atomicStore(&chunks.least, atomicLoad(&chunks.count));
}

@compute @workgroup_size(1)
fn cs_close() {
    atomicStore(&chunks.count, atomicLoad(&chunks.least));
    chunks.serial = build.serial.x;
}

// The records of the cell of an invocation.
var<private> made: array<vec4<u32>, 36>;
var<private> made_parts: array<u32, 36>;
// The mean height of the middle texels of the cell.
var<private> cell_middle: f32;

// Finds the records of a cell. Returns the first stop and the count.
fn find(face: i32, cell: vec2<i32>, m: i32, level: u32) -> vec2<u32> {
    let none = vec2<u32>(0u);
    let i = cell - 2;
    var near: Rows;
    if all(i >= vec2<i32>(0)) && all(i + 3 < vec2<i32>(m)) {
        near = face_rows(face, i, level);
    } else {
        near = edge_rows(face, i, m, level);
    }
    let stops = edge_stops_in(near, band_stop_count());
    if stops.x >= stops.y {
        return none;
    }
    let count = min(u32(stops.y - stops.x), MOST_STOPS);
    var rough = false;
    for (var c = 0; c < 16 && !rough; c++) {
        let t = vec2<f32>(f32(c % 4), f32(c / 4)) / 3.0;
        let shape = edge_shape(near, edge_weights(t), t, vec2<f32>(cell) - 1.0 + t, m);
        rough = shape.rough > 0.0;
    }
    if !rough {
        return none;
    }
    let base = near.r1.y;
    cell_middle = 0.25 * (near.r1.y + near.r1.z + near.r2.y + near.r2.z);
    let texels = edge_texels(face, cell - 4, m, level, base);
    var used = 0u;
    for (var k = 0u; k < count; k++) {
        made[k] = vec4<u32>(0u);
        made_parts[k] = 0u;
    }
    for (var c = 0; c < 16; c++) {
        let t = vec2<f32>(f32(c % 4), f32(c / 4)) / 3.0;
        let w = edge_weights(t);
        let shape = edge_shape(near, w, t, vec2<f32>(cell) - 1.0 + t, m);
        let sums = edge_sums(texels, t);
        let bits = 8u * u32(c % 4);
        // The number of the corner, or 4 for a place that is not a corner.
        var corner = 4u;
        if c % 3 == 0 && c != 6 && c != 9 {
            corner = u32(c % 4) / 3u + 2u * (u32(c / 4) / 3u);
        }
        for (var k = 0u; k < count; k++) {
            let limit = band_stop(stops.x + i32(k)) - base;
            let one = stop_edge(texels, sums, w, shape, limit);
            let value = u32(i32(round(clamp(one.value.x, -1.0, 1.0) * 127.0))) & 255u;
            made[k][c / 4] |= value << bits;
            if corner < 4u {
                let part = u32(round(clamp(one.part, 0.0, 1.0) * 255.0));
                made_parts[k] |= part << (8u * corner);
                used |= part;
            }
        }
    }
    if used == 0u {
        return none;
    }
    return vec2<u32>(u32(stops.x), count);
}

var<workgroup> cell_counts: array<u32, 64>;
var<workgroup> cell_starts: array<u32, 64>;
var<workgroup> cap: u32;
var<workgroup> taken: array<u32, 16>;
var<workgroup> fits: u32;

// Counts the records of the block and takes its chunks.
fn take_chunks(place: u32) {
    var most = MOST_STOPS;
    var total = 0u;
    // Each cell of a full block keeps at most the same number of stops.
    loop {
        total = 0u;
        for (var i = 0u; i < 64u; i++) {
            cell_starts[i] = total;
            total += min(cell_counts[i], most);
        }
        if total <= MOST_RECORDS || most <= 1u {
            break;
        }
        most -= 1u;
    }
    cap = most;
    let need = (total + CACHE_CHUNK - 1u) / CACHE_CHUNK;
    fits = 1u;
    if need > 0u {
        // After one block finds too few, the count stays below 0, and each
        // block after it fails too.
        let old = atomicSub(&chunks.count, i32(need));
        if old < i32(need) {
            fits = 0u;
            atomicAdd(&chunks.failed, 1u);
        } else {
            atomicMin(&chunks.least, old - i32(need));
            for (var i = 0u; i < need; i++) {
                taken[i] = chunks.ids[u32(old) - 1u - i];
                heads[place + i] = taken[i];
            }
        }
    }
}

@compute @workgroup_size(8, 8)
fn cs_build(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) i: u32,
) {
    let index = group.y * CACHE_ROW + group.x;
    let on = index < build.info.w;
    var job = vec4<u32>(0u);
    if on {
        job = jobs[build.info.z + index];
    }
    let level = job.y & 255u;
    let m = i32(max(1u, build.info.y >> level));
    let cell = vec2<i32>(job.zw + local.xy);
    var found = vec2<u32>(0u);
    if on && all(cell <= vec2<i32>(m)) {
        found = find(i32(job.y >> 8u), cell, m, level);
    }
    cell_counts[i] = found.y;
    workgroupBarrier();
    if i == 0u && on {
        take_chunks(chunk_place(job.x));
    }
    workgroupBarrier();
    if !on {
        return;
    }
    let count = min(found.y, cap);
    let place = (job.x / 64u) * CACHE_SLOT + (job.x % 64u) * 64u + i;
    if count == 0u || fits == 0u {
        heads[place] = 0u;
        return;
    }
    // The stops nearest to the middle of the cell.
    var skip = 0u;
    if count < found.y {
        atomicAdd(&chunks.cut, 1u);
        let middle = cell_middle;
        let below = stops_up_to(middle, band_stop_count()) - i32(found.x);
        skip = u32(clamp(below - i32(count / 2u), 0, i32(found.y - count)));
    }
    let start = cell_starts[i];
    for (var k = 0u; k < count; k++) {
        let record = start + k;
        let at = (taken[record / CACHE_CHUNK] - 1u) * CACHE_CHUNK_VECTORS * 4u;
        let r = record % CACHE_CHUNK;
        let v = made[skip + k];
        pool[at + r * 4u] = v.x;
        pool[at + r * 4u + 1u] = v.y;
        pool[at + r * 4u + 2u] = v.z;
        pool[at + r * 4u + 3u] = v.w;
        pool[at + CACHE_CHUNK * 4u + r] = made_parts[skip + k];
    }
    heads[place] = start | (count << 11u) | ((found.x + skip) << 17u);
}
