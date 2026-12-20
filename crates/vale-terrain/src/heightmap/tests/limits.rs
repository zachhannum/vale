//! The tests of the floor and the ceiling of a stroke.

use super::*;

/// Smooth ground with a different bump on each texel, so each mode moves
/// each texel under the brush.
fn bumpy_ground(n: usize) -> Heightmap {
    ground(n, |face, x, y, d| {
        let bump = hash(face as u32, x as u32, y as u32, 3) >> 20;
        (smooth_level(d) + f64::from(bump)).round() as u16
    })
}

/// The levels of bumpy ground before and after 3 stamps of a mode at a
/// cube corner. `limits` gets the level at the brush center and gives
/// the limits of the stamps.
fn limited_run(
    mode: Mode,
    level: u16,
    limits: impl Fn(u16) -> Limits,
) -> (Limits, Vec<u16>, Vec<u16>) {
    let mut map = bumpy_ground(64);
    let center = lonlat_to_dir(44.0, 34.0);
    let limits = limits(map.sample(center));
    let stamp = match mode {
        Mode::Weather => weather(center, 0.25, 20.0),
        Mode::Warp => warp_stamp(center, 0.25),
        Mode::Push => push_stamp(center, 0.25),
        _ => raise(center, 0.25),
    };
    let stamp = Stamp {
        mode,
        level,
        limits,
        ..stamp
    };
    let before = all_levels(&map);
    for _ in 0..3 {
        map.stamp(&stamp);
    }
    (limits, before, all_levels(&map))
}

/// Asserts that each texel outside the limits kept its level, and that
/// each other texel is still inside them.
fn assert_inside(limits: Limits, before: &[u16], after: &[u16], name: &str) {
    for (new, old) in after.iter().zip(before) {
        if (limits.floor..=limits.ceiling).contains(old) {
            assert!(*new >= limits.floor, "{name}: {old} {new}");
            assert!(*new <= limits.ceiling, "{name}: {old} {new}");
        } else {
            assert_eq!(new, old, "{name}");
        }
    }
}

/// Asserts that the limits of a run of `limited_run` hold and that they
/// change its result.
fn assert_limits_bind(mode: Mode, level: u16, limits: impl Fn(u16) -> Limits) {
    let name = format!("{mode:?}");
    let (limits, before, after) = limited_run(mode, level, limits);
    assert_inside(limits, &before, &after, &name);
    assert_ne!(after, before, "{name}");
    let (_, _, free) = limited_run(mode, level, |_| Limits::default());
    assert_ne!(after, free, "{name}");
}

#[test]
fn a_floor_stops_each_mode_that_lowers() {
    let modes = [
        Mode::Lower,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Weather,
        Mode::Warp,
        Mode::Push,
        Mode::Noise,
    ];
    for mode in modes {
        // The flatten mode and the paint mode go down to level 0.
        assert_limits_bind(mode, 0, |floor| Limits {
            floor,
            ..Limits::default()
        });
    }

    let limits = Limits {
        floor: Elevation::default().level(SEA_LEVEL) + 500,
        ..Limits::default()
    };
    let mut map = valley();
    let before = face_levels(&map);
    // The river is about 1300 steps above the sea at this place.
    for _ in 0..5 {
        map.stamp(&Stamp {
            limits,
            ..carve(-28.0, RIVER_LAT, 0.05)
        });
    }
    let after = face_levels(&map);
    assert_inside(limits, &before, &after, "Carve");
    let at = place(&map, -28.0, RIVER_LAT);
    assert!(before[at] > limits.floor + 500);
    assert_eq!(after[at], limits.floor);
}

#[test]
fn a_ceiling_stops_each_mode_that_raises() {
    let modes = [
        Mode::Raise,
        Mode::Uplift,
        Mode::Ridge,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Weather,
        Mode::Warp,
        Mode::Push,
        Mode::Noise,
    ];
    for mode in modes {
        // The flatten mode and the paint mode go up to the highest level.
        assert_limits_bind(mode, 65535, |ceiling| Limits {
            ceiling,
            ..Limits::default()
        });
    }
}

#[test]
fn ground_outside_the_limits_does_not_change() {
    let center = lonlat_to_dir(10.0, 5.0);
    let moved = |mode: Mode, limits: Limits| {
        let mut map = Heightmap::new(64, 20_000);
        map.stamp(&Stamp {
            mode,
            limits,
            ..raise(center, 0.1)
        });
        map.sample(center)
    };
    let floor = Limits {
        floor: 30_000,
        ..Limits::default()
    };
    assert_eq!(moved(Mode::Raise, floor), 20_000);
    assert_eq!(moved(Mode::Lower, floor), 20_000);
    let ceiling = Limits {
        ceiling: 10_000,
        ..Limits::default()
    };
    assert_eq!(moved(Mode::Lower, ceiling), 20_000);
    assert_eq!(moved(Mode::Raise, ceiling), 20_000);

    // A band around the level at the brush center leaves bumps above it
    // and below it.
    let modes = [
        Mode::Raise,
        Mode::Lower,
        Mode::Uplift,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Weather,
        Mode::Warp,
        Mode::Push,
        Mode::Noise,
    ];
    for mode in modes {
        let band = |level: u16| Limits {
            floor: level - 1000,
            ceiling: level + 1000,
        };
        let name = format!("{mode:?}");
        let (limits, before, after) = limited_run(mode, 0, band);
        assert_inside(limits, &before, &after, &name);
        let outside = |l: &u16| !(limits.floor..=limits.ceiling).contains(l);
        assert!(before.iter().filter(|l| outside(l)).count() > 100, "{name}");
        assert_ne!(after, before, "{name}");
    }
}

#[test]
fn weather_with_limits_keeps_the_sum_of_the_levels() {
    // The hill goes from level 20000 up to level 26000.
    let limits = Limits {
        floor: 21_000,
        ceiling: 24_000,
    };
    let run = |limits: Limits| {
        let mut map = Heightmap::with_tile_size(64, 16, 20_000);
        map.stamp(&Stamp {
            hardness: 0.2,
            strength: 6000.0,
            ..raise(map.texel_dir(0, 32, 32), 0.2)
        });
        let before = all_levels(&map);
        for step in 0..5 {
            map.stamp(&Stamp {
                hardness: 0.3,
                flow: 0.7,
                limits,
                ..weather(map.texel_dir(0, 30 + step, 33), 0.25, 20.0)
            });
        }
        (before, all_levels(&map))
    };
    let (before, after) = run(limits);
    assert_eq!(sum(&after), sum(&before));
    assert_inside(limits, &before, &after, "Weather");
    assert_ne!(after, before);
    assert_ne!(after, run(Limits::default()).1);
}

#[test]
fn limits_at_the_extreme_levels_change_nothing() {
    let limits = Limits {
        floor: 0,
        ceiling: 65535,
    };
    assert_eq!(limits, Limits::default());
    let levels = [0.0, 1.0, 7.0, 20_000.0, 65_528.0, 65_534.0, 65_535.0];
    for old in levels {
        for new in levels {
            assert_eq!(limits.apply(old, new), new, "{old} {new}");
            // A weather pair moves one eighth of the drop at most.
            let (high, low) = (f64::max(old, new), f64::min(old, new));
            let most = ((high - low) * 0.125).floor();
            assert!(limits.pair_room(high, low) >= most, "{old} {new}");
        }
    }
}
