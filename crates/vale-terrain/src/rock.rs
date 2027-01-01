//! The rock layers under the ground, and how fast each layer erodes.
//!
//! Each rock cell has a stack of pieces, from the ground down to 0 m. A piece
//! has a type and a thickness in whole meters. A cell with no pieces is all
//! plain rock, or it is sea.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::cube::{FACES, face_dir, face_of, unwarp, warp};
use crate::heightmap::{Heightmap, Mode, TILE_SIZE};
use crate::math::V3;
use crate::par;

mod column;
mod detail;
mod erode;
mod fold;
mod lift;
mod reader;
mod set;
mod source;
mod stroke;
mod tile;
mod tilt;

use column::Column;
pub(crate) use erode::{ErodeRock, rate};
pub(crate) use fold::{FoldPlace, LayerSet};
pub use reader::RockReader;
pub use set::{
    READY_ROCK_SETS, ROCK_LAYER_M, ROCK_SET_LAYERS, ReadyRockSet, RockLayer, RockSet, RockTypesFull,
};
use source::NEW_HARDNESS;
pub(crate) use stroke::cell_ground;
pub use stroke::{ROCK_LIFT_KM, RockRule};
use tile::{RockTile, TileWriter};
pub(crate) use tilt::{Bed, TiltPlace};

/// The sizes that a rock cell can have, in texels.
pub const ROCK_CELLS: [usize; 3] = [1, 2, 4];

/// The type of plain rock. It is not in the table of the types.
const PLAIN: u8 = 0;

/// The face, the column, and the row of a tile.
type Key = (usize, usize, usize);

/// The compressed cells of a tile, as the project file saves them.
type Blob = Arc<[u8]>;

/// The rock of a heightmap, in tiles with the texels of the tiles of the
/// heightmap. A tile of plain rock takes no memory. A copy shares the memory.
#[derive(Clone)]
pub struct RockMap {
    /// The number of texels along one side of a face.
    n: usize,
    /// The side of a cell, in texels.
    cell: usize,
    /// The hardness of each type, from 0 to 1.
    types: Arc<BTreeMap<u8, f64>>,
    tiles: Arc<HashMap<Key, Blob>>,
}

impl RockMap {
    /// Plain rock under a heightmap with `n` by `n` texels on each face.
    /// `cell` is one of `ROCK_CELLS`.
    pub fn new(n: usize, cell: usize) -> RockMap {
        let types = (1..).zip(NEW_HARDNESS).collect();
        RockMap::with_types(n, cell, types).expect("the sizes of the rock are valid")
    }

    /// Plain rock with the types of a saved copy: the number and the hardness
    /// of each. `None`: a size is wrong, a type has the number 0, or a
    /// hardness is not from 0 to 1.
    pub fn with_types(n: usize, cell: usize, types: BTreeMap<u8, f64>) -> Option<RockMap> {
        let valid = n > 0
            && ROCK_CELLS.contains(&cell)
            && !types.contains_key(&PLAIN)
            && types.values().all(|h| (0.0..=1.0).contains(h));
        valid.then(|| RockMap {
            n,
            cell,
            types: Arc::new(types),
            tiles: Arc::default(),
        })
    }

    /// Whether all the rock is plain.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// The number of texels along one side of a face.
    pub fn face_size(&self) -> usize {
        self.n
    }

    /// The side of a cell, in texels.
    pub fn cell_size(&self) -> usize {
        self.cell
    }

    /// The hardness of each type by its number.
    pub fn types(&self) -> &BTreeMap<u8, f64> {
        &self.types
    }

    /// Whether the two maps have equal sizes and equal types.
    pub fn same_header(&self, other: &RockMap) -> bool {
        (self.n, self.cell) == (other.n, other.cell)
            && (Arc::ptr_eq(&self.types, &other.types) || self.types == other.types)
    }

    /// The face, the column, and the row of each tile with a cell that is not
    /// plain, in order.
    pub fn tiles(&self) -> Vec<(usize, usize, usize)> {
        sorted(self.tiles.keys())
    }

    /// The tiles whose rock `old` does not share, in order. A tile that is
    /// only in `old` is one of them.
    pub fn changed_tiles(&self, old: &RockMap) -> Vec<(usize, usize, usize)> {
        if Arc::ptr_eq(&self.tiles, &old.tiles) {
            return Vec::new();
        }
        let gone = old.tiles.keys().filter(|key| !self.tiles.contains_key(key));
        sorted(self.own_tiles(old).map(|(key, _)| key).chain(gone))
    }

    /// The compressed cells of a tile. `None`: the rock of the tile is plain.
    pub fn tile(&self, key: (usize, usize, usize)) -> Option<Arc<[u8]>> {
        self.tiles.get(&key).cloned()
    }

    /// The memory of a tile, in bytes.
    pub fn tile_bytes(&self, key: (usize, usize, usize)) -> usize {
        self.tiles.get(&key).map_or(0, |blob| blob.len())
    }

    /// Sets the compressed cells of a tile. Returns false, and changes
    /// nothing, if the key or the header of the cells is wrong.
    pub fn load_tile(&mut self, key: (usize, usize, usize), blob: Option<Arc<[u8]>>) -> bool {
        let (face, column, row) = key;
        let side = self.n.div_ceil(TILE_SIZE);
        let valid = face < FACES
            && column < side
            && row < side
            && (blob.as_ref()).is_none_or(|blob| tile::piece_count(blob, self.cell).is_some());
        if valid {
            self.set_tiles(vec![(key, blob)]);
        }
        valid
    }

    /// The same sizes and types with plain rock.
    pub fn untouched(&self) -> RockMap {
        RockMap {
            tiles: Arc::default(),
            ..self.clone()
        }
    }

    /// The tiles of this map with the types of `header`. If the size of a
    /// cell differs, the rock is plain.
    pub(crate) fn with_header(self, header: &RockMap) -> RockMap {
        let mut new = header.untouched();
        if (self.n, self.cell) == (new.n, new.cell) {
            new.tiles = self.tiles;
        }
        new
    }

    fn set_tiles(&mut self, tiles: Vec<(Key, Option<Blob>)>) {
        if tiles.is_empty() {
            return;
        }
        let all = Arc::make_mut(&mut self.tiles);
        for (key, blob) in tiles {
            match blob {
                Some(blob) => all.insert(key, blob),
                None => all.remove(&key),
            };
        }
    }

    /// The memory of the tiles, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.tiles.values().map(|blob| blob.len()).sum()
    }

    /// Whether the two maps have the same header and share all their tiles.
    pub fn same(&self, other: &RockMap) -> bool {
        self.same_header(other)
            && (Arc::ptr_eq(&self.tiles, &other.tiles)
                || self.tiles.len() == other.tiles.len() && self.own_tiles(other).next().is_none())
    }

    /// The tiles of this map that `other` does not share.
    fn own_tiles<'a>(&'a self, other: &'a RockMap) -> impl Iterator<Item = (&'a Key, &'a Blob)> {
        (self.tiles.iter()).filter(|(key, blob)| {
            !(other.tiles.get(key)).is_some_and(|other| Arc::ptr_eq(other, blob))
        })
    }

    /// The memory of the tiles that `other` does not share, in bytes.
    fn bytes_beside(&self, other: Option<&RockMap>) -> usize {
        other.map_or(self.memory_bytes(), |other| {
            self.own_tiles(other).map(|(_, blob)| blob.len()).sum()
        })
    }

    /// The cells of a tile. `None`: the rock of the tile is plain. The rock
    /// of a damaged tile and of a type that is not in the table is plain.
    fn read(&self, key: Key) -> Option<RockTile> {
        let blob = self.tiles.get(&key)?;
        let mut tile = RockTile::read(blob, self.cell).unwrap_or_else(|| {
            tracing::warn!("the rock of tile {key:?} is damaged, and it is now plain");
            RockTile::plain(self.cell)
        });
        for kind in &mut tile.types {
            if !self.types.contains_key(kind) {
                *kind = PLAIN;
            }
        }
        Some(tile)
    }

    /// The new rock of a tile. `change` gets the number and the rock of each
    /// cell.
    fn rewritten(&self, key: Key, mut change: impl FnMut(usize, &mut Column)) -> Option<Blob> {
        let old = self.read(key);
        let mut new = TileWriter::new(self.cell);
        let mut column = Column::default();
        for at in 0..tile::cell_count(self.cell) {
            column.pieces.clear();
            if let Some(old) = &old {
                column.pieces.extend(old.pieces(at));
            }
            change(at, &mut column);
            new.push(&column.pieces);
        }
        new.finish()
    }

    /// Changes the tiles of `keys`. `change` gives the new rock of a tile, or
    /// `None` for no change. A tile with equal bytes stays shared.
    fn edit(
        &mut self,
        keys: &[Key],
        change: impl Fn(&RockMap, Key) -> Option<Option<Blob>> + Sync,
    ) {
        let map = &*self;
        let found = par::tasks(keys.len(), |k| {
            let new = change(map, keys[k])?;
            (new.as_ref() != map.tiles.get(&keys[k])).then_some((keys[k], new))
        });
        self.set_tiles(found.into_iter().flatten().collect());
    }

    /// The pieces at a direction, from the top down: the type and the
    /// thickness in meters. A place with no pieces is plain rock or sea.
    pub fn pieces_at(&self, dir: V3) -> Vec<(u8, u16)> {
        let (face, x, y) = texel_at(self.n, dir);
        let (key, at) = self.cell_of(face, x, y);
        self.read(key)
            .map_or(Vec::new(), |tile| tile.pieces(at).collect())
    }

    /// The type of the top piece of each cell of a tile, row by row, or 0 for
    /// plain rock and for the sea. `None`: the rock of the tile is plain.
    pub fn top_types(&self, key: (usize, usize, usize)) -> Option<Vec<u8>> {
        let tile = self.read(key)?;
        let top = |at| tile.pieces(at).next().map_or(PLAIN, |piece| piece.0);
        Some((0..tile::cell_count(self.cell)).map(top).collect())
    }

    /// The tile that holds a texel, and the number of its cell there.
    fn cell_of(&self, face: usize, x: usize, y: usize) -> (Key, usize) {
        let at = |x: usize| x % TILE_SIZE / self.cell;
        let key = (face, x / TILE_SIZE, y / TILE_SIZE);
        (key, at(y) * (TILE_SIZE / self.cell) + at(x))
    }
}

/// Whether the two maps have equal rock.
impl PartialEq for RockMap {
    fn eq(&self, other: &RockMap) -> bool {
        self.same_header(other) && self.tiles == other.tiles
    }
}

impl std::fmt::Debug for RockMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RockMap({} texels, cells of {}, {} types, {} tiles)",
            self.n,
            self.cell,
            self.types.len(),
            self.tiles.len()
        )
    }
}

fn sorted<'a>(keys: impl Iterator<Item = &'a Key>) -> Vec<Key> {
    let mut keys: Vec<Key> = keys.copied().collect();
    keys.sort_unstable();
    keys
}

/// Whether the rock of two heightmaps is the same, as in `RockMap::same`.
pub(crate) fn same_rock(a: Option<&RockMap>, b: Option<&RockMap>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same(b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// The memory that a step takes that holds one of the two rocks beside the
/// other, in bytes.
pub(crate) fn step_bytes(a: Option<&RockMap>, b: Option<&RockMap>) -> usize {
    let bytes = |a: Option<&RockMap>, b| a.map_or(0, |a| a.bytes_beside(b));
    bytes(a, b).max(bytes(b, a))
}

/// The face and the texel at a place on the grid of a face, which can be past
/// the face edge.
pub(crate) fn texel_past(n: usize, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
    let side = n as i64;
    if (0..side).contains(&x) && (0..side).contains(&y) {
        return (face, x as usize, y as usize);
    }
    let flat = |i: i64| flat(n, i as f64 + 0.5);
    texel_at(n, face_dir(face, flat(x), flat(y)))
}

/// The direction of the center of a texel.
pub(crate) fn texel_dir(n: usize, face: usize, x: usize, y: usize) -> V3 {
    face_dir(face, flat(n, x as f64 + 0.5), flat(n, y as f64 + 0.5))
}

/// The flat coordinate of a place in texels, which can be past the face edge.
fn flat(n: usize, texels: f64) -> f64 {
    unwarp((texels / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99))
}

/// The face and the texel of a direction.
pub(crate) fn texel_at(n: usize, dir: V3) -> (usize, usize, usize) {
    let (face, a, b) = face_of(dir);
    let index = |a: f64| (((warp(a) + 1.0) * 0.5 * n as f64) as usize).min(n - 1);
    (face, index(a), index(b))
}

#[cfg(test)]
mod tests;
