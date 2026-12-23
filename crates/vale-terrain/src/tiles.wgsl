// The heightmap as a pool of tiles. `tiles.rs` fills the bindings.

struct Tiles {
    // The level of each texel in a tile that has no memory.
    base: u32,
    // The number of texels along one side of a tile.
    tile: u32,
    // The number of levels of the pyramid in the tiles. Level `k` has
    // `max(1, n >> k)` texels along one side of a face.
    levels: u32,
    pad: u32,
}

@group(1) @binding(0) var<uniform> tiles: Tiles;
// One texel for each tile, and one layer for each face of each level, level
// by level. Each layer has the size of level 0. 0 is a tile that has
// no memory. For the other tiles, the number minus 1 holds the place of the
// tile in the pool. From the low byte to the high byte, the place is the
// column and the row in a layer, the layer, and the chunk.
@group(1) @binding(1) var tile_table: texture_2d_array<u32>;
// The chunks of the pool. A layer of a chunk holds rows of tiles.
@group(1) @binding(2) var tile_chunk_0: texture_2d_array<u32>;
@group(1) @binding(3) var tile_chunk_1: texture_2d_array<u32>;
@group(1) @binding(4) var tile_chunk_2: texture_2d_array<u32>;
@group(1) @binding(5) var tile_chunk_3: texture_2d_array<u32>;
@group(1) @binding(6) var tile_chunk_4: texture_2d_array<u32>;
@group(1) @binding(7) var tile_chunk_5: texture_2d_array<u32>;
@group(1) @binding(8) var tile_chunk_6: texture_2d_array<u32>;
@group(1) @binding(9) var tile_chunk_7: texture_2d_array<u32>;

// The level of a texel of a face. The texel is on the face.
fn tile_level(face: i32, at: vec2<i32>) -> u32 {
    return tile_level_of(face, at, 0u);
}

// The level of a texel of a face at pyramid level `k`. The texel is on the
// face of that level, and `k` is below `tiles.levels`. A pool with a start
// set has it at `k` equal to `tiles.levels`, with the texels of level 0.
fn tile_level_of(face: i32, at: vec2<i32>, k: u32) -> u32 {
    let side = i32(tiles.tile);
    let entry = textureLoad(tile_table, at / side, i32(k) * 6 + face, 0).r;
    if entry == 0u {
        return tiles.base;
    }
    let place = entry - 1u;
    let column = i32(place & 0xffu);
    let row = i32((place >> 8u) & 0xffu);
    let layer = i32((place >> 16u) & 0xffu);
    let p = vec2<i32>(column, row) * side + at % side;
    switch place >> 24u {
        case 0u {
            return textureLoad(tile_chunk_0, p, layer, 0).r;
        }
        case 1u {
            return textureLoad(tile_chunk_1, p, layer, 0).r;
        }
        case 2u {
            return textureLoad(tile_chunk_2, p, layer, 0).r;
        }
        case 3u {
            return textureLoad(tile_chunk_3, p, layer, 0).r;
        }
        case 4u {
            return textureLoad(tile_chunk_4, p, layer, 0).r;
        }
        case 5u {
            return textureLoad(tile_chunk_5, p, layer, 0).r;
        }
        case 6u {
            return textureLoad(tile_chunk_6, p, layer, 0).r;
        }
        default {
            return textureLoad(tile_chunk_7, p, layer, 0).r;
        }
    }
}

// The level of a texel of a face from before the stroke. The start set holds
// each tile that the stroke changed, so another tile has that level now.
fn tile_start(face: i32, at: vec2<i32>) -> u32 {
    let side = i32(tiles.tile);
    let entry = textureLoad(tile_table, at / side, i32(tiles.levels) * 6 + face, 0).r;
    return tile_level_of(face, at, select(tiles.levels, 0u, entry == 0u));
}

// 4 rows of 4 texels. The rows are 4 vectors and not an array, because a
// GPU can keep an array on its stack, and Metal limits the stack of a
// fragment function.
struct TileRows {
    r0: vec4<u32>,
    r1: vec4<u32>,
    r2: vec4<u32>,
    r3: vec4<u32>,
}

// The 4 texels of a chunk from `q` on along a row.
fn chunk_row(chunk: texture_2d_array<u32>, q: vec2<i32>, layer: i32) -> vec4<u32> {
    return vec4<u32>(
        textureLoad(chunk, q, layer, 0).r,
        textureLoad(chunk, q + vec2<i32>(1, 0), layer, 0).r,
        textureLoad(chunk, q + vec2<i32>(2, 0), layer, 0).r,
        textureLoad(chunk, q + vec2<i32>(3, 0), layer, 0).r,
    );
}

// The 4 by 4 texels of a chunk from `p` on.
fn chunk_block(chunk: texture_2d_array<u32>, p: vec2<i32>, layer: i32) -> TileRows {
    return TileRows(
        chunk_row(chunk, p, layer),
        chunk_row(chunk, p + vec2<i32>(0, 1), layer),
        chunk_row(chunk, p + vec2<i32>(0, 2), layer),
        chunk_row(chunk, p + vec2<i32>(0, 3), layer),
    );
}

// The 4 by 4 texels from `at` on, read from the tile of the table entry
// `entry` as if the tile went on past its edges. `start` is the place of the
// first texel of the tile from `at`.
fn entry_block(entry: u32, start: vec2<i32>) -> TileRows {
    if entry == 0u {
        let b = vec4<u32>(tiles.base);
        return TileRows(b, b, b, b);
    }
    let side = i32(tiles.tile);
    let place = entry - 1u;
    let column = i32(place & 0xffu);
    let row = i32((place >> 8u) & 0xffu);
    let layer = i32((place >> 16u) & 0xffu);
    let p = vec2<i32>(column, row) * side - start;
    switch place >> 24u {
        case 0u {
            return chunk_block(tile_chunk_0, p, layer);
        }
        case 1u {
            return chunk_block(tile_chunk_1, p, layer);
        }
        case 2u {
            return chunk_block(tile_chunk_2, p, layer);
        }
        case 3u {
            return chunk_block(tile_chunk_3, p, layer);
        }
        case 4u {
            return chunk_block(tile_chunk_4, p, layer);
        }
        case 5u {
            return chunk_block(tile_chunk_5, p, layer);
        }
        case 6u {
            return chunk_block(tile_chunk_6, p, layer);
        }
        default {
            return chunk_block(tile_chunk_7, p, layer);
        }
    }
}

// The levels of the 4 by 4 texels of a face at pyramid level `k` from `at`
// on. The texels are on the face, so they are in 4 tiles at most. Most
// blocks are in one tile, with one read of the tile table. `k` is below
// `tiles.levels`.
fn tile_block_of(face: i32, at: vec2<i32>, k: u32) -> TileRows {
    let side = i32(tiles.tile);
    let layer = i32(k) * 6 + face;
    let low = at / side;
    let span = (at + 3) / side - low + 1;
    if all(span == vec2<i32>(1)) {
        let entry = textureLoad(tile_table, low, layer, 0).r;
        return entry_block(entry, low * side - at);
    }
    // Each tile gives the texels of the block that are in it. Its reads of
    // the other texels are past the tile, and the masks drop them.
    var rows: TileRows;
    let lanes = vec4<i32>(0, 1, 2, 3);
    for (var t = 0; t < span.x * span.y; t++) {
        let tile = low + vec2<i32>(t % span.x, t / span.x);
        let start = tile * side - at;
        let first = max(start, vec2<i32>(0));
        let end = min(start + side, vec2<i32>(4));
        let entry = textureLoad(tile_table, tile, layer, 0).r;
        let got = entry_block(entry, start);
        let columns = lanes >= vec4<i32>(first.x) & lanes < vec4<i32>(end.x);
        let in_rows = lanes >= vec4<i32>(first.y) & lanes < vec4<i32>(end.y);
        rows.r0 = select(rows.r0, got.r0, columns & vec4<bool>(in_rows.x));
        rows.r1 = select(rows.r1, got.r1, columns & vec4<bool>(in_rows.y));
        rows.r2 = select(rows.r2, got.r2, columns & vec4<bool>(in_rows.z));
        rows.r3 = select(rows.r3, got.r3, columns & vec4<bool>(in_rows.w));
    }
    return rows;
}
