use super::*;

#[test]
fn layers_that_go_on_start_as_plain_rock() {
    let mut map = Heightmap::new(N, level(900.0));
    for cell in ROCK_CELLS {
        assert!(map.set_rock_detail(Some(cell)));
        assert!(!map.set_rock_detail(Some(cell)));
        assert_eq!(map.rock().unwrap().cell_size(), cell);
        assert!(map.rock().unwrap().is_empty());
        stroke(&mut map, (RockRule::New, 1), MIDDLE, |_, _, m| m + 200.0);
        assert!(!map.rock().unwrap().is_empty());
        assert!(map.set_rock_detail(None));
    }
}

/// Land with steps of one coarse cell.
fn stepped(cell: usize) -> Heightmap {
    let mut map = flat_world(cell, 300.0);
    let cells = TexelRect {
        x0: 88,
        y0: 188,
        x1: 272,
        y1: 264,
    };
    stroke(&mut map, (RockRule::New, 5), (0, cells), |x, y, m| {
        m + 600.0 + 40.0 * ((x / 4 * 7 + y / 4 * 3) % 11) as f64
    });
    map
}

#[test]
fn smaller_cells_and_back_give_the_same_rock() {
    for (from, to) in [(4, 2), (4, 1), (2, 1)] {
        let mut map = stepped(from);
        let before = map.rock().cloned().unwrap();
        for cell in [to, from] {
            assert!(map.set_rock_detail(Some(cell)));
            assert_fits(&map);
        }
        assert!(map.rock().unwrap() == &before);
    }
}

#[test]
fn a_new_cell_takes_the_layers_of_one_old_cell() {
    for from in ROCK_CELLS {
        for to in ROCK_CELLS.into_iter().filter(|to| *to != from) {
            let mut map = stepped(from);
            // Rough ground, with other heights in each cell.
            stroke(&mut map, (RockRule::Surface, 0), MIDDLE, |x, y, m| {
                m - ((x * 37 + y * 91) % 97) as f64
            });
            let old = map.snapshot();
            map.set_rock_detail(Some(to));
            assert_fits(&map);
            for y in (190..262).step_by(to) {
                for x in (92..268).step_by(to) {
                    let (x, y) = (x / to * to + to / 2, y / to * to + to / 2);
                    let before = meters(&pieces(&old, (x, y)));
                    let after = meters(&pieces(&map, (x, y)));
                    if before.is_empty() {
                        continue;
                    }
                    let both = before.len().min(after.len());
                    assert_eq!(before[..both], after[..both], "{from} {to} {x} {y}");
                    let top = before.last();
                    assert!(after[both..].iter().all(|kind| Some(kind) == top));
                }
            }
        }
    }
}

#[test]
fn each_change_of_the_setting_is_one_undo_step() {
    let mut map = stepped(2);
    let mut states = vec![map.rock().cloned()];
    for detail in [Some(4), Some(1), None, Some(2)] {
        assert!(map.set_rock_detail(detail));
        states.push(map.rock().cloned());
    }
    assert!(map.rock().unwrap().is_empty(), "on again is plain");
    let is = |map: &Heightmap, state: &Option<RockMap>| same_rock(map.rock(), state.as_ref());
    for state in states[..4].iter().rev() {
        assert!(map.undo() && is(&map, state));
    }
    for state in &states[1..] {
        assert!(map.redo() && is(&map, state));
    }
    // A change in an open stroke is a part of the step of the stroke.
    map.begin_stroke();
    map.set_rock_detail(Some(1));
    map.cancel_stroke();
    assert!(is(&map, &states[4]));
}
