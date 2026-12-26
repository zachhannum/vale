//! The rock layers under the ground, and how fast each layer erodes.
//!
//! All the land has the layers of a list, from the ground down to 0 m. A cell
//! holds how much of the list is gone there.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::cube::{FACES, face_dir, face_of, unwarp, warp};
use crate::heightmap::{Heightmap, Mode, TILE_SIZE, TexelRect, brush_rect};
use crate::math::V3;
use crate::par;

mod detail;
mod ground;
mod list;
mod stroke;

pub use ground::RockGround;
pub(crate) use ground::RockPlace;
pub use list::{MAX_ROCK_LAYERS, MAX_VARIATION, RockLayer, RockList, Variation};
pub use stroke::RockRule;

/// The side of a block of rock, in texels.
const ROCK_BLOCK: usize = 64;

/// The sizes that a rock cell can have, in texels.
pub const ROCK_CELLS: [usize; 3] = [1, 2, 4];

/// The bytes of a rock cell.
pub const ROCK_CELL_BYTES: usize = 4;

/// The rock of one cell. The default is untouched: all the layers of the
/// current list are there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RockCell {
    /// The number of the list, from 1. 0: the current list.
    pub list: u8,
    /// How much of the list is gone from its top, in meters.
    pub gone: u16,
    /// The part of a crack, from 0 to 255.
    pub crack: u8,
}

/// The face, the column, and the row of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct RockKey {
    face: usize,
    x: usize,
    y: usize,
}

impl RockKey {
    /// The texels of the block on a face with `n` by `n` texels.
    fn rect(self, n: usize) -> TexelRect {
        let at = |block: usize| (block * ROCK_BLOCK).min(n);
        TexelRect {
            x0: at(self.x),
            y0: at(self.y),
            x1: at(self.x + 1),
            y1: at(self.y + 1),
        }
    }

    /// The first texel of a cell of the block.
    fn texel(self, at: usize, cell: usize) -> (usize, usize) {
        let side = ROCK_BLOCK / cell;
        (
            self.x * ROCK_BLOCK + at % side * cell,
            self.y * ROCK_BLOCK + at / side * cell,
        )
    }
}

/// The blocks of all faces.
fn all_keys(n: usize) -> Vec<RockKey> {
    let side = n.div_ceil(ROCK_BLOCK);
    let key = |k: usize| RockKey {
        face: k / (side * side),
        x: k % side,
        y: k / side % side,
    };
    (0..FACES * side * side).map(key).collect()
}

/// The blocks that have a texel in one of the rectangles.
fn keys_over(rects: impl Iterator<Item = (usize, TexelRect)>) -> Vec<RockKey> {
    let mut keys: Vec<RockKey> = rects
        .flat_map(|(face, r)| {
            let columns = r.x0 / ROCK_BLOCK..r.x1.div_ceil(ROCK_BLOCK);
            (r.y0 / ROCK_BLOCK..r.y1.div_ceil(ROCK_BLOCK))
                .flat_map(move |y| columns.clone().map(move |x| RockKey { face, x, y }))
        })
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The number of blocks along one side of a tile of the heightmap.
const TILE_BLOCKS: usize = TILE_SIZE / ROCK_BLOCK;

/// The column and the row of each block in a tile.
fn tile_blocks() -> impl Iterator<Item = (usize, usize)> {
    (0..TILE_BLOCKS * TILE_BLOCKS).map(|k| (k % TILE_BLOCKS, k / TILE_BLOCKS))
}

/// The tiles of blocks, in order.
fn tiles_of(keys: impl Iterator<Item = RockKey>) -> Vec<(usize, usize, usize)> {
    let mut tiles: Vec<_> = keys
        .map(|key| (key.face, key.x / TILE_BLOCKS, key.y / TILE_BLOCKS))
        .collect();
    tiles.sort_unstable();
    tiles.dedup();
    tiles
}

/// The cells of a block, in planes of bytes: the list, the low byte and the
/// high byte of `gone`, and the crack. Each plane has the cells in row order.
type Block = Arc<[u8]>;

fn read_cell(block: &[u8], at: usize) -> RockCell {
    let count = block.len() / ROCK_CELL_BYTES;
    RockCell {
        list: block[at],
        gone: u16::from_le_bytes([block[count + at], block[2 * count + at]]),
        crack: block[3 * count + at],
    }
}

/// The planes of a block. `None`: all the cells are untouched.
fn pack(cells: &[RockCell]) -> Option<Block> {
    if cells.iter().all(|cell| *cell == RockCell::default()) {
        return None;
    }
    let count = cells.len();
    let mut block = vec![0; count * ROCK_CELL_BYTES];
    for (at, cell) in cells.iter().enumerate() {
        let [low, high] = cell.gone.to_le_bytes();
        let planes = [cell.list, low, high, cell.crack];
        for (plane, byte) in planes.into_iter().enumerate() {
            block[plane * count + at] = byte;
        }
    }
    Some(block.into())
}

/// The rock of a heightmap. The rock is in blocks, and an untouched block
/// takes no memory. A copy shares the memory.
#[derive(Clone)]
pub struct RockMap {
    /// The number of texels along one side of a face.
    n: usize,
    /// The side of a cell, in texels.
    cell: usize,
    /// The number of the list of the untouched cells.
    current: u8,
    lists: Arc<BTreeMap<u8, RockList>>,
    blocks: Arc<HashMap<RockKey, Block>>,
}

impl RockMap {
    /// Untouched rock under a heightmap with `n` by `n` texels on each face.
    /// The rock has one list. `cell` is one of `ROCK_CELLS`.
    pub fn new(n: usize, cell: usize, list: RockList) -> RockMap {
        RockMap::with_lists(n, cell, 1, BTreeMap::from([(1, list)]))
            .expect("the sizes of the rock are valid")
    }

    /// Untouched rock with the lists of a saved copy, each at its number.
    /// `current` is the number of the list of the untouched cells. `None`: a
    /// size is wrong, there is no current list, or a list has the number 0.
    pub fn with_lists(
        n: usize,
        cell: usize,
        current: u8,
        lists: BTreeMap<u8, RockList>,
    ) -> Option<RockMap> {
        let valid = n > 0
            && ROCK_CELLS.contains(&cell)
            && lists.contains_key(&current)
            && !lists.contains_key(&0);
        valid.then(|| RockMap {
            n,
            cell,
            current,
            lists: Arc::new(lists),
            blocks: Arc::default(),
        })
    }

    /// Whether all the rock is untouched.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The number of texels along one side of a face.
    pub fn face_size(&self) -> usize {
        self.n
    }

    /// The side of a cell, in texels.
    pub fn cell_size(&self) -> usize {
        self.cell
    }

    /// The number of the list of the untouched cells.
    pub fn current(&self) -> u8 {
        self.current
    }

    /// The lists by number.
    pub fn lists(&self) -> &BTreeMap<u8, RockList> {
        &self.lists
    }

    /// Whether the two maps have equal sizes, lists, and current lists.
    pub fn same_header(&self, other: &RockMap) -> bool {
        (self.n, self.cell, self.current) == (other.n, other.cell, other.current)
            && (Arc::ptr_eq(&self.lists, &other.lists) || self.lists == other.lists)
    }

    /// The memory of one block, in bytes.
    fn block_bytes(cell: usize) -> usize {
        (ROCK_BLOCK / cell).pow(2) * ROCK_CELL_BYTES
    }

    /// The bytes of one tile of the project file, before compression.
    pub fn tile_len(cell: usize) -> usize {
        (TILE_SIZE / cell).pow(2) * ROCK_CELL_BYTES
    }

    fn keys(&self) -> impl Iterator<Item = RockKey> + '_ {
        self.blocks.keys().copied()
    }

    /// The face, the column, and the row of each tile with a touched cell, in
    /// order. A tile has the texels of a tile of the heightmap.
    pub fn tiles(&self) -> Vec<(usize, usize, usize)> {
        tiles_of(self.keys())
    }

    /// The tiles whose rock differs from `old`, in order. A tile that is
    /// touched only in `old` is one of them. If the size of the cells
    /// differs, they are all the touched tiles of both maps.
    pub fn changed_tiles(&self, old: &RockMap) -> Vec<(usize, usize, usize)> {
        tiles_of(self.changed_blocks(old).into_iter())
    }

    /// The cells of a tile, in 4 planes of bytes: the list, the low byte and
    /// the high byte of `gone`, and the crack. Each plane has the cells in
    /// row order. `None`: the tile is untouched.
    pub fn tile_bytes(&self, face: usize, column: usize, row: usize) -> Option<Vec<u8>> {
        let side = ROCK_BLOCK / self.cell;
        let (wide, count) = (side * TILE_BLOCKS, side * side);
        let mut out = Vec::new();
        for (dx, dy) in tile_blocks() {
            let key = RockKey {
                face,
                x: column * TILE_BLOCKS + dx,
                y: row * TILE_BLOCKS + dy,
            };
            let Some(block) = self.blocks.get(&key) else {
                continue;
            };
            out.resize(RockMap::tile_len(self.cell), 0);
            for (k, cells) in block.chunks_exact(side).enumerate() {
                let (plane, y) = (k * side / count, k % side);
                let at = (plane * wide + dy * side + y) * wide + dx * side;
                out[at..at + side].copy_from_slice(cells);
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// Sets the cells of a tile from the bytes of `tile_bytes`. Returns
    /// false, and changes nothing, if the key or the length is wrong.
    pub fn load_tile(
        &mut self,
        (face, column, row): (usize, usize, usize),
        bytes: Option<&[u8]>,
    ) -> bool {
        let tiles = self.n.div_ceil(TILE_SIZE);
        let len = RockMap::tile_len(self.cell);
        if face >= FACES || column >= tiles || row >= tiles || bytes.is_some_and(|b| b.len() != len)
        {
            return false;
        }
        let side = ROCK_BLOCK / self.cell;
        let wide = side * TILE_BLOCKS;
        let blocks = self.n.div_ceil(ROCK_BLOCK);
        let new = tile_blocks().filter_map(|(dx, dy)| {
            let key = RockKey {
                face,
                x: column * TILE_BLOCKS + dx,
                y: row * TILE_BLOCKS + dy,
            };
            if key.x >= blocks || key.y >= blocks {
                return None;
            }
            let cells: Option<Vec<RockCell>> = bytes.map(|bytes| {
                (0..side * side)
                    .map(|k| read_cell(bytes, (dy * side + k / side) * wide + dx * side + k % side))
                    .collect()
            });
            Some((key, cells.and_then(|cells| pack(&cells))))
        });
        self.set_blocks(new.collect());
        true
    }

    /// The same lists and sizes with untouched cells.
    pub fn untouched(&self) -> RockMap {
        RockMap {
            blocks: Arc::default(),
            ..self.clone()
        }
    }

    /// The cells of this map with the lists of `header`. If the size of a
    /// cell differs, the cells are untouched.
    pub(crate) fn with_header(self, header: &RockMap) -> RockMap {
        let mut new = header.untouched();
        if (self.n, self.cell) == (new.n, new.cell) {
            new.blocks = self.blocks;
        }
        new
    }

    fn set_blocks(&mut self, blocks: Vec<(RockKey, Option<Block>)>) {
        if blocks.is_empty() {
            return;
        }
        let all = Arc::make_mut(&mut self.blocks);
        for (key, block) in blocks {
            match block {
                Some(block) => all.insert(key, block),
                None => all.remove(&key),
            };
        }
    }

    /// The memory of the blocks, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.blocks.len() * RockMap::block_bytes(self.cell)
    }

    /// Whether the two maps have the same header and share all their blocks.
    pub fn same(&self, other: &RockMap) -> bool {
        self.same_header(other)
            && (Arc::ptr_eq(&self.blocks, &other.blocks)
                || self.blocks.len() == other.blocks.len()
                    && self.own_blocks(other).next().is_none())
    }

    /// The blocks of this map that `other` does not share.
    fn own_blocks(&self, other: &RockMap) -> impl Iterator<Item = RockKey> {
        self.blocks.iter().filter_map(|(key, block)| {
            let shared = (other.blocks.get(key)).is_some_and(|b| Arc::ptr_eq(b, block));
            (!shared).then_some(*key)
        })
    }

    /// The blocks that differ from `old`, in order. A block that is only in
    /// `old` is one of them.
    fn changed_blocks(&self, old: &RockMap) -> Vec<RockKey> {
        if Arc::ptr_eq(&self.blocks, &old.blocks) {
            return Vec::new();
        }
        let gone = old
            .blocks
            .keys()
            .filter(|key| !self.blocks.contains_key(key));
        let mut keys: Vec<RockKey> = self.own_blocks(old).chain(gone.copied()).collect();
        keys.sort_unstable();
        keys
    }

    /// The memory of the blocks that `other` does not share, in bytes.
    fn bytes_beside(&self, other: Option<&RockMap>) -> usize {
        other.map_or(self.memory_bytes(), |other| {
            self.own_blocks(other).count() * RockMap::block_bytes(self.cell)
        })
    }

    /// Gives each cell near `center` the cell of `f`, which gets the
    /// direction of the cell and its rock. It reaches each block that has a
    /// place at most `radius` from `center`. The radius is an angle in
    /// radians.
    pub fn edit(&mut self, center: V3, radius: f64, f: impl Fn(V3, RockCell) -> RockCell + Sync) {
        let keys = if radius >= std::f64::consts::FRAC_PI_2 {
            all_keys(self.n)
        } else {
            keys_over(
                (0..FACES)
                    .filter_map(|face| Some((face, brush_rect(self.n, face, center, radius)?))),
            )
        };
        self.edit_blocks(keys, f);
    }

    /// Multiplies `gone` of each cell by `factor`.
    pub(crate) fn scale_gone(&mut self, factor: f64) {
        self.edit_blocks(self.keys().collect(), |_, cell| RockCell {
            gone: whole(f64::from(cell.gone) * factor),
            ..cell
        });
    }

    fn edit_blocks(&mut self, keys: Vec<RockKey>, f: impl Fn(V3, RockCell) -> RockCell + Sync) {
        let (n, cell) = (self.n, self.cell);
        let f = &f;
        let place = |texel: usize| {
            let middle = texel as f64 + 0.5 * cell as f64;
            unwarp((middle / n as f64).min(1.0) * 2.0 - 1.0)
        };
        self.edit_cells(keys, |key| {
            move |at, old| {
                let (x, y) = key.texel(at, cell);
                f(face_dir(key.face, place(x), place(y)), old)
            }
        });
    }

    /// Changes the cells of the blocks. `f` gives for each block a function
    /// that gets the number of a cell and its rock.
    fn edit_cells<F: Fn(usize, RockCell) -> RockCell>(
        &mut self,
        keys: Vec<RockKey>,
        f: impl Fn(RockKey) -> F + Sync,
    ) {
        let map = &*self;
        let count = (ROCK_BLOCK / self.cell).pow(2);
        let found = par::tasks(keys.len(), |k| {
            let key = keys[k];
            let block = map.blocks.get(&key);
            let f = f(key);
            let cells: Vec<RockCell> = (0..count)
                .map(|at| {
                    let old = block.map_or_else(RockCell::default, |b| read_cell(b, at));
                    map.settled(f(at, old))
                })
                .collect();
            let new = pack(&cells);
            (new.as_ref() != block).then_some((key, new))
        });
        self.set_blocks(found.into_iter().flatten().collect());
    }

    /// The form of a cell that the map stores. A cell with all the layers of
    /// the current list is untouched, and each other cell has the number of
    /// its list.
    fn settled(&self, cell: RockCell) -> RockCell {
        let list = if cell.list == 0 {
            self.current
        } else {
            cell.list
        };
        if (list, cell.gone, cell.crack) == (self.current, 0, 0) {
            return RockCell::default();
        }
        assert!(self.lists.contains_key(&list), "the list of a cell");
        RockCell { list, ..cell }
    }

    /// The cell that holds a texel.
    fn cell_of(&self, face: usize, x: usize, y: usize) -> RockCell {
        let key = RockKey {
            face,
            x: x / ROCK_BLOCK,
            y: y / ROCK_BLOCK,
        };
        let side = ROCK_BLOCK / self.cell;
        let at = |x: usize| x % ROCK_BLOCK / self.cell;
        (self.blocks.get(&key))
            .map_or_else(RockCell::default, |b| read_cell(b, at(y) * side + at(x)))
    }

    /// The cell at a direction.
    pub fn at(&self, dir: V3) -> RockCell {
        let (face, x, y) = texel_at(self.n, dir);
        self.cell_of(face, x, y)
    }
}

/// Whether the two maps have equal rock.
impl PartialEq for RockMap {
    fn eq(&self, other: &RockMap) -> bool {
        self.same_header(other) && self.blocks == other.blocks
    }
}

impl std::fmt::Debug for RockMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RockMap({} texels, cells of {}, {} lists, {} blocks)",
            self.n,
            self.cell,
            self.lists.len(),
            self.blocks.len()
        )
    }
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

/// The nearest amount in whole meters that a cell can hold as `gone`.
fn whole(meters: f64) -> u16 {
    meters.round() as u16
}

/// The face and the texel at a place on the grid of a face, which can be past
/// the face edge.
fn texel_past(n: usize, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
    let side = n as i64;
    if (0..side).contains(&x) && (0..side).contains(&y) {
        return (face, x as usize, y as usize);
    }
    let flat = |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
    texel_at(n, face_dir(face, flat(x), flat(y)))
}

/// The face and the texel of a direction.
fn texel_at(n: usize, dir: V3) -> (usize, usize, usize) {
    let (face, a, b) = face_of(dir);
    let index = |a: f64| (((warp(a) + 1.0) * 0.5 * n as f64) as usize).min(n - 1);
    (face, index(a), index(b))
}

#[cfg(test)]
mod tests;
