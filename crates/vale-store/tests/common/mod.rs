//! The rock tiles of the tests.

use std::io::Write;

use flate2::Compression;
use flate2::write::DeflateEncoder;

/// The cells of a rock tile: the number of pieces of each cell, then the
/// types, the low bytes of the thicknesses, and the high bytes. Each second
/// cell has type 1 on type 200, and the thicknesses are different for each
/// seed.
pub fn rock_cells(cell: u32, seed: u8) -> Vec<u8> {
    let cells = (256 / cell as usize).pow(2);
    let mut out: Vec<u8> = (0..cells).map(|i| 2 * (i % 2) as u8).collect();
    let thickness = |i: usize| (300 + 7 * (i % 100) as u16 + u16::from(seed)).to_le_bytes();
    out.extend((0..cells).map(|i| if i % 2 == 0 { 1 } else { 200 }));
    out.extend((0..cells).map(|i| thickness(i)[0]));
    out.extend((0..cells).map(|i| thickness(i)[1]));
    out
}

/// The compressed tile of `rock_cells`.
pub fn rock_blob(cell: u32, seed: u8) -> Vec<u8> {
    let pieces = (256 / cell).pow(2);
    let mut blob = vec![2, cell as u8];
    blob.extend(pieces.to_le_bytes());
    let mut deflate = DeflateEncoder::new(blob, Compression::fast());
    deflate.write_all(&rock_cells(cell, seed)).unwrap();
    deflate.finish().unwrap()
}
