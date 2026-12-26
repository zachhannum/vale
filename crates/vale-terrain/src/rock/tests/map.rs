use super::*;

/// A map with an amount gone over a circle.
fn disc(cell: usize, center: V3, radius: f64, gone: u16) -> RockMap {
    let mut rock = RockMap::new(N, cell, layers());
    rock.edit(center, radius, |dir, old| {
        if angle(dir, center) > radius {
            return old;
        }
        RockCell { gone, ..old }
    });
    rock
}

#[test]
fn an_untouched_block_takes_no_memory() {
    let mut rock = disc(2, MIDDLE, 0.05, 100);
    let count = rock.keys().count();
    assert!((1..=4).contains(&count), "{count}");
    assert_eq!(rock.memory_bytes(), count * 32 * 32 * 4);
    let before = rock.clone();
    // A cell with nothing gone is untouched, also with the number of its list.
    rock.edit(MIDDLE, 0.1, |_, _| RockCell {
        list: 1,
        ..RockCell::default()
    });
    assert!(rock.is_empty());
    assert_eq!(rock.changed_blocks(&before).len(), count);
}

#[test]
fn a_touched_cell_keeps_its_list_after_a_new_current_list() {
    let lists = BTreeMap::from([(1, layers()), (7, RockList::mixed(1))]);
    let header = RockMap::with_lists(N, 2, 7, lists).unwrap();
    let mut rock = disc(2, MIDDLE, 0.05, 100);
    assert_eq!(rock.at(MIDDLE).list, 1);
    rock = rock.with_header(&header);
    rock.edit(MIDDLE, 0.05, |_, cell| RockCell { gone: 0, ..cell });
    assert_eq!(rock.at(MIDDLE).list, 1);
    assert_eq!((rock.current(), rock.lists().len()), (7, 2));
}

#[test]
fn a_header_refuses_wrong_values() {
    let lists = |number| BTreeMap::from([(number, layers())]);
    assert!(RockMap::with_lists(N, 2, 3, lists(3)).is_some());
    assert!(RockMap::with_lists(N, 2, 1, BTreeMap::new()).is_none());
    assert!(RockMap::with_lists(N, 2, 1, lists(3)).is_none());
    assert!(RockMap::with_lists(N, 2, 0, lists(0)).is_none());
    assert!(RockMap::with_lists(N, 3, 1, lists(1)).is_none());
    assert!(RockMap::with_lists(0, 2, 1, lists(1)).is_none());
}

#[test]
fn an_edit_with_no_change_shares_each_block() {
    let rock = disc(1, MIDDLE, 0.1, 100);
    let mut other = rock.clone();
    other.edit(MIDDLE, 0.2, |_, cell| cell);
    assert!(other.same(&rock) && other.changed_blocks(&rock).is_empty());
}

#[test]
fn the_tiles_of_a_saved_copy_give_the_same_rock() {
    let corner = normalize([1.0, 1.0, 1.0]);
    for cell in ROCK_CELLS {
        let mut rock = disc(cell, corner, 0.1, 54_321);
        rock.edit(corner, 0.1, |dir, old| RockCell {
            gone: old.gone + (1000.0 * dir[0]) as u16,
            crack: (200.0 * dir[1]) as u8,
            ..old
        });
        let mut map = Heightmap::new(N, 0);
        assert!(!map.load_rock_tile((0, 0, 0), None), "the rock is off");
        map.load_rock_header(Some(&rock));
        assert!(map.rock().unwrap().is_empty() && !map.has_changes());
        for (face, column, row) in rock.tiles() {
            let bytes = rock.tile_bytes(face, column, row).unwrap();
            assert_eq!(bytes.len(), RockMap::tile_len(cell));
            assert!(map.load_rock_tile((face, column, row), Some(&bytes)));
        }
        assert!(map.rock() == Some(&rock) && !map.has_changes());
        let side = N / TILE_SIZE;
        for (key, bytes) in [
            ((0, side, 0), None),
            ((FACES, 0, 0), None),
            ((0, 0, 0), Some(&[0; 7][..])),
        ] {
            assert!(!map.load_rock_tile(key, bytes));
        }
        assert!(map.rock() == Some(&rock));
        map.load_rock_header(Some(&rock));
        assert!(map.rock() == Some(&rock), "an equal header keeps the cells");
        map.load_rock_header(None);
        assert!(map.rock().is_none() && !map.has_changes());
    }
}

#[test]
fn a_header_with_another_cell_size_has_untouched_cells() {
    let mut map = Heightmap::new(N, 0);
    map.load_rock(Some(disc(2, MIDDLE, 0.05, 100)));
    map.load_rock_header(Some(&RockMap::new(N, 4, layers())));
    let rock = map.rock().unwrap();
    assert!(rock.is_empty() && rock.cell_size() == 4 && !map.has_changes());
}

#[test]
fn a_save_gets_the_tiles_whose_rock_changed() {
    let mut map = Heightmap::new(N, 0);
    let rock = disc(2, MIDDLE, 0.05, 100);
    map.begin_stroke();
    map.set_rock(Some(rock.clone()));
    assert!(map.has_changes() && map.changed().next().is_none());
    assert_eq!(map.changed_rock(), rock.tiles());
    map.cancel_stroke();
    assert!(!map.has_changes());
    map.set_rock(Some(rock.untouched()));
    assert!(map.has_changes() && map.changed_rock().is_empty());
    map.set_rock(Some(rock.clone()));
    map.clear_changes();
    assert!(!map.has_changes() && map.changed_rock().is_empty());
    map.fill(0);
    assert_eq!(map.changed_rock(), rock.tiles());
    map.set_rock(None);
    assert_eq!(map.changed_rock(), rock.tiles());
}

#[test]
fn the_steps_of_the_heightmap_hold_the_rock() {
    let mut map = Heightmap::new(N, 9);
    let (a, b) = (disc(2, MIDDLE, 0.05, 100), disc(2, MIDDLE, 0.05, 200));
    map.set_rock(Some(a.clone()));
    let is = |map: &Heightmap, rock: &RockMap| map.rock().is_some_and(|r| r.same(rock));
    map.begin_stroke();
    map.set_rock(Some(b.clone()));
    assert!(is(&map.snapshot(), &b));
    map.cancel_stroke();
    assert!(is(&map, &a));

    map.begin_stroke();
    assert!(!map.end_stroke(), "a stroke with no change");
    map.begin_stroke();
    map.set_rock(Some(b.clone()));
    assert!(map.end_stroke());
    assert!(map.undo_memory_bytes() > 0);
    assert!(map.undo() && is(&map, &a));
    assert!(map.redo() && is(&map, &b));

    map.fill(9);
    assert!(map.rock().unwrap().is_empty());
    assert!(map.undo() && is(&map, &b));
}

#[test]
fn a_stretch_scales_the_rock_that_is_gone() {
    let mut map = Heightmap::with_tile_size(N, 64, Elevation::default().level(3000.0));
    map.set_rock(Some(disc(2, MIDDLE, 0.1, 100)));
    let keep = Elevation::new(-6000.0, 9000.0).unwrap();
    assert!(map.set_range(keep, RangeMode::Keep).is_some());
    assert_eq!(gone_at(&map, MIDDLE), 100);
    let double = Elevation::new(-7000.0, 18000.0).unwrap();
    assert!(map.set_range(double, RangeMode::Stretch).is_some());
    assert_eq!(gone_at(&map, MIDDLE), 200);
}

#[test]
fn a_stretch_stops_at_the_limit() {
    let mut map = Heightmap::with_tile_size(N, 64, 0);
    map.set_rock(Some(disc(2, MIDDLE, 0.1, 40_000)));
    let double = Elevation::new(-6000.0, 12_000.0).unwrap();
    assert!(map.set_range(double, RangeMode::Stretch).is_some());
    assert_eq!(gone_at(&map, MIDDLE), u16::MAX);
}
