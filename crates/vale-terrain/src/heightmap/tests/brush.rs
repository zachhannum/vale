//! The tests of how a stamp samples the texels.

use super::*;

/// A stroke with each mode across a cube corner gives a fixed result. The
/// sum is a hash of the levels of all texels.
#[test]
fn stamp_results_do_not_change() {
    let mut map = Heightmap::with_tile_size(64, 16, 30000);
    for (i, mode) in [Mode::Raise, Mode::Lower, Mode::Flatten, Mode::Smooth]
        .into_iter()
        .enumerate()
    {
        for step in 0..6 {
            map.stamp(&Stamp {
                hardness: 0.4,
                flow: 0.7,
                mode,
                level: 41000,
                strength: 900.0,
                ..raise(
                    lonlat_to_dir(40.0 + 2.0 * step as f64, 30.0 + i as f64),
                    0.5,
                )
            });
        }
    }
    let mut sum = 0u64;
    for face in 0..FACES {
        for y in 0..64 {
            for x in 0..64 {
                let level = u64::from(map.get(face, x, y));
                sum = sum.wrapping_mul(31).wrapping_add(level);
            }
        }
    }
    assert_eq!(sum, 9932189744419480299);
}

/// The rise of each texel column of face 0 after a raise stroke of
/// `radius` texels at 20 degrees to the rows. Only the columns away from
/// the ends of the stroke are in the list.
fn column_rises(radius: f64, hardness: f64) -> Vec<f64> {
    let n = 256;
    let texel = FRAC_PI_2 / n as f64;
    let mut map = Heightmap::with_tile_size(n, 64, 30000);
    // The stroke is a straight line in the equal-angle coordinates, so
    // the stamps are at equal steps of texels.
    let (start, end) = (-0.15, 0.15);
    let slope = 20f64.to_radians().tan();
    let spacing = 0.12 * radius * 20f64.to_radians().cos() * 2.0 / n as f64;
    let mut su = start;
    while su <= end {
        let (fu, fv) = (unwarp(su), unwarp(0.01 + slope * su));
        map.stamp(&Stamp {
            hardness,
            strength: 200.0,
            ..raise(face_dir(0, fu, fv), radius * texel)
        });
        su += spacing;
    }
    let margin = 0.02;
    (0..n)
        .filter(|&x| {
            let s = (x as f64 + 0.5) / n as f64 * 2.0 - 1.0;
            s > start + margin && s < end - margin
        })
        .map(|x| {
            (0..n)
                .map(|y| f64::from(map.get(0, x as i64, y as i64)) - 30000.0)
                .sum()
        })
        .collect()
}

/// A thin stroke puts the same amount of ground in each texel column
/// that it crosses. With one sample at each texel center, a brush that
/// is not much larger than a texel misses some texels and hits others.
#[test]
fn a_thin_stroke_is_even_from_texel_to_texel() {
    for radius in [0.6, 1.5] {
        for hardness in [0.0, 0.9] {
            let rises = column_rises(radius, hardness);
            assert!(rises.len() > 20);
            let low = rises.iter().copied().fold(f64::MAX, f64::min);
            let high = rises.iter().copied().fold(f64::MIN, f64::max);
            assert!(
                high / low < 1.02,
                "radius {radius}, hardness {hardness}: {low} to {high}"
            );
        }
    }
}

/// A brush with a wide falloff band takes one sample at each texel
/// center.
#[test]
fn a_large_soft_brush_samples_the_texel_centers() {
    let n = 256;
    let texel = FRAC_PI_2 / n as f64;
    let mut map = Heightmap::with_tile_size(n, 64, 30000);
    let stamp = Stamp {
        hardness: 0.0,
        strength: 900.0,
        ..raise(face_dir(0, 0.031, -0.017), 8.5 * texel)
    };
    let falloff = Falloff::new(0, &stamp, n);
    assert!(!falloff.fine);
    map.stamp(&stamp);
    let mut changed = 0;
    for y in 0..n {
        for x in 0..n {
            let amount = falloff.amount(map.flat[x], map.flat[y]);
            assert_eq!(falloff.texel(x, y, &map.flat), amount);
            let expected = (30000.0 + amount.unwrap_or(0.0) * 900.0).round();
            assert_eq!(f64::from(map.get(0, x as i64, y as i64)), expected);
            changed += usize::from(amount.is_some());
        }
    }
    assert!(changed > 200, "{changed}");
}

/// The effect at a texel that a hard brush covers in part is the part
/// that it covers.
#[test]
fn a_hard_brush_has_a_smooth_edge() {
    let n = 256;
    let texel = FRAC_PI_2 / n as f64;
    let stamp = raise(face_dir(0, 0.031, -0.017), 10.3 * texel);
    let falloff = Falloff::new(0, &stamp, n);
    assert!(falloff.fine);
    let flat = Heightmap::new(n, 0).flat;
    let amounts: Vec<f64> = (0..n * n)
        .filter_map(|i| falloff.texel(i % n, i / n, &flat))
        .collect();
    let part = amounts.iter().filter(|&&a| a < 0.9).count();
    assert!(part > 30, "{part}");
    // The sum of the effects is the area of the circle in texels.
    let area = amounts.iter().sum::<f64>();
    let circle = std::f64::consts::PI * 10.3 * 10.3;
    assert!((area - circle).abs() / circle < 0.01, "{area} {circle}");
}

/// A map of face 0 with the level of `level` at each texel.
fn face_map(n: usize, level: impl Fn(usize, usize) -> u16) -> Heightmap {
    let mut map = Heightmap::with_tile_size(n, 64, 20000);
    let levels: Vec<u16> = (0..n * n).map(|i| level(i % n, i / n)).collect();
    let face = TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    };
    map.store_rect(0, face, &levels);
    map
}

/// A smooth stamp with full flow at the middle of face 0, with a radius in
/// texels.
fn smooth_at_middle(n: usize, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Smooth,
        hardness: 1.0,
        ..raise([1.0, 0.0, 0.0], radius * FRAC_PI_2 / n as f64)
    }
}

/// A single peak becomes one hill: the ground falls on each side of it.
#[test]
fn smooth_leaves_no_copies_of_a_peak() {
    let (n, middle) = (256, 128);
    for radius in [9.0, 24.0, 50.0] {
        let mut map = face_map(n, |x, y| {
            let far = x.abs_diff(middle).max(y.abs_diff(middle));
            if far < 2 { 60000 } else { 20000 }
        });
        map.stamp(&smooth_at_middle(n, radius));
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (1, -1)] {
            let far = (0.7 * radius) as i64;
            let line: Vec<u16> = (0..far)
                .map(|k| map.get(0, middle as i64 + k * dx, middle as i64 + k * dy))
                .collect();
            assert!(line[0] < 60000);
            assert!(line.is_sorted_by(|a, b| a >= b), "{radius}: {line:?}");
        }
    }
}

/// Ripples at the old distance between the samples of the mode go away.
#[test]
fn smooth_removes_ripples_at_a_quarter_of_the_radius() {
    let n = 256;
    let mut map = face_map(n, |x, y| {
        let wave = |x: usize| (TAU * x as f64 / 10.0).cos();
        (30000.0 + 4000.0 * (wave(x) + wave(y))) as u16
    });
    map.stamp(&smooth_at_middle(n, 40.0));
    let levels = (115..141).flat_map(|y| (115..141).map(move |x| (x, y)));
    let levels: Vec<u16> = levels.map(|(x, y)| map.get(0, x, y)).collect();
    let (low, high) = (levels.iter().min().unwrap(), levels.iter().max().unwrap());
    assert!(high - low < 20, "from {low} to {high}");
}
