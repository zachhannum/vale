use super::*;

pub(super) const CENTER: V3 = [1.0, 0.0, 0.0];

/// A slope that goes down along one axis, from about 2,000 m, over the middle
/// of face 0.
fn slope(sea: bool) -> Heightmap {
    let mut map = Heightmap::new(1024, 0);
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

/// The rock of the land with one type in all cells.
fn rock(map: &Heightmap, cell: usize, hardness: f64) -> Option<RockMap> {
    let types = BTreeMap::from([(1, hardness)]);
    let mut rock = RockMap::with_types(map.face_size(), cell, types)?;
    let keys: Vec<Key> = (0..FACES * 16).map(|k| map.tile_key(k)).collect();
    rock.edit(&keys, |rock, key| {
        let ground = map.rock_ground(rock, key);
        Some(rock.rewritten(key, |at, column| column.add_bottom(1, ground[at])))
    });
    Some(rock)
}

fn window(map: &Heightmap) -> WindowHeights {
    WindowHeights::new(map, Window::centered(CENTER, map.face_size(), 1, 256))
}

const BRUSH: ErodeBrush = ErodeBrush {
    center: CENTER,
    radius: 40.0 * FRAC_PI_2 / 1024.0,
    hardness: 0.4,
    flow: 1.0,
};

fn sum(step: &ErodeStep) -> u64 {
    step.drops().iter().map(|&drop| u64::from(drop)).sum()
}

fn drops(erosion: &mut Erosion) -> u64 {
    sum(&erosion.steps(&[BRUSH], 2.0, 3))
}

fn particle_drops(erosion: &mut Erosion) -> u64 {
    let particles = ParticleBrush {
        settings: ParticleSettings::default(),
        world_km: 6371.0,
        runs: 3,
    };
    sum(&erosion.particle_step(&[BRUSH], &particles))
}

/// The two methods of Erode.
const METHODS: [fn(&mut Erosion) -> u64; 2] = [drops, particle_drops];

#[test]
fn hard_rock_erodes_less_than_soft_rock() {
    let map = slope(false);
    for drops in METHODS {
        let sum = |rock| {
            let mut erosion = Erosion::window_alone(&window(&map));
            erosion.set_rock(rock);
            drops(&mut erosion)
        };
        let off = sum(None);
        for cell in ROCK_CELLS {
            let [hard, soft] = [1.0, 0.0].map(|h| sum(rock(&map, cell, h)));
            assert!(0 < hard && hard < off && off < soft, "{hard} {off} {soft}");
        }
    }
}

#[test]
fn plain_rock_and_the_sea_erode_as_with_no_rock() {
    METHODS.into_iter().for_each(plain_rock_and_the_sea);
}

fn plain_rock_and_the_sea(drops: fn(&mut Erosion) -> u64) {
    let levels = |map: &Heightmap, rock| {
        let mut erosion = Erosion::window_alone(&window(map));
        erosion.set_rock(rock);
        erosion.set_branching(3, 0.5);
        drops(&mut erosion);
        erosion.levels().to_vec()
    };
    let (land, sea) = (slope(false), slope(true));
    let off = levels(&land, None);
    assert!(off != Erosion::window_alone(&window(&land)).levels());
    for cell in ROCK_CELLS {
        assert!(off == levels(&land, Some(RockMap::new(1024, cell))));
        assert!(off != levels(&land, rock(&land, cell, 1.0)));
    }
    // The ground around the plain place has layers.
    let mut part = land.snapshot();
    part.set_rock(Some(RockMap::new(1024, 2)));
    let far = TexelRect {
        x0: 256,
        y0: 256,
        x1: 300,
        y1: 768,
    };
    stroke(&mut part, (RockRule::New, 1), (0, far), |_, _, m| m + 900.0);
    assert!(!part.rock().unwrap().is_empty());
    assert!(off == levels(&land, part.rock().cloned()));
    // The erosion had layers before.
    let mut erosion = Erosion::window_alone(&window(&land));
    erosion.set_branching(3, 0.5);
    erosion.set_rock(rock(&land, 2, 1.0));
    erosion.set_rock(None);
    drops(&mut erosion);
    assert!(off == erosion.levels());
    // Rock from land has no effect on ground below 0 m.
    assert!(levels(&sea, None) == levels(&sea, rock(&land, 2, 1.0)));
}

/// Random layers over a corner of three faces, with other rock in each cell.
fn corner(cell: usize) -> Heightmap {
    let mut map = flat_world(cell, 300.0);
    for seed in [1, 2] {
        map.begin_stroke_with(RockRule::New, seed, REACH);
        for face in 0..FACES {
            let levels: Vec<u16> = (0..N * N)
                .map(|i| map.texel(face, i % N, i / N) + (i * 7 % 3000) as u16)
                .collect();
            map.store_face(face, &levels);
        }
        map.end_stroke();
    }
    map
}

/// Each cell reads the mean of the 4 rock cells around it, also across the
/// edge of a face, for each way to read the cells.
#[test]
fn each_window_reads_the_same_rock() {
    for cell in ROCK_CELLS {
        let map = corner(cell);
        let rock = map.rock().unwrap().clone();
        let factors = |window: Window| {
            let mut all = ErodeRock::new(rock.clone());
            let count = window.cells * window.cells;
            let dir = |i: usize| window.cell_dir(i % window.cells, i / window.cells);
            all.fill(&vec![1.0; count], dir);
            // The same cells in two parts, after a move of the window.
            let mut parts = all.moved();
            for part in [0, 1] {
                let weights: Vec<f32> = (0..count).map(|i| (i % 2 == part) as u8 as f32).collect();
                parts.fill(&weights, dir);
            }
            for i in (0..count).step_by(97) {
                let dir = dir(i);
                for m in [0.0, 400.0, 900.0] {
                    let want = factor_at(&rock, dir, m);
                    assert!((all.factor(i, m) / want - 1.0).abs() < 1e-4, "{i} {m}");
                    assert_eq!(all.factor(i, m), parts.factor(i, m));
                }
            }
        };
        let near = crate::math::normalize([1.0, 1.0, 0.98]);
        factors(Window::centered(near, N, 1, 128));
        factors(Window::centered(near, N, 4, 64));
        factors(Window::centered(CENTER, N, 2, 128));
    }
}

/// The factor from the pieces of the 4 rock cells around a direction.
fn factor_at(rock: &RockMap, dir: V3, m: f64) -> f64 {
    if m <= 0.0 {
        return 1.0;
    }
    let (cells, [tx, ty]) = rock.around(dir);
    let (tx, ty) = (f64::from(tx), f64::from(ty));
    let weights = [
        (1.0 - tx) * (1.0 - ty),
        tx * (1.0 - ty),
        (1.0 - tx) * ty,
        tx * ty,
    ];
    let mut hardness = 0.0;
    for ((key, at), weight) in cells.into_iter().zip(weights) {
        let tile = rock.read(key).unwrap();
        let column: Vec<_> = tile.pieces(at.into()).collect();
        let kinds = meters(&column);
        // The mean of each half meter from 90 m below to 90 m above.
        let kind_at = |z: f64| kinds.get(z.max(0.0) as usize).or(kinds.last());
        let sum: f64 = (0..360)
            .map(|k| kind_at(m - 90.0 + 0.5 * f64::from(k) + 0.25))
            .map(|kind| kind.and_then(|kind| rock.types().get(kind)))
            .map(|hardness| hardness.copied().unwrap_or(0.3))
            .sum();
        hardness += weight * sum / 360.0;
    }
    ((0.3 - hardness) * 14f64.ln()).exp()
}

#[test]
fn a_moved_window_keeps_the_rock() {
    let map = slope(false);
    for drops in METHODS {
        let sum = |rock| {
            let mut erosion = Erosion::window_alone(&window(&map));
            erosion.set_rock(rock);
            drops(&mut erosion);
            drops(&mut erosion.moved(&window(&map), None))
        };
        let [hard, off, soft] = [rock(&map, 2, 1.0), None, rock(&map, 2, 0.0)].map(sum);
        assert!(hard != off && off != soft, "{hard} {off} {soft}");
    }
}
