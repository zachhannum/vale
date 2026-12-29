//! The shape of the folds of a belt. A place is a distance along the axis of
//! the belt and a distance across it, and all lengths are in units.

use std::f64::consts::TAU;

/// The brush radius in units.
pub(super) const R: f64 = 130.0;

/// The angle of the folds to the belt at the most skew, in degrees.
const MAX_ANGLE: f64 = 40.0;
/// The mean distance between two rows of folds at an intensity of 0 and of 1.
const GAPS: (f64, f64) = (40.0, 18.0);
/// The mean length of a fold at a length of 0 and of 1, in gaps.
const LONG: (f64, f64) = (4.5, 15.0);

fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut h = seed
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add((x as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9))
        .wrapping_add((y as u64).wrapping_mul(0x94d0_49bb_1331_11eb));
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Gradient noise, from about -1 to 1.
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let at = |a: f64, b: f64| {
        let (s, c) = (hash((i + a) as i64, (j + b) as i64, seed) * TAU).sin_cos();
        c * (u - a) + s * (v - b)
    };
    let s = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * s(u);
    let low = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * s(u);
    (top + (low - top) * s(v)) * 1.5
}

/// Fractal noise with features of `size` units. The octaves have other
/// directions, so the lattice does not show.
pub(super) fn fractal(x: f64, y: f64, size: f64, octaves: u32, seed: u64) -> f64 {
    (0..octaves)
        .map(|o| {
            let (s, c) = (0.6 + 1.3 * f64::from(o)).sin_cos();
            let f = f64::from(1 << o) / size;
            let (x, y) = ((x * c - y * s) * f, (x * s + y * c) * f);
            noise(x, y, seed + u64::from(o)) / f64::from(1 << o)
        })
        .sum()
}

pub(super) fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The folds are in rows on a grid that turns with the skew. A fold comes
/// from the numbers of its row and of its place in the row, so it does not
/// change when the stroke grows.
pub(super) struct Folds {
    intensity: f64,
    s: u64,
    /// The side of the core, 1 or -1.
    pub side: f64,
    /// How much higher the side of the core is, from 0 to 1.
    uneven: f64,
    gap: f64,
    long: f64,
    sin: f64,
    cos: f64,
}

impl Folds {
    /// The settings are from 0 to 1, and the skew and the asymmetry are from
    /// -1 to 1. Two rows have at least the distance `least` between them.
    pub fn new(
        seed: u32,
        intensity: f64,
        length: f64,
        skew: f64,
        asymmetry: f64,
        least: f64,
    ) -> Folds {
        let s = u64::from(seed) * 1000 + 700;
        let gap = mix(GAPS.0, GAPS.1, intensity.powf(0.7)).max(least);
        let (sin, cos) = (skew * MAX_ANGLE).to_radians().sin_cos();
        Folds {
            intensity,
            s,
            side: if asymmetry < 0.0 { -1.0 } else { 1.0 },
            uneven: asymmetry.abs(),
            gap,
            long: gap * LONG.0 * (LONG.1 / LONG.0).powf(length),
            sin,
            cos,
        }
    }

    /// The start of fold `j` of row `k` along the row.
    fn start(&self, k: i64, j: i64) -> f64 {
        let shake = 0.6 * (hash(k * 7919 + j, 3, self.s) - 0.5);
        (j as f64 + hash(k, 2, self.s) + shake) * self.long
    }

    /// The place on the grid of the folds: along the folds and across them.
    fn turned(&self, u: f64, d: f64) -> (f64, f64) {
        // The rows are closer together near the core.
        let grow = 0.0035 * self.uneven;
        let e = d.max(-150.0) + 60.0;
        let e = if grow > 1e-9 {
            (grow * e).ln_1p() / grow
        } else {
            e
        };
        (u * self.cos + e * self.sin, e * self.cos - u * self.sin)
    }

    /// The distance across the belt of the row `k` at a place along it.
    fn row(&self, u: f64, k: i64) -> f64 {
        let e = (k as f64 * self.gap + u * self.sin) / self.cos;
        let grow = 0.0035 * self.uneven;
        let e = if grow > 1e-9 {
            (grow * e).exp_m1() / grow
        } else {
            e
        };
        e - 60.0
    }

    /// A random number of the row `k` at one end of the belt, from 0 to 1.
    pub fn row_end(&self, k: i64, end: i64) -> f64 {
        hash(k, 11 + end, self.s)
    }

    /// The distance between two rows.
    pub fn gap(&self) -> f64 {
        self.gap
    }

    /// The part of a crack across the belt at a place, from 0 to 1. The hard
    /// rock is weak there, so the rivers cut gaps through the ridges.
    pub fn crack(&self, u: f64, d: f64) -> f64 {
        let gap = 1.1 * R;
        let s = self.s + 61;
        let u = u + 26.0 * fractal(u, d, 70.0, 3, s);
        let near = (u / gap).round() as i64;
        (near - 1..=near + 1)
            .map(|k| {
                let rnd = |c: i64| hash(k, c, s);
                let at = (k as f64 + 0.7 * (rnd(0) - 0.5)) * gap + (rnd(1) - 0.5) * 0.9 * d;
                // Each crack crosses only a part of the belt.
                let (mid, half) = ((rnd(2) - 0.4) * 1.3 * R, (0.45 + 0.6 * rnd(3)) * R);
                let along = 1.0 - smoothstep(0.7, 1.0, (d - mid).abs() / half);
                along * (1.0 - smoothstep(1.5, 5.0, (u - at).abs()))
            })
            .fold(0.0, f64::max)
    }

    /// The sum of the folds at a place, in meters.
    /// `rows` gives the part of the full height of a row, from its number and
    /// its distance across the belt.
    fn humps(&self, u: f64, d: f64, rows: &dyn Fn(i64, f64) -> f64) -> f64 {
        let inside = smoothstep(-150.0, -100.0, d) * (1.0 - smoothstep(118.0, 145.0, d));
        if inside <= 0.0 {
            return 0.0;
        }
        let i = self.intensity;
        let (x, y) = self.turned(u, d);
        let near = (y / self.gap).round() as i64;
        let mut sum = 0.0;
        for k in near - 2..=near + 2 {
            let row = rows(k, self.row(u, k));
            if row <= 0.0 {
                continue;
            }
            let first = (x / self.long - hash(k, 2, self.s)).floor() as i64;
            for j in first - 1..=first + 1 {
                let rnd = |c: i64| hash(k * 7919 + j, c, self.s + 9);
                let (from, to) = (self.start(k, j), self.start(k, j + 1));
                // A fold reaches past the start of the next one.
                let half = 0.5 * (to - from) * 1.2;
                let a = (x - 0.5 * (from + to)) / half;
                if a.abs() >= 1.0 || rnd(3) < mix(0.18, 0.06, i) {
                    continue;
                }
                let crest = (k as f64 + 0.45 * (rnd(4) - 0.5)) * self.gap
                    + self.gap * ((rnd(5) - 0.5) * 0.35 * a + (rnd(6) - 0.5) * 0.3 * a * a);
                let v = y - crest;
                // The steep side is away from the core.
                let lean = mix(0.0, 0.42, i) * self.uneven;
                let wide = self.gap * (mix(0.27, 0.2, i) + 0.06 * rnd(7));
                let v = v / (wide * if v > 0.0 { 1.0 - lean } else { 1.0 + lean });
                if v.abs() < 3.5 {
                    let high = self.high() * (0.6 + 0.6 * rnd(8));
                    sum += row * high * (1.0 - a * a).powi(2) * (-0.5 * v * v).exp();
                }
            }
        }
        let from_core = ((d + 58.0) / 183.0).clamp(0.0, 1.0);
        let from_middle = ((d.abs() - 20.0) / 125.0).clamp(0.0, 1.0);
        let far = mix(from_middle, from_core, self.uneven);
        sum * (1.0 - 0.45 * far) * inside
    }

    /// The mean height of a fold in the rock, in meters.
    fn high(&self) -> f64 {
        mix(700.0, 2700.0, self.intensity)
    }

    /// The height of the folds in the ground, as a part of a full fold.
    pub fn arch(&self, humps: f64) -> f64 {
        humps / self.high()
    }

    /// The bend of the layers in meters at a place, and the part of it that
    /// comes from the folds.
    pub fn bend(&self, u: f64, d: f64, rows: &dyn Fn(i64, f64) -> f64) -> (f64, f64) {
        // The rows bend together, so they are not parallel to the pen.
        let d = d + 14.0 * noise(u / 170.0, d / 300.0, self.s + 41);
        let i = self.intensity;
        let humps = self.humps(u, d, rows);
        // The core is a wide arch under the folds. Its high parts lie along
        // the folds, so it turns with them.
        let (x, y) = self.turned(u, d);
        let at = d - self.core_shift();
        let core = mix(450.0, 1500.0, i)
            * smoothstep(-150.0, -105.0, at)
            * (1.0 - smoothstep(-95.0, -30.0, at))
            * (0.75 + 0.9 * noise(x / 120.0, y / 50.0, self.s + 31));
        (core + humps - self.sink(d), humps)
    }

    /// How far the core is from its place at the most asymmetry. In an even
    /// belt, the core is in the middle.
    fn core_shift(&self) -> f64 {
        90.0 * (1.0 - self.uneven)
    }

    /// How far the belt beside the core sinks, so that the top layer fills
    /// the troughs, in meters.
    pub fn sink(&self, d: f64) -> f64 {
        let belt = smoothstep(-150.0, -110.0, d) * (1.0 - smoothstep(110.0, 150.0, d));
        let from = mix(-35.0, -180.0, self.uneven);
        let at = d - self.core_shift();
        let core = smoothstep(from, from + 30.0, d) * (1.0 - smoothstep(-85.0, -55.0, at));
        mix(150.0, 850.0, self.intensity) * belt * (1.0 - core)
    }

    /// The part of the height that the ground rises. With asymmetry, the side
    /// of the core is high, and the ground goes down slowly to the other side.
    pub fn rise(&self, u: f64, d: f64) -> f64 {
        let a = d / R;
        let uneven = smoothstep(-1.15, -0.6, a) * (1.0 - smoothstep(-0.5, 1.15, a));
        let even = 1.0 - smoothstep(0.1, 1.15, a.abs());
        let dome = mix(even, uneven, self.uneven);
        // The high ground is longer along the folds than across them.
        let (x, y) = self.turned(u, d);
        let rough = 0.8 + 0.6 * fractal(x / 1.8, y, 0.55 * R, 6, self.s + 51);
        dome * rough.max(0.1)
    }
}
