//! The bent rock layers under the ground, and how fast each layer erodes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use crate::cube::{face_dir, face_of, unwarp, warp};
use crate::math::V3;

/// The side of a block of rock, in texels.
pub(crate) const BLOCK: usize = 64;

/// The knobs of the experiment.
pub static CELL: AtomicUsize = AtomicUsize::new(1);
pub static REPEAT: AtomicBool = AtomicBool::new(false);
/// The set that the next stroke lays.
pub static SET: AtomicUsize = AtomicUsize::new(0);
/// 0: fade to plain rock. 1: no fade between two sets, and a sharp change.
/// 2: a second column with a blend.
pub static MEET: AtomicUsize = AtomicUsize::new(0);

/// The layer list of the prototype of the current state: the thickness in
/// meters and the hardness of each layer from the top down. With a list, all
/// land has layers.
static LIST: OnceLock<List> = OnceLock::new();

struct List {
    layers: Vec<(f64, f64)>,
    /// The mean hardness at each meter down from `BLEND_M` above the top.
    table: Vec<f32>,
    /// How much the thickness changes over the globe. 0: not at all.
    vary: f64,
}

/// Sets the layer list. The last layer has no bottom.
pub fn set_layers(layers: Vec<(f64, f64)>, vary: f64) {
    let depth: f64 = layers.iter().map(|l| l.0).sum();
    let hard = |down: f64| layers[list_layer(&layers, down)].1;
    let table = (0..=depth as i32 + 2 * BLEND_M)
        .map(|k| {
            let steps = (-4..=4).map(|step| hard(f64::from(k - BLEND_M + step * BLEND_M / 4)));
            (steps.sum::<f64>() / 9.0) as f32
        })
        .collect();
    assert!(LIST.set(List { layers, table, vary }).is_ok(), "one list for each run");
}

/// Whether the rock has the layer list of `set_layers`.
pub(crate) fn has_list() -> bool {
    LIST.get().is_some()
}

fn list_layer(layers: &[(f64, f64)], down: f64) -> usize {
    let mut bottom = 0.0;
    for (k, layer) in layers.iter().enumerate() {
        bottom += layer.0;
        if down < bottom {
            return k;
        }
    }
    layers.len() - 1
}

impl List {
    /// The thickness of the layers at a direction, as a part of the list.
    fn stretch(&self, dir: V3) -> f64 {
        if self.vary == 0.0 {
            return 1.0;
        }
        let at = [dir[0] * 7.0, dir[1] * 7.0, dir[2] * 7.0];
        let noise = crate::heightmap::noise3(at, 77);
        (self.vary * noise[0]).exp2()
    }

    fn hardness(&self, down: f64) -> f64 {
        let k = (down + f64::from(BLEND_M)).max(0.0) as usize;
        f64::from(self.table[k.min(self.table.len() - 1)])
    }
}

/// The rock that is there now, in cells of `CELL` texels: how far down the
/// list the surface is, in meters. A block with 0 in all its cells is not
/// there.
#[derive(Clone, Default)]
pub struct RockState {
    pub blocks: HashMap<(usize, usize, usize), Vec<(i16, u8)>>,
}

type Column = &'static [(f64, bool)];
const COLUMNS: [Column; 2] = [
    &[(260.0, false), (600.0, true), (1150.0, false), (1480.0, true),
      (2150.0, false), (2500.0, true), (3300.0, false), (f64::MAX, true)],
    &[(700.0, false), (1000.0, true), (1900.0, false), (2050.0, true),
      (2200.0, false), (2350.0, true), (3300.0, false), (f64::MAX, true)],
];
/// The thickness of the bottom rock in a set that repeats.
const BOTTOM_M: f64 = 350.0;

/// The hardness of the top layer, from 0 to 1. It holds the plain beside a
/// belt.
const TOP_HARD: f64 = 0.05;

/// The softest rock erodes this number of times as fast as the hardest.
const CONTRAST: f64 = 14.0;

/// The hardness of the rock that erodes as fast as ground with no layers.
const EVEN: f64 = 0.3;

/// The part of the hardness that a full crack takes away.
const CRACK: f64 = 0.6;

/// The hardness is a mean over this number of meters to each side of a
/// height.
const BLEND_M: i32 = 80;

fn period() -> f64 {
    3300.0 + BOTTOM_M
}

/// The layer at a height in meters above the top of the layers.
fn layer(r: f64, col: u8) -> usize {
    let mut depth = -r;
    if REPEAT.load(Relaxed) && depth > 0.0 {
        depth %= period();
    }
    COLUMNS[col as usize].iter().position(|l| depth < l.0).unwrap_or(7)
}

/// The hardness at a height in meters above the top of the layers.
fn hardness(r: f64, col: u8) -> f64 {
    static TABLES: OnceLock<Vec<Vec<f32>>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        (0..COLUMNS.len()).map(|col| {
            let depth = 60_000;
            let hard = |r: i32| match layer(f64::from(r), col as u8) {
                0 => TOP_HARD,
                k => f64::from(u8::from(COLUMNS[col][k].1)),
            };
            (0..=depth).map(|k| {
                let steps = (-4..=4).map(|step| hard(BLEND_M - k + step * BLEND_M / 4));
                (steps.sum::<f64>() / 9.0) as f32
            }).collect()
        }).collect()
    });
    let table = &tables[col as usize];
    let k = (f64::from(BLEND_M) - r).max(0.0) as usize;
    f64::from(table[k.min(table.len() - 1)])
}

/// The rock of one texel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cell {
    pub top: i16,
    pub part: u8,
    pub crack: u8,
    pub col: u8,
    pub top2: i16,
    pub col2: u8,
    /// The weight of the second column.
    pub mix: u8,
}

impl Cell {
    fn hard(&self, meters: f64) -> f64 {
        let one = hardness(meters - f64::from(self.top), self.col);
        if self.mix == 0 {
            return one;
        }
        let two = hardness(meters - f64::from(self.top2), self.col2);
        let t = f64::from(self.mix) / 255.0;
        one * (1.0 - t) + two * t
    }
}

/// The mean of cells with weights. The column is that of the largest weight.
fn mean(cells: &[(Cell, f64)]) -> Cell {
    let mut votes = [0.0f64; 4];
    let mut all = 0.0;
    for (c, w) in cells {
        all += w;
        votes[c.col as usize] += w * f64::from(c.part);
    }
    let col = (0..4).max_by(|&a, &b| votes[a].total_cmp(&votes[b])).unwrap() as u8;
    let sum = |f: &dyn Fn(&Cell) -> f64| cells.iter().map(|(c, w)| w * f(c)).sum::<f64>();
    let same = |c: &Cell| f64::from(u8::from(c.col == col && c.part > 0));
    let own = sum(&same);
    if own <= 0.0 || all <= 0.0 {
        return Cell::default();
    }
    Cell {
        top: (sum(&|c| same(c) * f64::from(c.top)) / own).round() as i16,
        crack: (sum(&|c| same(c) * f64::from(c.crack)) / own).round() as u8,
        part: (sum(&|c| f64::from(c.part)) / all).round() as u8,
        col,
        ..Cell::default()
    }
}

/// The rock of a square of texels, in row order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RockTile {
    pub cells: Vec<Cell>,
}

impl RockTile {
    pub fn plain() -> RockTile {
        RockTile { cells: vec![Cell::default(); BLOCK * BLOCK] }
    }

    /// Gives each square of `CELL` texels its mean.
    fn coarsen(&mut self) {
        let c = CELL.load(Relaxed);
        if c == 1 {
            return;
        }
        for by in (0..BLOCK).step_by(c) {
            for bx in (0..BLOCK).step_by(c) {
                let at = |k: usize| (by + k / c) * BLOCK + bx + k % c;
                let all: Vec<_> = (0..c * c).map(|k| (self.cells[at(k)], 1.0)).collect();
                let m = mean(&all);
                (0..c * c).for_each(|k| self.cells[at(k)] = m);
            }
        }
    }
}

/// The face, the column, and the row of a block.
pub(crate) type BlockKey = (usize, usize, usize);

/// The block of a texel, and the number of the texel in it.
pub(crate) fn block_of(face: usize, x: usize, y: usize) -> (BlockKey, usize) {
    let at = (y % BLOCK) * BLOCK + x % BLOCK;
    ((face, x / BLOCK, y / BLOCK), at)
}

/// The face and the texel at a place on the grid of a face, which can be past
/// the face edge.
pub(crate) fn texel_past(n: usize, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
    let side = n as i64;
    if (0..side).contains(&x) && (0..side).contains(&y) {
        return (face, x as usize, y as usize);
    }
    let flat = |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
    texel_at(n, face_dir(face, flat(x), flat(y)))
}

/// The face and the texel of a direction.
pub(crate) fn texel_at(n: usize, dir: V3) -> (usize, usize, usize) {
    let (face, a, b) = face_of(dir);
    let index = |a: f64| (((warp(a) + 1.0) * 0.5 * n as f64) as usize).min(n - 1);
    (face, index(a), index(b))
}

/// The rock at a place and around it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RockPlace {
    cells: [Cell; 4],
    part: u8,
    stretch: f64,
}

impl RockPlace {
    pub fn factor(&self, meters: f64) -> f64 {
        if self.part == 0 {
            return 1.0;
        }
        let sum: f64 = (self.cells.iter())
            .map(|cell| {
                let crack = f64::from(cell.crack) / 255.0;
                let hard = match LIST.get() {
                    Some(list) => list.hardness((f64::from(cell.top) - meters) / self.stretch),
                    None => cell.hard(meters),
                };
                EVEN - hard * (1.0 - CRACK * crack)
            })
            .sum();
        (0.25 * sum * CONTRAST.ln() * f64::from(self.part) / 255.0).exp()
    }
}

fn cell_mean(
    face: usize,
    x: usize,
    y: usize,
    c: usize,
    ground: &impl Fn(usize, usize, usize) -> f64,
) -> f64 {
    let sum: f64 = (0..c * c).map(|k| ground(face, x + k % c, y + k / c)).sum();
    sum / (c * c) as f64
}

/// The rock layers of a heightmap. A texel with no layers is plain rock. A
/// copy shares the memory.
#[derive(Clone, Default)]
pub struct RockMap {
    /// The number of texels along one side of a face.
    n: usize,
    tiles: Arc<HashMap<BlockKey, Arc<RockTile>>>,
}

impl RockMap {
    /// Whether all the rock is plain.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Whether the two maps share all their memory.
    pub fn same(&self, other: &RockMap) -> bool {
        self.tiles.len() == other.tiles.len() && self.changes(other) == 0
    }

    /// The number of blocks that `other` does not share.
    fn changes(&self, other: &RockMap) -> usize {
        if Arc::ptr_eq(&self.tiles, &other.tiles) {
            return 0;
        }
        let shared = |(key, tile): &(&BlockKey, &Arc<RockTile>)| {
            (other.tiles.get(key)).is_some_and(|other| Arc::ptr_eq(tile, other))
        };
        self.tiles.len() - self.tiles.iter().filter(shared).count()
    }

    /// The memory of the blocks that `other` does not share, in bytes.
    pub(crate) fn bytes_beside(&self, other: &RockMap) -> usize {
        self.changes(other) * BLOCK * BLOCK * 4
    }

    /// How fast the ground erodes at a direction and a height in meters. 1 is
    /// plain rock.
    pub fn factor(&self, dir: V3, meters: f64) -> f64 {
        self.place(dir, 1).factor(meters)
    }

    /// The columns, the layers, and the weight of the second one.
    pub fn look(&self, dir: V3, meters: f64) -> Option<([(u8, usize); 2], f64)> {
        if self.is_empty() {
            return None;
        }
        let (face, x, y) = texel_at(self.n, dir);
        let c = self.texel(face, x, y);
        (c.part >= 38).then(|| {
            let at = |top: i16, col| (col, layer(meters - f64::from(top), col));
            ([at(c.top, c.col), at(c.top2, c.col2)], f64::from(c.mix) / 255.0)
        })
    }

    /// The depth below the top of the layers, in meters.
    pub fn depth(&self, dir: V3, meters: f64) -> Option<f64> {
        let (face, x, y) = texel_at(self.n, dir);
        let c = self.texel(face, x, y);
        (c.part >= 38).then(|| f64::from(c.top) - meters)
    }

    /// The layer of the list at a height in meters.
    pub fn list_layer(&self, dir: V3, meters: f64) -> Option<usize> {
        let list = LIST.get()?;
        let (face, x, y) = texel_at(self.n, dir);
        let c = self.texel(face, x, y);
        let down = (f64::from(c.top) - meters) / list.stretch(dir);
        (c.part > 0).then(|| list_layer(&list.layers, down))
    }

    /// The rock for a stroke. The top of the list at a cell is the mean
    /// ground of the cell and the part of the list that is gone.
    pub fn open(
        n: usize,
        state: &RockState,
        blocks: &[(usize, usize, usize)],
        ground: impl Fn(usize, usize, usize) -> f64 + Sync,
    ) -> RockMap {
        let c = CELL.load(Relaxed);
        let tiles = crate::par::tasks(blocks.len(), |k| {
            let key = blocks[k];
            let gone = state.blocks.get(&key);
            let mut tile = RockTile::plain();
            for (at, cell) in tile.cells.iter_mut().enumerate() {
                let (cx, cy) = (at % BLOCK / c, at / BLOCK / c);
                let (used, crack) = gone.map_or((0, 0), |g| g[cy * (BLOCK / c) + cx]);
                let (x, y) = (key.1 * BLOCK + cx * c, key.2 * BLOCK + cy * c);
                let mean = cell_mean(key.0, x, y, c, &ground);
                *cell = Cell {
                    top: (mean + f64::from(used)).round() as i16,
                    part: 255,
                    crack,
                    ..Cell::default()
                };
            }
            (key, tile)
        });
        let mut map = RockMap::default();
        map.set_tiles(n, tiles);
        map
    }

    /// The rock that is there after a stroke.
    pub fn settle(&self, ground: impl Fn(usize, usize, usize) -> f64 + Sync) -> RockState {
        let c = CELL.load(Relaxed);
        let side = BLOCK / c;
        let mut blocks = HashMap::new();
        for (key, tile) in self.tiles.iter() {
            let cells: Vec<(i16, u8)> = (0..side * side)
                .map(|k| {
                    let (cx, cy) = (k % side * c, k / side * c);
                    let cell = tile.cells[cy * BLOCK + cx];
                    let (x, y) = (key.1 * BLOCK + cx, key.2 * BLOCK + cy);
                    let mean = cell_mean(key.0, x, y, c, &ground);
                    ((f64::from(cell.top) - mean).round() as i16, cell.crack)
                })
                .collect();
            if cells.iter().any(|cell| *cell != (0, 0)) {
                blocks.insert(*key, cells);
            }
        }
        RockState { blocks }
    }

    fn raw(&self, face: usize, x: usize, y: usize) -> Cell {
        let (key, at) = block_of(face, x, y);
        self.tiles.get(&key).map_or(Cell::default(), |t| t.cells[at])
    }

    fn texel(&self, face: usize, x: usize, y: usize) -> Cell {
        let c = CELL.load(Relaxed);
        if c == 1 {
            return self.raw(face, x, y);
        }
        // Linear between the centers of the 4 cells around the texel.
        let half = c as f64 / 2.0;
        let place = |x: usize| {
            let p = (x as f64 + 0.5 - half) / c as f64;
            (p.floor() as i64, p - p.floor())
        };
        let ((cx, tx), (cy, ty)) = (place(x), place(y));
        let at = |dx: i64, dy: i64| {
            let to = |k: i64| k * c as i64 + c as i64 / 2;
            let (f, x, y) = texel_past(self.n, face, to(cx + dx), to(cy + dy));
            self.raw(f, x, y)
        };
        mean(&[
            (at(0, 0), (1.0 - tx) * (1.0 - ty)),
            (at(1, 0), tx * (1.0 - ty)),
            (at(0, 1), (1.0 - tx) * ty),
            (at(1, 1), tx * ty),
        ])
    }

    /// Moves the top of the layers with the ground.
    pub fn lift(&mut self, up: impl Fn(V3) -> f64 + Sync) {
        let n = self.n;
        let keys: Vec<BlockKey> = self.tiles.keys().copied().collect();
        let old = Arc::clone(&self.tiles);
        let tiles = crate::par::tasks(keys.len(), |k| {
            let key = keys[k];
            let mut tile = RockTile::clone(&old[&key]);
            let flat = |i: usize| unwarp((i as f64 + 0.5) / n as f64 * 2.0 - 1.0);
            for (at, cell) in tile.cells.iter_mut().enumerate() {
                let (x, y) = (key.1 * BLOCK + at % BLOCK, key.2 * BLOCK + at / BLOCK);
                let up = up(face_dir(key.0, flat(x), flat(y))).round() as i16;
                cell.top += up;
                cell.top2 += up;
            }
            (key, tile)
        });
        self.set_tiles(n, tiles);
    }

    /// The number of blocks of rock.
    pub fn blocks(&self) -> usize {
        self.tiles.len()
    }

    /// The rock at a direction, and at the 4 texels at `reach` texels from
    /// it.
    pub(crate) fn place(&self, dir: V3, reach: usize) -> RockPlace {
        if self.is_empty() {
            return RockPlace::default();
        }
        let (face, x, y) = texel_at(self.n, dir);
        let here = self.texel(face, x, y);
        if here.part == 0 {
            return RockPlace::default();
        }
        let (x, y, r) = (x as i64, y as i64, reach as i64);
        let cells = [(x - r, y), (x + r, y), (x, y - r), (x, y + r)].map(|(x, y)| {
            let (face, x, y) = texel_past(self.n, face, x, y);
            let there = self.texel(face, x, y);
            if there.part > 0 { there } else { here }
        });
        RockPlace { cells, part: here.part, stretch: LIST.get().map_or(1.0, |l| l.stretch(dir)) }
    }

    pub(crate) fn tile(&self, key: &BlockKey) -> Option<&Arc<RockTile>> {
        self.tiles.get(key)
    }

    /// Sets blocks of a map with `n` texels along one side of a face.
    pub(crate) fn set_tiles(&mut self, n: usize, tiles: Vec<(BlockKey, RockTile)>) {
        if tiles.is_empty() {
            return;
        }
        self.n = n;
        let all = Arc::make_mut(&mut self.tiles);
        all.extend(tiles.into_iter().map(|(key, mut tile)| {
            tile.coarsen();
            (key, Arc::new(tile))
        }));
    }

}
