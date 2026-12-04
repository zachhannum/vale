//! The block means that go up to the atmosphere and the spline that brings
//! its means down to the model cells.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::atmos::{BANDS, TILES};
use isotherm_sim::coupling::{CellAir, CoreMeans, Downscale, SurfaceBlocks, block_of, reduce};
use isotherm_sim::model::Params;
use isotherm_sim::{Grid, Setup};
use isotherm_world::{Heightmap, Planet, World};

const N: usize = 16;
const CORE: usize = 4;

/// A world with a continent in the north-east and a sea elsewhere.
fn world() -> World {
    let fine = 2 * N;
    let mut world = World::flat("Test", Planet::earth(), fine);
    let mut map = Heightmap::new(fine, world.terrain.level(-3000.0));
    let grid = Grid::new(fine);
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        if lat > 0.2 && lon > 0.0 {
            let (face, x, y) = grid.face_xy(i);
            map.set(face, x, y, world.terrain.level(200.0 + 1500.0 * lon / 3.2));
        }
    }
    world.terrain.heights = map;
    world
}

fn setup(world: &World, grid: &Grid) -> Setup {
    Setup::new(world, grid, Params::earth())
}

#[test]
fn a_constant_surface_reduces_to_its_constant() {
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let world = world();
    let setup = setup(&world, &grid);
    let mut state = setup.initial_state(&grid);
    let mut moisture = setup.initial_water(&state);
    for i in 0..grid.len() {
        state.temperature[i] = 285.0;
        state.ground[i] = 280.0;
        state.ice[i] = 0.0;
        state.snow.iter_mut().for_each(|s| *s = 0.0);
        moisture.soil[i] = 60.0;
        moisture.lai[i] = 2.0;
        moisture.canopy[i] = 2.0;
    }
    let block = block_of(&grid, &core);
    let sun = vec![300.0; grid.len()];
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &grid,
        &core,
        &block,
        &setup,
        &state,
        &moisture,
        &sun,
        &mut blocks,
    );
    assert!(blocks.is_valid());
    let mut land_seen = false;
    let mut sea_seen = false;
    for c in 0..core.len() {
        let share = |t: usize| blocks.share[c * TILES + t];
        // Land has its ground, the sea its mixed layer, and no ice.
        assert_eq!(share(2), 0.0);
        if share(0) > 0.0 {
            land_seen = true;
            assert!((blocks.ts[c * TILES] - 280.0).abs() < 1e-9);
            assert!((blocks.capacity[c * TILES] - setup.params.land_capacity).abs() < 1e-3);
        }
        if share(1) > 0.0 {
            sea_seen = true;
            assert!((blocks.ts[c * TILES + 1] - 285.0).abs() < 1e-9);
            assert!(
                (blocks.albedo[(c * TILES + 1) * BANDS] - setup.params.albedo_sea[0]).abs() < 1e-12
            );
        }
        let visible = blocks.insolation[c * BANDS];
        let infrared = blocks.insolation[c * BANDS + 1];
        assert!((visible + infrared - 300.0).abs() < 1e-9);
    }
    assert!(land_seen && sea_seen);
}

#[test]
fn the_blocks_hold_the_area_weighted_share_of_each_tile() {
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let world = world();
    let setup = setup(&world, &grid);
    let state = setup.initial_state(&grid);
    let moisture = setup.initial_water(&state);
    let block = block_of(&grid, &core);
    let sun = vec![0.0; grid.len()];
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &grid,
        &core,
        &block,
        &setup,
        &state,
        &moisture,
        &sun,
        &mut blocks,
    );
    let mut land = vec![0.0; core.len()];
    let mut area = vec![0.0; core.len()];
    for i in 0..grid.len() {
        let c = block[i] as usize;
        area[c] += grid.area(i);
        if setup.land[i] {
            land[c] += grid.area(i);
        }
    }
    for c in 0..core.len() {
        assert!((blocks.share[c * TILES] - land[c] / area[c]).abs() < 1e-12);
        // A block is the same area as its core cell.
        assert!((area[c] - core.area(c)).abs() < 1e-12 * core.area(c));
    }
}

/// The means of a core with the field `f(cell)` in each field.
fn means(core: &Grid, f: impl Fn(usize) -> f64) -> CoreMeans {
    let mut m = CoreMeans::new(core.len());
    for c in 0..core.len() {
        m.ta[c] = 285.0 + 10.0 * f(c);
        m.rh[c] = 0.6;
        m.qa[c] = 0.008;
        m.ps[c] = 101_000.0;
        m.pressure_a[c] = 99_000.0;
        m.height_a[c] = 100.0;
        m.slp[c] = 101_300.0 + 100.0 * f(c);
        m.lapse[c] = 6.5;
        m.cloud[c] = 0.5;
        m.precip[c] = 3e-5 * (1.0 + f(c));
        m.lw_down[c] = 330.0;
        for b in 0..BANDS {
            m.sw_down[c * BANDS + b] = 100.0;
            m.r_up[c * BANDS + b] = 0.2;
        }
        for t in 0..TILES {
            m.exchange[c * TILES + t] = 0.01;
            m.weight_2m[c * TILES + t] = 0.5;
        }
    }
    m
}

#[test]
fn the_downscale_of_a_constant_is_the_constant() {
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let mut world = world();
    // No relief, so the lapse-rate adjustment is the same at every cell.
    world.terrain.heights = Heightmap::new(2 * N, world.terrain.level(-100.0));
    let setup = setup(&world, &grid);
    let blocks = {
        let state = setup.initial_state(&grid);
        let moisture = setup.initial_water(&state);
        let mut b = SurfaceBlocks::new(core.len());
        let sun = vec![0.0; grid.len()];
        reduce(
            &grid,
            &core,
            &block_of(&grid, &core),
            &setup,
            &state,
            &moisture,
            &sun,
            &mut b,
        );
        b
    };
    let m = means(&core, |_| 0.0);
    let down = Downscale::new(&grid, &core, &setup);
    let mut air = CellAir::new(grid.len());
    down.apply(&grid, &setup, &blocks, &m, &mut air);
    // 285 K at 100 m with 6.5 K/km, at the surface of a sea of height 0.
    for i in 0..grid.len() {
        assert!((air.ta[i] - 285.0).abs() < 1e-9, "{}", air.ta[i]);
        assert!((air.rh[i] - 0.6).abs() < 1e-12);
        assert!((air.slp[i] - 101_300.0).abs() < 1e-8);
        assert!((air.cloud[i] - 0.5).abs() < 1e-12);
        assert!((air.precip[i] - 3e-5).abs() < 1e-17);
        assert!((air.sw_dn[i][0] - 100.0).abs() < 1e-9);
        assert!((air.r_up[i][1] - 0.2).abs() < 1e-12);
        assert!((air.lw_dn[i] - 330.0).abs() < 1e-8);
        assert!((air.t_ref[i] - (285.0 + 9.81 * 100.0 / 1004.0)).abs() < 0.1);
    }
}

#[test]
fn the_rain_keeps_the_global_water_of_the_core() {
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let world = world();
    let setup = setup(&world, &grid);
    let state = setup.initial_state(&grid);
    let moisture = setup.initial_water(&state);
    let block = block_of(&grid, &core);
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &grid,
        &core,
        &block,
        &setup,
        &state,
        &moisture,
        &vec![0.0; grid.len()],
        &mut blocks,
    );
    // A rain that varies from block to block, with dry blocks.
    let m = means(&core, |c| {
        if c % 7 == 3 {
            -1.0
        } else {
            (c as f64 * 0.37).sin()
        }
    });
    let down = Downscale::new(&grid, &core, &setup);
    let mut air = CellAir::new(grid.len());
    down.apply(&grid, &setup, &blocks, &m, &mut air);
    let mut total = 0.0;
    for i in 0..grid.len() {
        assert!(air.precip[i] >= 0.0);
        total += air.precip[i] * grid.area(i);
    }
    let want: f64 = down
        .block_area()
        .iter()
        .zip(&m.precip)
        .map(|(a, p)| a * p)
        .sum();
    assert!(
        (total - want).abs() <= 1e-12 * want,
        "{total} against {want}"
    );
    // The rain follows the spline inside a block that has rain.
    let wet = (0..core.len()).find(|&c| m.precip[c] > 0.0).unwrap();
    let cells: Vec<usize> = (0..grid.len())
        .filter(|&i| block[i] as usize == wet)
        .collect();
    let (lo, hi) = cells.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &i| {
        (lo.min(air.precip[i]), hi.max(air.precip[i]))
    });
    assert!(hi > lo, "the rain of a block is not uniform");
}

#[test]
fn the_rain_has_no_steps_at_the_edges_of_the_blocks() {
    let (n, ratio) = (32, 4);
    let (grid, core) = (Grid::new(n), Grid::new(n / ratio));
    // A sea with no relief, so that the land and the height add no steps.
    let mut world = World::flat("Test", Planet::earth(), 2 * n);
    world.terrain.heights = Heightmap::new(2 * n, world.terrain.level(-100.0));
    let setup = setup(&world, &grid);
    let state = setup.initial_state(&grid);
    let moisture = setup.initial_water(&state);
    let block = block_of(&grid, &core);
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &grid,
        &core,
        &block,
        &setup,
        &state,
        &moisture,
        &vec![0.0; grid.len()],
        &mut blocks,
    );
    // A smooth rain with bands of a few blocks.
    let m = means(&core, |c| {
        let (lat, lon) = core.lat_lon(c);
        0.8 * (3.0 * lat).cos() * (2.0 * lon).sin()
    });
    let down = Downscale::new(&grid, &core, &setup);
    let mut air = CellAir::new(grid.len());
    down.apply(&grid, &setup, &blocks, &m, &mut air);
    // The mean jump between two neighbor cells of a face along x, across
    // the edge of a block and inside a block.
    let (mut edge, mut inside) = ((0.0, 0), (0.0, 0));
    for f in 0..6 {
        for y in 0..n {
            for x in 0..n - 1 {
                let i = (f * n + y) * n + x;
                let jump = (air.precip[i + 1] - air.precip[i]).abs();
                let sum = if x % ratio == ratio - 1 {
                    &mut edge
                } else {
                    &mut inside
                };
                sum.0 += jump;
                sum.1 += 1;
            }
        }
    }
    let ratio = (edge.0 / f64::from(edge.1)) / (inside.0 / f64::from(inside.1));
    assert!(
        ratio < 1.2,
        "the jump at the edges is {ratio} times the jump inside"
    );
    // Each block has about the water of its core cell: within 5 % of the
    // mean rain.
    let mut water = vec![0.0; core.len()];
    for i in 0..grid.len() {
        water[block[i] as usize] += air.precip[i] * grid.area(i);
    }
    for c in 0..core.len() {
        let got = water[c] / down.block_area()[c];
        assert!(
            (got - m.precip[c]).abs() <= 0.05 * 3e-5,
            "block {c}: {got} against {}",
            m.precip[c]
        );
    }
}

#[test]
fn the_temperature_of_a_cell_follows_its_height() {
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let world = world();
    let setup = setup(&world, &grid);
    let state = setup.initial_state(&grid);
    let moisture = setup.initial_water(&state);
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &grid,
        &core,
        &block_of(&grid, &core),
        &setup,
        &state,
        &moisture,
        &vec![0.0; grid.len()],
        &mut blocks,
    );
    let block = block_of(&grid, &core);
    // A sea-level temperature of 285 K everywhere: the lowest level of each
    // core cell is colder by the lapse rate times its height above the sea.
    let mut m = means(&core, |_| 0.0);
    let (mut height, mut area) = (vec![0.0; core.len()], vec![0.0; core.len()]);
    for i in 0..grid.len() {
        height[block[i] as usize] += setup.height_m[i] * grid.area(i);
        area[block[i] as usize] += grid.area(i);
    }
    for c in 0..core.len() {
        m.ta[c] = 285.0 - 6.5e-3 * (height[c] / area[c] + m.height_a[c]);
    }
    let down = Downscale::new(&grid, &core, &setup);
    let mut air = CellAir::new(grid.len());
    down.apply(&grid, &setup, &blocks, &m, &mut air);
    // Two land cells of one block: the higher one is colder by the lapse rate
    // times the difference of their heights, as far as the spline of the
    // sea-level temperature allows (it is the same everywhere here).
    let mut best = None;
    for i in 0..grid.len() {
        for j in 0..grid.len() {
            if setup.land[i]
                && setup.land[j]
                && block[i] == block[j]
                && setup.height_m[i] - setup.height_m[j]
                    > best.map_or(30.0, |(a, b): (usize, usize)| {
                        setup.height_m[a] - setup.height_m[b]
                    })
            {
                best = Some((i, j));
            }
        }
    }
    let (high, low) = best.expect("a block with land of two heights");
    let expected = 6.5e-3 * (setup.height_m[high] - setup.height_m[low]);
    let got = air.ta[low] - air.ta[high];
    assert!((got - expected).abs() < 1e-6, "{got} {expected}");
}

#[test]
fn the_height_of_the_core_is_smoothed_and_keeps_its_mean() {
    use isotherm_sim::atmos::{Atmosphere, Config};
    let (grid, core) = (Grid::new(N), Grid::new(CORE));
    let world = world();
    let setup = setup(&world, &grid);
    let phis = |passes: usize| -> Vec<f64> {
        let config = Config {
            core_n: Some(CORE),
            smooth_orography: passes,
            ..Config::default()
        };
        Atmosphere::with_config(&grid, &setup, config)
            .core
            .phis
            .clone()
    };
    let (raw, smooth) = (phis(0), phis(2));
    let mean = |v: &[f64]| (0..core.len()).map(|c| v[c] * core.area(c)).sum::<f64>();
    let top = |v: &[f64]| v.iter().cloned().fold(0.0, f64::max);
    assert!(top(&smooth) < top(&raw), "{} {}", top(&smooth), top(&raw));
    assert!((mean(&smooth) / mean(&raw) - 1.0).abs() < 0.05);
    assert!(smooth.iter().all(|&p| p >= 0.0));
}
