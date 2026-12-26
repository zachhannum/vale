//! The rock at a height, for the erosion of a stroke.

use std::sync::OnceLock;

use super::*;
use crate::cube::Elevation;

/// The softest rock erodes this number of times as fast as the hardest.
const CONTRAST: f64 = 14.0;

/// The hardness of the rock that erodes as fast as ground with no layers.
const EVEN: f64 = 0.3;

/// The part of the hardness that a full crack takes away.
const CRACK: f64 = 0.6;

/// An erosion with cells of this number of texels or more reads so many
/// blocks that the means of the blocks take too much memory.
const COARSE: usize = 8;

/// The top of the list at a place.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RockTop {
    pub list: u8,
    pub crack: u8,
    /// The height in meters.
    pub top: f32,
}

/// The rock at 4 places around a cell of the erosion.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RockPlace {
    /// Each place with the thickness of its layers, as a part of the list.
    tops: [(RockTop, f32); 4],
}

/// The ground and the rock of a heightmap at one moment. A stroke that wears
/// the ground down reads it, because the top of the list stays in the stroke.
pub struct RockGround {
    pub(super) ground: Heightmap,
    pub(super) rock: RockMap,
    /// The `block_ground` of each block. It is empty if a cell is one texel.
    means: Vec<OnceLock<Box<[u16]>>>,
}

impl RockGround {
    /// `None`: the heightmap has no rock layers.
    pub fn new(map: &Heightmap) -> Option<Arc<RockGround>> {
        let rock = map.rock()?.clone();
        let blocks = match rock.cell {
            1 => 0,
            _ => FACES * rock.n.div_ceil(ROCK_BLOCK).pow(2),
        };
        Some(Arc::new(RockGround {
            ground: map.snapshot(),
            rock,
            means: (0..blocks).map(|_| OnceLock::new()).collect(),
        }))
    }

    pub fn rock(&self) -> &RockMap {
        &self.rock
    }

    /// The depth in the list of its place, at a direction and a height in
    /// meters. The depth is in meters of the list, for `RockList::layer`.
    pub fn depth(&self, dir: V3, meters: f64) -> f64 {
        let (face, x, y) = texel_at(self.rock.n, dir);
        let top = self.texel(face, x, y, true);
        let stretch = self
            .rock
            .lists
            .get(&top.list)
            .map_or(1.0, |l| l.stretch(dir));
        (f64::from(top.top) - meters) / stretch
    }

    /// The ground of the cell that holds a texel, as in `block_ground`.
    /// With `keep`, it keeps the ground of the block of the cell.
    fn mean(&self, face: usize, x: usize, y: usize, keep: bool) -> u16 {
        let (n, cell) = (self.rock.n, self.rock.cell);
        if cell > 1 && keep {
            let key = RockKey {
                face,
                x: x / ROCK_BLOCK,
                y: y / ROCK_BLOCK,
            };
            let blocks = n.div_ceil(ROCK_BLOCK);
            let block = self.means[(face * blocks + key.y) * blocks + key.x]
                .get_or_init(|| block_ground(&self.ground, key, cell).into());
            let at = |x: usize| x % ROCK_BLOCK / cell;
            return block[at(y) * (ROCK_BLOCK / cell) + at(x)];
        }
        let texels = |x: usize| x / cell * cell..((x / cell + 1) * cell).min(n);
        let sum = texels(y)
            .flat_map(|y| texels(x).map(move |x| (x, y)))
            .map(|(x, y)| u32::from(self.ground.texel(face, x, y)))
            .sum();
        whole_ground(
            self.ground.elevation(),
            sum,
            texels(x).len() * texels(y).len(),
        )
    }

    /// The top of the list at the cell that holds a texel.
    pub(super) fn cell_top(&self, face: usize, x: usize, y: usize, keep: bool) -> RockTop {
        self.top_of(self.rock.cell_of(face, x, y), self.mean(face, x, y, keep))
    }

    /// The top of the list at a cell with a ground, as in `block_ground`.
    pub(super) fn top_of(&self, cell: RockCell, ground: u16) -> RockTop {
        RockTop {
            list: match cell.list {
                0 => self.rock.current,
                list => list,
            },
            crack: cell.crack,
            top: (i32::from(ground) + i32::from(cell.gone)) as f32,
        }
    }

    /// A texel of each of the 4 cells around a place on the grid of a face,
    /// and the weight of the cell. The weight is linear between the centers
    /// of the cells.
    pub(super) fn around(&self, face: usize, x: f64, y: f64) -> [((usize, usize, usize), f64); 4] {
        let (n, cell) = (self.rock.n, self.rock.cell as i64);
        let place = |x: f64| {
            let p = x / cell as f64 - 0.5;
            (p.floor() as i64, p - p.floor())
        };
        let ((cx, tx), (cy, ty)) = (place(x), place(y));
        let texel = |k: i64| k * cell + cell / 2;
        let at = |dx: i64, dy: i64| texel_past(n, face, texel(cx + dx), texel(cy + dy));
        [
            (at(0, 0), (1.0 - tx) * (1.0 - ty)),
            (at(1, 0), tx * (1.0 - ty)),
            (at(0, 1), (1.0 - tx) * ty),
            (at(1, 1), tx * ty),
        ]
    }

    /// The top of the list at a texel, between the centers of the 4 cells
    /// around it.
    fn texel(&self, face: usize, x: usize, y: usize, keep: bool) -> RockTop {
        if self.rock.cell == 1 {
            return self.cell_top(face, x, y, keep);
        }
        let around = self.around(face, x as f64 + 0.5, y as f64 + 0.5);
        mean_top(&around.map(|((face, x, y), w)| (self.cell_top(face, x, y, keep), w)))
    }

    /// The rock at the 4 texels at `reach` texels from a direction.
    pub(crate) fn place(&self, dir: V3, reach: usize) -> RockPlace {
        let (face, x, y) = texel_at(self.rock.n, dir);
        let (x, y, r) = (x as i64, y as i64, reach as i64);
        let keep = 2 * reach < COARSE;
        let mut last: Option<(u8, f32)> = None;
        let tops = [(x - r, y), (x + r, y), (x, y - r), (x, y + r)].map(|(x, y)| {
            let (face, x, y) = texel_past(self.rock.n, face, x, y);
            let top = self.texel(face, x, y, keep);
            let stretch = match last {
                Some((list, stretch)) if list == top.list => stretch,
                _ => (self.rock.lists.get(&top.list)).map_or(1.0, |l| l.stretch(dir)) as f32,
            };
            last = Some((top.list, stretch));
            (top, stretch)
        });
        RockPlace { tops }
    }

    /// How fast the ground at a place and at a height in meters erodes. 1 is
    /// ground with no layers, and the ground at 0 m and below has none. It is
    /// a mean of the 4 texels, so a thin layer on a slope has no gaps.
    pub(crate) fn factor(&self, place: &RockPlace, meters: f64) -> f64 {
        if meters <= 0.0 {
            return 1.0;
        }
        let sum: f64 = (place.tops.iter())
            .map(|(top, stretch)| {
                // A damaged file can have a cell with no list.
                let Some(list) = self.rock.lists.get(&top.list) else {
                    return 0.0;
                };
                let depth = (f64::from(top.top) - meters) / f64::from(*stretch);
                let crack = f64::from(top.crack) / 255.0;
                EVEN - list.hardness(depth) * (1.0 - CRACK * crack)
            })
            .sum();
        (0.25 * sum * CONTRAST.ln()).exp()
    }
}

/// The mean of tops with weights. Two lists have no mean, so the list with
/// the most weight gives the top and the crack.
pub(super) fn mean_top(tops: &[(RockTop, f64)]) -> RockTop {
    let weight = |list: u8| -> f64 {
        let same = tops.iter().filter(|(top, _)| top.list == list);
        same.map(|(_, w)| w).sum()
    };
    let mut list = tops[0].0.list;
    for (top, _) in &tops[1..] {
        if top.list != list && weight(top.list) > weight(list) {
            list = top.list;
        }
    }
    let all = weight(list);
    let of = |f: fn(&RockTop) -> f64| {
        let same = tops.iter().filter(|(top, _)| top.list == list);
        same.map(|(top, w)| w * f(top)).sum::<f64>() / all
    };
    RockTop {
        list,
        crack: of(|t| f64::from(t.crack)).round() as u8,
        top: of(|t| f64::from(t.top)) as f32,
    }
}

/// The mean elevation of texels in whole meters, rounded down, or 0 below
/// sea level. `sum` is the sum of the levels. The result depends only on the
/// texels, so the changes of many strokes in one direction add up to the
/// change of one.
fn whole_ground(elevation: Elevation, sum: u32, count: usize) -> u16 {
    let level = f64::from(sum) / count as f64;
    let meters = elevation.min + level / 65535.0 * (elevation.max - elevation.min);
    meters.floor().max(0.0) as u16
}

/// The mean ground of each cell of a block, as in `whole_ground`. A cell past
/// the face edge has 0.
pub(super) fn block_ground(map: &Heightmap, key: RockKey, cell: usize) -> Vec<u16> {
    let rect = key.rect(map.face_size());
    let mut levels = Vec::with_capacity(ROCK_BLOCK * ROCK_BLOCK);
    map.read_rect(key.face, rect, &mut levels);
    let (width, height) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
    let elevation = map.elevation();
    let side = ROCK_BLOCK / cell;
    (0..side * side)
        .map(|at| {
            let (x0, y0) = (at % side * cell, at / side * cell);
            let (x1, y1) = ((x0 + cell).min(width), (y0 + cell).min(height));
            if x0 >= x1 || y0 >= y1 {
                return 0;
            }
            let row = |y: usize| levels[y * width + x0..y * width + x1].iter();
            let sum = (y0..y1).flat_map(row).map(|&l| u32::from(l)).sum();
            whole_ground(elevation, sum, (x1 - x0) * (y1 - y0))
        })
        .collect()
}
