//! The header of the compressed rock cells of one tile.
//!
//! Byte 0 is the codec, byte 1 is the side of a cell in texels, and bytes 2
//! to 5 are the number of pieces of rock in the tile, with the low byte first.
//! The compressed pieces follow. `vale-terrain` writes and reads them.

use crate::TILE_SIZE;

const CODEC: u8 = 2;
/// The most pieces that a cell can have.
const CELL_PIECES: u32 = 255;

/// True if the blob has the header of a tile with cells of `cell` texels. The
/// check does not read the pieces.
pub(crate) fn check(blob: &[u8], cell: u32) -> bool {
    let Some((&[codec, side, ref pieces @ ..], stream)) = blob.split_first_chunk::<6>() else {
        return false;
    };
    matches!(cell, 1 | 2 | 4)
        && codec == CODEC
        && u32::from(side) == cell
        && (1..=CELL_PIECES * (TILE_SIZE as u32 / cell).pow(2))
            .contains(&u32::from_le_bytes(*pieces))
        && !stream.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(codec: u8, side: u8, pieces: u32) -> Vec<u8> {
        let mut blob = vec![codec, side];
        blob.extend(pieces.to_le_bytes());
        blob.push(0);
        blob
    }

    #[test]
    fn a_header_has_the_codec_the_cell_size_and_the_number_of_pieces() {
        for (cell, most) in [(1, 16_711_680), (2, 4_177_920), (4, 1_044_480)] {
            let side = cell as u8;
            assert!(check(&blob(2, side, 1), cell));
            assert!(check(&blob(2, side, most), cell));
            assert!(!check(&blob(2, side, 0), cell));
            assert!(!check(&blob(2, side, most + 1), cell));
            assert!(!check(&blob(1, side, 1), cell));
            assert!(!check(&blob(3, side, 1), cell));
            for other in [0, 1, 2, 3, 4, 8, 258].into_iter().filter(|&c| c != cell) {
                assert!(!check(&blob(2, side, 1), other), "{cell} as {other}");
            }
            // A header with no pieces after it, and a part of a header.
            for len in 0..7 {
                assert!(!check(&blob(2, side, 1)[..len], cell), "{len} bytes");
            }
        }
        // No tile has cells of these sizes.
        for cell in [0, 3, 8] {
            assert!(!check(&blob(2, cell as u8, 1), cell));
        }
    }
}
