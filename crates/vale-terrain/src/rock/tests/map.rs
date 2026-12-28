use super::*;

#[test]
fn the_top_types_are_those_of_the_first_pieces() {
    for cell in ROCK_CELLS {
        let mut map = flat_world(cell, 300.0);
        stroke(&mut map, (RockRule::New, 1), MIDDLE, |x, _, _| {
            20.0 * x as f64
        });
        stroke(&mut map, (RockRule::Surface, 1), MIDDLE, |_, y, m| {
            m - 5.0 * (y - 190) as f64
        });
        let rock = map.rock().unwrap();
        let tops = rock.top_types((0, 0, 0)).unwrap();
        let side = TILE_SIZE / cell;
        for (at, &top) in tops.iter().enumerate().step_by(97) {
            let place = (at % side * cell, at / side * cell);
            let first = pieces(&map, place).first().map_or(PLAIN, |piece| piece.0);
            assert_eq!(top, first, "{place:?}");
        }
        assert!(tops.iter().any(|&top| top != PLAIN));
        assert_eq!(rock.top_types((3, 0, 0)), None);
    }
}

/// Rock with layers in the four tiles of `MIDDLE`.
fn layered(cell: usize) -> Heightmap {
    let mut map = flat_world(cell, 200.0);
    stroke(&mut map, (RockRule::New, 1), MIDDLE, |_, _, m| m + 900.0);
    map
}

#[test]
fn a_header_refuses_wrong_values() {
    let types = |number, hardness| BTreeMap::from([(number, hardness)]);
    assert!(RockMap::with_types(N, 2, types(3, 1.0)).is_some());
    assert!(RockMap::with_types(N, 2, BTreeMap::new()).is_some());
    assert!(RockMap::with_types(N, 2, types(0, 0.5)).is_none());
    assert!(RockMap::with_types(N, 2, types(3, 1.1)).is_none());
    assert!(RockMap::with_types(N, 2, types(3, f64::NAN)).is_none());
    assert!(RockMap::with_types(N, 3, types(3, 0.5)).is_none());
    assert!(RockMap::with_types(0, 2, types(3, 0.5)).is_none());
}

#[test]
fn the_tiles_of_a_saved_copy_give_the_same_rock() {
    for cell in ROCK_CELLS {
        let saved = layered(cell).rock().unwrap().clone();
        assert_eq!(saved.tiles().len(), 4);
        let sizes = saved.tiles().into_iter().map(|key| saved.tile_bytes(key));
        assert_eq!(sizes.sum::<usize>(), saved.memory_bytes());
        let mut map = Heightmap::new(N, 0);
        assert!(!map.load_rock_tile((0, 0, 0), None), "the rock is off");
        map.load_rock_header(Some(&saved));
        assert!(map.rock().unwrap().is_empty() && !map.has_changes());
        for key in saved.tiles() {
            assert!(map.load_rock_tile(key, saved.tile(key)));
        }
        assert!(map.rock().unwrap().same(&saved) && !map.has_changes());
        let blob = saved.tile((0, 0, 0)).unwrap();
        for (key, blob) in [
            ((0, 2, 0), None),
            ((FACES, 0, 0), None),
            ((0, 0, 0), Some(blob[..6].into())),
        ] {
            assert!(!map.load_rock_tile(key, blob));
        }
        assert!(map.rock() == Some(&saved));
        map.load_rock_header(Some(&saved));
        assert!(
            map.rock() == Some(&saved),
            "an equal header keeps the tiles"
        );
        let other = if cell == 2 { 4 } else { 2 };
        map.load_rock_header(Some(&RockMap::new(N, other)));
        assert!(map.rock().unwrap().is_empty() && !map.has_changes());
        map.load_rock_header(None);
        assert!(map.rock().is_none() && !map.has_changes());
    }
}

#[test]
fn a_save_gets_the_tiles_whose_rock_changed() {
    let mut map = layered(2);
    let tiles = map.rock().unwrap().tiles();
    assert_eq!(map.changed_rock(), tiles);
    map.clear_changes();
    assert!(!map.has_changes() && map.changed_rock().is_empty());
    let one = TexelRect {
        x0: 100,
        y0: 200,
        x1: 104,
        y1: 204,
    };
    stroke(&mut map, (RockRule::Surface, 0), (0, one), |_, _, m| {
        m - 9.0
    });
    assert_eq!(map.changed_rock(), [(0, 0, 0)]);
    map.clear_changes();
    map.clear_rock();
    assert_eq!(map.changed_rock(), tiles);
    map.set_rock(None);
    assert!(map.has_changes());
    assert_eq!(map.changed_rock(), tiles);
}

#[test]
fn damaged_rock_and_types_with_no_hardness_are_plain() {
    let map = layered(2);
    let rock = map.rock().unwrap();
    let mut blob = rock.tile((0, 0, 0)).unwrap().to_vec();
    blob.truncate(blob.len() - 1);
    let mut damaged = rock.clone();
    assert!(damaged.load_tile((0, 0, 0), Some(blob.into())));
    let dir = map.texel_dir(0, PLACE.0, PLACE.1);
    assert!(!rock.pieces_at(dir).is_empty() && damaged.pieces_at(dir).is_empty());

    let mut map = map.snapshot();
    map.set_rock(Some(damaged));
    stroke(&mut map, (RockRule::Surface, 0), MIDDLE, |_, _, m| m - 9.0);
    assert_fits(&map);
    assert!(pieces(&map, PLACE).is_empty() && !pieces(&map, (260, 200)).is_empty());

    let bare = RockMap::with_types(N, 2, BTreeMap::new()).unwrap();
    let bare = rock.clone().with_header(&bare);
    assert!(bare.pieces_at(dir).iter().all(|p| p.0 == PLAIN));
}

/// Land of an import has no rock from before it.
#[test]
fn an_import_and_a_fill_make_the_rock_plain_in_one_step() {
    let changes: [fn(&mut Heightmap); 2] = [
        |map| map.fill(level(700.0)),
        |map| {
            map.begin_stroke();
            map.store_face(0, &[level(700.0); N * N]);
            map.clear_rock();
            map.end_stroke();
        },
    ];
    for change in changes {
        let mut map = layered(2);
        let before = map.rock().cloned().unwrap();
        change(&mut map);
        let after = map.rock().unwrap();
        assert!(after.is_empty() && after.same_header(&before));
        assert!(map.undo() && map.rock().unwrap().same(&before));
        assert!(map.redo() && map.rock().unwrap().is_empty());
    }
}

#[test]
fn a_range_that_stays_cuts_the_rock_and_a_stretch_scales_it() {
    for cell in ROCK_CELLS {
        let mut map = layered(cell);
        let before = meters(&pieces(&map, PLACE));
        let low = Elevation::new(-6000.0, 800.0).unwrap();
        map.set_range(low, RangeMode::Keep).unwrap();
        assert_fits(&map);
        let kept = meters(&pieces(&map, PLACE));
        assert!((799..=800).contains(&kept.len()));
        assert_eq!(kept, before[..kept.len()]);

        let double = Elevation::new(-6000.0, 1600.0).unwrap();
        map.set_range(double, RangeMode::Stretch).unwrap();
        assert_fits(&map);
        let after = meters(&pieces(&map, PLACE));
        let wrong = (0..kept.len()).filter(|&m| after[2 * m] != kept[m]);
        assert!(wrong.count() <= 2 * MAX_PIECES, "each border can move 1 m");
    }
}
