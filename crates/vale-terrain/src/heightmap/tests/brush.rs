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
                // The target of the flatten mode has no noise.
                strength: if mode == Mode::Flatten { 0.0 } else { 900.0 },
                lower: 0.0,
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
    assert_eq!(sum, 18151904666013036291);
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
