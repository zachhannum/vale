//! The random layers that a stroke brings.

use std::f64::consts::TAU;

use super::*;

/// The hardness of the types that a stroke brings: `KINDS` hard types, and
/// then `KINDS` soft types.
pub(super) const NEW_HARDNESS: [f64; 2 * KINDS] =
    [0.95, 0.8, 0.88, 1.0, 0.75, 0.05, 0.15, 0.0, 0.2, 0.1];
const KINDS: usize = 5;

/// The size of the noise of the thickness, in radians.
const NOISE_SIZE: f64 = 0.08;

/// The least thickness of a layer, as a part of its mean.
const LEAST_PART: f64 = 0.35;

/// The most layers of a stroke. The last one has no bottom.
const MAX_LAYERS: usize = 200;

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

/// The layers of one stroke in one tile, from the top down. The thickness of
/// a layer is on a grid of nodes, which the tiles share at their edges.
pub(super) struct Source {
    seed: u64,
    /// The number of each type of `NEW_HARDNESS` in the table of the rock.
    numbers: [u8; NEW_HARDNESS.len()],
    /// The texels between two nodes, and the nodes along one side.
    step: usize,
    side: usize,
    dirs: Vec<V3>,
    /// 0 if the first layer is hard, and 1 if it is soft.
    first: u64,
    layers: Vec<(u8, Vec<f32>)>,
}

impl Source {
    /// `first_hard` is whether the first layer is hard. With `None`, the seed
    /// gives it.
    pub fn new(
        (seed, first_hard): (u64, Option<bool>),
        numbers: [u8; NEW_HARDNESS.len()],
        n: usize,
        (face, column, row): Key,
    ) -> Source {
        let step = (n / 128).clamp(4, 16).next_power_of_two();
        let side = TILE_SIZE / step + 1;
        let place = |tile: usize, k: usize| flat(n, (tile * TILE_SIZE + k * step) as f64);
        let dirs = (0..side * side)
            .map(|k| face_dir(face, place(column, k % side), place(row, k / side)))
            .collect();
        let hard = first_hard.unwrap_or_else(|| random([1, 1, 1], seed) <= 0.5);
        Source {
            first: u64::from(!hard),
            seed,
            numbers,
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
        let (mean, group) = if (k + self.first).is_multiple_of(2) {
            (300.0 + 525.0 * r(1), 0)
        } else {
            (375.0 + 900.0 * r(1), KINDS)
        };
        let number = self.numbers[group + (r(2) * KINDS as f64) as usize];
        // Each layer has its own noise.
        let seed = mix(self.seed.wrapping_add(100 + k));
        let thickness = |dir: &V3| {
            let vary = 1.0 + 1.5 * noise(dir.map(|c| c / NOISE_SIZE), seed);
            (mean * vary.max(LEAST_PART)) as f32
        };
        let grid = self.dirs.iter().map(thickness).collect();
        self.layers.push((number, grid));
    }

    /// The type and the thickness in meters of a layer, at a place in the
    /// tile in texels.
    pub fn layer(&mut self, k: usize, x: f64, y: f64) -> (u8, f64) {
        while self.layers.len() <= k {
            self.grow();
        }
        let (number, grid) = &self.layers[k];
        if k + 1 >= MAX_LAYERS {
            return (*number, f64::INFINITY);
        }
        let place = |x: f64| {
            let p = x / self.step as f64;
            (p as usize, p.fract())
        };
        let ((x, tx), (y, ty)) = (place(x), place(y));
        let at = y * self.side + x;
        let row = |at: usize| f64::from(grid[at]) * (1.0 - tx) + f64::from(grid[at + 1]) * tx;
        (*number, row(at) * (1.0 - ty) + row(at + self.side) * ty)
    }
}

/// The number of the type of each hardness in a table. A type that is not
/// there gets the lowest free number. In a full table, it gets the number of
/// the nearest hardness.
pub(super) fn add_types<const N: usize>(
    types: &mut BTreeMap<u8, f64>,
    hardness: [f64; N],
) -> [u8; N] {
    hardness.map(|hardness| {
        let far = |h: &f64| (h - hardness).abs();
        let nearest = (types.iter())
            .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
            .map(|(&number, h)| (number, far(h)));
        match (nearest, (1..=u8::MAX).find(|k| !types.contains_key(k))) {
            (Some((number, 0.0)), _) | (Some((number, _)), None) => number,
            (_, free) => {
                let number = free.expect("an empty table has a free number");
                types.insert(number, hardness);
                number
            }
        }
    })
}

/// How many of the hardnesses are not in a table.
pub(super) fn missing_types(types: &BTreeMap<u8, f64>, hardness: &[f64]) -> usize {
    let new = |k: &usize| {
        let same = |h: &f64| *h == hardness[*k];
        !types.values().any(same) && !hardness[..*k].iter().any(same)
    };
    (0..hardness.len()).filter(new).count()
}
