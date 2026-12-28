//! The smooth lift of the rock under a stroke that brings new layers.

use super::*;

/// The least number of blocks in the reach of the lift.
const LEAST_BLOCKS: usize = 2;

/// The largest reach of the lift, in texels.
const MOST_TEXELS: f64 = 512.0;

/// How far a stroke lifts the rock, in meters. The lift is smooth, and it is
/// not below the rise of the ground. The rise of a block of texels is its
/// largest rise. A node at each corner of the blocks has a mean of the largest
/// rises near it, and the lift between the nodes is linear.
pub(super) struct Lift {
    n: usize,
    /// The side of a block, in texels.
    step: usize,
    /// The number of blocks in the reach.
    reach: usize,
    tiles: HashMap<Key, Vec<f32>>,
}

impl Lift {
    /// `reach` is an angle in radians. `rises` has the rise of each cell of
    /// the tiles where the ground rose.
    pub fn new(map: &RockMap, reach: f64, rises: Vec<(Key, Vec<u16>)>) -> Lift {
        let n = map.n;
        let most = MOST_TEXELS.min(n as f64 / 8.0);
        let texels = (reach / std::f64::consts::FRAC_PI_2 * n as f64).clamp(0.0, most);
        let step = ((texels / 4.0) as usize).next_power_of_two().max(map.cell);
        let mut lift = Lift {
            n,
            step,
            reach: ((texels / step as f64).round() as usize).max(LEAST_BLOCKS),
            tiles: HashMap::new(),
        };
        let blocks: HashMap<Key, Vec<u16>> = (rises.into_iter())
            .map(|(key, rise)| (key, lift.blocks(map.cell, &rise)))
            .collect();
        let near = par::tasks(blocks.len(), {
            let keys: Vec<Key> = blocks.keys().copied().collect();
            let lift = &lift;
            move |k| lift.near(keys[k])
        });
        let mut keys: Vec<Key> = near.into_iter().flatten().collect();
        keys.sort_unstable();
        keys.dedup();
        let nodes = par::tasks(keys.len(), |k| lift.nodes(&blocks, keys[k]));
        lift.tiles = keys.iter().copied().zip(nodes).collect();
        let edges = par::tasks(keys.len(), |k| lift.joined(keys[k]));
        lift.tiles = keys.into_iter().zip(edges).collect();
        lift
    }

    /// The tiles that the lift changes.
    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.tiles.keys().copied()
    }

    /// The number of blocks along the side of a tile.
    fn side(&self) -> usize {
        TILE_SIZE / self.step
    }

    /// The largest rise in each block of a tile.
    fn blocks(&self, cell: usize, rise: &[u16]) -> Vec<u16> {
        let (cells, side) = (TILE_SIZE / cell, self.side());
        let mut blocks = vec![0; side * side];
        for (at, &rise) in rise.iter().enumerate() {
            let block = |k: usize| k * cell / self.step;
            let most = &mut blocks[block(at / cells) * side + block(at % cells)];
            *most = rise.max(*most);
        }
        blocks
    }

    /// The tiles with a node that a tile can change.
    fn near(&self, (face, column, row): Key) -> Vec<Key> {
        let pad = (2 * self.reach * self.step) as i64;
        let places = |tile: usize| {
            let start = (tile * TILE_SIZE) as i64;
            let end = start + TILE_SIZE as i64 + pad;
            (start - pad..end)
                .step_by(TILE_SIZE / 4)
                .chain(std::iter::once(end - 1))
        };
        let mut keys: Vec<Key> = places(row)
            .flat_map(|y| places(column).map(move |x| (x, y)))
            .map(|(x, y)| {
                let (face, x, y) = texel_past(self.n, face, x, y);
                (face, x / TILE_SIZE, y / TILE_SIZE)
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// The lift at the nodes of a tile. The nodes at the edge of two tiles of
    /// a face are equal.
    fn nodes(&self, blocks: &HashMap<Key, Vec<u16>>, (face, column, row): Key) -> Vec<f32> {
        let (side, reach, step) = (self.side(), self.reach, self.step);
        let pad = 2 * reach;
        let width = side + 2 * pad;
        let place = |tile: usize, k: usize| {
            ((tile * side + k) as i64 - pad as i64) * step as i64 + step as i64 / 2
        };
        let mut rises = vec![0.0f32; width * width];
        for (at, rise) in rises.iter_mut().enumerate() {
            let (x, y) = (place(column, at % width), place(row, at / width));
            let (face, x, y) = texel_past(self.n, face, x, y);
            if let Some(blocks) = blocks.get(&(face, x / TILE_SIZE, y / TILE_SIZE)) {
                let block = |x: usize| x % TILE_SIZE / step;
                *rise = f32::from(blocks[block(y) * side + block(x)]);
            }
        }
        // Each pass works on the rows and turns the grid, so two passes work
        // on the rows and then on the columns.
        let turned = |from: &[f32], width: usize, span: usize, f: &dyn Fn(&[f32]) -> f32| {
            let (rows, out) = (from.len() / width, width + 1 - span);
            let mut to = vec![0.0; rows * out];
            for (y, row) in from.chunks_exact(width).enumerate() {
                for (x, part) in row.windows(span).enumerate() {
                    to[x * rows + y] = f(part);
                }
            }
            to
        };
        let most = |part: &[f32]| part.iter().copied().fold(0.0, f32::max);
        let weights: Vec<f32> = (0..2 * reach)
            .map(|k| {
                let far = (k as f64 + 0.5 - reach as f64) / reach as f64;
                (far * std::f64::consts::FRAC_PI_2).cos().powi(2) as f32
            })
            .collect();
        let total: f32 = weights.iter().sum();
        let mean = |part: &[f32]| {
            let sum: f32 = part.iter().zip(&weights).map(|(v, w)| v * w).sum();
            sum / total
        };
        let grid = turned(&rises, width, 2 * reach + 1, &most);
        let grid = turned(&grid, width, 2 * reach + 1, &most);
        let width = width - 2 * reach;
        let grid = turned(&grid, width, 2 * reach, &mean);
        turned(&grid, width, 2 * reach, &mean)
    }

    /// The nodes of a tile, where a node at the edge of a face has the largest
    /// lift of the faces that share it.
    fn joined(&self, key: Key) -> Vec<f32> {
        let (face, column, row) = key;
        let mut nodes = self.tiles[&key].clone();
        if !self.n.is_multiple_of(self.step) {
            return nodes;
        }
        let (side, last) = (self.side(), self.n / self.step);
        for (at, node) in nodes.iter_mut().enumerate() {
            let x = column * side + at % (side + 1);
            let y = row * side + at / (side + 1);
            let edge = |k: usize| k == 0 || k == last;
            if x > last || y > last || !(edge(x) || edge(y)) {
                continue;
            }
            let dir = face_dir(
                face,
                flat(self.n, (x * self.step) as f64),
                flat(self.n, (y * self.step) as f64),
            );
            for other in (0..FACES).filter(|&other| other != face) {
                *node = node.max(self.node_on(other, dir));
            }
        }
        nodes
    }

    /// The lift at the node of a face at a direction, or 0 if the face does
    /// not have the direction.
    fn node_on(&self, face: usize, dir: V3) -> f32 {
        let axis = face / 2;
        let depth = if face.is_multiple_of(2) {
            dir[axis]
        } else {
            -dir[axis]
        };
        let most = dir.iter().fold(0.0, |most: f64, c| most.max(c.abs()));
        if depth < most - 1e-9 {
            return 0.0;
        }
        let last = self.n / self.step;
        let index = |k: usize| {
            let part = (warp(dir[(axis + k) % 3] / depth) + 1.0) * 0.5;
            ((part * last as f64).round() as usize).min(last)
        };
        let (x, y, side) = (index(1), index(2), self.side());
        // The node can be in the tile before the edge and in the one after it.
        let tiles = |k: usize| [k / side, k.saturating_sub(1) / side];
        (tiles(y).into_iter())
            .flat_map(|row| tiles(x).map(|column| (column, row)))
            .find_map(|(column, row)| {
                let nodes = self.tiles.get(&(face, column, row))?;
                Some(nodes[(y - row * side) * (side + 1) + x - column * side])
            })
            .unwrap_or(0.0)
    }

    /// The lift at a place in a tile in texels, in whole meters.
    pub fn at(&self, key: Key, x: f64, y: f64) -> u16 {
        let Some(nodes) = self.tiles.get(&key) else {
            return 0;
        };
        let place = |x: f64| {
            let p = x / self.step as f64;
            (p as usize, p.fract() as f32)
        };
        let ((x, tx), (y, ty)) = (place(x), place(y));
        let width = self.side() + 1;
        let row = |y: usize| {
            let at = y * width + x;
            nodes[at] * (1.0 - tx) + nodes[at + 1] * tx
        };
        (row(y) * (1.0 - ty) + row(y + 1) * ty) as u16
    }
}
