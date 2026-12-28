//! The compressed cells of one tile.
//!
//! Byte 0 is `CODEC`, byte 1 is the side of a cell in texels, and bytes 2 to 5
//! are the number of pieces. A deflate stream follows. It has the number of
//! pieces of each cell, row by row, then the types, the low bytes of the
//! thicknesses, and the high bytes. The pieces are in the order of the cells,
//! from the top down. A cell past the face edge has no pieces.

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};

use super::*;

const CODEC: u8 = 2;
const HEADER: usize = 6;

/// The number of cells in a tile.
pub(super) fn cell_count(cell: usize) -> usize {
    (TILE_SIZE / cell).pow(2)
}

/// The number of pieces in the header. `None`: the header is wrong for cells
/// of `cell` texels.
pub(super) fn piece_count(blob: &[u8], cell: usize) -> Option<usize> {
    let (header, stream) = blob.split_first_chunk::<HEADER>()?;
    let [codec, side, count @ ..] = *header;
    let count = u32::from_le_bytes(count) as usize;
    let valid = !stream.is_empty()
        && codec == CODEC
        && usize::from(side) == cell
        && (1..=usize::from(u8::MAX) * cell_count(cell)).contains(&count);
    valid.then_some(count)
}

/// The cells of one tile.
pub(super) struct RockTile {
    /// The end of the pieces of each cell.
    ends: Vec<u32>,
    pub types: Vec<u8>,
    thickness: Vec<u16>,
}

impl RockTile {
    pub fn plain(cell: usize) -> RockTile {
        RockTile {
            ends: vec![0; cell_count(cell)],
            types: Vec::new(),
            thickness: Vec::new(),
        }
    }

    /// `None`: the bytes are damaged, or their cells have another size.
    pub fn read(blob: &[u8], cell: usize) -> Option<RockTile> {
        let pieces = piece_count(blob, cell)?;
        let (stream, cells) = (&blob[HEADER..], cell_count(cell));
        let len = cells + 3 * pieces;
        // With one more byte, a stream that is too long does not end.
        let mut bytes = Vec::with_capacity(len + 1);
        let mut inflate = Decompress::new(false);
        let status = inflate.decompress_vec(stream, &mut bytes, FlushDecompress::Finish);
        let whole = matches!(status, Ok(Status::StreamEnd))
            && inflate.total_in() == stream.len() as u64
            && bytes.len() == len;
        if !whole {
            return None;
        }
        let (counts, bytes) = bytes.split_at(cells);
        let (types, bytes) = bytes.split_at(pieces);
        let (low, high) = bytes.split_at(pieces);
        let mut end = 0;
        let ends: Vec<u32> = (counts.iter())
            .map(|&count| {
                end += u32::from(count);
                end
            })
            .collect();
        let thickness: Vec<u16> = (low.iter().zip(high))
            .map(|(&low, &high)| u16::from_le_bytes([low, high]))
            .collect();
        (end as usize == pieces && !thickness.contains(&0)).then(|| RockTile {
            ends,
            types: types.to_vec(),
            thickness,
        })
    }

    /// The number of cells.
    pub fn cells(&self) -> usize {
        self.ends.len()
    }

    /// The pieces of a cell, from the top down.
    pub fn pieces(&self, at: usize) -> impl ExactSizeIterator<Item = (u8, u16)> + '_ {
        let start = if at == 0 { 0 } else { self.ends[at - 1] };
        (start as usize..self.ends[at] as usize).map(|k| (self.types[k], self.thickness[k]))
    }

    pub fn memory_bytes(&self) -> usize {
        self.ends.len() * size_of::<u32>() + self.types.len() * 3
    }
}

/// Makes the bytes of a tile from its cells in order.
pub(super) struct TileWriter {
    cell: usize,
    pub counts: Vec<u8>,
    types: Vec<u8>,
    low: Vec<u8>,
    high: Vec<u8>,
}

impl TileWriter {
    pub fn new(cell: usize) -> TileWriter {
        TileWriter {
            cell,
            counts: Vec::with_capacity(cell_count(cell)),
            types: Vec::new(),
            low: Vec::new(),
            high: Vec::new(),
        }
    }

    /// Adds the next cell.
    pub fn push(&mut self, pieces: &[(u8, u16)]) {
        self.counts.push(pieces.len() as u8);
        for &(kind, thickness) in pieces {
            let [low, high] = thickness.to_le_bytes();
            self.types.push(kind);
            self.low.push(low);
            self.high.push(high);
        }
    }

    /// `None`: no cell has pieces.
    pub fn finish(self) -> Option<Blob> {
        if self.types.is_empty() {
            return None;
        }
        let mut blob = vec![CODEC, self.cell as u8];
        blob.extend((self.types.len() as u32).to_le_bytes());
        let mut deflate = DeflateEncoder::new(blob, Compression::fast());
        for part in [self.counts, self.types, self.low, self.high] {
            deflate.write_all(&part).expect("a write to memory");
        }
        Some(deflate.finish().expect("a write to memory").into())
    }
}
