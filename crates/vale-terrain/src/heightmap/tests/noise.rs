//! The tests of the noise mode.

use super::*;

#[test]
fn a_noise_stamp_adds_the_noise_times_the_weight_and_the_strength() {
    let n = 256;
    for (place, center) in warp_places() {
        for ridged in [false, true] {
            let mut map = ground_at(n, 1000.0);
            let old = f64::from(map.get(0, 0, 0));
            let stamp = Stamp {
                ridged,
                ..noise_stamp(center, 0.2)
            };
            let plan = map.stamp_plan(&stamp);
            let octaves = noise_octaves(plan.stamp.scale, n);
            assert_eq!(octaves, 4);
            map.stamp(&stamp);
            let mut changed = 0;
            for (face, x, y) in plan_texels(&plan) {
                let falloff = Falloff::new(face, &plan.stamp, n);
                let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
                let p = map.texel_dir(face, x, y);
                let value = fractal(p, &plan.stamp, octaves);
                assert!((-1.0..=1.0).contains(&value));
                let expected = (old + amount * 8000.0 * value).round();
                let level = f64::from(map.get(face, x as i64, y as i64));
                assert_eq!(level, expected, "{place}: {face} {x} {y}");
                changed += usize::from(level != old);
            }
            assert!(changed > 1000, "{place}: {changed}");
        }
    }
}

#[test]
fn the_cells_of_an_uplift_rise_as_the_texels_do() {
    use crate::erode::{ErodeBrush, Erosion};
    use crate::flow::{Window, WindowHeights};
    let n = 256;
    let center = lonlat_to_dir(5.0, 3.0);
    let window = Window::centered(center, n, 1, 128);
    let after = |relief: f64| {
        let mut map = ground_at(n, 1000.0);
        let stamp = Stamp {
            mode: Mode::Uplift,
            relief,
            scale: 0.1,
            ..raise(center, 0.2)
        };
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        let brush = ErodeBrush {
            center,
            radius: stamp.radius,
            hardness: stamp.hardness,
            flow: stamp.flow,
        };
        erosion.uplift(&[brush], &stamp);
        map.stamp(&stamp);
        // The hard edge of the brush takes a mean over the texel, and the
        // cells do not.
        let mut same = 0;
        for y in 0..128 {
            for x in 0..128 {
                let dir = window.cell_dir(x, y);
                if crate::math::angle(dir, center) > 0.18 {
                    continue;
                }
                let (face, tx, ty) = map.texel_of(dir);
                let level = map.get(face, tx as i64, ty as i64);
                let cell = erosion.levels()[y * 128 + x];
                assert!(level.abs_diff(cell) <= 1, "{x} {y}: {level} {cell}");
                same += 1;
            }
        }
        assert!(same > 500, "{same}");
        all_levels(&map)
    };
    let mut raised = ground_at(n, 1000.0);
    raised.stamp(&raise(center, 0.2));
    // With no relief, the uplift has an even rate.
    assert!(after(0.0) == all_levels(&raised));
    assert!(after(1.0) != all_levels(&raised));
    assert!(after(1.0) == after(1.0));
}

/// The number of texels that a stamp raises and the number that it
/// lowers, on ground 1000 meters above sea level.
fn rises_and_drops(stamp: Stamp) -> (usize, usize) {
    let mut map = ground_at(256, 1000.0);
    let old = map.get(0, 0, 0);
    map.stamp(&stamp);
    let levels = all_levels(&map);
    let rises = levels.iter().filter(|&&l| l > old).count();
    let drops = levels.iter().filter(|&&l| l < old).count();
    (rises, drops)
}

#[test]
fn noise_with_no_drop_only_raises() {
    let stamp = Stamp {
        lower: 0.0,
        ..noise_stamp(lonlat_to_dir(10.0, 5.0), 0.2)
    };
    let (rises, drops) = rises_and_drops(stamp);
    assert!(rises > 500, "{rises}");
    assert_eq!(drops, 0);
}

#[test]
fn noise_with_no_rise_only_lowers() {
    let stamp = Stamp {
        strength: 0.0,
        lower: 8000.0,
        ..noise_stamp(lonlat_to_dir(10.0, 5.0), 0.2)
    };
    let (rises, drops) = rises_and_drops(stamp);
    assert_eq!(rises, 0);
    assert!(drops > 500, "{drops}");
}

#[test]
fn noise_scales_the_rise_and_the_drop_apart() {
    let n = 256;
    let center = lonlat_to_dir(10.0, 5.0);
    let mut map = ground_at(n, 1000.0);
    let old = f64::from(map.get(0, 0, 0));
    let stamp = Stamp {
        lower: 2000.0,
        ..noise_stamp(center, 0.2)
    };
    let plan = map.stamp_plan(&stamp);
    let octaves = noise_octaves(plan.stamp.scale, n);
    map.stamp(&stamp);
    for (face, x, y) in plan_texels(&plan) {
        let falloff = Falloff::new(face, &plan.stamp, n);
        let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
        let value = fractal(map.texel_dir(face, x, y), &plan.stamp, octaves);
        let size = if value > 0.0 { 8000.0 } else { 2000.0 };
        let expected = (old + amount * size * value).round();
        let level = f64::from(map.get(face, x as i64, y as i64));
        assert_eq!(level, expected, "{face} {x} {y}");
    }
}

#[test]
fn noise_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    // Face 0 and face 2 meet at longitude 45.
    let mut map = smooth_ground(n);
    stroke(&mut map, noise_stamp(lonlat_to_dir(45.0, 2.0), 0.2));
    for m in (110..150).step_by(4) {
        assert_no_seam(&map, 0, m);
    }
    // Faces 0, 2, and 4 meet at this corner.
    let mut map = smooth_ground(n);
    stroke(&mut map, noise_stamp(lonlat_to_dir(45.0, 35.264), 0.2));
    for face in [0, 2, 4] {
        for m in [236, 243, 249] {
            assert_no_seam(&map, face, m);
        }
    }
}

/// The mean change of the noise of `stamp` between places on all parts
/// of the sphere and places `apart` radians to the east of them, in a
/// band of latitudes.
fn noise_change(stamp: &Stamp, octaves: u32, lat: (f64, f64), apart: f64) -> f64 {
    let count = 4000;
    let places = (0..count).map(|i| {
        let t = f64::from(i) / f64::from(count);
        (0.37 * f64::from(i), lat.0 + (lat.1 - lat.0) * t)
    });
    let sum: f64 = places
        .map(|(lon, lat)| {
            let p = lonlat_to_dir(lon, lat);
            let q = lonlat_to_dir(lon + apart.to_degrees() / lat.to_radians().cos(), lat);
            (fractal(p, stamp, octaves) - fractal(q, stamp, octaves)).abs()
        })
        .sum();
    sum / f64::from(count)
}

#[test]
fn a_noise_feature_has_the_same_size_at_each_place() {
    let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
    for octaves in [1, 4] {
        let at = |lat| noise_change(&stamp, octaves, lat, 0.02);
        let (equator, middle, pole) = (at((-20.0, 20.0)), at((30.0, 50.0)), at((65.0, 85.0)));
        for other in [middle, pole] {
            assert!((other / equator - 1.0).abs() < 0.15, "{equator} {other}");
        }
    }
}

#[test]
fn the_scale_sets_the_size_of_the_largest_noise_feature() {
    let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
    let wide = Stamp {
        scale: 0.2,
        ..stamp
    };
    let band = (-60.0, 60.0);
    // Features twice as large change as much over twice the distance.
    let narrow = noise_change(&stamp, 1, band, 0.02);
    let large = noise_change(&wide, 1, band, 0.04);
    assert!((large / narrow - 1.0).abs() < 0.15, "{narrow} {large}");
    assert!(noise_change(&wide, 1, band, 0.02) < 0.7 * narrow);
    // A smaller octave is at least 2 texel steps, and an octave is at most
    // the scale.
    let step = FRAC_PI_2 / 1024.0;
    assert_eq!(noise_octaves(4.0 * step, 1024), 2);
    assert_eq!(noise_octaves(4.0 * step - 1e-9, 1024), 1);
    assert_eq!(noise_octaves(step, 1024), 1);
    assert_eq!(noise_octaves(1.0, 1024), NOISE_OCTAVES);
}

#[test]
fn the_ridged_noise_folds_the_soft_noise_at_zero() {
    let stamp = noise_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
    let ridged = Stamp {
        ridged: true,
        ..stamp
    };
    let mut crest = 0.0f64;
    for i in 0..2000 {
        let p = lonlat_to_dir(0.37 * f64::from(i), 0.08 * f64::from(i) - 80.0);
        let soft = fractal(p, &stamp, 1);
        assert!((fractal(p, &ridged, 1) - (1.0 - 2.0 * soft.abs())).abs() < 1e-12);
        crest = crest.max(fractal(p, &ridged, 3));
        // The inverted ridged noise is upside down, and the inverted soft
        // noise does not change.
        let inverted = Stamp {
            invert: true,
            ..ridged
        };
        assert_eq!(fractal(p, &inverted, 3), -fractal(p, &ridged, 3));
        let soft = Stamp {
            invert: true,
            ..stamp
        };
        assert_eq!(fractal(p, &soft, 3), fractal(p, &stamp, 3));
    }
    assert!(crest > 0.9, "{crest}");
}

#[test]
fn the_relief_setting_keeps_low_ground_calm() {
    let n = 128;
    let center = lonlat_to_dir(10.0, 5.0);
    // The largest change of a stamp on ground at a height.
    let change = |meters: f64, relief: f64| {
        let mut map = ground_at(n, meters);
        let before = all_levels(&map);
        map.stamp(&Stamp {
            relief,
            ..noise_stamp(center, 0.2)
        });
        let after = all_levels(&map);
        let pairs = before.iter().zip(&after);
        pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    };
    let full = change(NOISE_RELIEF_M, 0.0);
    assert!(full > 3000, "{full}");
    // With no relief setting, the height does not matter.
    assert_eq!(change(0.0, 0.0), full);
    assert_eq!(change(-3000.0, 0.0), full);
    // With the full setting, the noise grows with the height above sea
    // level.
    assert_eq!(change(NOISE_RELIEF_M, 1.0), full);
    assert_eq!(change(0.0, 1.0), 0);
    assert_eq!(change(-3000.0, 1.0), 0);
    let half = change(0.5 * NOISE_RELIEF_M, 1.0);
    assert!(half.abs_diff(full / 2) < full / 20, "{half} {full}");
    let some = change(0.0, 0.25);
    assert!(some.abs_diff(3 * full / 4) < full / 20, "{some} {full}");
}

#[test]
fn the_seed_sets_the_noise() {
    let noised = |seed: u32| {
        let mut map = smooth_ground(128);
        map.begin_stroke();
        for lon in [0.0, 3.0, 6.0] {
            map.stamp(&Stamp {
                seed,
                ..noise_stamp(lonlat_to_dir(lon, 5.0), 0.15)
            });
        }
        map.end_stroke();
        all_levels(&map)
    };
    assert!(noised(3) == noised(3));
    assert!(noised(3) != noised(4));
}

/// A noise stamp with grain that moves toward `to`.
fn grain_stamp(center: V3, to: V3, grain: f64) -> Stamp {
    Stamp {
        motion: scale(arc_motion(center, to), 1e-3),
        grain,
        ..noise_stamp(center, 0.2)
    }
}

#[test]
fn noise_with_no_grain_or_no_motion_has_no_direction() {
    let center = lonlat_to_dir(10.0, 5.0);
    let levels = |stamp: Stamp| {
        let mut map = ground_at(128, 1000.0);
        map.stamp(&stamp);
        all_levels(&map)
    };
    let plain = levels(noise_stamp(center, 0.2));
    let east = lonlat_to_dir(11.0, 5.0);
    assert!(levels(grain_stamp(center, east, 0.0)) == plain);
    let still = Stamp {
        motion: [0.0; 3],
        ..grain_stamp(center, east, 4.0)
    };
    assert!(levels(still) == plain);
    assert!(levels(grain_stamp(center, east, 4.0)) != plain);
}

/// The root mean square change of the noise of `stamp` for a move of
/// `step` radians along its great circle and across it, at places
/// within 0.2 radians of the great circle, with 8 seeds.
fn grain_change(stamp: &Stamp, octaves: u32, step: f64) -> (f64, f64) {
    let axis = normalize(cross(stamp.center, stamp.motion));
    let dir = cross(axis, stamp.center);
    let count = 20_000;
    let (mut along, mut across) = (0.0, 0.0);
    for (i, seed) in (0..count).flat_map(|i| (1..=8).map(move |seed| (i, seed))) {
        let stamp = &Stamp { seed, ..*stamp };
        let t = TAU * f64::from(i) / f64::from(count);
        let u = 0.2 * (f64::from(i) * 0.618_034).fract() * 2.0 - 0.2;
        let circle = add(scale(stamp.center, t.cos()), scale(dir, t.sin()));
        let p = normalize(add(scale(circle, u.cos()), scale(axis, u.sin())));
        let forward = normalize(cross(axis, p));
        let side = cross(p, forward);
        let value = fractal(p, stamp, octaves);
        let change = |d: V3| fractal(normalize(add(p, scale(d, step))), stamp, octaves) - value;
        along += change(forward).powi(2);
        across += change(side).powi(2);
    }
    (along.sqrt(), across.sqrt())
}

#[test]
fn grain_makes_features_longer_along_the_stroke_by_its_ratio() {
    let places = [(10.0, 5.0, 0.0), (-70.0, 40.0, 1.0), (130.0, -60.0, 2.5)];
    for (lon, lat, turn) in places {
        let center = lonlat_to_dir(lon, lat);
        let to = lonlat_to_dir(lon + f64::cos(turn), lat + f64::sin(turn));
        for grain in [1.0, 3.0, 7.0] {
            let stamp = grain_stamp(center, to, grain);
            let (along, across) = grain_change(&stamp, 1, 1e-4);
            let ratio = across / along;
            let expected = 1.0 + grain;
            assert!(
                (ratio / expected - 1.0).abs() < 0.15,
                "{lon} {lat}: {grain} {ratio}"
            );
        }
    }
}

#[test]
fn the_stamps_of_a_straight_stroke_share_one_grain() {
    // Two stamps on the equator, which is a great circle, with each
    // direction.
    let (a, b) = (lonlat_to_dir(0.0, 0.0), lonlat_to_dir(4.0, 0.0));
    let first = grain_stamp(a, b, 3.0);
    let second = grain_stamp(b, lonlat_to_dir(8.0, 0.0), 3.0);
    let back = grain_stamp(b, a, 3.0);
    for i in 0..200 {
        let p = lonlat_to_dir(0.02 * f64::from(i), 0.013 * f64::from(i) - 1.3);
        let value = fractal(p, &first, 4);
        assert!((fractal(p, &second, 4) - value).abs() < 1e-9);
        assert!((fractal(p, &back, 4) - value).abs() < 1e-9);
    }
}

#[test]
fn the_grain_follows_a_curved_stroke() {
    // A stroke on a small circle around `pole`, of 4 brush radii.
    let pole = lonlat_to_dir(20.0, 30.0);
    let e1 = normalize(cross(pole, [0.0, 0.0, 1.0]));
    let e2 = cross(pole, e1);
    let (curve, radius) = (0.4, 0.1);
    let at = |t: f64| {
        let side = add(scale(e1, t.cos()), scale(e2, t.sin()));
        add(scale(pole, f64::cos(curve)), scale(side, f64::sin(curve)))
    };
    let step = 0.12 * radius / curve;
    let centers: Vec<V3> = (0..(std::f64::consts::PI / step) as usize)
        .map(|i| at(i as f64 * step))
        .collect();
    let stamps: Vec<Stamp> = centers
        .windows(2)
        .map(|w| Stamp {
            motion: arc_motion(w[0], w[1]),
            grain: 3.0,
            scale: 0.05,
            ..noise_stamp(w[1], radius)
        })
        .collect();
    // The sum of the noise of the stamps, each with a smooth weight.
    let height = |p: V3, seed: u32| -> f64 {
        stamps
            .iter()
            .filter_map(|s| {
                let t = angle(p, s.center) / radius;
                let s = Stamp { seed, ..*s };
                (t < 1.0).then(|| (1.0 - t * t).powi(2) * fractal(p, &s, 3))
            })
            .sum()
    };
    // On the middle of the stroke, the ground changes faster across the
    // stroke than along it, at each part of the curve. The direction of
    // the stroke turns by more than 120 degrees over the parts.
    for part in 0..4 {
        let (mut along, mut across) = (0.0, 0.0);
        for i in 0..50 {
            let p = at(0.3 + (f64::from(part) + f64::from(i) / 50.0) * 0.6);
            let tangent = normalize(cross(pole, p));
            let normal = cross(p, tangent);
            for seed in 1..=6 {
                let old = height(p, seed);
                let change = |dir: V3| height(normalize(add(p, scale(dir, 1e-4))), seed) - old;
                along += change(tangent).powi(2);
                across += change(normal).powi(2);
            }
        }
        let ratio = (across / along).sqrt();
        assert!(ratio > 2.5, "{part}: {ratio}");
    }
}

#[test]
fn crossed_strokes_with_grain_leave_no_seam() {
    let n = 256;
    let radius = 0.06;
    let mut map = ground_at(n, 1000.0);
    // A stroke along the equator and a stroke along longitude 0.
    let lines: [&dyn Fn(f64) -> V3; 2] = [&|t| lonlat_to_dir(t, 0.0), &|t| lonlat_to_dir(0.0, t)];
    for line in lines {
        map.begin_stroke();
        let mut last = line(-12.0);
        for i in 1..100 {
            let center = line(-12.0 + 0.24 * f64::from(i));
            map.stamp(&Stamp {
                motion: arc_motion(last, center),
                grain: 4.0,
                strength: 300.0,
                lower: 300.0,
                ..noise_stamp(center, radius)
            });
            last = center;
        }
        map.end_stroke();
    }
    // The largest second difference of the levels on face 0, in the
    // place where the strokes cross and in the other places of the
    // strokes.
    let (mut cross_bend, mut line_bend) = (0, 0);
    let level = |x: usize, y: usize| i32::from(map.get(0, x as i64, y as i64));
    for y in 1..n - 1 {
        for x in 1..n - 1 {
            let (lon, lat) = dir_to_lonlat(map.texel_dir(0, x, y));
            let (lon, lat) = (lon.abs().to_radians(), lat.abs().to_radians());
            let bend = (2 * level(x, y) - level(x - 1, y) - level(x + 1, y))
                .abs()
                .max((2 * level(x, y) - level(x, y - 1) - level(x, y + 1)).abs());
            if lon < radius && lat < radius {
                cross_bend = cross_bend.max(bend);
            } else if (lon < 0.5 * radius || lat < 0.5 * radius)
                && lon.max(lat) > 2.0 * radius
                && lon.max(lat) < 0.15
            {
                line_bend = line_bend.max(bend);
            }
        }
    }
    assert!(line_bend > 20, "{line_bend}");
    assert!(
        f64::from(cross_bend) <= 1.5 * f64::from(line_bend),
        "{cross_bend} {line_bend}"
    );
}

#[test]
fn an_ocean_ridge_stamp_changes_nothing() {
    let mut map = smooth_ground(64);
    let before = all_levels(&map);
    map.begin_stroke();
    let stamp = Stamp {
        mode: Mode::OceanRidge,
        ..raise(lonlat_to_dir(10.0, 10.0), 0.2)
    };
    assert_eq!(map.stamp(&stamp), 0);
    assert!(!map.end_stroke());
    assert!(all_levels(&map) == before);
}

/// A flatten stamp to 1000 m with noise of 400 levels up and 300 down.
fn rough_flatten(center: V3, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Flatten,
        level: Elevation::default().level(SEA_LEVEL + 1000.0),
        strength: 400.0,
        lower: 300.0,
        ..noise_stamp(center, radius)
    }
}

#[test]
fn more_flatten_stamps_with_noise_settle_on_one_surface() {
    let n = 256;
    for (place, center) in warp_places() {
        let stamp = rough_flatten(center, 0.2);
        // One full stamp moves the ground to its target.
        let once = |meters: f64| {
            let mut map = ground_at(n, meters);
            map.stamp(&stamp);
            map
        };
        let (low, high) = (once(100.0), once(3000.0));
        let mut more = once(100.0);
        for _ in 0..5 {
            more.stamp(&stamp);
        }
        let plan = low.stamp_plan(&stamp);
        let level = i32::from(stamp.level);
        let (mut up, mut down) = (0, 0);
        for (face, x, y) in plan_texels(&plan) {
            let falloff = Falloff::new(face, &plan.stamp, n);
            if falloff.texel(x, y, &low.flat).unwrap_or(0.0) < 1.0 {
                continue;
            }
            let at = |map: &Heightmap| map.get(face, x as i64, y as i64);
            assert_eq!(at(&low), at(&high), "{place}: {face} {x} {y}");
            assert_eq!(at(&low), at(&more), "{place}: {face} {x} {y}");
            let offset = i32::from(at(&low)) - level;
            assert!((-300..=400).contains(&offset), "{place}: {offset}");
            up += usize::from(offset > 0);
            down += usize::from(offset < 0);
        }
        assert!(up > 0 && down > 0, "{place}: {up} up, {down} down");
    }
}

#[test]
fn flatten_strokes_with_noise_that_touch_have_the_same_target() {
    let n = 256;
    for (place, center) in warp_places() {
        // The texels under both brushes get the same level from each one.
        let a = rough_flatten(center, 0.2);
        let b = rough_flatten(normalize(add(center, [0.02, 0.02, 0.01])), 0.12);
        let (mut first, mut second) = (ground_at(n, 100.0), ground_at(n, 100.0));
        first.stamp(&a);
        second.stamp(&b);
        let plan = second.stamp_plan(&b);
        let mut both = 0;
        for (face, x, y) in plan_texels(&plan) {
            let falloff = Falloff::new(face, &plan.stamp, n);
            if falloff.texel(x, y, &second.flat).unwrap_or(0.0) < 1.0 {
                continue;
            }
            let (x, y) = (x as i64, y as i64);
            assert_eq!(first.get(face, x, y), second.get(face, x, y), "{place}");
            both += 1;
        }
        assert!(both > 50, "{place}: {both}");
    }
}
