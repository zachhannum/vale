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

// The texels of a chunk for the part of a 4 by 4 block in one tile, put in
// `rows`. `p` is the place of the first texel of the block in the chunk, as
// if the tile went on past its edges. The part is the columns from
// `first.x` to before `end.x` and the rows from `first.y` to before `end.y`.
fn chunk_part(
    chunk: texture_2d_array<u32>,
    p: vec2<i32>,
    layer: i32,
    first: vec2<i32>,
    end: vec2<i32>,
    rows: array<vec4<u32>, 4>,
) -> array<vec4<u32>, 4> {
    var out = rows;
    for (var r = 0; r < 4; r++) {
        for (var c = 0; c < 4; c++) {
            let at = vec2<i32>(c, r);
            if all(at >= first) && all(at < end) {
                out[r][c] = textureLoad(chunk, p + at, layer, 0).r;
            }
        }
    }
    return out;
}

// The texels of a 4 by 4 block from `at` on that are in the tile `tile`,
// put in `rows`. `entry` is the entry of the tile in the tile table.
fn tile_part(entry: u32, tile: vec2<i32>, at: vec2<i32>, rows: array<vec4<u32>, 4>) -> array<vec4<u32>, 4> {
    let side = i32(tiles.tile);
    // The texels of the block in this tile.
    let start = tile * side - at;
    let first = max(start, vec2<i32>(0));
    let end = min(start + side, vec2<i32>(4));
    if entry == 0u {
        var out = rows;
        for (var r = 0; r < 4; r++) {
            for (var c = 0; c < 4; c++) {
                let at = vec2<i32>(c, r);
                if all(at >= first) && all(at < end) {
                    out[r][c] = tiles.base;
                }
            }
        }
        return out;
    }
    let place = entry - 1u;
    let column = i32(place & 0xffu);
    let row = i32((place >> 8u) & 0xffu);
    let layer = i32((place >> 16u) & 0xffu);
    let p = vec2<i32>(column, row) * side - start;
    switch place >> 24u {
        case 0u {
            return chunk_part(tile_chunk_0, p, layer, first, end, rows);
        }
        case 1u {
            return chunk_part(tile_chunk_1, p, layer, first, end, rows);
        }
        case 2u {
            return chunk_part(tile_chunk_2, p, layer, first, end, rows);
        }
        case 3u {
            return chunk_part(tile_chunk_3, p, layer, first, end, rows);
        }
        case 4u {
            return chunk_part(tile_chunk_4, p, layer, first, end, rows);
        }
        case 5u {
            return chunk_part(tile_chunk_5, p, layer, first, end, rows);
        }
        case 6u {
            return chunk_part(tile_chunk_6, p, layer, first, end, rows);
        }
        default {
            return chunk_part(tile_chunk_7, p, layer, first, end, rows);
        }
    }
}

// The 4 by 4 texels of a chunk from `p` on, as rows of 4 texels.
fn chunk_block(chunk: texture_2d_array<u32>, p: vec2<i32>, layer: i32) -> array<vec4<u32>, 4> {
    var rows: array<vec4<u32>, 4>;
    for (var r = 0; r < 4; r++) {
        let q = p + vec2<i32>(0, r);
        rows[r] = vec4<u32>(
            textureLoad(chunk, q, layer, 0).r,
            textureLoad(chunk, q + vec2<i32>(1, 0), layer, 0).r,
            textureLoad(chunk, q + vec2<i32>(2, 0), layer, 0).r,
            textureLoad(chunk, q + vec2<i32>(3, 0), layer, 0).r,
        );
    }
    return rows;
}

// The levels of the 4 by 4 texels of a face at pyramid level `k` from `at`
// on, as rows of 4 texels. The texels are on the face, so they are in 4
// tiles at most. Most blocks are in one tile, with one read of the tile
// table. `k` is below `tiles.levels`.
fn tile_block_of(face: i32, at: vec2<i32>, k: u32) -> array<vec4<u32>, 4> {
    let side = i32(tiles.tile);
    let low = at / side;
    let high = (at + 3) / side;
    if any(high != low) {
        return tile_parts(face, at, k);
    }
    let entry = textureLoad(tile_table, low, i32(k) * 6 + face, 0).r;
    if entry == 0u {
        let b = vec4<u32>(tiles.base);
        return array<vec4<u32>, 4>(b, b, b, b);
    }
    let place = entry - 1u;
    let column = i32(place & 0xffu);
    let row = i32((place >> 8u) & 0xffu);
    let layer = i32((place >> 16u) & 0xffu);
    let p = vec2<i32>(column, row) * side + at % side;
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

// `tile_block_of` for a block in more than one tile. Each tile takes one
// read of the tile table.
fn tile_parts(face: i32, at: vec2<i32>, k: u32) -> array<vec4<u32>, 4> {
    let side = i32(tiles.tile);
    let low = at / side;
    let span = (at + 3) / side - low + 1;
    var rows: array<vec4<u32>, 4>;
    for (var t = 0; t < span.x * span.y; t++) {
        let tile = low + vec2<i32>(t % span.x, t / span.x);
        let entry = textureLoad(tile_table, tile, i32(k) * 6 + face, 0).r;
        rows = tile_part(entry, tile, at, rows);
    }
    return rows;
}
