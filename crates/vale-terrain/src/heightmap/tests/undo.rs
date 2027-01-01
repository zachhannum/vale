//! The tests of undo, redo, and the marks for a save.

use super::*;

/// All texels of a heightmap with 64 texels on a face side.
fn texels(map: &Heightmap) -> Vec<u16> {
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: 64,
        y1: 64,
    };
    let mut out = Vec::new();
    for face in 0..FACES {
        map.read_rect(face, all, &mut out);
    }
    out
}

#[test]
fn an_uplift_stamp_gives_the_levels_of_a_raise_stamp() {
    let center = lonlat_to_dir(44.0, 34.0);
    let mut raised = Heightmap::new(64, 20_000);
    let mut lifted = Heightmap::new(64, 20_000);
    for flow in [1.0, 0.3] {
        let stamp = Stamp {
            flow,
            hardness: 0.3,
            ..raise(center, 0.2)
        };
        assert!(stroke(&mut raised, stamp));
        let stamp = Stamp {
            mode: Mode::Uplift,
            ..stamp
        };
        assert!(stroke(&mut lifted, stamp));
    }
    assert!(texels(&raised) == texels(&lifted));
}

#[test]
fn an_irregular_stamp_stays_in_the_brush_circle_and_is_equal_for_equal_input() {
    let center = lonlat_to_dir(44.0, 34.0);
    let base = 20_000;
    let modes = [
        Mode::Uplift,
        Mode::Raise,
        Mode::Lower,
        Mode::Flatten,
        Mode::Terrace,
        Mode::Paint,
    ];
    for (mode, hardness) in modes.into_iter().flat_map(|m| [(m, 0.3), (m, 1.0)]) {
        let painted = |irregularity: f64, seed: u32, radius: f64| {
            let mut map = Heightmap::new(64, base);
            let stamp = Stamp {
                mode,
                hardness,
                level: if mode == Mode::Terrace { 7_000 } else { 30_000 },
                strength: if mode == Mode::Paint { 1.0 } else { 9_000.0 },
                irregularity: Irregularity {
                    amount: irregularity,
                    seed,
                },
                ..raise(center, radius)
            };
            assert!(stroke(&mut map, stamp), "{mode:?}");
            let after = texels(&map);
            assert!(map.undo() && !map.can_undo(), "{mode:?}");
            assert!(texels(&map).iter().all(|&level| level == base));
            after
        };
        let circle = painted(0.0, 1, 0.2);
        for irregularity in [0.5, 1.0] {
            let bent = painted(irregularity, 1, 0.2);
            assert!(bent != circle, "{mode:?}");
            // Each texel that the circle does not change stays.
            assert!(
                bent.iter()
                    .zip(&circle)
                    .all(|(&b, &c)| c != base || b == base),
                "{mode:?}"
            );
            assert!(bent == painted(irregularity, 1, 0.2), "{mode:?}");
            assert!(bent != painted(irregularity, 2, 0.2), "{mode:?}");
        }
        assert!(circle == painted(0.0, 2, 0.2), "{mode:?}");
        // A brush of some texels is a circle.
        assert!(painted(1.0, 1, 0.05) == painted(0.0, 1, 0.05), "{mode:?}");
    }
}

#[test]
fn undo_and_redo_work_for_each_mode() {
    // The place is near a cube corner, so a stroke changes three faces.
    let center = lonlat_to_dir(44.0, 34.0);
    let modes = [
        Mode::Raise,
        Mode::Lower,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Weather,
        Mode::Uplift,
        Mode::Warp,
        Mode::Push,
        Mode::Noise,
        Mode::Coastline,
    ];
    for mode in modes {
        // The coastline mode changes only ground near sea level.
        let base = match mode {
            Mode::Coastline => Elevation::default().level(0.0),
            _ => 20_000,
        };
        let mut map = Heightmap::with_tile_size(64, 16, base);
        // A hill gives the smooth mode a slope.
        assert!(stroke(&mut map, raise(center, 0.1)));
        let before = texels(&map);
        let stamp = Stamp {
            mode,
            level: 30_000,
            motion: arc_motion(lonlat_to_dir(40.0, 34.0), center),
            ..raise(center, 0.25)
        };
        assert!(stroke(&mut map, stamp), "{mode:?}");
        let after = texels(&map);
        assert_ne!(before, after, "{mode:?}");
        map.take_dirty();

        assert!(map.undo() && map.can_redo(), "{mode:?}");
        assert!(texels(&map) == before, "{mode:?}: undo");
        assert!(map.take_dirty().iter().flatten().count() >= 3, "{mode:?}");
        assert!(map.redo() && !map.can_redo(), "{mode:?}");
        assert!(texels(&map) == after, "{mode:?}: redo");
        assert!(map.take_dirty().iter().flatten().count() >= 3, "{mode:?}");
        // Two steps go back to the empty heightmap.
        assert!(map.undo() && map.undo() && !map.can_undo(), "{mode:?}");
        assert_eq!(map.allocated_tiles(), 0, "{mode:?}");
        assert!(map.redo() && map.redo() && !map.redo(), "{mode:?}");
        assert!(texels(&map) == after, "{mode:?}: two redo steps");
    }
}

/// A paint stamp at the center of face 0 to `level`, with `flow` and
/// `opacity`.
fn value(map: &Heightmap, level: u16, flow: f64, opacity: f64) -> Stamp {
    Stamp {
        mode: Mode::Paint,
        level,
        flow,
        strength: opacity,
        ..raise(map.texel_dir(0, 32, 32), 0.1)
    }
}

#[test]
fn a_hard_paint_stamp_sets_the_exact_level() {
    let mut map = Heightmap::with_tile_size(64, 16, 30_000);
    let stamp = value(&map, 41_234, 1.0, 1.0);
    assert!(stroke(&mut map, stamp));
    assert_eq!(map.texel(0, 32, 32), 41_234);
    assert_eq!(map.texel(0, 30, 33), 41_234);
    // Ground above the level goes down to it.
    let stamp = value(&map, 12_345, 1.0, 1.0);
    assert!(stroke(&mut map, stamp));
    assert_eq!(map.texel(0, 32, 32), 12_345);
}

#[test]
fn opacity_caps_a_paint_stroke() {
    let mut map = Heightmap::with_tile_size(64, 16, 30_000);
    let stamp = value(&map, 40_000, 0.5, 0.5);
    map.begin_stroke();
    for _ in 0..30 {
        map.stamp(&stamp);
        assert!(map.texel(0, 32, 32) <= 35_000);
    }
    assert!(map.end_stroke());
    assert!(map.texel(0, 32, 32).abs_diff(35_000) <= 1);
}

#[test]
fn a_new_paint_stroke_starts_again() {
    let mut map = Heightmap::with_tile_size(64, 16, 30_000);
    let stamp = value(&map, 40_000, 0.5, 0.5);
    for _ in 0..2 {
        map.begin_stroke();
        for _ in 0..30 {
            map.stamp(&stamp);
        }
        assert!(map.end_stroke());
    }
    // The second stroke goes half the way from 35000 to the level.
    assert!(map.texel(0, 32, 32).abs_diff(37_500) <= 1);
    // One stroke is one undo step.
    assert!(map.undo());
    assert!(map.texel(0, 32, 32).abs_diff(35_000) <= 1);
    assert!(map.undo() && !map.can_undo());
    assert_eq!(map.texel(0, 32, 32), 30_000);
}

#[test]
fn a_new_stroke_removes_the_redo_steps() {
    let mut map = Heightmap::with_tile_size(64, 16, 0);
    let center = lonlat_to_dir(10.0, 5.0);
    stroke(&mut map, raise(center, 0.1));
    stroke(&mut map, raise(center, 0.1));
    map.undo();
    // A stroke that changes nothing keeps the redo step.
    map.begin_stroke();
    assert!(!map.end_stroke());
    assert!(map.can_redo());
    stroke(&mut map, raise(center, 0.05));
    assert!(!map.can_redo() && !map.redo());
    assert_eq!(
        map.undo_memory_bytes(),
        map.undo.iter().map(Saved::bytes).sum()
    );
}

#[test]
fn the_undo_steps_stay_inside_the_memory_limit() {
    let tile = 16 * 16 * size_of::<u16>();
    let mut map = Heightmap::with_tile_size(64, 16, 0);
    assert_eq!(map.undo_memory_limit(), UNDO_MEMORY_LIMIT);
    let center = lonlat_to_dir(10.0, 5.0);
    // The first stroke gives memory to the tiles of the place.
    stroke(&mut map, raise(center, 0.2));
    let tiles = map.allocated_tiles();
    assert!(tiles >= 2);
    assert_eq!(map.undo_memory_bytes(), 0);
    // The limit holds three steps of this stroke, and not four.
    let limit = 3 * tiles * tile + tile;
    map.set_undo_memory_limit(limit);
    let strokes = 10;
    for i in 0..strokes {
        stroke(&mut map, raise(center, 0.2));
        let bytes = map.undo_memory_bytes();
        assert_eq!(bytes, (i + 1).min(3) * tiles * tile);
        assert!(bytes <= limit);
    }
    let top = texels(&map);

    // The newest steps are the ones that stay.
    let mut undone = 0;
    while map.undo() {
        undone += 1;
        assert!(map.undo_memory_bytes() <= limit);
    }
    assert_eq!(undone, 3);
    assert!(texels(&map) != top);
    let mut redone = 0;
    while map.redo() {
        redone += 1;
        assert!(map.undo_memory_bytes() <= limit);
    }
    assert_eq!(redone, 3);
    assert!(texels(&map) == top);

    // A smaller limit removes steps at once.
    map.set_undo_memory_limit(tiles * tile);
    assert_eq!(map.undo_memory_bytes(), tiles * tile);
    assert!(map.undo() && !map.undo());
}

#[test]
fn a_step_that_is_larger_than_the_limit_is_not_kept() {
    let mut map = Heightmap::with_tile_size(64, 16, 0);
    let center = lonlat_to_dir(10.0, 5.0);
    stroke(&mut map, raise(center, 0.2));
    map.set_undo_memory_limit(16 * 16 * size_of::<u16>());
    // The undo step of the first stroke holds no tile. Its redo step
    // holds all tiles of the stroke.
    assert!(map.can_undo());
    assert!(map.undo());
    assert!(!map.can_redo());
    assert_eq!(map.undo_memory_bytes(), 0);
    stroke(&mut map, raise(center, 0.2));
    assert!(stroke(&mut map, raise(center, 0.2)));
    assert!(!map.can_undo());
    assert_eq!(map.undo_memory_bytes(), 0);
}

#[test]
fn a_stroke_marks_only_its_tiles_for_a_save() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    assert!(!map.has_changes());
    map.begin_stroke();
    map.set(0, 3, 20, 7);
    map.set(0, 4, 20, 7);
    map.set(5, 63, 63, 7);
    map.end_stroke();
    // 4 tiles on a side: row 1 of face 0, and the last tile of face 5.
    assert_eq!(changed(&map), [4, 95]);
    assert_eq!(map.tile_key(4), (0, 0, 1));
    assert_eq!(map.tile_key(95), (5, 3, 3));
    assert!(!map.changed_all());
    map.clear_changes();
    assert!(!map.has_changes());

    // A readback of texels that are the same marks nothing.
    let rect = TexelRect {
        x0: 0,
        y0: 0,
        x1: 64,
        y1: 64,
    };
    let mut data = Vec::new();
    map.read_rect(0, rect, &mut data);
    map.store_rect(0, rect, &data);
    assert!(!map.has_changes());
    data[40 * 64 + 40] = 9;
    map.begin_stroke();
    map.store_rect(0, rect, &data);
    assert_eq!(changed(&map), [10]);
    map.clear_changes();

    // A canceled stroke puts the old texels back, so its tile is saved again.
    map.cancel_stroke();
    assert_eq!(changed(&map), [10]);
    assert_eq!(map.tile(10), None);
    map.clear_changes();

    // Undo takes the memory of a tile away, and redo gives it back.
    assert!(map.undo());
    assert_eq!(changed(&map), [4, 95]);
    assert_eq!(map.tile(95), None);
    map.clear_changes();
    assert!(map.redo());
    assert_eq!(changed(&map), [4, 95]);
    assert_eq!(map.tile(95).unwrap()[255], 7);
    assert_eq!(map.allocated().collect::<Vec<_>>(), [4, 95]);
}

#[test]
fn mapped_levels_in_a_stroke_are_one_undo_step_and_a_cancel_puts_them_back() {
    let mut map = Heightmap::new(64, 100);
    map.set(0, 5, 5, 200);
    map.clear_changes();
    let table: Vec<u16> = (0..=u16::MAX).map(|l| l.saturating_mul(2)).collect();

    map.begin_stroke();
    assert!(map.map_levels(&table));
    assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (400, 200));
    map.cancel_stroke();
    assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (200, 100));
    assert!(!map.can_undo());

    map.begin_stroke();
    map.map_levels(&table);
    assert!(map.end_stroke());
    assert!(map.undo());
    assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (200, 100));
    assert!(!map.can_undo());
    assert!(map.redo());
    assert_eq!((map.texel(0, 5, 5), map.texel(1, 0, 0)), (400, 200));
}

#[test]
fn a_stamp_marks_the_tiles_that_it_changes() {
    let mut map = Heightmap::new(1024, 1000);
    let center = face_dir(2, 0.0, 0.0);
    assert!(stroke(&mut map, raise(center, 0.01)));
    let marked = changed(&map);
    assert!(!marked.is_empty() && marked.len() <= 4, "{marked:?}");
    assert_eq!(marked, map.allocated().collect::<Vec<_>>());
}

#[test]
fn a_new_base_level_marks_all_for_a_save() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    map.set(1, 0, 0, 7);
    map.clear_changes();
    map.fill(100);
    assert_eq!(changed(&map), [16]);
    assert!(!map.changed_all());
    map.fill(300);
    assert!(map.changed_all());
    map.clear_changes();
    assert!(map.undo());
    assert!(map.changed_all());
}

#[test]
fn a_loaded_tile_has_no_undo_step_and_no_mark() {
    let mut map = Heightmap::with_tile_size(40, 16, 100);
    map.take_reset();
    let data: Vec<u16> = (0..256).collect();
    map.load_tile(3, 2, 1, &data);
    assert!(!map.has_changes() && !map.can_undo());
    assert_eq!(map.tile(map.allocated().next().unwrap()), Some(&data[..]));
    assert_eq!(map.tile_size(), 16);
    assert_eq!(map.get(3, 33, 17), 17);
    // The texels of the tile go to the GPU copy.
    let rect = |x0, y0, x1, y1| TexelRect { x0, y0, x1, y1 };
    assert_eq!(map.take_dirty()[3], Some(rect(32, 16, 40, 32)));
}

#[test]
fn a_heightmap_can_keep_no_undo_steps() {
    let mut map = Heightmap::with_tile_size(40, 16, 100);
    let data: Vec<u16> = (0..256).collect();
    let rect = TexelRect {
        x0: 0,
        y0: 0,
        x1: 16,
        y1: 16,
    };
    map.begin_stroke();
    map.store_rect(0, rect, &data);
    assert!(map.end_stroke() && map.can_undo());
    map.set_undo_steps(false);
    assert!(!map.can_undo());

    // A stroke still ends as a change, and a cancel still works.
    map.clear_changes();
    map.begin_stroke();
    map.store_rect(1, rect, &data);
    assert!(map.end_stroke());
    assert!(map.has_changes() && !map.can_undo() && map.undo_memory_bytes() == 0);
    map.begin_stroke();
    map.store_rect(2, rect, &data);
    map.cancel_stroke();
    assert_eq!(map.get(2, 5, 0), 100);
}

#[test]
fn a_cleared_tile_and_a_loaded_base_have_no_undo_step_and_no_mark() {
    let mut map = Heightmap::with_tile_size(40, 16, 100);
    let data: Vec<u16> = (0..256).collect();
    map.load_tile(3, 2, 1, &data);
    map.take_reset();
    map.take_dirty();
    map.clear_tile(3, 2, 1);
    assert_eq!(map.get(3, 33, 17), 100);
    assert_eq!(map.allocated().count(), 0);
    assert!(map.take_dirty()[3].is_some());
    map.load_base(7);
    assert_eq!((map.base(), map.get(0, 0, 0)), (7, 7));
    assert!(map.take_reset());
    assert!(!map.has_changes() && !map.can_undo());
}
