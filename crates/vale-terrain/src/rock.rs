//! The bent rock layers under the ground, and how fast each layer erodes.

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
const CRACK: f64 = 0.6;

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

    /// The memory of the blocks that `other` does not share, in bytes.
    pub(crate) fn bytes_beside(&self, other: &RockMap) -> usize {
        self.changes(other) * BLOCK * BLOCK * 4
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
        all.extend(tiles.into_iter().map(|(key, tile)| (key, Arc::new(tile))));
    }

    /// Whether the two maps have equal rock.
    #[cfg(test)]
    pub(crate) fn equal(&self, other: &RockMap) -> bool {
        self.tiles == other.tiles
    }

    /// A map with the layers at one height over a circle.
    #[cfg(test)]
    pub(crate) fn disc(n: usize, center: V3, radius: f64, top: i16) -> RockMap {
        let mut tiles = Vec::new();
        for face in 0..crate::cube::FACES {
            let Some(rect) = crate::heightmap::brush_rect(n, face, center, radius) else {
                continue;
            };
            for by in rect.y0 / BLOCK..rect.y1.div_ceil(BLOCK) {
                for bx in rect.x0 / BLOCK..rect.x1.div_ceil(BLOCK) {
                    let mut tile = RockTile::plain();
                    tile.top.fill(top);
                    tile.part.fill(255);
                    tiles.push(((face, bx, by), tile));
                }
            }
        }
        let mut rock = RockMap::default();
        rock.set_tiles(n, tiles);
        rock
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;
    use crate::erode::{ErodeBrush, Erosion};
    use crate::flow::{Window, WindowHeights};
    use crate::heightmap::Heightmap;

    const N: usize = 1024;
    const MIDDLE: V3 = [1.0, 0.0, 0.0];

    /// A slope that goes down along one axis.
    fn slope() -> Heightmap {
        let mut map = Heightmap::with_tile_size(N, 64, 0);
        let elevation = map.elevation();
        for y in 256..768 {
            for x in 256..768 {
                let bumps = ((x * 37 + y * 91) % 17) as f64;
                map.set(0, x, y, elevation.level(500.0 + 2.0 * x as f64 + bumps));
            }
        }
        map
    }

    fn window(map: &Heightmap) -> WindowHeights {
        WindowHeights::new(map, Window::centered(MIDDLE, N, 1, 256))
    }

    fn brush() -> ErodeBrush {
        ErodeBrush {
            center: MIDDLE,
            radius: 40.0 * FRAC_PI_2 / N as f64,
            hardness: 0.4,
            flow: 1.0,
        }
    }

    fn drops(erosion: &mut Erosion) -> u64 {
        let step = erosion.steps(&[brush()], 2.0, 3);
        step.drops().iter().map(|&drop| u64::from(drop)).sum()
    }

    /// The rock where the ground of the slope is in the hard layer or in the
    /// soft layer below it.
    fn rock(hard: bool) -> RockMap {
        RockMap::disc(N, MIDDLE, 0.3, if hard { 1950 } else { 2400 })
    }

    #[test]
    fn hard_rock_erodes_less_than_soft_rock() {
        let map = slope();
        let sum = |rock| {
            let mut erosion = Erosion::window_alone(&window(&map));
            erosion.set_rock(rock);
            drops(&mut erosion)
        };
        let (hard, soft) = (sum(Some(rock(true))), sum(Some(rock(false))));
        assert!(hard > 0 && hard < soft, "{hard} and {soft}");
        // A map with no layers is the same as no map.
        assert_eq!(sum(None), sum(Some(RockMap::default())));
    }

    #[test]
    fn an_empty_map_gives_equal_steps() {
        let map = slope();
        let levels = |rock| {
            let mut erosion = Erosion::window_alone(&window(&map));
            erosion.set_rock(rock);
            erosion.set_branching(3, 0.5);
            drops(&mut erosion);
            erosion.levels().to_vec()
        };
        assert!(levels(None) == levels(Some(RockMap::default())));
        let far = RockMap::disc(N, [-1.0, 0.0, 0.0], 0.1, 0);
        assert!(levels(None) == levels(Some(far)));
    }

    #[test]
    fn a_moved_window_keeps_the_rock() {
        let map = slope();
        let sum = |rock| {
            let mut erosion = Erosion::window_alone(&window(&map));
            erosion.set_rock(rock);
            drops(&mut erosion.moved(&window(&map), None))
        };
        assert!(sum(Some(rock(true))) < sum(Some(rock(false))));
    }

    #[test]
    fn the_steps_of_the_heightmap_hold_the_rock() {
        let mut map = slope();
        let (a, b) = (rock(true), rock(false));
        map.set_rock(a.clone());
        map.begin_stroke();
        map.set_rock(b.clone());
        assert!(map.snapshot().rock().same(&b));
        map.cancel_stroke();
        assert!(map.rock().same(&a));

        map.begin_stroke();
        assert!(!map.end_stroke(), "a stroke with no change");
        map.begin_stroke();
        map.set_rock(b.clone());
        assert!(map.end_stroke());
        assert!(map.undo_memory_bytes() > 0);
        assert!(map.undo() && map.rock().same(&a));
        assert!(map.redo() && map.rock().same(&b));

        map.fill(9);
        assert!(map.rock().is_empty());
        assert!(map.undo() && map.rock().same(&b));
    }

    #[test]
    fn plain_rock_has_a_factor_of_one() {
        assert_eq!(RockMap::default().factor(MIDDLE, 100.0), 1.0);
        let far = RockMap::disc(N, [-1.0, 0.0, 0.0], 0.1, 0);
        assert_eq!(far.factor(MIDDLE, 100.0), 1.0);
        assert_eq!(far.layer(MIDDLE, 100.0), None);
        assert!(rock(true).factor(MIDDLE, 1524.0) < rock(false).factor(MIDDLE, 1524.0));
    }
}
