//! A throwaway prototype: each rock cell has its own stack of rock pieces.
//!
//! A stroke that lifts the land adds random rock at the bottom of each cell,
//! as thick as the lift there. Erosion takes rock from the top. The stacks are
//! only in memory, in one block for each tile of the heightmap. An empty cell
//! is plain rock, or the sea.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::f64::consts::TAU;
use std::sync::Arc;

use crate::cube::{FACES, face_dir, face_of, unwarp, warp};
use crate::erode::RateAt;
use crate::heightmap::Mode;
use crate::math::V3;

mod fold;

pub(crate) use fold::FoldChange;
pub use fold::FoldRock;

/// The side of a rock cell, in texels.
pub const ROCK_STACK_CELL: usize = 2;
/// The most pieces in a cell.
pub const ROCK_STACK_PIECES: usize = 12;
/// The type that `Heightmap::rock_stack_types` gives for the sea.
pub const ROCK_STACK_SEA: u8 = u8::MAX;
/// The hardness of each rock type, from 0 to 1. Type 0 is plain rock, 1 to 5
/// are hard, 6 to 10 are soft, 11 is lava, and 12 is loose material.
pub const ROCK_STACK_HARDNESS: [f64; 13] = [
    0.3, 0.95, 0.8, 0.88, 1.0, 0.75, 0.05, 0.15, 0.0, 0.2, 0.1, 0.95, 0.0,
];
/// The color of each rock type in a test view.
pub const ROCK_STACK_COLORS: [[u8; 3]; 13] = [
    [176, 176, 170],
    [58, 92, 140],
    [84, 70, 128],
    [40, 116, 120],
    [110, 64, 96],
    [70, 78, 92],
    [246, 224, 160],
    [240, 180, 110],
    [222, 214, 190],
    [232, 150, 120],
    [212, 200, 110],
    [214, 52, 24],
    [250, 250, 90],
];

const LOOSE: u8 = 12;

/// True: a stroke of the mode brings new random rock where it lifts the
/// ground. These are the modes that model land or the sea floor. The rock of
/// the other modes is plain or loose.
fn brings_rock(mode: Mode) -> bool {
    match mode {
        Mode::Mountains
        | Mode::Range
        | Mode::Folds
        | Mode::Uplift
        | Mode::Basin
        | Mode::Island
        | Mode::Compress
        | Mode::IslandChain
        | Mode::Margin
        | Mode::OceanRidge
        | Mode::AbyssalHills
        | Mode::Trench
        | Mode::Plateau
        | Mode::Scarp
        | Mode::Seamounts
        | Mode::Hotspot => true,
        Mode::Raise
        | Mode::Lower
        | Mode::Smooth
        | Mode::Flatten
        | Mode::Paint
        | Mode::Warp
        | Mode::Push
        | Mode::Noise
        | Mode::Coastline
        | Mode::Erode
        | Mode::Carve
        | Mode::Ridge
        | Mode::Deposit
        | Mode::Weather
        | Mode::Shape
        | Mode::Terrace => false,
    }
}
/// The size of the thickness noise, in radians.
const NOISE_SIZE: f64 = 0.08;
/// The rock over this height above and below a place sets its hardness, in
/// meters.
const BLEND_M: f64 = 90.0;
/// The most meters that a cell counts as added.
const MOST_ADDED: u16 = 40_000;
/// The limit of the memory of the kept states of the tiles, in bytes.
const KEEP_BYTES: usize = 512 << 20;

/// The size of the stacks in memory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RockStackStats {
    /// The cells with a stack that is not only plain rock.
    pub painted: usize,
    /// The mean number of pieces in a painted cell.
    pub mean_pieces: f64,
    /// The painted cells with the most pieces.
    pub full: usize,
    /// The memory of the present stacks.
    pub bytes: usize,
    /// The memory of the states that undo can need. They share blocks with the
    /// present stacks.
    pub kept_bytes: usize,
}

fn mix(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// A number from 0 to 1 for a place on a lattice.
fn random(at: [i64; 3], seed: u64) -> f64 {
    let step = |h: u64, v: i64| mix(h.wrapping_add(v as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let h = at.into_iter().fold(mix(seed.wrapping_add(1)), step);
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Gradient noise in space, from about -1 to 1.
fn noise(p: V3, seed: u64) -> f64 {
    let low = p.map(f64::floor);
    let part = [0, 1, 2].map(|a| p[a] - low[a]);
    let ease = part.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let mut sum = 0.0;
    for corner in 0..8usize {
        let step = [0, 1, 2].map(|a| (corner >> a & 1) as f64);
        let at = [0, 1, 2].map(|a| (low[a] + step[a]) as i64);
        let z = random(at, seed) * 2.0 - 1.0;
        let (s, c) = (random(at, seed ^ 0x5bd1) * TAU).sin_cos();
        let flat = (1.0 - z * z).sqrt();
        let slope = [c * flat, s * flat, z];
        let (mut dot, mut weight) = (0.0, 1.0);
        for a in 0..3 {
            dot += slope[a] * (part[a] - step[a]);
            weight *= if step[a] > 0.0 {
                ease[a]
            } else {
                1.0 - ease[a]
            };
        }
        sum += dot * weight;
    }
    sum * 1.6
}

/// The rock that a stroke does at its end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StackStroke {
    pub mode: Mode,
    pub seed: u64,
}

/// The place of a tile on the sphere.
#[derive(Clone, Copy)]
pub(crate) struct TilePlace {
    pub face: usize,
    pub x0: usize,
    pub y0: usize,
    /// The side of a face and of a tile, in texels.
    pub n: usize,
    pub tile: usize,
}

/// The random layers of one stroke in one tile. The thickness of each layer
/// is on a coarse grid, which the tiles share at their edges.
struct Source {
    seed: u64,
    first: u64,
    /// The cells between two nodes, and the nodes on a side.
    step: usize,
    side: usize,
    dirs: Vec<V3>,
    layers: Vec<(u8, Vec<f32>)>,
}

impl Source {
    fn new(seed: u64, place: TilePlace) -> Source {
        let cells = place.tile.div_ceil(ROCK_STACK_CELL);
        let step = (place.n / 256).clamp(1, 8);
        let side = cells.div_ceil(step) + 1;
        let flat = |first: usize, k: usize| {
            let texel = (first + k * step * ROCK_STACK_CELL).min(place.n);
            unwarp(texel as f64 / place.n as f64 * 2.0 - 1.0)
        };
        let dirs = (0..side * side)
            .map(|i| {
                let (a, b) = (flat(place.x0, i % side), flat(place.y0, i / side));
                face_dir(place.face, a, b)
            })
            .collect();
        Source {
            seed,
            first: u64::from(random([1, 1, 1], seed) > 0.5),
            step,
            side,
            dirs,
            layers: Vec::new(),
        }
    }

    /// Makes one more layer below the others.
    fn grow(&mut self) {
        let k = self.layers.len() as u64;
        let r = |part: i64| random([k as i64, part, 0], self.seed.wrapping_add(13));
        let hard = (k + self.first).is_multiple_of(2);
        let mean = if hard {
            200.0 + 350.0 * r(1)
        } else {
            250.0 + 600.0 * r(1)
        };
        let kind = (if hard { 1 } else { 6 }) + (r(2) * 5.0) as u8;
        let seed = mix(self.seed.wrapping_add(100 + k));
        // Each layer has its own noise, so a layer can end at a place.
        let thick = |d: &V3| {
            let vary = 1.0 + 1.5 * noise(d.map(|c| c / NOISE_SIZE), seed);
            (mean * vary.max(0.0)) as f32
        };
        let grid = self.dirs.iter().map(thick).collect();
        self.layers.push((kind, grid));
    }

    /// The type and the thickness of a layer at a cell.
    fn layer(&mut self, k: usize, x: usize, y: usize) -> (u8, f64) {
        while self.layers.len() <= k {
            self.grow();
        }
        let (kind, grid) = &self.layers[k];
        let part = |c: usize| ((c % self.step) as f64 + 0.5) / self.step as f64;
        let (tx, ty) = (part(x), part(y));
        let at = y / self.step * self.side + x / self.step;
        let row = |at: usize| f64::from(grid[at]) * (1.0 - tx) + f64::from(grid[at + 1]) * tx;
        (*kind, row(at) * (1.0 - ty) + row(at + self.side) * ty)
    }
}

/// The rock of one cell: the type and the thickness in whole meters of each
/// piece, from the top down.
#[derive(Default)]
struct Column {
    pieces: Vec<(u8, u16)>,
    /// The meters of rock that strokes added at the bottom.
    added: u16,
}

impl Column {
    fn thickness(&self) -> u16 {
        self.pieces.iter().map(|p| p.1).sum()
    }

    fn add_bottom(&mut self, kind: u8, thick: u16) {
        match self.pieces.last_mut() {
            Some(last) if last.0 == kind => last.1 += thick,
            _ if thick > 0 => self.pieces.push((kind, thick)),
            _ => {}
        }
    }

    fn add_top(&mut self, kind: u8, thick: u16) {
        match self.pieces.first_mut() {
            Some(first) if first.0 == kind => first.1 += thick,
            _ if thick > 0 => self.pieces.insert(0, (kind, thick)),
            _ => {}
        }
    }

    fn take_top(&mut self, mut depth: u16) {
        while depth > 0 && !self.pieces.is_empty() {
            let part = depth.min(self.pieces[0].1);
            self.pieces[0].1 -= part;
            depth -= part;
            if self.pieces[0].1 == 0 {
                self.pieces.remove(0);
            }
        }
    }

    fn take_bottom(&mut self, mut depth: u16) {
        while depth > 0
            && let Some(last) = self.pieces.last_mut()
        {
            let part = depth.min(last.1);
            last.1 -= part;
            depth -= part;
            if last.1 == 0 {
                self.pieces.pop();
            }
        }
    }

    /// Makes the pieces as thick as the ground.
    fn fit(&mut self, ground: u16) {
        let now = self.thickness();
        if now > ground {
            self.take_top(now - ground);
        } else {
            self.add_bottom(0, ground - now);
        }
    }

    /// Adds the rock of a stroke at the bottom.
    fn lift(&mut self, mut up: u16, source: &mut Source, x: usize, y: usize, least: u16) {
        if self.added > MOST_ADDED - up.min(MOST_ADDED) {
            self.added = 0;
        }
        if self.added > 0
            && let Some(last) = self.pieces.last_mut()
        {
            let part = least.saturating_sub(last.1).min(up);
            last.1 += part;
            self.added += part;
            up -= part;
        }
        let to = f64::from(self.added) + f64::from(up);
        let (mut bottom, mut k) = (0.0, 0);
        while up > 0 {
            let (kind, thick) = source.layer(k, x, y);
            bottom += thick;
            let end = bottom.round().min(to) as u16;
            if end > self.added {
                self.add_bottom(kind, end - self.added);
                up -= end - self.added;
                self.added = end;
            }
            k += 1;
        }
    }

    /// Merges the thinnest piece into a neighbor until the cell has few.
    fn limit(&mut self) {
        while self.pieces.len() > ROCK_STACK_PIECES {
            let thinnest = (0..self.pieces.len()).min_by_key(|&k| self.pieces[k].1);
            let k = thinnest.expect("the cell has pieces");
            let thin = self.pieces.remove(k);
            self.pieces[k.saturating_sub(1)].1 += thin.1;
        }
        // Two pieces of one type can now touch.
        self.pieces.dedup_by(|b, a| {
            a.0 == b.0 && {
                a.1 += b.1;
                true
            }
        });
        // Plain rock needs no memory.
        if self.pieces.iter().all(|p| p.0 == 0) {
            self.pieces.clear();
            self.added = 0;
        }
    }
}

/// The mean hardness around a height, of pieces from the top down. The top
/// piece goes on above the ground, and the last one below it.
fn mean_hardness(mut pieces: impl Iterator<Item = (u8, f64)>, mut top: f64, meters: f64) -> f64 {
    let (high, low) = (meters + BLEND_M, meters - BLEND_M);
    let (mut sum, mut from) = (0.0, high);
    let mut kind = 0;
    while from > low {
        let to = match pieces.next() {
            Some(piece) => {
                kind = piece.0;
                top -= piece.1;
                top.max(low)
            }
            None => low,
        };
        if to < from {
            sum += (from - to) * ROCK_STACK_HARDNESS[usize::from(kind)];
            from = to;
        }
    }
    sum / (high - low)
}

/// The stacks of the cells of one tile, row by row.
#[derive(Debug, PartialEq)]
pub(crate) struct Block {
    side: usize,
    /// The first piece of each row.
    rows: Box<[u32]>,
    /// The end of the pieces of each cell, from the first piece of its row.
    ends: Box<[u16]>,
    added: Box<[u16]>,
    kinds: Box<[u8]>,
    thick: Box<[u16]>,
}

impl Block {
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        let row = self.rows[i / self.side] as usize;
        let from = match i % self.side {
            0 => 0,
            _ => self.ends[i - 1] as usize,
        };
        row + from..row + self.ends[i] as usize
    }

    fn pieces(&self, i: usize) -> impl Iterator<Item = (u8, u16)> + '_ {
        self.range(i).map(|k| (self.kinds[k], self.thick[k]))
    }

    /// The type of the top piece.
    fn top(&self, i: usize) -> u8 {
        self.pieces(i).next().map_or(0, |p| p.0)
    }

    /// The mean hardness around a height.
    fn hardness(&self, i: usize, meters: f64) -> f64 {
        let top = self.pieces(i).map(|p| f64::from(p.1)).sum();
        let pieces = self.pieces(i).map(|(kind, t)| (kind, f64::from(t)));
        mean_hardness(pieces, top, meters)
    }

    fn bytes(&self) -> usize {
        self.rows.len() * 4
            + (self.ends.len() + self.added.len() + self.thick.len()) * 2
            + self.kinds.len()
    }
}

/// The changes that a stroke makes in one tile. The grounds are in whole
/// meters, for each cell.
pub(crate) struct TileChange {
    pub index: usize,
    pub place: TilePlace,
    pub old: Vec<u16>,
    pub new: Vec<u16>,
}

/// The kept state of a tile, by the tile and the hash of its heights.
type Key = (usize, u64);

/// The stacks of a heightmap.
pub(crate) struct RockStacks {
    pub seed: u64,
    /// The least thickness of the last layer before new rock starts.
    pub min_layer: u16,
    pub blocks: Vec<Option<Arc<Block>>>,
    /// The open stroke. `None`: it brings no new rock.
    pub stroke: Option<StackStroke>,
    /// The folds of the open stroke.
    pub fold: Option<FoldRock>,
    kept: HashMap<Key, (Option<Arc<Block>>, u64)>,
    order: VecDeque<(Key, u64)>,
    kept_bytes: usize,
    keep_limit: usize,
    count: u64,
    pub dirty: BTreeSet<usize>,
}

impl RockStacks {
    pub fn new(seed: u64, tiles: usize) -> RockStacks {
        RockStacks {
            seed,
            min_layer: 0,
            blocks: vec![None; tiles],
            stroke: None,
            fold: None,
            kept: HashMap::new(),
            order: VecDeque::new(),
            kept_bytes: 0,
            keep_limit: KEEP_BYTES,
            count: 0,
            dirty: (0..tiles).collect(),
        }
    }

    /// The block of a tile after the open stroke.
    pub fn changed(&self, change: &TileChange) -> Option<Arc<Block>> {
        let TileChange {
            index,
            place,
            old,
            new,
        } = change;
        let before = self.blocks[*index].as_deref();
        if before.is_none() && self.stroke.is_none() {
            return None;
        }
        let rule = self.stroke.map(|s| s.mode.rock_rule());
        let follow = rule == Some(crate::rock::RockRule::Follow);
        // The rock goes down with the ground.
        let sinks =
            (self.stroke).is_some_and(|s| matches!(s.mode, Mode::Lower | Mode::Warp | Mode::Push));
        let put = match self.stroke.map(|s| s.mode) {
            Some(Mode::Erode | Mode::Weather | Mode::Deposit) => LOOSE,
            _ => 0,
        };
        let mut source = (self.stroke)
            .filter(|s| brings_rock(s.mode))
            .map(|s| Source::new(mix(mix(self.seed).wrapping_add(s.seed)), *place));
        let side = place.tile.div_ceil(ROCK_STACK_CELL);
        let mut rows = Vec::with_capacity(side);
        let (mut ends, mut added) = (Vec::with_capacity(side * side), Vec::new());
        let (mut kinds, mut thick) = (Vec::new(), Vec::new());
        let mut cell = Column::default();
        for i in 0..side * side {
            if i % side == 0 {
                rows.push(kinds.len() as u32);
            }
            cell.pieces.clear();
            cell.added = 0;
            if let Some(before) = before {
                cell.pieces.extend(before.pieces(i));
                cell.added = before.added[i];
            }
            let (old, new) = (old[i], new[i]);
            if new == 0 {
                cell.pieces.clear();
                cell.added = 0;
            } else if let Some(fold) = &self.fold
                && fold.cut(
                    place.face,
                    place.x0 / ROCK_STACK_CELL + i % side,
                    place.y0 / ROCK_STACK_CELL + i / side,
                    new,
                    &mut cell,
                )
            {
                cell.limit();
            } else if old != new {
                cell.fit(old);
                match &mut source {
                    _ if new < old && sinks => cell.take_bottom(old - new),
                    _ if new < old => cell.take_top(old - new),
                    Some(source) => {
                        cell.lift(new - old, source, i % side, i / side, self.min_layer);
                    }
                    None if follow || self.stroke.is_none() => cell.add_bottom(0, new - old),
                    None => cell.add_top(put, new - old),
                }
                cell.limit();
            }
            for &(kind, t) in &cell.pieces {
                kinds.push(kind);
                thick.push(t);
            }
            ends.push((kinds.len() - rows[i / side] as usize) as u16);
            added.push(cell.added);
        }
        if kinds.is_empty() {
            return None;
        }
        Some(Arc::new(Block {
            side,
            rows: rows.into(),
            ends: ends.into(),
            added: added.into(),
            kinds: kinds.into(),
            thick: thick.into(),
        }))
    }

    /// Keeps the present block of a tile for the heights with a hash.
    pub fn keep(&mut self, index: usize, hash: u64) {
        let size = |b: &Option<Arc<Block>>| 64 + b.as_ref().map_or(0, |b| b.bytes());
        let (key, block) = ((index, hash), self.blocks[index].clone());
        self.count += 1;
        self.kept_bytes += size(&block);
        if let Some((old, _)) = self.kept.insert(key, (block, self.count)) {
            self.kept_bytes -= size(&old);
        }
        self.order.push_back((key, self.count));
        while self.kept_bytes > self.keep_limit {
            let Some((key, stamp)) = self.order.pop_front() else {
                break;
            };
            if self.kept.get(&key).is_some_and(|k| k.1 == stamp)
                && let Some((old, _)) = self.kept.remove(&key)
            {
                self.kept_bytes -= size(&old);
            }
        }
    }

    /// Puts back the block of a tile for the heights with a hash.
    pub fn find(&mut self, index: usize, hash: u64) {
        self.blocks[index] = self.kept.get(&(index, hash)).and_then(|k| k.0.clone());
        self.dirty.insert(index);
    }

    pub fn tops(&self, index: usize) -> Option<Vec<u8>> {
        let block = self.blocks[index].as_ref()?;
        Some((0..block.side * block.side).map(|i| block.top(i)).collect())
    }

    pub fn pieces_of(&self, index: usize, cell: usize) -> Vec<(u8, u16)> {
        let block = self.blocks[index].as_ref();
        block.map_or(Vec::new(), |b| b.pieces(cell).collect())
    }

    pub fn top_of(&self, index: usize, cell: usize) -> u8 {
        self.blocks[index].as_ref().map_or(0, |b| b.top(cell))
    }

    #[cfg(test)]
    pub fn thickness(&self, index: usize, cell: usize) -> Option<u16> {
        let block = self.blocks[index].as_ref()?;
        (!block.range(cell).is_empty()).then(|| block.pieces(cell).map(|p| p.1).sum())
    }

    pub fn stats(&self) -> RockStackStats {
        let mut stats = RockStackStats {
            kept_bytes: self.kept_bytes,
            ..RockStackStats::default()
        };
        let mut pieces = 0;
        for block in self.blocks.iter().flatten() {
            stats.bytes += block.bytes();
            pieces += block.kinds.len();
            for i in 0..block.side * block.side {
                let len = block.range(i).len();
                stats.painted += usize::from(len > 0);
                stats.full += usize::from(len == ROCK_STACK_PIECES);
            }
        }
        stats.mean_pieces = pieces as f64 / stats.painted.max(1) as f64;
        stats
    }

    /// The factor of the erosion rate at a direction and a height, from the
    /// present stacks.
    pub fn rate_at(&self, n: usize, tile: usize) -> Arc<RateAt> {
        let blocks = self.blocks.clone();
        let per_side = n.div_ceil(tile);
        let side = tile.div_ceil(ROCK_STACK_CELL);
        debug_assert_eq!(blocks.len(), FACES * per_side * per_side);
        // Bilinear interpolation stops at the edge of a face.
        let most = n.div_ceil(ROCK_STACK_CELL) - 1;
        Arc::new(move |dir, meters| {
            if meters <= 0.0 {
                return 1.0;
            }
            let (face, a, b) = face_of(dir);
            let place = |a: f64| {
                let p = (warp(a) + 1.0) * 0.5 * n as f64 / ROCK_STACK_CELL as f64 - 0.5;
                let p = p.clamp(0.0, most as f64);
                (p as usize, p.fract())
            };
            let ((x, tx), (y, ty)) = (place(a), place(b));
            let at = |x: usize, y: usize| {
                let (x, y) = (x.min(most), y.min(most));
                let index = (face * per_side + y / side) * per_side + x / side;
                match &blocks[index] {
                    Some(block) => block.hardness(y % side * side + x % side, meters),
                    None => ROCK_STACK_HARDNESS[0],
                }
            };
            let row = |y: usize| at(x, y) * (1.0 - tx) + at(x + 1, y) * tx;
            let hard = row(y) * (1.0 - ty) + row(y + 1) * ty;
            // The contrast of the present rock layers.
            ((ROCK_STACK_HARDNESS[0] - hard) * 14f64.ln()).exp()
        })
    }
}

/// The hash of the levels of a tile.
pub(crate) fn hash_levels(levels: &[u16]) -> u64 {
    let mut h = levels.len() as u64;
    for four in levels.chunks(4) {
        let v = four.iter().fold(0, |v, &l| v << 16 | u64::from(l));
        h = (h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    }
    mix(h)
}
