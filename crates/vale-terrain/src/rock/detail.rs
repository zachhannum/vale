//! Turns the rock layers on and off, and changes the size of the rock cells.

use std::f64::consts::FRAC_PI_2;

use super::ground::{block_ground, mean_top};
use super::*;
use crate::reduce::reduction_factor;

/// The largest face of the smoothed copy of the ground, in texels.
const SMOOTH_FACE: u32 = 1024;

/// The smoothed copy starts from the highest ground at this angle or less
/// from each place, in radians.
const SMOOTH_REACH: f64 = 0.003;

/// The steps with a mean that come after that.
const SMOOTH_MEANS: usize = 3;

/// The part of the smoothed copy above the ground that takes no rock away, in
/// meters. Thus low hills stay untouched.
const SMOOTH_SLACK_M: f64 = 50.0;

impl Heightmap {
    /// Turns the rock layers off with `None`, or on with cells of a size in
    /// `ROCK_CELLS`. A new size keeps the layers. Layers that were off get a
    /// list from `seed`, and `rebuild_rock` puts it under the ground. Outside
    /// a stroke, the change is one undo step. Returns whether the setting
    /// changed.
    pub fn set_rock_detail(&mut self, cell: Option<usize>, seed: u32) -> bool {
        let old = self.rock().map(RockMap::cell_size);
        if cell == old {
            return false;
        }
        let alone = !self.in_stroke();
        if alone {
            self.begin_stroke();
        }
        match (cell, RockGround::new(self)) {
            (None, _) => self.set_rock(None),
            (Some(cell), Some(ground)) => self.set_rock(Some(ground.resampled(cell))),
            (Some(cell), None) => {
                let list = RockList::mixed(seed);
                self.set_rock(Some(RockMap::new(self.face_size(), cell, list)));
                self.rebuild_rock();
            }
        }
        if alone {
            self.end_stroke();
        }
        true
    }

    /// Puts all the rock under new ground. The top of the current list
    /// follows a smoothed copy of the ground, so the valleys cut the layers.
    pub fn rebuild_rock(&mut self) {
        let Some(rock) = self.rock() else {
            return;
        };
        let (cell, mut new) = (rock.cell, rock.untouched());
        let tops: Vec<Smoothed> = {
            let reduced = Reduced::new(self);
            par::tasks(FACES, |face| Smoothed::new(&reduced, face))
        };
        let ground = &*self;
        new.edit_cells(all_keys(self.face_size()), |key| {
            let ground = block_ground(ground, key, cell);
            let top = &tops[key.face];
            move |at, untouched| {
                if ground[at] == 0 {
                    return untouched;
                }
                let (x, y) = key.texel(at, cell);
                let middle = |x: usize| x as f64 + 0.5 * cell as f64;
                let above = top.at(middle(x), middle(y)) - f64::from(ground[at]);
                RockCell {
                    gone: whole(above - SMOOTH_SLACK_M),
                    ..untouched
                }
            }
        });
        self.set_rock(Some(new));
    }
}

/// The ground in meters, or 0 below sea level, on faces of at most
/// `SMOOTH_FACE` texels.
struct Reduced {
    /// The texels along one side of a face.
    m: usize,
    /// The texels of the heightmap along one side of a texel.
    factor: usize,
    /// The texels of all faces, face by face, in row order.
    meters: Vec<f32>,
}

impl Reduced {
    fn new(map: &Heightmap) -> Reduced {
        const ROWS: usize = 32;
        let n = map.face_size();
        let factor = reduction_factor(n as u32, SMOOTH_FACE) as usize;
        let m = n.div_ceil(factor);
        let parts = m.div_ceil(ROWS);
        let elevation = map.elevation();
        let rows = par::tasks(FACES * parts, |k| {
            let y0 = k % parts * ROWS;
            let rect = TexelRect {
                x0: 0,
                y0,
                x1: m,
                y1: (y0 + ROWS).min(m),
            };
            let mut levels = Vec::new();
            map.read_reduced(k / parts, rect, factor, &mut levels);
            let meters = |level| elevation.meters(level).max(0.0) as f32;
            levels.into_iter().map(meters).collect::<Vec<f32>>()
        });
        Reduced {
            m,
            factor,
            meters: rows.concat(),
        }
    }
}

/// The smoothed ground of a face, with a margin past the face edges.
struct Smoothed {
    margin: usize,
    /// The texels along one side, with the margins.
    side: usize,
    factor: usize,
    meters: Vec<f32>,
}

impl Smoothed {
    fn new(ground: &Reduced, face: usize) -> Smoothed {
        let m = ground.m;
        let reach = (SMOOTH_REACH / (FRAC_PI_2 / m as f64)).round().max(1.0) as usize;
        // Each step reads `reach` texels past the last one, and `at` reads
        // one more.
        let margin = (SMOOTH_MEANS + 1) * reach + 1;
        let side = m + 2 * margin;
        let mut meters: Vec<f32> = (0..side * side)
            .map(|i| {
                let place = |i: usize| i as i64 - margin as i64;
                let (face, x, y) = texel_past(m, face, place(i % side), place(i / side));
                ground.meters[(face * m + y) * m + x]
            })
            .collect();
        for step in 0..=SMOOTH_MEANS {
            for along in [1, side] {
                meters = blurred(&meters, side, along, reach, step == 0);
            }
        }
        Smoothed {
            margin,
            side,
            factor: ground.factor,
            meters,
        }
    }

    /// The height at a place in texels of the heightmap.
    fn at(&self, x: f64, y: f64) -> f64 {
        let place = |x: f64| {
            let p = x / self.factor as f64 - 0.5 + self.margin as f64;
            (p as usize, p.fract())
        };
        let ((x, tx), (y, ty)) = (place(x), place(y));
        let at = |x: usize, y: usize| f64::from(self.meters[y * self.side + x]);
        let row = |y: usize| at(x, y) * (1.0 - tx) + at(x + 1, y) * tx;
        row(y) * (1.0 - ty) + row(y + 1) * ty
    }
}

/// The highest value or the mean of the cells at `reach` or less from each
/// cell, along the rows with `along` 1 or along the columns with `along`
/// `side`.
fn blurred(cells: &[f32], side: usize, along: usize, reach: usize, highest: bool) -> Vec<f32> {
    let near = |i: usize| {
        let p = i / along % side;
        let (a, b) = (p.saturating_sub(reach), (p + reach).min(side - 1));
        let first = i - (p - a) * along;
        (0..b - a + 1).map(move |k| cells[first + k * along])
    };
    (0..cells.len())
        .map(|i| {
            if highest {
                near(i).fold(f32::MIN, f32::max)
            } else {
                near(i).sum::<f32>() / near(i).len() as f32
            }
        })
        .collect()
}

impl RockGround {
    /// The rock in cells of another size. The top of the list keeps its
    /// height at each place, or goes up to the ground.
    fn resampled(&self, cell: usize) -> RockMap {
        let (ground, old) = (&self.ground, &self.rock);
        let n = old.n;
        let mut new = RockMap {
            cell,
            ..old.untouched()
        };
        let keys = if cell > old.cell {
            old.keys().collect()
        } else {
            keys_around(old)
        };
        new.edit_cells(keys, |key| {
            let ground = block_ground(ground, key, cell);
            move |at, untouched| {
                let (x, y) = key.texel(at, cell);
                if x >= n || y >= n {
                    return untouched;
                }
                // The old cells in the new cell, or around its center.
                let sources: Vec<_> = if cell > old.cell {
                    let texels = |x: usize| (x..(x + cell).min(n)).step_by(old.cell);
                    texels(y)
                        .flat_map(|y| texels(x).map(move |x| ((key.face, x, y), 1.0)))
                        .collect()
                } else {
                    let middle = |x: usize| x as f64 + 0.5 * cell as f64;
                    self.around(key.face, middle(x), middle(y)).to_vec()
                };
                let whole_rock = |((face, x, y), _): &((usize, usize, usize), f64)| {
                    old.cell_of(*face, *x, *y) == RockCell::default()
                };
                if sources.iter().all(whole_rock) {
                    return untouched;
                }
                let tops: Vec<_> = (sources.into_iter())
                    .map(|((face, x, y), w)| (self.cell_top(face, x, y, true), w))
                    .collect();
                let top = mean_top(&tops);
                RockCell {
                    list: top.list,
                    gone: whole(f64::from(top.top) - f64::from(ground[at])),
                    crack: top.crack,
                }
            }
        });
        new
    }
}

/// The blocks of the map and the blocks next to them, also across a face
/// edge.
fn keys_around(map: &RockMap) -> Vec<RockKey> {
    let block = ROCK_BLOCK as i64;
    let reach = map.cell as i64;
    // Across a face edge, a place can move along the edge by one cell.
    let places = [
        -reach,
        -1,
        0,
        block / 2,
        block - 1,
        block,
        block - 1 + reach,
    ];
    let mut keys: Vec<RockKey> = (map.keys())
        .flat_map(|key| {
            let first = [key.x, key.y].map(|x| x as i64 * block);
            (0..places.len().pow(2)).map(move |k| {
                let [x, y] = [
                    first[0] + places[k % places.len()],
                    first[1] + places[k / places.len()],
                ];
                let (face, x, y) = texel_past(map.n, key.face, x, y);
                RockKey {
                    face,
                    x: x / ROCK_BLOCK,
                    y: y / ROCK_BLOCK,
                }
            })
        })
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}
