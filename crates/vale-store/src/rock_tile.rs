//! The rock cells of one tile as a compressed blob.
//!
//! The cells are five planes of one byte for each cell, row by row: the
//! number of the column, the low byte and the high byte of the top, the part
//! of the layers, and the crack. The first byte of a blob is the codec.
//! Codec 1 is a deflate stream of the planes, with the difference of each top
//! in the place of the top. The difference of a cell is from the cell to its
//! left, and for the first column from the cell above.

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};

use crate::gpkg::{StoreError, corrupt};
use crate::tile::TILE_SIZE;

/// The bytes of one cell.
const PLANES: usize = 5;
const DELTA_DEFLATE: u8 = 1;

/// The number of cells along the side of a tile. `None`: a cell cannot have
/// this size.
fn side(cell: u32) -> Option<usize> {
    matches!(cell, 1 | 2 | 4).then(|| TILE_SIZE / cell as usize)
}

/// The blob of the planes of a tile with cells of `cell` by `cell` texels.
pub(crate) fn encode(planes: &[u8], cell: u32) -> Vec<u8> {
    let side = side(cell).expect("the cell size");
    let cells = side * side;
    assert_eq!(planes.len(), PLANES * cells, "the size of a rock tile");
    let mut out = planes.to_vec();
    let top = |i: usize| i16::from_le_bytes([planes[cells + i], planes[2 * cells + i]]);
    for i in 0..cells {
        let before = match i {
            0 => 0,
            _ if i.is_multiple_of(side) => top(i - side),
            _ => top(i - 1),
        };
        let [low, high] = top(i).wrapping_sub(before).to_le_bytes();
        (out[cells + i], out[2 * cells + i]) = (low, high);
    }
    let mut encoder = DeflateEncoder::new(vec![DELTA_DEFLATE], Compression::fast());
    encoder
        .write_all(&out)
        .and_then(|()| encoder.finish())
        .expect("a write to memory")
}

/// The planes of a blob of a tile with cells of `cell` by `cell` texels. A
/// blob that is not such a tile gives an error.
pub fn decode(blob: &[u8], cell: u32) -> Result<Vec<u8>, StoreError> {
    planes(blob, cell).ok_or_else(|| corrupt("the cells of a rock tile"))
}

fn planes(blob: &[u8], cell: u32) -> Option<Vec<u8>> {
    let side = side(cell)?;
    let cells = side * side;
    let (&codec, stream) = blob.split_first()?;
    if codec != DELTA_DEFLATE {
        return None;
    }
    // One more byte than a tile has, so that a longer stream fails.
    let mut planes = Vec::with_capacity(PLANES * cells + 1);
    let status = Decompress::new(false)
        .decompress_vec(stream, &mut planes, FlushDecompress::Finish)
        .ok()?;
    if status != Status::StreamEnd || planes.len() != PLANES * cells {
        return None;
    }
    let (low, high) = planes[cells..3 * cells].split_at_mut(cells);
    let mut above = 0i16;
    for (low, high) in low.chunks_mut(side).zip(high.chunks_mut(side)) {
        let mut left = above;
        for (l, h) in low.iter_mut().zip(high.iter_mut()) {
            left = i16::from_le_bytes([*l, *h]).wrapping_add(left);
            [*l, *h] = left.to_le_bytes();
        }
        above = i16::from_le_bytes([low[0], high[0]]);
    }
    Some(planes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells with tops from a slope that crosses sea level, or with no
    /// pattern.
    fn cells(cell: u32, noise: bool) -> Vec<u8> {
        let side = side(cell).unwrap();
        let mut state = 7u32;
        let mut random = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state >> 16
        };
        let mut planes = vec![0; PLANES * side * side];
        for i in 0..side * side {
            let top = match noise {
                true => random() as i16,
                false => (3 * (i % side) + 2 * (i / side)) as i16 - 300,
            };
            let [low, high] = top.to_le_bytes();
            let part = if noise { random() as u8 } else { 255 };
            for (plane, byte) in [1, low, high, part, 0].into_iter().enumerate() {
                planes[plane * side * side + i] = byte;
            }
        }
        planes
    }

    #[test]
    fn a_rock_tile_is_the_same_after_encode_and_decode() {
        for cell in [1, 2, 4] {
            let len = cells(cell, false).len();
            assert_eq!(len, 5 * (256 / cell as usize).pow(2));
            for planes in [
                cells(cell, false),
                cells(cell, true),
                vec![0; len],
                vec![255; len],
            ] {
                assert_eq!(decode(&encode(&planes, cell), cell).unwrap(), planes);
            }
        }
    }

    #[test]
    fn a_blob_that_is_not_a_rock_tile_fails() {
        let blob = encode(&cells(2, true), 2);
        let mut other = blob.clone();
        other[0] = 2;
        for bad in [&[][..], &[DELTA_DEFLATE], &blob[..blob.len() / 2], &other] {
            assert!(matches!(decode(bad, 2), Err(StoreError::Corrupt(_))));
        }
        // The blob is of a different cell size, or there is no such size.
        for cell in [0, 1, 3, 4, 512] {
            assert!(decode(&blob, cell).is_err(), "{cell}");
        }
        // A stream of a different length.
        let len = PLANES * 128 * 128;
        for len in [len - 1, len + 1, 100 * len] {
            let mut encoder = DeflateEncoder::new(vec![DELTA_DEFLATE], Compression::fast());
            encoder.write_all(&vec![0; len]).unwrap();
            assert!(decode(&encoder.finish().unwrap(), 2).is_err(), "{len}");
        }
    }
}
