use super::*;
use crate::rock::tile::cell_count;

/// Cells with 0 to 255 pieces.
fn cells(cell: usize) -> Vec<Vec<(u8, u16)>> {
    let mut h = 7u32;
    let mut next = move || {
        h = h.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        h >> 16
    };
    (0..cell_count(cell))
        .map(|at| {
            let count = if at == 5 { 255 } else { next() % 6 };
            let piece = |_| (next() as u8, (next() % 65_535 + 1) as u16);
            (0..count).map(piece).collect()
        })
        .collect()
}

fn write(cell: usize, cells: &[Vec<(u8, u16)>]) -> Option<Blob> {
    let mut writer = TileWriter::new(cell);
    cells.iter().for_each(|pieces| writer.push(pieces));
    writer.finish()
}

#[test]
fn a_tile_gives_back_its_cells() {
    for cell in ROCK_CELLS {
        let cells = cells(cell);
        let blob = write(cell, &cells).unwrap();
        let tile = RockTile::read(&blob, cell).unwrap();
        for (at, pieces) in cells.iter().enumerate() {
            assert!(tile.pieces(at).eq(pieces.iter().copied()), "{cell} {at}");
        }
        assert!(write(cell, &vec![Vec::new(); cells.len()]).is_none());
    }
}

#[test]
fn a_damaged_tile_gives_nothing() {
    let good = write(2, &cells(2)).unwrap();
    let refused = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut blob = good.to_vec();
        change(&mut blob);
        assert!(RockTile::read(&blob, 2).is_none());
    };
    for len in [0, 1, 5, 6, 7, good.len() / 2, good.len() - 1] {
        refused(&|blob| blob.truncate(len));
    }
    refused(&|blob| blob.push(0));
    refused(&|blob| blob[0] = 1);
    refused(&|blob| blob[1] = 4);
    refused(&|blob| blob[2..6].fill(0));
    refused(&|blob| blob[2..6].fill(255));
    refused(&|blob| blob[2] ^= 1);
    assert!(RockTile::read(&good, 1).is_none());

    let mut cells = cells(2);
    cells[9] = vec![(1, 5), (2, 0)];
    let zero = write(2, &cells).unwrap();
    assert!(RockTile::read(&zero, 2).is_none(), "a thickness of 0");
    // Each other damage gives nothing or some rock.
    for at in (6..good.len()).step_by(good.len() / 200) {
        let mut blob = good.to_vec();
        blob[at] ^= 0x55;
        RockTile::read(&blob, 2);
    }
}

#[test]
fn the_sum_of_the_counts_is_the_number_of_pieces() {
    let mut writer = TileWriter::new(4);
    writer.push(&[(1, 5)]);
    (1..cell_count(4)).for_each(|_| writer.push(&[]));
    writer.counts[0] = 2;
    assert!(RockTile::read(&writer.finish().unwrap(), 4).is_none());
}
