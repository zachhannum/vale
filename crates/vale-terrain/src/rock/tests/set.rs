use super::*;

/// A set of layers of 500 m.
fn set(hardness: &[f64]) -> RockSet {
    let layer = |&hardness: &f64| RockLayer {
        thickness_m: 500.0,
        hardness,
    };
    RockSet::new(&hardness.iter().map(layer).collect::<Vec<_>>()).unwrap()
}

/// Rock with a full list of types, where a cell has each type below `used`.
fn full(used: u8) -> RockMap {
    let hardness = |k: u8| f64::from(k) / 1000.0 + 0.0005;
    let types = (1..=u8::MAX).map(|k| (k, hardness(k))).collect();
    let mut rock = RockMap::with_types(TILE_SIZE, 1, types).unwrap();
    let mut tile = TileWriter::new(1);
    for at in 0..TILE_SIZE * TILE_SIZE {
        let kind = (at % usize::from(used)) as u8;
        tile.push(&[(kind, 100)][..usize::from(kind > 0)]);
    }
    rock.set_tiles(vec![((0, 0, 0), tile.finish())]);
    rock
}

#[test]
fn a_set_keeps_its_values_inside_the_limits() {
    let layer = |thickness_m, hardness| RockLayer {
        thickness_m,
        hardness,
    };
    let set = RockSet::new(&[layer(1.0, -1.0), layer(1e9, 0.123)]).unwrap();
    assert_eq!(set.layers(), [layer(100.0, 0.0), layer(5000.0, 0.12)]);
    assert!(RockSet::new(&[]).is_none());
    assert!(RockSet::new(&[layer(f64::NAN, 0.5)]).is_none());
    let many = RockSet::new(&[layer(200.0, 0.5); 20]).unwrap();
    assert_eq!(many.layers().len(), ROCK_SET_LAYERS);
}

#[test]
fn the_ready_sets_are_valid_and_have_their_own_ids() {
    for (k, ready) in READY_ROCK_SETS.iter().enumerate() {
        assert_eq!(RockSet::new(ready.set.layers()), Some(ready.set));
        assert!(READY_ROCK_SETS[..k].iter().all(|r| r.id != ready.id));
    }
}

#[test]
fn a_set_takes_the_place_of_types_that_no_cell_has() {
    let mut rock = full(200);
    let before = rock.clone();
    rock.make_room(&set(&[0.9, 0.7])).unwrap();
    assert_eq!(rock.types().len(), 199);
    assert_eq!(rock.tile((0, 0, 0)), before.tile((0, 0, 0)));
    for (number, hardness) in rock.types() {
        assert_eq!(before.types()[number], *hardness);
    }
    let laid = rock.for_layers(1, &LayerSet::of(&set(&[0.9, 0.7])));
    assert!(
        [0.9, 0.7]
            .iter()
            .all(|h| laid.types().values().any(|t| t == h))
    );
}

#[test]
fn a_full_list_of_types_gives_an_error_and_does_not_change() {
    let mut rock = full(254);
    let before = rock.clone();
    // The two types that are free do not hold the set and its weak types.
    assert_eq!(rock.make_room(&set(&[0.9])), Err(RockTypesFull));
    assert!(rock == before);
}

#[test]
fn a_list_with_room_does_not_change() {
    let mut rock = RockMap::new(TILE_SIZE, 1);
    let before = rock.clone();
    rock.make_room(&set(&[0.33, 0.66])).unwrap();
    assert!(rock == before);
}
