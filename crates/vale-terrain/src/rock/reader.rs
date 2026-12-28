//! Reads the rock of many places, for example of the places along a line.

use super::*;

/// The open tiles of the last read. A read opens only the tiles that the
/// last read did not have, or that changed after it.
#[derive(Default)]
pub struct RockReader {
    tiles: HashMap<Key, (Blob, RockTile)>,
}

impl RockReader {
    /// The pieces at each direction, as `RockMap::pieces_at` gives them.
    pub fn pieces(&mut self, rock: &RockMap, dirs: &[V3]) -> Vec<Vec<(u8, u16)>> {
        let mut last = std::mem::take(&mut self.tiles);
        dirs.iter()
            .map(|&dir| {
                let (face, x, y) = texel_at(rock.n, dir);
                let (key, at) = rock.cell_of(face, x, y);
                let Some(blob) = rock.tiles.get(&key) else {
                    return Vec::new();
                };
                let (_, tile) = self.tiles.entry(key).or_insert_with(|| {
                    let open = last.remove(&key).filter(|(old, tile)| {
                        Arc::ptr_eq(old, blob) && tile.cells() == tile::cell_count(rock.cell)
                    });
                    open.unwrap_or_else(|| {
                        let tile = rock.read(key);
                        (blob.clone(), tile.expect("the tile is there"))
                    })
                });
                tile.pieces(at).collect()
            })
            .collect()
    }

    /// The number of the open tiles.
    pub fn open_tiles(&self) -> usize {
        self.tiles.len()
    }
}
