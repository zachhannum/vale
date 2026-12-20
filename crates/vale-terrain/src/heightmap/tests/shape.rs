//! The tests of the terrace and the shape modes.

use super::*;

/// A face of 64 texels with a ramp along x: `sea + (x - 32) * 30` on
/// each row. The ramp crosses sea level at the face center.
fn terrace_ramp() -> (Heightmap, f64) {
    let sea = f64::from(Elevation::default().sea_level());
    let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
    let rect = TexelRect {
        x0: 0,
        y0: 0,
        x1: 64,
        y1: 64,
    };
    let row: Vec<u16> = (0..64)
        .map(|x| (sea + (x as f64 - 32.0) * 30.0) as u16)
        .collect();
    map.store_rect(0, rect, &row.repeat(64));
    (map, sea)
}

fn terrace(flow: f64, hardness: f64) -> Stamp {
    Stamp {
        mode: Mode::Terrace,
        level: 200,
        flow,
        hardness,
        ..raise([1.0, 0.0, 0.0], 0.3)
    }
}

#[test]
fn terrace_moves_each_texel_toward_the_nearest_step_level() {
    let (mut map, sea) = terrace_ramp();
    let before: Vec<u16> = (0..64).map(|x| map.get(0, x, 32)).collect();
    map.stamp(&terrace(0.5, 1.0));
    let mut moved = 0;
    for x in 26..38 {
        let old = f64::from(before[x as usize]);
        let target = terrace_level(old, sea, 200);
        let new = f64::from(map.get(0, x, 32));
        assert_eq!(new, (old + (target - old) * 0.5).round(), "texel {x}");
        moved += usize::from(new != old);
    }
    assert!(moved > 6);
    // The brush weight scales the move: the edge moves less than the core.
    let (mut soft, _) = terrace_ramp();
    soft.stamp(&terrace(1.0, 0.0));
    let (mut hard, _) = terrace_ramp();
    hard.stamp(&terrace(1.0, 1.0));
    let step = |map: &Heightmap, x| f64::from(map.get(0, x, 32)) - f64::from(before[x as usize]);
    assert!(step(&soft, 40).abs() < step(&hard, 40).abs());
}

#[test]
fn many_terrace_stamps_give_flat_steps_with_steep_sides() {
    let (mut map, sea) = terrace_ramp();
    for _ in 0..40 {
        map.stamp(&Stamp {
            flow: 0.3,
            ..terrace(0.3, 0.6)
        });
    }
    let row: Vec<f64> = (0..64).map(|x| f64::from(map.get(0, x, 32))).collect();
    // Each texel of the core is on a step level, to within one level.
    let mut steps = BTreeSet::new();
    for (x, &old) in row.iter().enumerate().take(38).skip(27) {
        let level = terrace_level(old, sea, 200);
        assert!((old - level).abs() <= 1.0, "texel {x}: {old}");
        steps.insert(level as i64);
    }
    assert!(steps.len() >= 2, "{steps:?}");
    // Neighbors on one step are flat, and the side between two steps is
    // one full step high. The step below sea level is one level lower.
    for x in 27..37 {
        let rise = row[x + 1] - row[x];
        assert!(
            rise.abs() <= 2.0 || (rise - 200.0).abs() <= 3.0,
            "{x}: {rise}"
        );
    }
}

#[test]
fn terrace_does_not_move_a_texel_across_sea_level() {
    let sea = f64::from(Elevation::default().sea_level());
    for old in [
        sea - 900.0,
        sea - 300.0,
        sea - 1.0,
        sea,
        sea + 1.0,
        sea + 450.0,
    ] {
        let mut map = Heightmap::with_tile_size(64, 16, old as u16);
        for _ in 0..10 {
            map.stamp(&Stamp {
                level: 1000,
                ..terrace(1.0, 1.0)
            });
        }
        let new = f64::from(map.get(0, 32, 32));
        assert_eq!(new < sea, old < sea, "{old} went to {new}");
    }
    assert_eq!(terrace_level(sea - 1.0, sea, 1000), sea - 1.0);
    assert_eq!(terrace_level(sea + 400.0, sea, 1000), sea);
    assert_eq!(terrace_level(sea - 600.0, sea, 1000), sea - 1000.0);
}

/// A face of 64 texels with ridges along y. Each row has sharp crests
/// at each multiple of 16 and valleys between them, with straight slopes.
fn shape_ridges() -> (Heightmap, f64) {
    let sea = f64::from(Elevation::default().sea_level());
    let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
    let row: Vec<u16> = (0..64)
        .map(|x: i64| (sea + 1000.0 + 125.0 * ((x % 16) - 8).abs() as f64) as u16)
        .collect();
    map.store_rect(0, face_rect(64), &row.repeat(64));
    (map, sea)
}

fn shape(shape: f64) -> Stamp {
    Stamp {
        mode: Mode::Shape,
        strength: shape,
        ..raise([1.0, 0.0, 0.0], 0.3)
    }
}

/// A stroke at full strength: stamps that apply the curve about once.
fn shape_stroke(map: &mut Heightmap, stamp: &Stamp) {
    for _ in 0..8 {
        map.stamp(&Stamp {
            flow: 0.12,
            ..*stamp
        });
    }
}

/// The height of the middle of the slope from the crest at x = 32 to
/// the valley at x = 40, above the straight line between them.
fn bulge(map: &Heightmap) -> f64 {
    let at = |x| f64::from(map.get(0, x, 32));
    at(36) - 0.5 * (at(32) + at(40))
}

#[test]
fn shape_toward_old_makes_a_slope_convex_and_toward_young_concave() {
    let (flat, _) = shape_ridges();
    assert_eq!(bulge(&flat), 0.0);
    for (value, sign) in [(-1.0, 1.0), (-0.5, 1.0), (0.5, -1.0), (1.0, -1.0)] {
        let (mut map, _) = shape_ridges();
        shape_stroke(&mut map, &shape(value));
        let bulge = bulge(&map);
        assert!(bulge * sign > 100.0, "shape {value}: {bulge}");
        // Each texel of the slope is on the same side of the line.
        let at = |x| f64::from(map.get(0, x, 32));
        for x in 33..40 {
            let line = at(32) + (at(40) - at(32)) * (x - 32) as f64 / 8.0;
            let above = at(x) - line;
            assert!(above * sign > 0.0, "shape {value}, texel {x}: {above}");
        }
    }
    // A shape of zero keeps the straight slopes.
    let (mut map, _) = shape_ridges();
    map.stamp(&shape(0.0));
    assert!(all_levels(&map) == all_levels(&flat));
}

#[test]
fn shape_keeps_the_crests_and_the_valley_floors() {
    for value in [-1.0, 1.0] {
        let (mut map, _) = shape_ridges();
        let before = all_levels(&map);
        shape_stroke(&mut map, &shape(value));
        let after = all_levels(&map);
        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        assert!(changed > 300, "{changed}");
        for x in [16, 24, 32, 40, 48] {
            for y in 24..40 {
                assert_eq!(
                    map.get(0, x, y),
                    before[y as usize * 64 + x as usize],
                    "{x}, {y}"
                );
            }
        }
    }
}

#[test]
fn shape_does_not_move_a_texel_across_sea_level() {
    let sea = f64::from(Elevation::default().sea_level());
    // Ridges that cross sea level, so that the curve of a texel crosses it.
    // The texels at 0 m are sea.
    for value in [-1.0, 1.0] {
        let mut map = Heightmap::with_tile_size(64, 16, sea as u16);
        let row: Vec<u16> = (0..64)
            .map(|x: i64| (sea - 501.0 + 125.0 * ((x % 16) - 8).abs() as f64) as u16)
            .collect();
        let zero = Elevation::default().level(SEA_LEVEL);
        assert!(row.contains(&zero));
        map.store_rect(0, face_rect(64), &row.repeat(64));
        let before = all_levels(&map);
        shape_stroke(&mut map, &shape(value));
        let after = all_levels(&map);
        let mut moved = 0;
        for (&old, &new) in before.iter().zip(&after) {
            let (old, new) = (f64::from(old), f64::from(new));
            assert_eq!(new < sea, old < sea, "shape {value}: {old} went to {new}");
            moved += usize::from(old != new);
        }
        assert!(moved > 300, "{moved}");
    }
    assert_eq!(
        shape_level(sea - 10.0, sea - 100.0, sea + 100.0, 0.25, sea),
        sea - 1.0
    );
    assert_eq!(
        shape_level(sea + 10.0, sea - 100.0, sea + 100.0, 4.0, sea),
        sea
    );
}

#[test]
fn shape_leaves_the_receivers_of_the_rivers() {
    // Ridges along the columns of face 0, with a valley on each 12th
    // column. The valleys fall to the sea in the south, so the rivers run
    // along them, and each slope falls along the rows.
    let n = 256;
    let sea = f64::from(Elevation::default().sea_level());
    let map = ground(n, |face, x, y, p| {
        if face != 0 || p[0] < 0.5 {
            return (sea - 1000.0) as u16;
        }
        let ridges = 500.0 * ((x as i64 % 12) - 6).abs() as f64;
        (sea + 200.0 + ridges + 10.0 * y as f64) as u16
    });
    let before = FlowMap::new(&CoarseHeights::new(&map));
    let before_levels = all_levels(&map);
    let m = CoarseHeights::size_for(n);
    for value in [-1.0, 1.0] {
        let mut map = map.snapshot();
        shape_stroke(
            &mut map,
            &Stamp {
                radius: 0.25,
                ..shape(value)
            },
        );
        let after_levels = all_levels(&map);
        let changed = before_levels.iter().zip(&after_levels);
        let changed = changed.filter(|(a, b)| a != b).count();
        assert!(changed > 5000, "{changed}");
        let after = FlowMap::new(&CoarseHeights::new(&map));
        // The cells near the brush center.
        let near = |x: usize| (x as f64 + 0.5 - 0.5 * m as f64).abs() < 0.08 * m as f64;
        let mut rivers = 0;
        for y in (0..m).filter(|&y| near(y)) {
            for x in (0..m).filter(|&x| near(x) && before.is_river(0, x, y)) {
                let receiver = before.receiver(0, x, y);
                assert_eq!(after.receiver(0, x, y), receiver, "shape {value}, {x}, {y}");
                rivers += 1;
            }
        }
        assert!(rivers > 20, "{rivers}");
    }
}

#[test]
fn shape_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    for value in [-1.0, 1.0] {
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // Face 0 and face 2 meet at longitude 45.
        for i in 0..16 {
            map.stamp(&Stamp {
                center: lonlat_to_dir(41.0 + 0.5 * f64::from(i), 2.0),
                radius: 0.15,
                ..shape(value)
            });
        }
        let after = all_levels(&map);
        for m in (118..150).step_by(4) {
            let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
            assert!(changed[0] && changed[1], "{m}");
            assert_no_seam(&map, 0, m);
        }
    }
}

#[test]
fn one_undo_step_takes_back_a_shape_stroke() {
    let (mut map, _) = shape_ridges();
    let before = all_levels(&map);
    map.begin_stroke();
    for i in 0..8 {
        map.stamp(&Stamp {
            center: lonlat_to_dir(-4.0 + f64::from(i), 0.0),
            ..shape(-1.0)
        });
    }
    assert!(map.end_stroke());
    assert!(all_levels(&map) != before);
    assert!(map.undo());
    assert!(all_levels(&map) == before);
}
