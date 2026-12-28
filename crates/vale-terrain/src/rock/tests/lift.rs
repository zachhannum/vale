use super::super::column::LEAST_M;
use super::super::lift::Lift;
use super::*;

/// A rise with narrow ridges around a corner of face 0, in meters.
fn rise(dir: V3) -> f64 {
    let corner = face_dir(0, 1.0, 1.0);
    let near = (dir[0] * corner[0] + dir[1] * corner[1] + dir[2] * corner[2]).acos();
    let ridge = (dir[1] * 90.0 + dir[2] * 40.0).sin().abs();
    900.0 * (1.0 - near / 0.6).max(0.0) * (0.3 + 0.7 * ridge)
}

#[test]
fn the_lift_is_above_the_rise_and_smooth_at_tile_and_face_edges() {
    let map = RockMap::new(N, 1);
    let dir = |face, x: usize, y: usize| {
        let at = |x: usize| flat(N, x as f64 + 0.5);
        face_dir(face, at(x), at(y))
    };
    let mut rises = Vec::new();
    for tile in 0..FACES * 4 {
        let (face, column, row) = (tile / 4, tile % 2, tile / 2 % 2);
        let cells: Vec<u16> = (0..TILE_SIZE * TILE_SIZE)
            .map(|at| {
                let (x, y) = (at % TILE_SIZE, at / TILE_SIZE);
                rise(dir(face, column * TILE_SIZE + x, row * TILE_SIZE + y)) as u16
            })
            .collect();
        if cells.iter().any(|&up| up > 0) {
            rises.push(((face, column, row), cells));
        }
    }
    let lift = Lift::new(&map, REACH, rises);
    let at = |x: i64, y: i64| {
        let (face, x, y) = texel_past(N, 0, x, y);
        let key = (face, x / TILE_SIZE, y / TILE_SIZE);
        let part = |x: usize| (x % TILE_SIZE) as f64 + 0.5;
        let up = lift.at(key, part(x), part(y));
        assert!(up >= rise(dir(face, x, y)) as u16, "{key:?}");
        up
    };
    let step = |edge: i64| {
        (100..512)
            .map(|k| {
                let across = at(edge, k).abs_diff(at(edge + 1, k));
                across.max(at(k, edge).abs_diff(at(k, edge + 1)))
            })
            .max()
            .unwrap()
    };
    let inside = (300..500).step_by(7).map(step).max().unwrap();
    assert!(inside > 0);
    for edge in [255, 511] {
        assert!(step(edge) <= inside + 2, "{edge}: {} {inside}", step(edge));
    }
    assert!(at(511, 511) > 800);
}

/// Land with one hard layer on plain rock, and ridges from one stroke.
fn ridges() -> Heightmap {
    let mut map = flat_world(1, 600.0);
    map.set_rock(RockMap::with_types(N, 1, BTreeMap::from([(9, 0.9)])));
    stroke(&mut map, (RockRule::Surface, 0), MIDDLE, |_, _, m| m);
    let mut rock = map.rock().cloned().unwrap();
    rock.edit(&[(0, 0, 0), (0, 1, 0), (0, 0, 1), (0, 1, 1)], |map, key| {
        Some(map.rewritten(key, |_, column| {
            column.pieces = vec![(9, 300), (PLAIN, 300)]
        }))
    });
    map.set_rock(Some(rock));
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: N,
        y1: N,
    };
    stroke(&mut map, (RockRule::New, 4), (0, all), |x, _, m| {
        m + 100.0 + 900.0 * (x as f64 * 0.4).sin().abs()
    });
    map
}

/// The elevation of the bottom of the hard layer, if it is there.
fn hard_bottom(pieces: &[(u8, u16)]) -> Option<u32> {
    let k = pieces.iter().position(|p| p.0 == 9)?;
    Some(pieces[k + 1..].iter().map(|p| u32::from(p.1)).sum())
}

#[test]
fn ridges_lift_the_old_layers_smoothly_and_valleys_cut_them() {
    let map = ridges();
    assert_fits(&map);
    let columns: Vec<_> = (100..400).map(|x| pieces(&map, (x, 200))).collect();
    let bottoms: Vec<_> = columns.iter().filter_map(|p| hard_bottom(p)).collect();
    // The ridges keep the hard layer, and the valleys do not.
    assert!(bottoms.len() > 50 && bottoms.len() < 250);
    let (low, high) = (bottoms.iter().min(), bottoms.iter().max());
    assert!(high.unwrap() - low.unwrap() < 60, "{low:?} {high:?}");
}

#[test]
fn no_piece_is_thin_after_strokes() {
    let mut map = flat_world(2, 100.0);
    for k in 0..6 {
        stroke(&mut map, (RockRule::New, k), MIDDLE, |x, y, m| {
            m + 60.0 + ((x * 13 + y * 7) % 400) as f64
        });
        stroke(&mut map, (RockRule::Surface, k), MIDDLE, |x, y, m| {
            m - ((x * 5 + y * 11) % 90) as f64
        });
    }
    assert_fits(&map);
    let mut layered = 0;
    for x in MIDDLE.1.x0..MIDDLE.1.x1 {
        let pieces = pieces(&map, (x, 220));
        layered += usize::from(pieces.len() > 1);
        assert!(pieces.len() == 1 || pieces.iter().all(|p| p.1 >= LEAST_M));
    }
    assert!(layered > 100);
}

#[test]
fn new_rock_contrasts_with_the_rock_above_it() {
    for seed in 0..12 {
        let mut map = flat_world(2, 0.0);
        // One small stroke brings a part of one layer.
        for k in 0..4 {
            stroke(
                &mut map,
                (RockRule::New, seed * 9 + k),
                MIDDLE,
                |_, _, m| m + 100.0,
            );
        }
        let types = map.rock().unwrap().types();
        let hard: Vec<bool> = (pieces(&map, PLACE).iter())
            .map(|p| types[&p.0] > 0.5)
            .collect();
        assert_eq!(hard.len(), 4);
        assert!(hard.windows(2).all(|p| p[0] != p[1]), "{hard:?}");
    }
}

#[test]
fn the_rock_outside_a_stroke_stays_the_same() {
    let thin = vec![(1, 20), (6, 500), (2, 80)];
    let mut map = flat_world(1, 600.0);
    let mut rock = map.rock().cloned().unwrap();
    rock.edit(&[(0, 0, 0)], |map, key| {
        Some(map.rewritten(key, |_, column| column.pieces.clone_from(&thin)))
    });
    map.set_rock(Some(rock));
    let rect = TexelRect {
        x0: 0,
        y0: 0,
        x1: 20,
        y1: 20,
    };
    stroke(&mut map, (RockRule::New, 1), (0, rect), |_, _, m| m + 400.0);
    assert_ne!(pieces(&map, (10, 10)), thin);
    assert_eq!(pieces(&map, (100, 100)), thin);
}
