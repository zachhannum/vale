use super::*;

/// A slope that goes down along one axis, from about 2,000 m.
fn slope(sea: bool) -> Heightmap {
    let mut map = Heightmap::with_tile_size(N, 64, 0);
    let elevation = map.elevation();
    for y in 256..768 {
        for x in 256..768 {
            let bumps = ((x * 37 + y * 91) % 17) as f64;
            let m = 500.0 + 2.0 * x as f64 + bumps - if sea { 3000.0 } else { 0.0 };
            map.set(0, x, y, elevation.level(m));
        }
    }
    map
}

fn window(map: &Heightmap) -> WindowHeights {
    WindowHeights::new(map, Window::centered(MIDDLE, N, 1, 256))
}

fn drops(erosion: &mut Erosion) -> u64 {
    let brush = ErodeBrush {
        center: MIDDLE,
        radius: 40.0 * FRAC_PI_2 / N as f64,
        hardness: 0.4,
        flow: 1.0,
    };
    let step = erosion.steps(&[brush], 2.0, 3);
    step.drops().iter().map(|&drop| u64::from(drop)).sum()
}

/// The rock with a thick first layer.
fn rock(map: &Heightmap, cell: usize, hard: bool) -> Option<Arc<RockGround>> {
    let first = if hard { 1.0 } else { 0.0 };
    let list = flat_list(&[(20_000.0, first), (0.0, 0.5)]);
    let mut map = map.snapshot();
    map.set_rock(Some(RockMap::new(N, cell, list)));
    RockGround::new(&map)
}

#[test]
fn hard_rock_erodes_less_than_soft_rock() {
    let map = slope(false);
    let sum = |rock| {
        let mut erosion = Erosion::window_alone(&window(&map));
        erosion.set_rock(rock);
        drops(&mut erosion)
    };
    let off = sum(None);
    for cell in ROCK_CELLS {
        let [hard, soft] = [true, false].map(|hard| sum(rock(&map, cell, hard)));
        assert!(0 < hard && hard < off && off < soft, "{hard} {off} {soft}");
    }
}

#[test]
fn rock_that_is_off_and_the_sea_erode_at_the_plain_rate() {
    let levels = |map: &Heightmap, rock| {
        let mut erosion = Erosion::window_alone(&window(map));
        erosion.set_rock(rock);
        erosion.set_branching(3, 0.5);
        assert!(drops(&mut erosion) > 0);
        erosion.levels().to_vec()
    };
    let (land, sea) = (slope(false), slope(true));
    assert!(RockGround::new(&land).is_none());
    assert!(levels(&land, None) != levels(&land, rock(&land, 2, true)));
    assert!(levels(&sea, None) == levels(&sea, rock(&sea, 2, true)));
}

#[test]
fn a_moved_window_keeps_the_rock() {
    let map = slope(false);
    let sum = |rock| {
        let mut erosion = Erosion::window_alone(&window(&map));
        erosion.set_rock(rock);
        drops(&mut erosion.moved(&window(&map), None))
    };
    assert!(sum(rock(&map, 2, true)) < sum(rock(&map, 2, false)));
}

#[test]
fn a_lower_pixel_is_deeper_in_the_list() {
    let mut map = Heightmap::with_tile_size(N, 64, 0);
    let elevation = map.elevation();
    for y in 448..576 {
        for x in 448..576 {
            // Each cell has the mean 1,000 m, and rows of 900 m and 1,100 m.
            let m = if y % 2 == 0 { 900.0 } else { 1100.0 };
            map.set(0, x, y, elevation.level(m));
        }
    }
    let mut rock = RockMap::new(N, 2, layers());
    rock.edit(MIDDLE, 0.05, |_, cell| RockCell { gone: 300, ..cell });
    map.set_rock(Some(rock));
    let ground = RockGround::new(&map).unwrap();
    for (y, want) in [(512, 400.0), (513, 200.0)] {
        let dir = map.texel_dir(0, 512, y);
        let depth = ground.depth(dir, elevation.meters(map.sample(dir)));
        assert!((depth - want).abs() < 2.0, "{depth}");
    }
}

#[test]
fn a_thick_place_of_the_list_reads_a_smaller_depth() {
    let variation = Variation {
        seed: 5,
        strength: 1.0,
    };
    let list = RockList::new(layers().layers().to_vec(), variation).unwrap();
    let mut map = Heightmap::with_tile_size(N, 64, Elevation::default().level(2000.0));
    map.set_rock(Some(RockMap::new(N, 4, list.clone())));
    let ground = RockGround::new(&map).unwrap();
    for dir in [[0.6, 0.48, 0.64], [-0.36, 0.48, -0.8]] {
        let depth = ground.depth(dir, 1000.0);
        assert!((depth * list.stretch(dir) - 1000.0).abs() < 2.0);
    }
}

/// The reads with and without the kept means are equal, also at a face edge
/// and on a face whose size is not a multiple of a cell.
#[test]
fn a_coarse_erosion_reads_the_same_rock() {
    for n in [256, 250] {
        let mut map = Heightmap::with_tile_size(n, 64, 0);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    map.set(face, x, y, 40_000 + ((x * 37 + y * 91) % 97 * 40) as u16);
                }
            }
        }
        for cell in ROCK_CELLS {
            map.set_rock(Some(RockMap::new(n, cell, layers())));
            let ground = RockGround::new(&map).unwrap();
            for (x, y) in [(0, 0), (n - 1, 7), (100, n - 1), (120, 77)] {
                let [a, b] = [true, false].map(|keep| ground.cell_top(2, x, y, keep));
                assert_eq!((a.top, a.list), (b.top, b.list), "{n} {cell} {x} {y}");
            }
        }
    }
}
