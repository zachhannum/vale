//! The outputs at the resolution of the terrain.

use isotherm_sim::{Fine, Grid, Params};
use isotherm_world::{Heightmap, Planet, World};

const N: usize = 8;
const TEXELS: usize = 4 * N;

/// A world with the height `height(face, x, y)` at each texel, in m.
fn world(height: impl Fn(usize, usize, usize) -> f64) -> World {
    let mut world = World::flat("Test", Planet::earth(), TEXELS);
    let mut map = Heightmap::new(TEXELS, 0);
    for face in 0..6 {
        for y in 0..TEXELS {
            for x in 0..TEXELS {
                map.set(face, x, y, world.terrain.level(height(face, x, y)));
            }
        }
    }
    world.terrain.heights = map;
    world
}

fn lapse() -> f64 {
    Params::earth().lapse(Planet::earth().gravity)
}

#[test]
fn a_coast_takes_the_temperature_of_its_own_kind() {
    // Face 0 is land in its low half of columns and sea in the other half.
    let world = world(|face, x, _| {
        if face == 0 && x < TEXELS / 2 {
            10.0
        } else {
            -1000.0
        }
    });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let land: Vec<bool> = fine.land().to_vec();
    assert!(land[grid.index(0, N / 2 - 1, N / 2)] && !land[grid.index(0, N / 2, N / 2)]);
    // Warm land and cold sea.
    let field: Vec<f32> = land.iter().map(|&l| if l { 30.0 } else { 0.0 }).collect();
    let t = fine.temperature(&field, |v| v);
    let at = |x: usize| t[(TEXELS / 2) * TEXELS + x];
    let coast = TEXELS / 2;
    // The texels on each side of the coast keep the value of their kind.
    assert!((at(coast - 1) - 30.0).abs() < 0.01, "{}", at(coast - 1));
    assert!(at(coast).abs() < 0.01, "{}", at(coast));
}

#[test]
fn a_high_texel_is_colder_by_the_lapse_rate() {
    // All land: the texels of each cell are at 0 m and 2,000 m, so the mean
    // height of each cell is 1,000 m.
    let world = world(|_, x, _| if x % 2 == 0 { 0.0 } else { 2000.0 });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let field = vec![10.0_f32; grid.len()];
    let t = fine.temperature(&field, |v| v);
    let g = lapse() as f32;
    assert!((t[0] - (10.0 + 1000.0 * g)).abs() < 0.01, "{}", t[0]);
    assert!((t[1] - (10.0 - 1000.0 * g)).abs() < 0.01, "{}", t[1]);
}

#[test]
fn the_fine_cover_keeps_the_cover_of_each_cell() {
    // Rough land, with a temperature and a cover that change with the
    // latitude.
    let world = world(|face, x, y| ((face * 7 + x * 13 + y * 29) % 17) as f64 * 200.0);
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees() as f32;
    let field: Vec<f32> = (0..grid.len()).map(|i| 25.0 - 0.6 * lat(i).abs()).collect();
    let cover: Vec<f32> = (0..grid.len())
        .map(|i| ((lat(i).abs() - 20.0) / 50.0).clamp(0.0, 1.0))
        .collect();
    let fine_cover = fine.cover(&field, &cover, |v| v);
    let k = TEXELS / N;
    let mut worst: f32 = 0.0;
    let mut total = 0.0;
    for (i, &cell) in cover.iter().enumerate() {
        let (face, cx, cy) = grid.face_xy(i);
        let mut sum = 0.0;
        for y in cy * k..(cy + 1) * k {
            for x in cx * k..(cx + 1) * k {
                sum += fine_cover[(face * TEXELS + y) * TEXELS + x];
            }
        }
        let error = (sum / (k * k) as f32 - cell).abs();
        worst = worst.max(error);
        total += error;
    }
    let mean = total / grid.len() as f32;
    assert!(mean < 0.05 && worst < 0.2, "mean {mean}, worst {worst}");
}

#[test]
#[ignore = "manual"]
fn manual_time_of_the_fine_values_of_the_largest_terrain() {
    let texels = 2048;
    let mut world = World::flat("Test", Planet::earth(), texels);
    world.terrain.heights = Heightmap::new(texels, world.terrain.level(500.0));
    for n in [32, 128, 256] {
        let grid = Grid::new(n);
        let fine = Fine::new(&world, &grid, lapse());
        let field = vec![10.0_f32; grid.len()];
        let cover = vec![0.5_f32; grid.len()];
        let start = std::time::Instant::now();
        let t = fine.temperature(&field, |v| v);
        let temperature = start.elapsed();
        let start = std::time::Instant::now();
        let c = fine.cover(&field, &cover, |v| v);
        println!(
            "grid {n}: temperature {temperature:?}, cover {:?}, {} texels",
            start.elapsed(),
            t.len().min(c.len())
        );
    }
}

#[test]
fn the_value_at_a_place_is_the_value_of_its_texel() {
    // Land on a band of each face, with peaks, so that the coasts cross the
    // face edges.
    let world = world(|face, x, y| {
        if (x + 2 * y + face) % 11 < 5 {
            ((x * y) % 7) as f64 * 400.0
        } else {
            -500.0
        }
    });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees() as f32;
    let field: Vec<f32> = (0..grid.len()).map(|i| 25.0 - 0.6 * lat(i).abs()).collect();
    let cover: Vec<f32> = (0..grid.len())
        .map(|i| ((lat(i).abs() - 20.0) / 50.0).clamp(0.0, 1.0))
        .collect();
    let t = fine.temperature(&field, |v| v);
    let c = fine.cover(&field, &cover, |v| v);
    let heights = &world.terrain.heights;
    for face in 0..6 {
        for y in 0..TEXELS {
            for x in 0..TEXELS {
                let d = heights.texel_dir(face, x, y);
                let k = (face * TEXELS + y) * TEXELS + x;
                assert!((fine.temperature_at(&field, d) - t[k]).abs() < 1e-3);
                assert!((fine.cover_at(&field, &cover, d) - c[k]).abs() < 1e-3);
            }
        }
    }
}

#[test]
fn a_peak_in_cells_with_no_cover_has_no_cover() {
    // Land at 500 m with one peak of 3,300 m in each cell, at a texel that
    // the threshold does not read.
    let world = world(|_, x, y| {
        if x % 4 == 3 && y % 4 == 3 {
            3300.0
        } else {
            500.0
        }
    });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let field = vec![25.0_f32; grid.len()];
    let none = fine.cover(&field, &vec![0.0; grid.len()], |v| v);
    assert!(none.iter().all(|&c| c == 0.0));
    let all = fine.cover(&field, &vec![1.0; grid.len()], |v| v);
    assert!(all.iter().all(|&c| c == 1.0));
    let peak = (5 * N / 2 + 3) * TEXELS + 4 * (N / 2) + 3;
    let d = world
        .terrain
        .heights
        .texel_dir(0, 4 * (N / 2) + 3, 4 * (N / 2) + 3);
    assert_eq!(fine.cover_at(&field, &vec![0.0; grid.len()], d), 0.0);
    assert_eq!(none[peak], 0.0);
}

#[test]
fn an_island_takes_the_cover_of_the_sea_around_it() {
    // A peak of 3,300 m on a quarter of one cell of a deep sea, so that no
    // cell is land.
    let c = 4 * (N / 2);
    let world = world(|face, x, y| {
        if face == 0 && (c..c + 2).contains(&x) && (c..c + 2).contains(&y) {
            3300.0
        } else {
            -3000.0
        }
    });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    assert!(fine.land().iter().all(|&l| !l));
    let d = world.terrain.heights.texel_dir(0, c + 1, c + 1);
    for (t, cover) in [(26.0, 0.0), (-20.0, 1.0)] {
        let field = vec![t; grid.len()];
        let got = fine.cover_at(&field, &vec![cover; grid.len()], d);
        assert_eq!(got, cover, "{t}");
    }
}

#[test]
fn the_months_of_a_land_texel_are_the_fine_values_of_each_month() {
    // Land on a band of each face, with peaks, as above.
    let world = world(|face, x, y| {
        if (x + 2 * y + face) % 11 < 5 {
            ((x * y) % 7) as f64 * 400.0
        } else {
            -500.0
        }
    });
    let grid = Grid::new(N);
    let fine = Fine::new(&world, &grid, lapse());
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees() as f32;
    let t: Vec<Vec<f32>> = (0..12)
        .map(|m| {
            (0..grid.len())
                .map(|i| 25.0 - 0.6 * lat(i).abs() + m as f32)
                .collect()
        })
        .collect();
    let p: Vec<Vec<f32>> = (0..12).map(|m| vec![1.0 + m as f32; grid.len()]).collect();
    let t: [&[f32]; 12] = std::array::from_fn(|m| &t[m][..]);
    let p: [&[f32]; 12] = std::array::from_fn(|m| &p[m][..]);
    let months = fine.land_months(&t, &p, |m| m.copied());
    let temperature: Vec<Vec<f32>> = (0..12).map(|m| fine.temperature(t[m], |v| v)).collect();
    let heights = &world.terrain.heights;
    let mut land = 0;
    for face in 0..6 {
        for y in 0..TEXELS {
            for x in 0..TEXELS {
                let k = (face * TEXELS + y) * TEXELS + x;
                let d = heights.texel_dir(face, x, y);
                let at = fine.months_at(&t, &p, d);
                assert_eq!(months[k].is_some(), at.is_some());
                let Some(texel) = months[k] else {
                    assert!(!fine.texel_height(face, x, y).1);
                    continue;
                };
                land += 1;
                let at = at.unwrap();
                for (m, month) in temperature.iter().enumerate() {
                    assert!((texel.temperature[m] - month[k]).abs() < 1e-3);
                    assert!((texel.temperature[m] - at.temperature[m]).abs() < 1e-3);
                    assert!((texel.precipitation[m] - at.precipitation[m]).abs() < 1e-3);
                    let wet = 1.0 + m as f32;
                    assert!((texel.precipitation[m] - wet).abs() < 1e-3, "{texel:?}");
                }
            }
        }
    }
    assert!(land > 0);
}
