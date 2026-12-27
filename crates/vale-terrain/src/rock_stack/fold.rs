//! The folded rock of one stroke of the folds brush. Each cell has a column
//! that the folds moved up or down as a whole: the rock that was in the cell,
//! and the random layers of the stroke below it. The ground can cut the column
//! at any height.

use super::*;
use crate::folds::BLOCK;

/// The cells on a side of a block.
const SIDE: usize = BLOCK / ROCK_STACK_CELL;

/// The columns of a block.
struct FoldTile {
    cells: Vec<Option<FoldCell>>,
}

struct FoldCell {
    /// The height of the top of the column, in meters.
    top: f64,
    crack: f64,
    /// The type and the thickness in meters, from the top down.
    pieces: Vec<(u8, f64)>,
}

/// The ground of a block before the stroke, and how far the folds move the
/// rock of each texel. A texel with NaN is not in the belt.
pub(crate) struct FoldChange {
    pub key: (usize, usize, usize),
    pub ground: Vec<f32>,
    pub shift: Vec<f32>,
    pub crack: Vec<f32>,
}

#[derive(Clone)]
pub struct FoldRock {
    seed: u64,
    n: usize,
    tile: usize,
    old: Arc<Vec<Option<Arc<Block>>>>,
    tiles: Arc<HashMap<(usize, usize, usize), Arc<FoldTile>>>,
}

impl FoldRock {
    pub(crate) fn new(stacks: &RockStacks, seed: u64, n: usize, tile: usize) -> FoldRock {
        assert!(tile.is_multiple_of(BLOCK));
        FoldRock {
            seed: mix(mix(stacks.seed).wrapping_add(seed)),
            n,
            tile,
            old: Arc::new(stacks.blocks.clone()),
            tiles: Arc::default(),
        }
    }

    /// The old block and the number of a cell, from its place on the face.
    fn old(&self, face: usize, x: usize, y: usize) -> (Option<&Block>, usize) {
        let side = self.tile / ROCK_STACK_CELL;
        let per_side = self.n.div_ceil(self.tile);
        let index = (face * per_side + y / side) * per_side + x / side;
        (self.old[index].as_deref(), y % side * side + x % side)
    }

    fn cell(&self, face: usize, x: usize, y: usize) -> Option<&FoldCell> {
        let tile = self.tiles.get(&(face, x / SIDE, y / SIDE))?;
        tile.cells[y % SIDE * SIDE + x % SIDE].as_ref()
    }

    fn fold(&self, change: &FoldChange) -> FoldTile {
        let (face, bx, by) = change.key;
        let place = TilePlace {
            face,
            x0: bx * BLOCK,
            y0: by * BLOCK,
            n: self.n,
            tile: BLOCK,
        };
        let mut source = Source::new(self.seed, place);
        let mut column = Column::default();
        let cells = (0..SIDE * SIDE).map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let at = y * ROCK_STACK_CELL * BLOCK + x * ROCK_STACK_CELL;
            let texels = [at, at + 1, at + BLOCK, at + BLOCK + 1];
            if texels.iter().all(|&t| change.shift[t].is_nan()) {
                return None;
            }
            let mean = |v: &[f32]| {
                let sum: f32 = texels
                    .map(|t| if v[t].is_nan() { 0.0 } else { v[t] })
                    .iter()
                    .sum();
                f64::from(sum) / 4.0
            };
            let (ground, shift) = (mean(&change.ground), mean(&change.shift));
            let (old, at) = self.old(face, bx * SIDE + x, by * SIDE + y);
            column.pieces.clear();
            column
                .pieces
                .extend(old.into_iter().flat_map(|b| b.pieces(at)));
            column.fit(ground.max(0.0) as u16);
            let mut pieces: Vec<(u8, f64)> = (column.pieces.iter())
                .map(|&(kind, t)| (kind, f64::from(t)))
                .collect();
            let top = ground + shift;
            let mut bottom = top - ground.max(0.0);
            let mut k = 0;
            while bottom > -BLEND_M {
                let (kind, thick) = source.layer(k, x, y);
                if thick > 0.0 {
                    pieces.push((kind, thick));
                    bottom -= thick;
                }
                k += 1;
            }
            Some(FoldCell {
                top,
                crack: mean(&change.crack),
                pieces,
            })
        });
        FoldTile {
            cells: cells.collect(),
        }
    }

    /// Sets the folds of some blocks.
    pub(crate) fn set(&mut self, changes: &[FoldChange]) {
        let new = crate::par::tasks(changes.len(), |k| Arc::new(self.fold(&changes[k])));
        let keys = changes.iter().map(|change| change.key);
        Arc::make_mut(&mut self.tiles).extend(keys.zip(new));
    }

    /// The factor of the erosion rate during the stroke. The cracks make hard
    /// rock weak, as in the first model of the folds.
    pub(crate) fn rate_at(&self) -> Arc<RateAt> {
        let rock = self.clone();
        let most = self.n / ROCK_STACK_CELL - 1;
        Arc::new(move |dir, meters| {
            if meters <= 0.0 {
                return 1.0;
            }
            let (face, a, b) = face_of(dir);
            let place = |a: f64| {
                let p = (warp(a) + 1.0) * 0.5 * rock.n as f64 / ROCK_STACK_CELL as f64 - 0.5;
                let p = p.clamp(0.0, most as f64);
                (p as usize, p.fract())
            };
            let ((x, tx), (y, ty)) = (place(a), place(b));
            let at = |x: usize, y: usize| {
                let (x, y) = (x.min(most), y.min(most));
                if let Some(cell) = rock.cell(face, x, y) {
                    let pieces = cell.pieces.iter().copied();
                    return mean_hardness(pieces, cell.top, meters)
                        * (1.0 - crate::folds::CRACK * cell.crack);
                }
                match rock.old(face, x, y) {
                    (Some(block), i) => block.hardness(i, meters),
                    _ => ROCK_STACK_HARDNESS[0],
                }
            };
            let row = |y: usize| at(x, y) * (1.0 - tx) + at(x + 1, y) * tx;
            let hard = row(y) * (1.0 - ty) + row(y + 1) * ty;
            ((ROCK_STACK_HARDNESS[0] - hard) * 14f64.ln()).exp()
        })
    }

    /// Cuts the column of a cell at the ground and at 0 m. If the ground is
    /// above the column, the top piece gets thicker. False: the cell is not in
    /// the belt.
    pub(super) fn cut(
        &self,
        face: usize,
        x: usize,
        y: usize,
        ground: u16,
        to: &mut Column,
    ) -> bool {
        let Some(cell) = self.cell(face, x, y) else {
            return false;
        };
        to.pieces.clear();
        to.added = 0;
        let (mut from, mut height) = (ground, cell.top);
        for &(kind, thick) in &cell.pieces {
            height -= thick;
            let bottom = height.round().clamp(0.0, f64::from(from)) as u16;
            to.add_bottom(kind, from - bottom);
            from = bottom;
        }
        if from > 0 {
            let last = cell.pieces.last().map_or(0, |p| p.0);
            to.add_bottom(last, from);
        }
        true
    }
}
