//! The tests of the range of elevations.

use super::*;

/// The range from -3,000 m to 3,000 m.
fn narrow() -> Elevation {
    Elevation::new(-3000.0, 3000.0).unwrap()
}

#[test]
fn a_raise_of_1000_m_on_a_narrow_range_raises_1000_m() {
    let mut map = Heightmap::new(64, Elevation::default().level(0.0));
    assert!(map.set_range(narrow(), RangeMode::Keep).is_some());
    let range = map.elevation();
    assert_eq!(range, narrow());
    let half = 0.5 * range.meters_per_level();
    assert!(range.meters(map.base()).abs() <= half);
    let center = lonlat_to_dir(0.0, 0.0);
    map.stamp(&Stamp {
        strength: 1000.0 / range.meters_per_level(),
        ..raise(center, 0.2)
    });
    let raised = range.meters(map.sample(center)) - range.meters(map.base());
    assert!((raised - 1000.0).abs() <= half + 1e-9, "{raised}");
}

#[test]
fn keep_keeps_the_meters_and_clamps_to_the_ends() {
    let old = Elevation::default();
    let mut map = Heightmap::with_tile_size(64, 32, old.level(0.0));
    let meters = [-5000.0, -2999.0, -1234.5, 0.3, 2500.0, 5900.0];
    for (x, &m) in meters.iter().enumerate() {
        map.set(0, 3 * x, 5, old.level(m));
    }
    let stored: Vec<f64> = (0..meters.len())
        .map(|x| old.meters(map.get(0, 3 * x as i64, 5)))
        .collect();
    assert_eq!(map.set_range(narrow(), RangeMode::Keep), Some(true));
    let range = map.elevation();
    let half = 0.5 * range.meters_per_level();
    for (x, &was) in stored.iter().enumerate() {
        let now = range.meters(map.get(0, 3 * x as i64, 5));
        let want = was.clamp(range.min, range.max);
        assert!((now - want).abs() <= half + 1e-9, "{was}: {now}");
    }
    assert!(map.changed().count() > 0);
    assert!(map.take_reset());
}

#[test]
fn keep_moves_the_base_level_and_leaves_empty_tiles_empty() {
    let old = Elevation::default();
    let mut map = Heightmap::with_tile_size(64, 32, old.level(-1000.0));
    map.set(0, 1, 1, old.level(500.0));
    assert_eq!(map.allocated_tiles(), 1);
    let wide = Elevation::new(-11000.0, 9000.0).unwrap();
    assert_eq!(map.set_range(wide, RangeMode::Keep), Some(true));
    let half = 0.5 * wide.meters_per_level();
    assert!((wide.meters(map.base()) - old.meters(old.level(-1000.0))).abs() <= half);
    assert!((wide.meters(map.get(0, 1, 1)) - old.meters(old.level(500.0))).abs() <= half);
    assert_eq!(map.allocated_tiles(), 1);
    assert!(map.changed_all());
    assert_eq!(map.bands.min(), wide.min);
    assert_eq!(map.bands.max(), wide.max);
}

#[test]
fn stretch_scales_the_depths_and_the_heights_and_keeps_the_coast() {
    let old = Elevation::default();
    let mut map = Heightmap::with_tile_size(64, 32, old.level(-1000.0));
    map.set(0, 1, 1, old.level(500.0));
    map.set(3, 40, 7, old.level(5900.0));
    map.set(4, 9, 9, old.level(0.0));
    map.set(5, 2, 3, old.level(-5000.0));
    map.clear_changes();
    let new = Elevation {
        min: -11000.0,
        max: 3000.0,
    };
    assert_eq!(map.set_range(new, RangeMode::Stretch), Some(true));
    assert!(map.has_changes());
    assert_eq!(map.elevation(), new);
    let half = new.meters_per_level() / 2.0 + old.meters_per_level();
    for (face, x, y, m) in [
        (0, 1, 1, 250.0),
        (3, 40, 7, 2950.0),
        (4, 9, 9, 0.0),
        (5, 2, 3, -9166.7),
        (1, 5, 5, -1833.3),
    ] {
        let got = new.meters(map.texel(face, x, y));
        assert!((got - m).abs() < half + 0.1, "{m}: {got}");
    }
    // Land stays land, and sea stays sea.
    for level in [old.level(0.0) - 1, old.level(0.0), old.level(0.0) + 1] {
        let m = old.meters(level);
        let n = stretch(old, new, m);
        assert_eq!(m < 0.0, n < 0.0, "{m}");
    }
    assert_eq!(
        map.set_range(
            Elevation {
                min: 3000.0,
                max: 200.0
            },
            RangeMode::Keep
        ),
        None
    );
}

#[test]
fn set_range_keeps_each_texel_on_its_side_of_the_coast() {
    let range = |min, max| Elevation::new(min, max).unwrap();
    for (old, new) in [
        (Elevation::default(), range(-3000.0, 3000.0)),
        (Elevation::default(), range(-11000.0, 9000.0)),
        (range(-3000.0, 3000.0), Elevation::default()),
        (Elevation::default(), range(0.0, 3000.0)),
    ] {
        let sea = old.sea_level() as u16;
        for mode in [RangeMode::Keep, RangeMode::Stretch] {
            let mut map = Heightmap::with_tile_size(64, 32, sea - 1);
            let levels = [sea.saturating_sub(2), sea - 1, sea, sea + 1, sea + 2];
            for (x, &level) in levels.iter().enumerate() {
                map.set(0, x, 5, level);
            }
            assert!(map.set_range(new, mode).is_some());
            let new_sea = new.sea_level() as u16;
            assert!(map.base() < new_sea, "{old:?} {new:?} {mode:?}");
            for (x, &level) in levels.iter().enumerate() {
                let now = map.get(0, x as i64, 5);
                assert_eq!(
                    level < sea,
                    now < new_sea,
                    "{old:?} {new:?} {mode:?} {level}"
                );
            }
        }
    }
}

#[test]
fn stretch_maps_linearly_when_a_range_has_no_sea() {
    let range = |min, max| Elevation::new(min, max).unwrap();
    let default = Elevation::default();
    for (old, new) in [
        (default, range(0.0, 3000.0)),
        (range(0.0, 3000.0), default),
        (range(-6000.0, 0.0), range(-3000.0, 3000.0)),
        (default, range(200.0, 3000.0)),
        (range(200.0, 3000.0), range(-6000.0, -200.0)),
    ] {
        let at = |m: f64| stretch(old, new, m);
        assert_eq!((at(old.min), at(old.max)), (new.min, new.max));
        let steps: Vec<f64> = (0..=100)
            .map(|i| at(old.min + f64::from(i) / 100.0 * (old.max - old.min)))
            .collect();
        assert!(steps.iter().all(|m| m.is_finite()));
        assert!(steps.is_sorted(), "{old:?} {new:?}");
        // Each stop moves with the terrain, so each place keeps its color.
        let bands = Bands::default().with_range_kept(old.min, old.max).unwrap();
        let moved = bands.with_range_stretched(new.min, new.max).unwrap();
        let values = |b: &Bands| b.stops().iter().map(|s| s.value).collect::<Vec<_>>();
        let expected: Vec<f64> = values(&bands).iter().map(|&m| at(m)).collect();
        let got = values(&moved);
        for m in got {
            let near = expected.iter().any(|e| (e - m).abs() < MIN_BAND);
            assert!(near || m == SEA_LEVEL, "{old:?} {new:?}: {m}");
        }
    }
}

#[test]
fn noise_changes_a_range_with_no_sea_without_jumps() {
    let center = lonlat_to_dir(10.0, 5.0);
    for (min, max) in [(2000.0, 5000.0), (-6000.0, -200.0)] {
        let mut map = Heightmap::new(64, 0);
        let range = Elevation::new(min, max).unwrap();
        assert!(map.set_range(range, RangeMode::Keep).is_some());
        let before = all_levels(&map);
        assert!(before.iter().all(|&level| level == 0));
        map.stamp(&Stamp {
            strength: 300.0,
            lower: 300.0,
            relief: 0.5,
            ..noise_stamp(center, 0.3)
        });
        let after = all_levels(&map);
        assert!(after != before, "{min}..{max}");
        let top = range.level(min + 400.0);
        assert!(after.iter().all(|&level| level <= top), "{min}..{max}");
    }
}

#[test]
fn ridge_raises_land_at_sea_level() {
    let sea = Elevation::default().sea_level() as u16;
    let center = lonlat_to_dir(10.0, 5.0);
    for (level, raised) in [(sea, true), (sea - 1, false)] {
        let mut map = Heightmap::new(64, level);
        map.set_channels(None);
        let before = all_levels(&map);
        map.stamp(&Stamp {
            mode: Mode::Ridge,
            ..raise(center, 0.2)
        });
        assert_eq!(all_levels(&map) != before, raised, "{level}");
    }
}
