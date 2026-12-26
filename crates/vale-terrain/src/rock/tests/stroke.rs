use super::*;

const KEY: RockKey = RockKey {
    face: 0,
    x: 0,
    y: 3,
};

/// Changes the levels of the texels of `KEY` in one stroke.
fn stroke(map: &mut Heightmap, rule: RockRule, f: impl Fn(usize, usize, i32) -> i32) {
    map.begin_stroke_with(rule);
    let rect = KEY.rect(map.face_size());
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let old = i32::from(map.texel(KEY.face, x, y));
            map.set(KEY.face, x, y, f(x, y, old).clamp(0, 65535) as u16);
        }
    }
    map.end_stroke();
}

fn to_meters(map: &mut Heightmap, rule: RockRule, m: f64) {
    let level = i32::from(map.elevation().level(m));
    stroke(map, rule, |_, _, _| level);
}

/// Rough ground near a height in meters, with rock.
fn rough(cell: usize, m: f64) -> Heightmap {
    let elevation = Elevation::default();
    let mut map = Heightmap::with_tile_size(256, 64, elevation.level(m));
    let level = |x: usize, y: usize| elevation.level(m + ((x * 37 + y * 91) % 29) as f64);
    stroke(&mut map, RockRule::Follow, |x, y, _| level(x, y).into());
    map.set_rock(Some(RockMap::new(256, cell, layers())));
    map
}

fn uneven(x: usize, y: usize) -> i32 {
    ((x * 13 + y * 7) % 5) as i32
}

#[test]
fn many_small_strokes_give_the_rock_of_one_large_stroke() {
    for cell in ROCK_CELLS {
        // The second one goes below 0 m.
        for m in [900.0, 60.0] {
            let (mut small, mut large) = (rough(cell, m), rough(cell, m));
            let before = tops(&small, KEY);
            for _ in 0..1000 {
                stroke(&mut small, RockRule::Surface, |x, y, l| {
                    l - uneven(x, y) % 2
                });
            }
            stroke(&mut large, RockRule::Surface, |x, y, l| {
                l - 1000 * (uneven(x, y) % 2)
            });
            assert!(!small.rock().unwrap().is_empty());
            assert!(small.rock() == large.rock());
            assert_eq!(tops(&small, KEY), before);
        }
    }
}

/// A mode such as Smooth raises some cells and lowers others.
#[test]
fn a_surface_that_goes_up_and_down_leaves_the_layers_at_their_heights() {
    for cell in ROCK_CELLS {
        // Some of the land goes below 0 m and comes back.
        let mut map = rough(cell, 400.0);
        stroke(&mut map, RockRule::Surface, |_, _, l| l - 2100);
        let start = map.rock().cloned();
        let before = tops(&map, KEY);
        let levels = map.snapshot();
        for k in 0..200 {
            stroke(&mut map, RockRule::Surface, |x, y, l| {
                l + 40 * (uneven(x + k, y + 3 * k) - 2)
            });
            assert_eq!(tops(&map, KEY), before, "stroke {k}");
        }
        stroke(&mut map, RockRule::Surface, |x, y, _| {
            levels.texel(KEY.face, x, y).into()
        });
        assert!(map.rock() == start.as_ref());
    }
}

#[test]
fn raise_and_lower_move_the_layers_with_the_ground() {
    let mut map = rough(2, 900.0);
    to_meters(&mut map, RockRule::Surface, 700.0);
    let rock = map.rock().cloned();
    assert!(!rock.as_ref().unwrap().is_empty());
    for m in [3000.0, -500.0, 700.0] {
        to_meters(&mut map, RockRule::Follow, m);
        assert!(map.rock() == rock.as_ref());
    }
    assert_eq!(Mode::Raise.rock_rule(), RockRule::Follow);
    assert_eq!(Mode::Lower.rock_rule(), RockRule::Follow);
    assert_eq!(Mode::Erode.rock_rule(), RockRule::Surface);
    assert_eq!(Mode::Smooth.rock_rule(), RockRule::Surface);
}

#[test]
fn land_that_comes_back_from_the_sea_keeps_the_rock_that_was_gone() {
    let mut map = rough(2, 900.0);
    to_meters(&mut map, RockRule::Follow, 900.0);
    let dir = map.texel_dir(KEY.face, 9, 200);
    let ground = |m: f64| Elevation::default().meters(Elevation::default().level(m));
    let land = ground(900.0).floor() as u16;
    to_meters(&mut map, RockRule::Surface, -400.0);
    assert_eq!(gone_at(&map, dir), land);
    // The sea has no rock, so a change under water removes none.
    to_meters(&mut map, RockRule::Surface, -900.0);
    assert_eq!(gone_at(&map, dir), land);
    to_meters(&mut map, RockRule::Follow, 1500.0);
    assert_eq!(gone_at(&map, dir), land);
}

#[test]
fn new_land_from_the_sea_has_all_its_layers() {
    for cell in ROCK_CELLS {
        let mut map = rough(cell, -500.0);
        for _ in 0..100 {
            stroke(&mut map, Mode::Paint.rock_rule(), |x, y, l| {
                l + 180 + uneven(x, y)
            });
            assert!(map.rock().unwrap().is_empty());
        }
        let (face, rect) = (KEY.face, KEY.rect(256));
        let level = map.texel(face, rect.x0, rect.y0);
        assert!(map.elevation().meters(level) > 2700.0);
    }
}

#[test]
fn many_strokes_up_give_the_rock_of_one_stroke() {
    for cell in ROCK_CELLS {
        // The ground of some cells goes up above the top of the list.
        let mut small = rough(cell, 900.0);
        stroke(&mut small, RockRule::Surface, |x, y, l| {
            l - 1000 * uneven(x / 8, y / 8)
        });
        let mut large = small.snapshot();
        for _ in 0..500 {
            stroke(&mut small, RockRule::Surface, |_, _, l| l + 5);
        }
        stroke(&mut large, RockRule::Surface, |_, _, l| l + 2500);
        assert!(small.rock() == large.rock());
        let rock = small.rock().unwrap();
        let gone = |uneven_at: usize| rock.cell_of(KEY.face, uneven_at * 8, 192).gone;
        let all: Vec<u16> = (0..5).map(gone).collect();
        assert!(all.contains(&0) && all.iter().any(|&g| g > 200), "{all:?}");
    }
}

#[test]
fn ground_above_the_full_list_lifts_the_layers() {
    let mut map = Heightmap::with_tile_size(256, 64, 0);
    map.set_rock(Some(RockMap::new(256, 1, layers())));
    let dir = map.texel_dir(KEY.face, 9, 200);
    let meters = |map: &Heightmap| map.elevation().meters(map.sample(dir)).floor() as u16;
    to_meters(&mut map, RockRule::Follow, 1000.0);
    let low = meters(&map);
    to_meters(&mut map, RockRule::Surface, 3000.0);
    assert_eq!(gone_at(&map, dir), 0);
    let high = meters(&map);
    to_meters(&mut map, RockRule::Surface, 1000.0);
    assert_eq!(gone_at(&map, dir), high - low);
    // From land to the sea and back.
    to_meters(&mut map, RockRule::Surface, -100.0);
    assert_eq!(gone_at(&map, dir), high);
    to_meters(&mut map, RockRule::Surface, 1000.0);
    assert_eq!(gone_at(&map, dir), high - low);
}

#[test]
fn an_amount_past_the_limit_stops_at_the_limit() {
    let mut map = Heightmap::with_tile_size(256, 64, 0);
    let elevation = Elevation::new(-30_000.0, 30_000.0).unwrap();
    map.set_range(elevation, RangeMode::Keep).unwrap();
    map.set_rock(Some(RockMap::new(256, 2, layers())));
    let dir = map.texel_dir(KEY.face, 9, 200);
    for want in [30_000, 60_000, u16::MAX, u16::MAX] {
        to_meters(&mut map, RockRule::Follow, 30_000.0);
        to_meters(&mut map, RockRule::Surface, -10.0);
        assert_eq!(gone_at(&map, dir), want);
    }
    to_meters(&mut map, RockRule::Follow, 30_000.0);
    assert_eq!(tops(&map, KEY)[0], 95_535);
    let depth = |map: &Heightmap| RockGround::new(map).unwrap().depth(dir, 20_000.0);
    assert!((depth(&map) - 75_535.0).abs() < 1.0);
    for cell in [4, 1, 2] {
        map.set_rock_detail(Some(cell), 1);
        assert_eq!(gone_at(&map, dir), u16::MAX);
        assert!((depth(&map) - 75_535.0).abs() < 1.0);
    }
    // The next strokes go on from the limit.
    to_meters(&mut map, RockRule::Follow, -10.0);
    to_meters(&mut map, RockRule::Surface, 30_000.0);
    assert_eq!(gone_at(&map, dir), u16::MAX - 30_000);
}

#[test]
fn undo_and_redo_restore_the_rock_with_the_ground() {
    let mut map = rough(2, 900.0);
    let states: Vec<_> = [800.0, 500.0, -20.0]
        .into_iter()
        .map(|m| {
            let before = (map.snapshot(), map.rock().cloned());
            to_meters(&mut map, RockRule::Surface, m);
            before
        })
        .collect();
    let last = (map.snapshot(), map.rock().cloned());
    let is = |map: &Heightmap, (ground, rock): &(Heightmap, Option<RockMap>)| {
        map.same_tiles(ground) && map.rock() == rock.as_ref()
    };
    for state in states.iter().rev() {
        assert!(map.undo() && is(&map, state));
    }
    for state in states[1..].iter().chain([&last]) {
        assert!(map.redo() && is(&map, state));
    }
    // A stroke after a redo goes on from the restored rock.
    let top = tops(&map, KEY);
    to_meters(&mut map, RockRule::Surface, 300.0);
    assert_eq!(tops(&map, KEY), top);
    // A canceled stroke changes no rock.
    let rock = map.rock().cloned();
    map.begin_stroke_with(RockRule::Surface);
    map.set(0, 5, 200, 0);
    map.cancel_stroke();
    assert!(map.rock() == rock.as_ref());
    // With no steps in memory, the rule still has the old ground.
    map.set_undo_steps(false);
    to_meters(&mut map, RockRule::Surface, 100.0);
    assert_eq!(tops(&map, KEY), top);
}

#[test]
fn a_stroke_changes_only_the_rock_under_its_changes() {
    // The last block of the face has only a part of its cells on the face.
    let n = 250;
    let elevation = Elevation::default();
    for cell in ROCK_CELLS {
        let mut map = Heightmap::with_tile_size(n, 100, elevation.level(500.0));
        map.set_rock(Some(RockMap::new(n, cell, layers())));
        map.begin_stroke_with(RockRule::Surface);
        for (x, y) in [(249, 249), (249, 100), (99, 249)] {
            for face in 0..FACES {
                map.set(face, x, y, elevation.level(100.0));
            }
        }
        map.end_stroke();
        let rock = map.rock().unwrap();
        for face in 0..FACES {
            let gone = |x, y| rock.cell_of(face, x, y).gone;
            for (x, y) in [(249, 249), (249, 100), (99, 249)] {
                assert!(gone(x, y) >= 24, "{cell} {face} {x} {y}");
            }
            for (x, y) in [(243, 249), (0, 0), (103, 249), (249, 96)] {
                assert_eq!(gone(x, y), 0, "{cell} {face} {x} {y}");
            }
        }
    }
}

#[test]
fn a_new_base_level_in_a_surface_stroke_keeps_the_layers_at_their_heights() {
    let mut map = rough(2, 900.0);
    let table: Vec<u16> = (0..=u16::MAX).map(|l| l.saturating_sub(1000)).collect();
    let other = RockKey { face: 4, ..KEY };
    let before = (tops(&map, KEY), tops(&map, other));
    map.begin_stroke_with(RockRule::Surface);
    map.map_levels(&table);
    map.end_stroke();
    assert_eq!((tops(&map, KEY), tops(&map, other)), before);
}
