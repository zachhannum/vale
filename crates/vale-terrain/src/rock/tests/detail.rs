use super::*;

/// Land of some height with a ridge along the edge of two faces, and sea on
/// the other side of the globe.
fn world(ridge: f64) -> Heightmap {
    let n = 256;
    let mut map = Heightmap::with_tile_size(n, 64, 0);
    let elevation = map.elevation();
    let edge = normalize([1.0, 1.0, 0.0]);
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let dir = map.texel_dir(face, x, y);
                let far = angle(dir, edge);
                if far < 1.2 {
                    let bumps = ((x * 37 + y * 91) % 13) as f64;
                    let up = ridge * (1.0 - far / 0.5).max(0.0);
                    map.set(face, x, y, elevation.level(300.0 + bumps + up));
                }
            }
        }
    }
    map
}

#[test]
fn flat_land_stays_untouched() {
    let mut map = world(0.0);
    assert!(map.set_rock_detail(Some(2), 1));
    let rock = map.rock().unwrap();
    // Only the coast has a slope, and all its blocks are far from the middle.
    let edge = normalize([1.0, 1.0, 0.0]);
    let mut inland = 0;
    for face in 0..FACES {
        for y in (0..256).step_by(2) {
            for x in (0..256).step_by(2) {
                if angle(map.texel_dir(face, x, y), edge) < 1.1 {
                    assert_eq!(rock.cell_of(face, x, y), RockCell::default());
                    inland += 1;
                }
            }
        }
    }
    assert!(inland > 1000);
    assert_eq!(rock.at([-1.0, 0.0, 0.0]), RockCell::default());
}

#[test]
fn the_layers_follow_a_smoothed_copy_of_the_ground() {
    let mut map = world(4000.0);
    // A valley along a row that goes across the face edge.
    let edge = normalize([1.0, 1.0, 0.0]);
    let elevation = map.elevation();
    for face in [0, 2] {
        for i in 0..256 * 256 {
            let (x, y) = (i % 256, i / 256);
            let dir = map.texel_dir(face, x, y);
            if dir[2].abs() < 0.006 && angle(dir, edge) < 0.3 {
                let m = elevation.meters(map.texel(face, x, y));
                map.set(face, x, y, elevation.level(m - 1000.0));
            }
        }
    }
    for cell in ROCK_CELLS {
        let mut map = map.snapshot();
        map.set_rock_detail(Some(cell), 1);
        // The two sides of the face edge, in the valley and beside it.
        for side in [0.99, 1.01] {
            let gone = |z: f64| gone_at(&map, normalize([1.0, side, z]));
            let [valley, beside] = [0.0, 0.1].map(gone);
            assert!(valley > beside + 150, "{cell}: {valley} {beside}");
        }
    }
}

#[test]
fn a_new_cell_size_keeps_the_layers_at_their_heights() {
    let mut map = world(4000.0);
    map.set_rock_detail(Some(2), 1);
    let ground = RockGround::new(&map).unwrap();
    let list = map.rock().unwrap().lists().clone();
    for cell in [4, 2, 1, 4, 1, 2] {
        assert!(map.set_rock_detail(Some(cell), 9));
        assert!(!map.set_rock_detail(Some(cell), 9));
        assert_eq!(map.rock().unwrap().cell_size(), cell);
        assert_eq!(map.rock().unwrap().lists(), &list);
        let new = RockGround::new(&map).unwrap();
        for z in -20..=20 {
            // The slopes go up 50 m in each texel.
            for y in [0.8, 1.2] {
                let dir = normalize([1.0, y, f64::from(z) * 0.01]);
                let stretch = list[&1].stretch(dir);
                let moved = (ground.depth(dir, 0.0) - new.depth(dir, 0.0)) * stretch;
                assert!(moved.abs() < 15.0, "{cell} {y} {z}: {moved}");
            }
        }
    }
}

#[test]
fn untouched_rock_stays_untouched_in_a_new_cell_size() {
    let mut map = world(4000.0);
    map.set_rock(Some(RockMap::new(256, 2, layers())));
    for cell in [4, 1, 2] {
        map.set_rock_detail(Some(cell), 1);
        assert!(map.rock().unwrap().is_empty());
    }
}

#[test]
fn each_change_of_the_setting_is_one_undo_step() {
    let mut map = world(4000.0);
    let mut states = vec![None];
    for detail in [Some(2), Some(4), None] {
        assert!(map.set_rock_detail(detail, 1));
        states.push(map.rock().cloned());
    }
    assert!(!states[1].as_ref().unwrap().is_empty());
    for state in states[..3].iter().rev() {
        assert!(map.undo() && map.rock() == state.as_ref());
    }
    for state in &states[1..] {
        assert!(map.redo() && map.rock() == state.as_ref());
    }
    // A change in an open stroke is a part of the step of the stroke.
    map.begin_stroke();
    map.set_rock_detail(Some(1), 1);
    map.cancel_stroke();
    assert!(map.rock().is_none());
}

#[test]
fn an_import_puts_all_the_rock_under_the_new_ground() {
    let mut map = world(4000.0);
    map.set_rock_detail(Some(2), 1);
    let before = map.rock().cloned();
    map.begin_stroke();
    for face in 0..FACES {
        map.store_face(face, &vec![40_000; 256 * 256]);
    }
    map.rebuild_rock();
    map.end_stroke();
    let rock = map.rock().unwrap();
    assert!(rock.is_empty() && rock.same_header(before.as_ref().unwrap()));
    assert!(map.undo() && map.rock() == before.as_ref());
}

#[test]
fn each_new_cell_is_the_mean_of_the_old_cells_there() {
    for from in ROCK_CELLS {
        let mut map = world(4000.0);
        map.set_rock_detail(Some(from), 1);
        let mut rock = map.rock().unwrap().clone();
        // Rock on both sides of a face edge, and untouched land beside it.
        let edge = normalize([1.0, 1.0, 0.0]);
        rock.edit(edge, 0.4, |dir, _| RockCell {
            gone: (900.0 * (1.0 + (40.0 * dir[0]).sin() * (55.0 * dir[2]).cos())) as u16
                * u16::from(angle(dir, edge) < 0.4),
            crack: 0,
            list: 0,
        });
        map.set_rock(Some(rock));
        let old = RockGround::new(&map).unwrap();
        for to in ROCK_CELLS.into_iter().filter(|to| *to != from) {
            let mut map = map.snapshot();
            map.set_rock_detail(Some(to), 1);
            let new = map.rock().unwrap();
            let after = RockGround::new(&map).unwrap();
            let mut touched = 0;
            for i in 0..FACES * (256 / to).pow(2) {
                let side = 256 / to;
                let (face, x, y) = (i / side.pow(2), i % side * to, i / side % side * to);
                let sources: Vec<_> = if to > from {
                    (0..(to / from).pow(2))
                        .map(|k| (k % (to / from) * from, k / (to / from) * from))
                        .map(|(dx, dy)| ((face, x + dx, y + dy), 1.0))
                        .collect()
                } else {
                    let middle = |x: usize| x as f64 + 0.5 * to as f64;
                    old.around(face, middle(x), middle(y)).to_vec()
                };
                let whole = |&((f, x, y), _): &((usize, usize, usize), f64)| {
                    old.rock().cell_of(f, x, y) == RockCell::default()
                };
                let cell = new.cell_of(face, x, y);
                if sources.iter().all(whole) {
                    assert_eq!(cell, RockCell::default());
                    continue;
                }
                let sum: f64 = sources.iter().map(|(_, w)| w).sum();
                let top: f64 = (sources.iter())
                    .map(|&((f, x, y), w)| w / sum * f64::from(old.cell_top(f, x, y, true).top))
                    .sum();
                let ground = f64::from(after.cell_top(face, x, y, true).top) - f64::from(cell.gone);
                let gone = (top - ground).max(0.0);
                assert!((f64::from(cell.gone) - gone).abs() < 0.51, "{from} to {to}");
                touched += 1;
            }
            assert!(touched > 100);
        }
    }
}
