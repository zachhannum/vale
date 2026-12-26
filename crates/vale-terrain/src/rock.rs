//! The rock layers under the ground, and how fast each layer erodes.

use std::collections::HashMap;
use std::sync::Arc;

use crate::cube::{FACES, face_dir, face_of, unwarp, warp};
use crate::heightmap::{TILE_SIZE, brush_rect};
use crate::math::V3;
use crate::par;

/// The side of a block of rock, in texels.
const ROCK_BLOCK: usize = 64;

/// The sizes that a rock cell can have, in texels.
pub const ROCK_CELLS: [usize; 3] = [1, 2, 4];

/// The default size of a rock cell, in texels.
pub const ROCK_CELL: usize = 2;

/// The most columns of a rock map. Column 0 is plain rock.
pub const MAX_ROCK_COLUMNS: usize = 255;

/// The most layers of a column.
pub const MAX_ROCK_LAYERS: usize = 64;

/// The bytes of a rock cell.
pub const ROCK_CELL_BYTES: usize = 5;

/// The most meters from the top of a column to its last layer.
const MAX_DEPTH_M: f64 = 60_000.0;

/// The softest rock erodes this number of times as fast as the hardest.
const CONTRAST: f64 = 14.0;

/// The hardness of the rock that erodes as fast as plain rock.
const EVEN: f64 = 0.3;

/// The part of the hardness that a full crack takes away.
const CRACK: f64 = 0.6;

/// The hardness is a mean over this number of meters to each side of a
/// height.
const BLEND_M: i32 = 80;

/// One layer of a rock column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockLayer {
    /// The thickness in meters. The last layer of a column has no bottom, and
    /// its thickness has no effect.
    pub thickness: f64,
    /// 0 is the softest rock, and 1 is the hardest.
    pub hardness: f64,
}

/// A list of rock layers from the top down.
#[derive(Clone, Debug, PartialEq)]
pub struct RockColumn {
    layers: Vec<RockLayer>,
    /// The mean hardness at each meter down from `BLEND_M` above the top.
    table: Vec<f32>,
}

impl RockColumn {
    /// `None`: there is no layer or there are too many, a number is not in
    /// its range, or the layers are too thick.
    pub fn new(layers: Vec<RockLayer>) -> Option<RockColumn> {
        let (last, upper) = layers.split_last()?;
        let valid = layers.len() <= MAX_ROCK_LAYERS
            && upper
                .iter()
                .all(|l| l.thickness.is_finite() && l.thickness > 0.0)
            && layers.iter().all(|l| (0.0..=1.0).contains(&l.hardness))
            && upper.iter().map(|l| l.thickness).sum::<f64>() <= MAX_DEPTH_M;
        if !valid {
            return None;
        }
        // The thickness of the last layer has no effect, so equal columns
        // have an equal one.
        let mut own = upper.to_vec();
        own.push(RockLayer {
            thickness: 0.0,
            hardness: last.hardness,
        });
        let depth = upper.iter().map(|l| l.thickness).sum::<f64>().ceil() as i32 + 2 * BLEND_M;
        let table = (0..=depth)
            .map(|k| {
                let steps = (-4..=4).map(|step| {
                    let down = f64::from(k - BLEND_M + step * BLEND_M / 4);
                    own[layer_at(&own, down)].hardness
                });
                (steps.sum::<f64>() / 9.0) as f32
            })
            .collect();
        Some(RockColumn { layers: own, table })
    }

    /// The layers from the top down.
    pub fn layers(&self) -> &[RockLayer] {
        &self.layers
    }

    /// The number of the layer at a depth in meters below the top. The first
    /// layer goes on above the top.
    pub fn layer(&self, depth: f64) -> usize {
        layer_at(&self.layers, depth)
    }

    fn hardness(&self, depth: f64) -> f64 {
        let k = (depth + f64::from(BLEND_M)).max(0.0) as usize;
        f64::from(self.table[k.min(self.table.len() - 1)])
    }
}

/// Four hard layers and four soft layers.
impl Default for RockColumn {
    fn default() -> RockColumn {
        let layers = [
            // The top layer holds the plain beside a belt.
            (260.0, 0.05),
            (340.0, 1.0),
            (550.0, 0.0),
            (330.0, 1.0),
            (670.0, 0.0),
            (350.0, 1.0),
            (800.0, 0.0),
            (0.0, 1.0),
        ];
        let layer = |(thickness, hardness)| RockLayer {
            thickness,
            hardness,
        };
        RockColumn::new(layers.map(layer).to_vec()).expect("the layers are valid")
    }
}

fn layer_at(layers: &[RockLayer], depth: f64) -> usize {
    let mut bottom = 0.0;
    for (k, layer) in layers[..layers.len() - 1].iter().enumerate() {
        bottom += layer.thickness;
        if depth < bottom {
            return k;
        }
    }
    layers.len() - 1
}

/// The rock of one cell. The default is plain rock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RockCell {
    /// The number of the column, from 1. 0: plain rock.
    pub column: u8,
    /// The height of the top of the layers, in meters.
    pub top: i16,
    /// The part of the layers in the rock, from 0 to 255. The rest is plain
    /// rock.
    pub part: u8,
    /// The part of a crack, from 0 to 255.
    pub crack: u8,
}

impl RockCell {
    /// Whether the cell has only plain rock.
    pub fn is_plain(&self) -> bool {
        self.column == 0 || self.part == 0
    }
}

/// The face, the column, and the row of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct RockKey {
    face: usize,
    x: usize,
    y: usize,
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

/// The cells of a block, in planes of bytes: the column, the low byte and
/// the high byte of the top, the part, and the crack. Each plane has the
/// cells in row order.
type Block = Arc<[u8]>;

fn read_cell(block: &[u8], at: usize) -> RockCell {
    let count = block.len() / ROCK_CELL_BYTES;
    RockCell {
        column: block[at],
        top: i16::from_le_bytes([block[count + at], block[2 * count + at]]),
        part: block[3 * count + at],
        crack: block[4 * count + at],
    }
}

/// The planes of a block. `None`: all the cells are plain rock.
fn pack(cells: &[RockCell]) -> Option<Block> {
    if cells.iter().all(RockCell::is_plain) {
        return None;
    }
    let count = cells.len();
    let mut block = vec![0; count * ROCK_CELL_BYTES];
    for (at, cell) in cells.iter().enumerate().filter(|(_, c)| !c.is_plain()) {
        let [low, high] = cell.top.to_le_bytes();
        for (plane, byte) in [cell.column, low, high, cell.part, cell.crack]
            .into_iter()
            .enumerate()
        {
            block[plane * count + at] = byte;
        }
    }
    Some(block.into())
}

/// The rock at 4 places around a cell of the erosion.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RockPlace {
    cells: [RockCell; 4],
    part: u8,
}

/// The rock layers of a heightmap. The rock is in blocks, and a block with
/// only plain rock takes no memory. A copy shares the memory.
#[derive(Clone)]
pub struct RockMap {
    /// The number of texels along one side of a face.
    n: usize,
    /// The side of a cell, in texels.
    cell: usize,
    columns: Arc<Vec<RockColumn>>,
    blocks: Arc<HashMap<RockKey, Block>>,
}

impl RockMap {
    /// Plain rock under a heightmap with `n` by `n` texels on each face.
    /// `cell` is one of `ROCK_CELLS`.
    pub fn new(n: usize, cell: usize) -> RockMap {
        assert!(n > 0 && ROCK_CELLS.contains(&cell), "the sizes of the rock");
        RockMap {
            n,
            cell,
            columns: Arc::default(),
            blocks: Arc::default(),
        }
    }

    /// Whether all the rock is plain.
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

    /// The columns. A cell with the number 1 has the first one.
    pub fn columns(&self) -> &[RockColumn] {
        &self.columns
    }

    /// Replaces the columns with those of a saved copy.
    pub fn load_columns(&mut self, columns: Vec<RockColumn>) {
        assert!(columns.len() <= MAX_ROCK_COLUMNS, "the number of columns");
        self.columns = Arc::new(columns);
    }

    /// The number of a column, which goes at the end of the list if the list
    /// does not have it. `None`: the list is full.
    pub fn add_column(&mut self, column: &RockColumn) -> Option<u8> {
        if let Some(k) = self.columns.iter().position(|c| c == column) {
            return Some(k as u8 + 1);
        }
        if self.columns.len() >= MAX_ROCK_COLUMNS {
            return None;
        }
        Arc::make_mut(&mut self.columns).push(column.clone());
        Some(self.columns.len() as u8)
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

    /// The face, the column, and the row of each tile with rock, in order. A
    /// tile has the texels of a tile of the heightmap.
    pub fn tiles(&self) -> Vec<(usize, usize, usize)> {
        tiles_of(self.keys())
    }

    /// The tiles whose rock differs from `old`, in order. A tile with rock
    /// only in `old` is one of them.
    pub fn changed_tiles(&self, old: &RockMap) -> Vec<(usize, usize, usize)> {
        tiles_of(self.changed_blocks(old).into_iter())
    }

    /// The cells of a tile, in 5 planes of bytes: the column, the low byte
    /// and the high byte of the top, the part, and the crack. Each plane has
    /// the cells in row order. `None`: the tile has only plain rock.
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

    /// Gives all cells plain rock. The columns stay.
    pub fn clear(&mut self) {
        self.blocks = Arc::default();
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

    /// Whether the two maps share all their memory.
    pub fn same(&self, other: &RockMap) -> bool {
        (self.n, self.cell) == (other.n, other.cell)
            && self.same_columns(other)
            && (Arc::ptr_eq(&self.blocks, &other.blocks)
                || self.blocks.len() == other.blocks.len()
                    && self.own_blocks(other).next().is_none())
    }

    /// Whether the two maps have equal columns.
    pub fn same_columns(&self, other: &RockMap) -> bool {
        Arc::ptr_eq(&self.columns, &other.columns) || self.columns == other.columns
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
    pub(crate) fn bytes_beside(&self, other: &RockMap) -> usize {
        self.own_blocks(other).count() * RockMap::block_bytes(self.cell)
    }

    /// Gives each cell near `center` the cell of `f`, which gets the
    /// direction of the cell and its rock. It reaches each block that has a
    /// place at most `radius` from `center`. The radius is an angle in
    /// radians.
    pub fn edit(&mut self, center: V3, radius: f64, f: impl Fn(V3, RockCell) -> RockCell + Sync) {
        let whole = radius >= std::f64::consts::FRAC_PI_2;
        let side = self.n.div_ceil(ROCK_BLOCK);
        let mut keys = Vec::new();
        for face in 0..FACES {
            let [x0, y0, x1, y1] = if whole {
                [0, 0, side, side]
            } else if let Some(r) = brush_rect(self.n, face, center, radius) {
                let last = |x: usize| x.div_ceil(ROCK_BLOCK);
                [r.x0 / ROCK_BLOCK, r.y0 / ROCK_BLOCK, last(r.x1), last(r.y1)]
            } else {
                continue;
            };
            keys.extend((y0..y1).flat_map(|y| (x0..x1).map(move |x| RockKey { face, x, y })));
        }
        self.edit_blocks(keys, f);
    }

    /// Moves the top of the layers of each cell up by `f` meters. `f` gets the
    /// direction of the cell.
    pub(crate) fn lift(&mut self, f: impl Fn(V3) -> f64 + Sync) {
        self.edit_blocks(self.keys().collect(), |dir, cell| RockCell {
            top: (f64::from(cell.top) + f(dir)).round() as i16,
            ..cell
        });
    }

    fn edit_blocks(&mut self, keys: Vec<RockKey>, f: impl Fn(V3, RockCell) -> RockCell + Sync) {
        let (n, cell, side) = (self.n, self.cell, ROCK_BLOCK / self.cell);
        let columns = self.columns.len();
        let old = &self.blocks;
        let found = par::tasks(keys.len(), |k| {
            let key = keys[k];
            let block = old.get(&key);
            let cells: Vec<RockCell> = (0..side * side)
                .map(|at| {
                    let place = |block: usize, at: usize| {
                        let texel = (block * ROCK_BLOCK + at * cell) as f64 + 0.5 * cell as f64;
                        unwarp((texel / n as f64).min(1.0) * 2.0 - 1.0)
                    };
                    let dir = face_dir(key.face, place(key.x, at % side), place(key.y, at / side));
                    let new = f(
                        dir,
                        block.map_or_else(RockCell::default, |b| read_cell(b, at)),
                    );
                    assert!(usize::from(new.column) <= columns, "the column of a cell");
                    new
                })
                .collect();
            let new = pack(&cells);
            (new.as_ref() != block).then_some((key, new))
        });
        self.set_blocks(found.into_iter().flatten().collect());
    }

    /// The rock for a heightmap with `n` texels along one side of a face, with
    /// cells of the same number of texels.
    pub fn resampled(&self, n: usize) -> RockMap {
        let mut new = RockMap::new(n, self.cell);
        new.columns = Arc::clone(&self.columns);
        if self.is_empty() {
            return new;
        }
        // The new blocks over each old block, with the blocks around them.
        let (old_n, side) = (self.n as f64, n.div_ceil(ROCK_BLOCK));
        let reach = |block: usize| {
            let at = |b: f64| (b.clamp(0.0, old_n) / old_n * n as f64) as usize / ROCK_BLOCK;
            let first = (block * ROCK_BLOCK) as f64;
            let last = first + (ROCK_BLOCK + self.cell) as f64;
            at(first - self.cell as f64)..=at(last).min(side - 1)
        };
        let mut keys: Vec<RockKey> = (self.blocks.keys())
            .flat_map(|key| {
                let face = key.face;
                let columns = reach(key.x);
                reach(key.y).flat_map(move |y| columns.clone().map(move |x| RockKey { face, x, y }))
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        new.edit_blocks(keys, |dir, _| self.at(dir));
        new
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

    /// The rock at a texel, between the centers of the 4 cells around it.
    fn texel(&self, face: usize, x: usize, y: usize) -> RockCell {
        if self.cell == 1 {
            return self.cell_of(face, x, y);
        }
        let size = self.cell as f64;
        let place = |x: usize| {
            let p = (x as f64 + 0.5) / size - 0.5;
            (p.floor() as i64, p - p.floor())
        };
        let ((cx, tx), (cy, ty)) = (place(x), place(y));
        let at = |dx: i64, dy: i64| {
            let texel = |k: i64| k * self.cell as i64 + self.cell as i64 / 2;
            let (face, x, y) = texel_past(self.n, face, texel(cx + dx), texel(cy + dy));
            self.cell_of(face, x, y)
        };
        mean([
            (at(0, 0), (1.0 - tx) * (1.0 - ty)),
            (at(1, 0), tx * (1.0 - ty)),
            (at(0, 1), (1.0 - tx) * ty),
            (at(1, 1), tx * ty),
        ])
    }

    /// The rock at a direction.
    pub fn at(&self, dir: V3) -> RockCell {
        if self.is_empty() {
            return RockCell::default();
        }
        let (face, x, y) = texel_at(self.n, dir);
        self.texel(face, x, y)
    }

    /// The rock at a direction, and at the 4 texels at `reach` texels from
    /// it.
    pub(crate) fn place(&self, dir: V3, reach: usize) -> RockPlace {
        if self.is_empty() {
            return RockPlace::default();
        }
        let (face, x, y) = texel_at(self.n, dir);
        let here = self.texel(face, x, y);
        if here.is_plain() {
            return RockPlace::default();
        }
        let (x, y, r) = (x as i64, y as i64, reach as i64);
        let cells = [(x - r, y), (x + r, y), (x, y - r), (x, y + r)].map(|(x, y)| {
            let (face, x, y) = texel_past(self.n, face, x, y);
            let there = self.texel(face, x, y);
            if there.is_plain() { here } else { there }
        });
        RockPlace {
            cells,
            part: here.part,
        }
    }

    /// How fast the ground at a place and at a height in meters erodes. 1 is
    /// plain rock. It is a mean of the 4 texels, so a thin layer on a slope
    /// has no gaps.
    pub(crate) fn factor(&self, place: &RockPlace, meters: f64) -> f64 {
        if place.part == 0 {
            return 1.0;
        }
        let sum: f64 = (place.cells.iter())
            .map(|cell| {
                // A damaged file can have a cell with no column.
                let Some(column) = self.columns.get(usize::from(cell.column) - 1) else {
                    return 0.0;
                };
                let crack = f64::from(cell.crack) / 255.0;
                let hardness = column.hardness(f64::from(cell.top) - meters);
                EVEN - hardness * (1.0 - CRACK * crack)
            })
            .sum();
        (0.25 * sum * CONTRAST.ln() * f64::from(place.part) / 255.0).exp()
    }
}

/// Whether the two maps have equal rock.
impl PartialEq for RockMap {
    fn eq(&self, other: &RockMap) -> bool {
        (self.n, self.cell) == (other.n, other.cell)
            && self.columns == other.columns
            && self.blocks == other.blocks
    }
}

impl std::fmt::Debug for RockMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RockMap({} texels, cells of {}, {} columns, {} blocks)",
            self.n,
            self.cell,
            self.columns.len(),
            self.blocks.len()
        )
    }
}

/// The mean of cells with weights that have the sum 1. Two columns have no
/// mean, so the column with the most rock gives the top and the crack.
fn mean(cells: [(RockCell, f64); 4]) -> RockCell {
    let weight = |(cell, w): &(RockCell, f64)| {
        if cell.is_plain() {
            0.0
        } else {
            w * f64::from(cell.part)
        }
    };
    let rock = |column: u8| -> f64 {
        let same = cells.iter().filter(|(cell, _)| cell.column == column);
        same.map(weight).sum()
    };
    let part: f64 = cells.iter().map(weight).sum();
    let mut column = cells[0].0.column;
    for (cell, _) in &cells[1..] {
        if rock(cell.column) > rock(column) {
            column = cell.column;
        }
    }
    let own = || {
        cells
            .iter()
            .filter(|(c, _)| c.column == column && !c.is_plain())
    };
    let all: f64 = own().map(|(_, w)| w).sum();
    if part <= 0.0 || all <= 0.0 {
        return RockCell::default();
    }
    let of = |f: fn(&RockCell) -> f64| own().map(|(c, w)| w * f(c)).sum::<f64>() / all;
    RockCell {
        column,
        top: of(|c| f64::from(c.top)).round() as i16,
        part: part.round() as u8,
        crack: of(|c| f64::from(c.crack)).round() as u8,
    }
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
