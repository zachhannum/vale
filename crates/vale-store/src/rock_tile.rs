//! The rock cells of one tile as a compressed blob.
//!
//! The cells are four planes of one byte for each cell, row by row: the
//! number of the list, the low byte and the high byte of the meters that are
//! gone, and the crack. The first byte of a blob is the codec. Codec 1 is a
//! deflate stream of the planes, with the difference of each number of meters
//! in the place of the number. The difference of a cell is from the cell to
//! its left, and for the first column from the cell above.

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};

use crate::RasterRock;
use crate::gpkg::{StoreError, corrupt};
use crate::tile::TILE_SIZE;

/// The bytes of one cell.
const PLANES: usize = 4;
const DELTA_DEFLATE: u8 = 1;

/// The number of cells along the side of a tile. `None`: a cell cannot have
/// this size.
fn side(cell: u32) -> Option<usize> {
    matches!(cell, 1 | 2 | 4).then(|| TILE_SIZE / cell as usize)
}

/// True if the rock has the list of each cell. A cell of the current list can
/// have the number 0.
fn has_lists(numbers: &[u8], rock: &RasterRock) -> bool {
    let mut known = [false; 256];
    known[0] = true;
    for list in &rock.lists {
        known[usize::from(list.number)] = true;
    }
    numbers.iter().all(|&number| known[usize::from(number)])
}

/// The blob of the planes of a tile. `None`: the planes are not of a tile of
/// this rock.
pub(crate) fn encode(planes: &[u8], rock: &RasterRock) -> Option<Vec<u8>> {
    let side = side(rock.cell)?;
    let cells = side * side;
    if planes.len() != PLANES * cells || !has_lists(&planes[..cells], rock) {
        return None;
    }
    let mut out = planes.to_vec();
    let gone = |i: usize| u16::from_le_bytes([planes[cells + i], planes[2 * cells + i]]);
    for i in 0..cells {
        let before = match i {
            0 => 0,
            _ if i.is_multiple_of(side) => gone(i - side),
            _ => gone(i - 1),
        };
        let [low, high] = gone(i).wrapping_sub(before).to_le_bytes();
        (out[cells + i], out[2 * cells + i]) = (low, high);
    }
    let mut encoder = DeflateEncoder::new(vec![DELTA_DEFLATE], Compression::fast());
    let blob = encoder.write_all(&out).and_then(|()| encoder.finish());
    Some(blob.expect("a write to memory"))
}

/// The planes of a blob, as `RockChanges::read` gives them. A blob that is not
/// a tile of this rock gives an error.
pub fn decode(blob: &[u8], rock: &RasterRock) -> Result<Vec<u8>, StoreError> {
    planes(blob, rock.cell)
        .filter(|planes| has_lists(&planes[..planes.len() / PLANES], rock))
        .ok_or_else(|| corrupt("the cells of a rock tile"))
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
    let mut above = 0u16;
    for (low, high) in low.chunks_mut(side).zip(high.chunks_mut(side)) {
        let mut left = above;
        for (l, h) in low.iter_mut().zip(high.iter_mut()) {
            left = u16::from_le_bytes([*l, *h]).wrapping_add(left);
            [*l, *h] = left.to_le_bytes();
        }
        above = u16::from_le_bytes([low[0], high[0]]);
    }
    Some(planes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RockLayer, RockList};

    fn rock(cell: u32) -> RasterRock {
        let list = |number| RockList {
            number,
            seed: 0,
            variation: 0.0,
            layers: vec![RockLayer {
                thickness: 0.0,
                hardness: 0.5,
            }],
        };
        RasterRock {
            cell,
            current: 1,
            lists: vec![list(1), list(255)],
        }
    }

    /// Cells with a slope of `gone`, or with no pattern.
    fn cells(cell: u32, noise: bool) -> Vec<u8> {
        let side = side(cell).unwrap();
        let mut state = 7u32;
        let mut random = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state >> 16
        };
        let mut planes = vec![0; PLANES * side * side];
        for i in 0..side * side {
            let gone = match noise {
                true => random() as u16,
                false => (3 * (i % side) + 2 * (i / side)) as u16,
            };
            let [low, high] = gone.to_le_bytes();
            let crack = if noise { random() as u8 } else { 0 };
            for (plane, byte) in [1, low, high, crack].into_iter().enumerate() {
                planes[plane * side * side + i] = byte;
            }
        }
        planes
    }

    #[test]
    fn a_rock_tile_is_the_same_after_encode_and_decode() {
        for cell in [1, 2, 4] {
            let rock = rock(cell);
            let len = cells(cell, false).len();
            assert_eq!(len, 4 * (256 / cell as usize).pow(2));
            for planes in [
                cells(cell, false),
                cells(cell, true),
                vec![0; len],
                // The most meters that a cell can hold.
                vec![255; len],
            ] {
                let blob = encode(&planes, &rock).unwrap();
                assert_eq!(decode(&blob, &rock).unwrap(), planes);
            }
        }
    }

    #[test]
    fn a_tile_with_a_list_that_the_rock_does_not_have_fails() {
        let mut planes = cells(2, false);
        planes[9] = 2;
        assert_eq!(encode(&planes, &rock(2)), None);
        let mut more = rock(2);
        more.lists[1].number = 2;
        let blob = encode(&planes, &more).unwrap();
        assert!(decode(&blob, &more).is_ok());
        assert!(decode(&blob, &rock(2)).is_err());
        planes.pop();
        assert_eq!(encode(&planes, &more), None);
    }

    #[test]
    fn a_blob_that_is_not_a_rock_tile_fails() {
        let blob = encode(&cells(2, true), &rock(2)).unwrap();
        let mut other = blob.clone();
        other[0] = 2;
        for bad in [&[][..], &[DELTA_DEFLATE], &blob[..blob.len() / 2], &other] {
            assert!(matches!(decode(bad, &rock(2)), Err(StoreError::Corrupt(_))));
        }
        // The blob is of a different cell size, or there is no such size.
        for cell in [0, 1, 3, 4, 512] {
            assert!(decode(&blob, &rock(cell)).is_err(), "{cell}");
        }
        // A stream of a different length.
        let len = PLANES * 128 * 128;
        for len in [len - 1, len + 1, 100 * len] {
            let mut encoder = DeflateEncoder::new(vec![DELTA_DEFLATE], Compression::fast());
            encoder.write_all(&vec![0; len]).unwrap();
            assert!(
                decode(&encoder.finish().unwrap(), &rock(2)).is_err(),
                "{len}"
            );
        }
    }
}
