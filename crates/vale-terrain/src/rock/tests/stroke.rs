use super::super::column::LEAST_M;
use super::*;

const NEW: [Mode; 12] = [
    Mode::Basin,
    Mode::Island,
    Mode::IslandChain,
    Mode::Compress,
    Mode::Margin,
    Mode::OceanRidge,
    Mode::AbyssalHills,
    Mode::Trench,
    Mode::Plateau,
    Mode::Scarp,
    Mode::Seamounts,
    Mode::Hotspot,
];
const MOVE: [Mode; 4] = [Mode::Raise, Mode::Lower, Mode::Warp, Mode::Push];
const SURFACE: [Mode; 16] = [
    Mode::Mountains,
    Mode::Uplift,
    Mode::Range,
    Mode::Smooth,
    Mode::Flatten,
    Mode::Paint,
    Mode::Terrace,
    Mode::Shape,
    Mode::Carve,
    Mode::Ridge,
    Mode::Deposit,
    Mode::Erode,
    Mode::Weather,
    Mode::Noise,
    Mode::Coastline,
    Mode::Land,
];

/// Uneven land with layers from two strokes.
fn land(cell: usize) -> Heightmap {
    let mut map = flat_world(cell, 300.0);
    for (seed, up) in [(1, 800.0), (2, 700.0)] {
        stroke(&mut map, (RockRule::New, seed), MIDDLE, |x, y, m| {
            m + up + ((x * 13 + y * 7) % 50) as f64
        });
    }
    map
}

#[test]
fn only_the_brushes_that_model_land_bring_layers() {
    for (modes, rule) in [
        (&NEW[..], RockRule::New),
        (&MOVE[..], RockRule::Move),
        (&SURFACE[..], RockRule::Surface),
    ] {
        for mode in modes {
            assert_eq!(mode.rock_rule(), rule, "{mode:?}");
        }
        let mut map = flat_world(2, 300.0);
        stroke(&mut map, (rule, 1), MIDDLE, |_, _, m| m + 900.0);
        assert_eq!(map.rock().unwrap().is_empty(), rule != RockRule::New);
    }
}

#[test]
fn the_rock_is_as_thick_as_the_ground_after_each_change() {
    let rules = [RockRule::New, RockRule::Move, RockRule::Surface];
    let details = [2, 4, 1, 2, 1, 4];
    let mut map = flat_world(1, 300.0);
    for k in 0..36u64 {
        let rule = rules[(random(k, 0) * 3.0) as usize];
        let height = 1800.0 * (random(k, 1) - 0.4);
        let x0 = (random(k, 2) * 200.0) as usize;
        let rect = TexelRect {
            x0,
            y0: x0 / 2 + 60,
            x1: x0 + 150,
            y1: x0 / 2 + 200,
        };
        // A part of the ground goes up, and a part goes down.
        stroke(&mut map, (rule, k), (0, rect), |x, y, m| {
            m + height * (1.3 * ((x as f64 * 0.05).sin() * (y as f64 * 0.07).cos()).abs() - 0.2)
        });
        assert_fits(&map);
        if k % 6 == 5 {
            map.set_rock_detail(Some(details[k as usize / 6]));
            assert_fits(&map);
            let top = 4000.0 + 500.0 * k as f64;
            let range = Elevation::new(-5000.0, top).unwrap();
            let mode = [RangeMode::Keep, RangeMode::Stretch][k as usize / 6 % 2];
            map.set_range(range, mode).unwrap();
            assert_fits(&map);
        }
    }
    assert!(map.rock().unwrap().tiles().len() >= 4);
}

/// A number from 0 to 1.
fn random(k: u64, part: u64) -> f64 {
    let h = (k * 8 + part + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((h ^ (h >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 40) as f64 / (1u64 << 24) as f64
}

#[test]
fn the_seed_gives_the_layers() {
    let rock = |seed| {
        let mut map = flat_world(2, 300.0);
        stroke(&mut map, (RockRule::New, seed), MIDDLE, |_, _, m| m + 900.0);
        map.rock().unwrap().clone()
    };
    assert!(rock(1) == rock(1));
    assert!(rock(1) != rock(2));
}

/// The meters where two columns of one height have different types.
fn differ(a: &[(u8, u16)], b: &[(u8, u16)]) -> usize {
    let (a, b) = (meters(a), meters(b));
    assert!(a.len() == b.len() && a.len() > 1000);
    a.iter().zip(&b).filter(|(a, b)| a != b).count()
}

/// Flat land with new layers around a corner of tiles and a face edge.
fn lifted(cell: usize) -> Heightmap {
    let mut map = flat_world(cell, 0.0);
    map.begin_stroke_with(RockRule::New, 4, REACH);
    for face in 0..FACES {
        map.store_face(face, &vec![level(2000.0); N * N]);
    }
    map.end_stroke();
    map
}

#[test]
fn the_layers_go_on_across_tiles_and_faces() {
    let map = lifted(1);
    let at = |x: i64, y: i64| {
        let (face, x, y) = texel_past(N, 0, x, y);
        map.rock().unwrap().pieces_at(map.texel_dir(face, x, y))
    };
    // The mean difference of two columns or rows at `x` and `x + by`.
    let mean = |x: i64, by: i64| {
        let step = |y| differ(&at(x, y), &at(x + by, y)) + differ(&at(y, x), &at(y, x + by));
        (0..512).step_by(13).map(step).sum::<usize>() / 80
    };
    let inside = (mean(100, 1) + mean(180, 1) + mean(330, 1) + mean(430, 1)) / 4;
    assert!(inside > 0);
    for edge in [-1, 255, 511] {
        let next = mean(edge, 1);
        assert!(next <= 2 * inside, "{edge}: {next} {inside}");
    }
    let far = mean(100, 300);
    assert!(far > 5 * inside, "{far} {inside}");
}

#[test]
fn each_detail_has_the_same_layers() {
    let [fine, medium, coarse] = [1, 2, 4].map(lifted);
    for y in (3..512).step_by(37) {
        let (a, b) = (pieces(&fine, (258, y)), pieces(&fine, (262, y)));
        // The middles of the cells are less than 4 texels from each other.
        let near = 20 + 2 * differ(&a, &b);
        for other in [&medium, &coarse] {
            assert!(differ(&a, &pieces(other, (258, y))) <= near, "{y}");
        }
    }
}

#[test]
fn a_stroke_over_many_tiles_adds_layers_below_the_old_ones() {
    let mut map = land(2);
    let before = pieces(&map, PLACE);
    stroke(&mut map, (RockRule::New, 9), MIDDLE, |_, _, m| m + 300.0);
    let after = pieces(&map, PLACE);
    let top = before.len() - 1;
    assert_eq!(after[1..top], before[1..top]);
    // The lift is as high as the largest rise near the cell, in whole meters.
    assert!(after[0].0 == before[0].0 && after[0].1.abs_diff(before[0].1) <= 1);
    assert!(meters(&after).len() >= meters(&before).len() + 299);
}

#[test]
fn raise_and_lower_keep_the_upper_pieces() {
    for cell in ROCK_CELLS {
        let mut map = land(cell);
        let before = meters(&pieces(&map, PLACE));
        stroke(&mut map, (RockRule::Move, 0), MIDDLE, |_, _, m| m + 500.0);
        assert_fits(&map);
        let up = meters(&pieces(&map, PLACE));
        let (low, high) = up.split_at(up.len() - before.len());
        assert!((499..=501).contains(&low.len()) && low.iter().all(|&kind| kind == PLAIN));
        assert_eq!(high, before);
        stroke(&mut map, (RockRule::Move, 0), MIDDLE, |_, _, m| m - 1100.0);
        assert_fits(&map);
        let down = meters(&pieces(&map, PLACE));
        assert!(!down.is_empty() && before.ends_with(&down));
    }
}

#[test]
fn many_small_falls_remove_the_rock_of_one_large_fall() {
    for cell in ROCK_CELLS {
        let start = land(cell);
        let before = meters(&pieces(&start, PLACE));
        let part = |x: usize, y: usize| ((x * 13 + y * 7) % 5) as f64;
        let (mut small, mut large) = (start.snapshot(), start.snapshot());
        // Whole levels, so the two ways end at one ground.
        let one = Elevation::default().meters_per_level();
        for _ in 0..40 {
            stroke(&mut small, (RockRule::Surface, 0), MIDDLE, |x, y, m| {
                m - 25.0 * one * part(x, y)
            });
        }
        stroke(&mut large, (RockRule::Surface, 0), MIDDLE, |x, y, m| {
            m - 1000.0 * one * part(x, y)
        });
        assert!(small.rock() == large.rock());
        assert_fits(&large);
        let after = meters(&pieces(&large, (PLACE.0 + 1, PLACE.1)));
        assert!(!after.is_empty() && after.len() < before.len());
        // The lower pieces keep their elevations. A thin piece at the top
        // merges with the one below it.
        let same = meters(&pieces(&start, (PLACE.0 + 1, PLACE.1)));
        let low = after.len() - usize::from(LEAST_M);
        assert_eq!(after[..low], same[..low]);
    }
}

#[test]
fn a_surface_that_goes_up_gets_plain_rock_on_top() {
    let mut map = land(2);
    let before = meters(&pieces(&map, PLACE));
    stroke(&mut map, (RockRule::Surface, 0), MIDDLE, |_, _, m| {
        m + 300.0
    });
    let after = meters(&pieces(&map, PLACE));
    assert_eq!(after[..before.len()], before);
    assert!(after[before.len()..].iter().all(|&kind| kind == PLAIN));
}

#[test]
fn land_below_the_sea_loses_its_rock() {
    for rule in [RockRule::Move, RockRule::Surface, RockRule::New] {
        let mut map = land(2);
        stroke(&mut map, (rule, 7), MIDDLE, |_, _, _| -50.0);
        assert!(pieces(&map, PLACE).is_empty());
        stroke(&mut map, (rule, 8), MIDDLE, |_, _, _| 900.0);
        assert_fits(&map);
        // Only the brush rule gives rock to the new land.
        let mut new = flat_world(2, -50.0);
        stroke(&mut new, (rule, 8), MIDDLE, |_, _, _| 900.0);
        assert_eq!(pieces(&map, PLACE), pieces(&new, PLACE));
    }
}

#[test]
fn undo_and_redo_put_back_the_same_tiles() {
    let mut map = land(2);
    let mut states = vec![(map.snapshot(), map.rock().cloned().unwrap())];
    for (k, rule) in [RockRule::New, RockRule::Move, RockRule::Surface]
        .into_iter()
        .enumerate()
    {
        for up in [123.4, -321.7] {
            stroke(&mut map, (rule, k as u64), MIDDLE, |x, _, m| {
                m + up + 0.37 * x as f64
            });
            states.push((map.snapshot(), map.rock().cloned().unwrap()));
        }
    }
    let is = |map: &Heightmap, (ground, rock): &(Heightmap, RockMap)| {
        map.same_tiles(ground) && map.rock().unwrap().same(rock)
    };
    assert!(map.undo_memory_bytes() > states[1].1.memory_bytes());
    for state in states[..6].iter().rev() {
        assert!(map.undo() && is(&map, state));
    }
    for state in &states[1..] {
        assert!(map.redo() && is(&map, state));
    }
}

#[test]
fn a_canceled_stroke_and_a_stroke_with_no_change_keep_the_rock() {
    let mut map = land(2);
    let rock = map.rock().cloned().unwrap();
    map.begin_stroke_with(RockRule::New, 3, REACH);
    map.set(0, PLACE.0, PLACE.1, level(5000.0));
    map.cancel_stroke();
    assert!(map.rock().unwrap().same(&rock));
    map.begin_stroke_with(RockRule::New, 3, REACH);
    assert!(!map.end_stroke());
    // A change of less than one meter in the ground of a cell.
    let m = map.elevation().meters(map.texel(0, PLACE.0, PLACE.1));
    map.begin_stroke_with(RockRule::Surface, 3, REACH);
    map.set(0, PLACE.0, PLACE.1, level(m.floor() + 0.5));
    map.end_stroke();
    assert!(map.rock().unwrap().same(&rock));
}

#[test]
fn a_new_base_level_changes_the_rock_of_all_tiles() {
    let mut map = flat_world(4, 300.0);
    let table: Vec<u16> = (0..=u16::MAX).map(|l| l.saturating_add(3000)).collect();
    map.begin_stroke_with(RockRule::New, 1, REACH);
    map.map_levels(&table);
    map.end_stroke();
    assert_eq!(map.rock().unwrap().tiles().len(), FACES * 4);
    assert_fits(&map);
}

/// A face whose size is not a multiple of a cell or of a tile.
#[test]
fn the_cells_at_the_face_edge_have_the_rock_of_their_texels() {
    let n = 301;
    for cell in ROCK_CELLS {
        let mut map = Heightmap::new(n, level(200.0));
        map.set_rock(Some(RockMap::new(n, cell)));
        map.begin_stroke_with(RockRule::New, 1, REACH);
        for face in 0..FACES {
            map.store_face(face, &vec![level(1500.0); n * n]);
        }
        map.end_stroke();
        assert_fits(&map);
        let edge = map.rock().unwrap().pieces_at(map.texel_dir(3, 300, 300));
        assert!(meters(&edge).len() >= 1499);
        for other in ROCK_CELLS {
            map.set_rock_detail(Some(other));
            assert_fits(&map);
        }
    }
}

#[test]
fn a_table_with_other_types_keeps_its_rock() {
    let types = BTreeMap::from([(2, 0.4), (4, 0.95), (200, 0.6)]);
    let mut map = flat_world(2, 300.0);
    map.set_rock(RockMap::with_types(N, 2, types.clone()));
    // A stroke with no new rock adds no types.
    stroke(&mut map, (RockRule::Surface, 0), MIDDLE, |_, _, m| m + 5.0);
    assert_eq!(map.rock().unwrap().types(), &types);
    stroke(&mut map, (RockRule::New, 1), MIDDLE, |_, _, m| m + 1500.0);
    let all = map.rock().unwrap().types().clone();
    assert_eq!(all.len(), 3 + source::NEW_HARDNESS.len() - 1);
    assert!(types.iter().all(|(number, h)| all[number] == *h));
    assert_eq!((all[&1], all[&3], all[&5]), (0.8, 0.88, 1.0));
    let used = pieces(&map, PLACE);
    assert!(
        used.iter()
            .all(|p| p.0 == PLAIN || source::NEW_HARDNESS.contains(&all[&p.0]))
    );

    let full: BTreeMap<u8, f64> = (1..=255).map(|k| (k, f64::from(k) / 255.0)).collect();
    map.set_rock(RockMap::with_types(N, 2, full.clone()));
    stroke(&mut map, (RockRule::New, 1), MIDDLE, |_, _, m| m + 1500.0);
    assert_eq!(map.rock().unwrap().types(), &full);
    assert_fits(&map);
}

#[test]
fn a_cell_keeps_at_most_12_pieces() {
    let mut column = Column::default();
    for k in 0..40u16 {
        column.add_bottom((k % 3) as u8 + 1, 10 + k * 7 % 31);
    }
    column.add_top(PLAIN, 3);
    let sum: u16 = column.pieces.iter().map(|p| p.1).sum();
    column.settle(0);
    assert!(column.pieces.len() <= MAX_PIECES);
    assert_eq!(column.pieces.iter().map(|p| p.1).sum::<u16>(), sum);
}
