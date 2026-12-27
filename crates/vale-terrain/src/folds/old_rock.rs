//! The first model of the folded rock, to compare with the rock stacks: the bent
//! rock layers under the ground, and how fast each layer erodes.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::cube::{face_dir, face_of, unwarp, warp};
use crate::math::V3;

/// The side of a block of rock, in texels.
pub(crate) const BLOCK: usize = 64;

/// The layers from the top down: the depth of the bottom in meters, and
/// whether the rock is hard. The last layer has no bottom.
const LAYERS: [(f64, bool); 8] = [
    (260.0, false),
    (600.0, true),
    (1150.0, false),
    (1480.0, true),
    (2150.0, false),
    (2500.0, true),
    (3300.0, false),
    (f64::MAX, true),
];

/// The hardness of the top layer, from 0 to 1. It holds the plain beside a
/// belt.
const TOP_HARD: f64 = 0.05;

/// The softest rock erodes this number of times as fast as the hardest.
const CONTRAST: f64 = 14.0;

/// The hardness of the rock that erodes as fast as ground with no layers.
const EVEN: f64 = 0.3;

/// The part of the hardness that a full crack takes away.
pub(crate) const CRACK: f64 = 0.6;

/// The hardness is a mean over this number of meters to each side of a
/// height.
const BLEND_M: i32 = 80;

/// The layer at a height in meters above the top of the layers.
fn layer(r: f64) -> usize {
    LAYERS.iter().position(|l| -r < l.0).unwrap_or(7)
}

/// The hardness at a height in meters above the top of the layers.
fn hardness(r: f64) -> f64 {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let depth = LAYERS[LAYERS.len() - 2].0 as i32 + 2 * BLEND_M;
        let hard = |r: i32| match layer(f64::from(r)) {
            0 => TOP_HARD,
            k => f64::from(u8::from(LAYERS[k].1)),
        };
        (0..=depth)
            .map(|k| {
                let steps = (-4..=4).map(|step| hard(BLEND_M - k + step * BLEND_M / 4));
                (steps.sum::<f64>() / 9.0) as f32
            })
            .collect()
    });
    let k = (f64::from(BLEND_M) - r).max(0.0) as usize;
    f64::from(table[k.min(table.len() - 1)])
}

/// The rock of a square of texels, in row order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RockTile {
    /// The height of the top of the layers, in meters.
    pub top: Vec<i16>,
    /// The part of the layers in the rock. The rest is plain rock.
    pub part: Vec<u8>,
    /// The part of a crack.
    pub crack: Vec<u8>,
}

impl RockTile {
    pub fn plain() -> RockTile {
        RockTile {
            top: vec![0; BLOCK * BLOCK],
            part: vec![0; BLOCK * BLOCK],
            crack: vec![0; BLOCK * BLOCK],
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
    /// The height of the top of the layers at 4 texels, in meters.
    tops: [i16; 4],
    cracks: [u8; 4],
    part: u8,
}

impl RockPlace {
    /// The factor of the erosion at a height in meters. It is a mean of the 4
    /// texels, so a thin layer on a slope has no gaps.
    pub fn factor(&self, meters: f64) -> f64 {
        if self.part == 0 {
            return 1.0;
        }
        let sum: f64 = (self.tops.iter().zip(&self.cracks))
            .map(|(&top, &crack)| {
                let crack = f64::from(crack) / 255.0;
                EVEN - hardness(meters - f64::from(top)) * (1.0 - CRACK * crack)
            })
            .sum();
        (0.25 * sum * CONTRAST.ln() * f64::from(self.part) / 255.0).exp()
    }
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

    /// How fast the ground erodes at a direction and a height in meters. 1 is
    /// plain rock.
    pub fn factor(&self, dir: V3, meters: f64) -> f64 {
        self.place(dir, 1).factor(meters)
    }

    /// The number of the layer at a direction and a height in meters, from
    /// the top down. `None`: the rock is plain.
    pub fn layer(&self, dir: V3, meters: f64) -> Option<usize> {
        if self.is_empty() {
            return None;
        }
        let (face, x, y) = texel_at(self.n, dir);
        let (top, part, _) = self.texel(face, x, y);
        (part >= 38).then(|| layer(meters - f64::from(top)))
    }

    /// The top, the part of the layers, and the part of a crack at a texel.
    fn texel(&self, face: usize, x: usize, y: usize) -> (i16, u8, u8) {
        let (key, at) = block_of(face, x, y);
        (self.tiles.get(&key)).map_or((0, 0, 0), |t| (t.top[at], t.part[at], t.crack[at]))
    }

    /// The rock at a direction, and at the 4 texels at `reach` texels from
    /// it.
    pub(crate) fn place(&self, dir: V3, reach: usize) -> RockPlace {
        if self.is_empty() {
            return RockPlace::default();
        }
        let (face, x, y) = texel_at(self.n, dir);
        let here = self.texel(face, x, y);
        if here.1 == 0 {
            return RockPlace::default();
        }
        let (x, y, r) = (x as i64, y as i64, reach as i64);
        let around = [(x - r, y), (x + r, y), (x, y - r), (x, y + r)].map(|(x, y)| {
            let (face, x, y) = texel_past(self.n, face, x, y);
            let there = self.texel(face, x, y);
            if there.1 > 0 { there } else { here }
        });
        RockPlace {
            tops: around.map(|t| t.0),
            cracks: around.map(|t| t.2),
            part: here.1,
        }
    }

    /// Sets blocks of a map with `n` texels along one side of a face.
    pub(crate) fn set_tiles(&mut self, n: usize, tiles: Vec<(BlockKey, RockTile)>) {
        if tiles.is_empty() {
            return;
        }
        self.n = n;
        let all = Arc::make_mut(&mut self.tiles);
        all.extend(tiles.into_iter().map(|(key, tile)| (key, Arc::new(tile))));
    }
}
