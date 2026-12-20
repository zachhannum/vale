//! A seeded field that makes the line of a line brush irregular.
//!
//! The field bends a line at several scales, breaks it into segments with
//! offsets at seeded places, and gives values that change along a stroke.
//! The bends and the values are noise at the direction of a texel, in the
//! space of the sphere, so the floor away from the line has no stripes. The
//! shader has the same steps in `stamp/noise.wgsl`.

use crate::heightmap::{hash, noise3};
use crate::line::{smoothstep, unit};
use crate::math::{V3, add, scale};

/// The bends of a line: the move across the line and the move along it, in
/// radians.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LineField {
    pub seed: u32,
    /// The size of the largest octave, in radians.
    pub coarse: f64,
    /// The size of a texel, in radians. Octaves of less than 2 texels are
    /// absent, and octaves of 2 to 4 texels fade in.
    pub texel: f64,
    /// The size of the smallest octave of the move along the line, in
    /// radians.
    pub along_fine: f64,
    /// The amplitude of each octave of the move across the line over its
    /// size.
    pub slope: f64,
    /// The amplitude of each octave of the move along the line over its
    /// size.
    pub along_slope: f64,
}

/// The size of each octave over the size of the next smaller one.
pub(crate) const LACUNARITY: f64 = 2.2;
/// The most octaves of a bend.
pub(crate) const MAX_OCTAVES: u32 = 10;
/// A turn of the lattice from one octave to the next, so the lattices do
/// not line up. Its rows are orthonormal.
pub(crate) const TURN: [V3; 3] = [[0.0, 0.8, 0.6], [-0.8, 0.36, -0.48], [-0.6, -0.48, 0.64]];
const SALT_OCTAVE: u32 = 0x2c1b_3c6d;

fn turned(p: V3) -> V3 {
    TURN.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2])
}

impl LineField {
    /// The move across the line and the move along it at a unit direction.
    pub(crate) fn bend(&self, p: V3) -> [f64; 2] {
        let (mut across, mut along) = (0.0, 0.0);
        let mut q = p;
        let mut size = self.coarse;
        for k in 0..MAX_OCTAVES {
            let weight = smoothstep(2.0 * self.texel, 4.0 * self.texel, size);
            if weight <= 0.0 {
                break;
            }
            let n = noise3(
                q.map(|c| c / size),
                self.seed ^ SALT_OCTAVE.wrapping_mul(k + 1),
            );
            across += weight * self.slope * size * n[0];
            if size >= self.along_fine {
                along += weight * self.along_slope * size * n[1];
            }
            q = turned(q);
            size /= LACUNARITY;
        }
        [across, along]
    }
}

/// Three values from about -1 to 1 at a unit direction that change over
/// about `size` radians: noise with cells of `size`, plus half of noise
/// with cells of 0.4 of `size`, over 1.5.
pub(crate) fn wander(p: V3, size: f64, seed: u32) -> V3 {
    let wide = noise3(p.map(|c| c / size), seed);
    let fine = noise3(turned(p).map(|c| c / (0.4 * size)), seed ^ SALT_OCTAVE);
    scale(add(wide, scale(fine, 0.5)), 1.0 / 1.5)
}

/// The place of break `j` along a line of segments of length `length`,
/// from `j - jitter` to `j + jitter` times `length`.
pub(crate) fn break_at(j: i32, length: f64, jitter: f64, seed: u32) -> f64 {
    let draw = 2.0 * unit(hash(j as u32, 0, 0, seed)) - 1.0;
    (f64::from(j) + jitter * draw) * length
}

/// The seeded offset of segment `k` across the line, from -1 to 1.
pub(crate) fn offset_of(k: i32, seed: u32) -> f64 {
    2.0 * unit(hash(k as u32, 4, 0, seed)) - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::normalize;

    fn field(seed: u32) -> LineField {
        LineField {
            seed,
            coarse: 0.3,
            texel: 1e-3,
            along_fine: 0.02,
            slope: 0.07,
            along_slope: 0.03,
        }
    }

    fn dir(x: f64, y: f64) -> V3 {
        normalize([1.0, x, y])
    }

    #[test]
    fn equal_inputs_give_equal_bends() {
        let p = dir(0.1, 0.2);
        assert_eq!(field(3).bend(p), field(3).bend(p));
        assert_eq!(wander(p, 0.1, 3), wander(p, 0.1, 3));
    }

    #[test]
    fn two_seeds_bend_the_line_differently() {
        let p = dir(0.1, 0.2);
        let (a, b) = (field(3).bend(p), field(4).bend(p));
        assert!((a[0] - b[0]).abs() > 1e-4, "{a:?} {b:?}");
    }

    #[test]
    fn the_bend_has_no_step_between_near_places() {
        let f = field(5);
        let step = 0.1 * f.texel;
        for i in 0..2000 {
            let x = i as f64 * step;
            let (a, b) = (f.bend(dir(x, 0.05)), f.bend(dir(x + step, 0.05)));
            // A slope of 3 for each octave is more than the steepest noise.
            let most = 3.0 * f.slope * MAX_OCTAVES as f64 * step;
            assert!((a[0] - b[0]).abs() < most, "{x}: {a:?} {b:?}");
        }
    }

    #[test]
    fn the_bend_has_octaves_from_several_sizes_down_to_a_few_texels() {
        let f = field(6);
        let coarse_only = LineField {
            texel: f.coarse / 8.0,
            ..f
        };
        // The fine octaves give a change over a few texels that the coarse
        // octaves do not give.
        let rough = |g: &LineField| {
            let mut sum = 0.0;
            for i in 0..400 {
                let x = i as f64 * 2.0 * f.texel;
                let (a, b) = (g.bend(dir(x, 0.0)), g.bend(dir(x + 3.0 * f.texel, 0.0)));
                let mid = g.bend(dir(x + 1.5 * f.texel, 0.0));
                sum += (mid[0] - 0.5 * (a[0] + b[0])).abs();
            }
            sum
        };
        assert!(rough(&f) > 5.0 * rough(&coarse_only));
        // The coarse octaves move the line by more than a few texels.
        let mut most: f64 = 0.0;
        for i in 0..100 {
            most = most.max(f.bend(dir(0.01 * i as f64, 0.0))[0].abs());
        }
        assert!(most > 0.1 * f.slope * f.coarse, "{most}");
    }

    #[test]
    fn the_distance_across_the_line_with_the_bend_does_not_fold() {
        let f = field(7);
        let step = f.texel;
        for row in 0..20 {
            let y = 0.02 * row as f64;
            let mut last = f64::MIN;
            for i in 0..600 {
                let across = i as f64 * step;
                let bent = across + f.bend(dir(y, across))[0];
                assert!(bent > last, "{row} {i}");
                last = bent;
            }
        }
    }

    #[test]
    fn the_breaks_and_the_offsets_are_seeded() {
        let a: Vec<f64> = (0..8).map(|j| break_at(j, 1.0, 0.3, 1)).collect();
        let b: Vec<f64> = (0..8).map(|j| break_at(j, 1.0, 0.3, 2)).collect();
        assert_ne!(a, b);
        assert!(a.windows(2).all(|w| w[1] > w[0]));
        assert!((0..8).all(|k| offset_of(k, 1).abs() <= 1.0));
    }
}
