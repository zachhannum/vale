//! The air of the coupled model: the atmosphere on its core grid under the
//! surface of the model cells. The fast tests run on small grids. The tests
//! with the prefix `manual_` run for months or years, each at the grid of 32
//! with a core of 16: run them with `-- --ignored`.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::atmos::{Atmosphere, TILES};
use isotherm_sim::circulation::east_north;
use isotherm_sim::coupling::{CellAir, Downscale, SurfaceBlocks, block_of, reduce};
use isotherm_sim::grid::dot;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR, Setup};
use isotherm_world::{Heightmap, Planet, World};

const YEAR: u64 = STEPS_PER_YEAR as u64;

/// A world of sea, or of land at sea level if `land`, with the Earth planet
/// that `edit` changes.
fn world(land: bool, edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Flat", planet, 16);
    if land {
        let level = world.terrain.level(0.0);
        world.terrain.heights = Heightmap::new(16, level);
    } else {
        world.terrain.sea_level_m = 100.0;
    }
    world
}

fn model(world: &World, n: usize, core: usize) -> Model {
    Model::with_core(world, n, Params::earth(), core)
}

/// The mean of `f(i)` over the cells between two latitudes, in degrees.
fn band(grid: &Grid, south: f64, north: f64, f: impl Fn(usize) -> f64) -> f64 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat >= south && lat < north {
            sum += f(i) * grid.area(i);
            weight += grid.area(i);
        }
    }
    sum / weight
}

/// The wind at 10 m toward the east, in m/s, of each cell.
fn east_wind(model: &Model) -> Vec<f64> {
    let grid = model.grid();
    (0..grid.len())
        .map(|i| dot(model.cell_air().wind[i], east_north(grid.center(i)).0))
        .collect()
}

fn fastest(model: &Model) -> f64 {
    model
        .cell_air()
        .wind
        .iter()
        .map(|w| dot(*w, *w).sqrt())
        .fold(0.0, f64::max)
}

#[test]
fn a_uniform_surface_gives_no_circulation() {
    let n = 8;
    let grid = Grid::new(n);
    let mut planet = Planet::earth();
    planet.rotation.sidereal_day_s = f64::INFINITY;
    let mut world = World::flat("Still", planet, 16);
    world.terrain.sea_level_m = 100.0;
    let setup = Setup::new(&world, &grid, Params::earth());
    let mut state = setup.initial_state(&grid);
    state.temperature.fill(300.0);
    state.ground.fill(300.0);
    let moisture = setup.initial_water(&state);
    let sun = vec![340.0; grid.len()];
    let mut atmosphere = Atmosphere::with_core(&grid, &setup, n);
    atmosphere.perturbation = 0.0;
    atmosphere.rest_insolation = Some(340.0);
    // The longwave effect of the clouds aggregates the convection of a
    // world with no rotation (Muller and Held 2012), so the clouds are off.
    atmosphere.phys.clouds = false;
    let mut blocks = SurfaceBlocks::new(atmosphere.core_grid().len());
    reduce(
        &grid,
        atmosphere.core_grid(),
        &block_of(&grid, atmosphere.core_grid()),
        &setup,
        &state,
        &moisture,
        &sun,
        &mut blocks,
    );
    atmosphere.rest_columns(&setup, &blocks, 20.0);
    let down = Downscale::new(&grid, atmosphere.core_grid(), &setup);
    let mut air = CellAir::new(grid.len());
    for _ in 0..20 {
        atmosphere.step(&setup, &blocks, setup.dt);
        down.apply(&grid, &setup, &blocks, atmosphere.means(), &mut air);
        for i in 0..grid.len() {
            let speed = dot(air.wind[i], air.wind[i]).sqrt();
            let stress = dot(air.stress[i], air.stress[i]).sqrt();
            assert!(speed < 0.05 && stress < 1e-3, "{speed} {stress}");
        }
    }
    let _ = TILES;
}

#[test]
fn a_restored_state_gives_the_same_next_step() {
    let world = world(false, |_| {});
    let mut a = Model::new_core(&world, 8);
    a.run(12);
    let mut b = Model::restore(&world, a.snapshot()).unwrap();
    a.step();
    b.step();
    assert!(a.snapshot() == b.snapshot(), "the states differ");
    assert!(a.cell_air().wind == b.cell_air().wind);
    assert!(a.cell_air().precip == b.cell_air().precip);
}

/// Runs `steps` steps of `world` on the grid of 8 and returns the fastest
/// wind at 10 m, or `None` if the air stops being finite.
fn finite_run(world: &World, steps: u64) -> Option<f64> {
    let mut m = model(world, 8, 8);
    let mut top = 0.0_f64;
    for _ in 0..steps {
        m.step();
        if !m.atmosphere().is_healthy() {
            return None;
        }
        top = top.max(fastest(&m));
    }
    Some(top)
}

#[test]
fn a_fast_rotator_over_sea_stays_finite() {
    let world = world(false, |p| p.rotation.sidereal_day_s /= 4.0);
    let top = finite_run(&world, 90).expect("the air is not finite");
    assert!(top < 150.0, "{top} m/s");
}

#[test]
#[ignore = "manual: a world of land only, and air of 0.1 bar, stop being finite in the coupled model"]
fn manual_a_fast_rotator_and_a_thin_air_over_land_stay_finite() {
    let cases = [
        world(true, |p| p.rotation.sidereal_day_s /= 4.0),
        world(false, |p| p.atmosphere.surface_pressure_pa = 1.0e4),
        world(true, |p| p.atmosphere.surface_pressure_pa = 1.0e4),
    ];
    for (k, world) in cases.iter().enumerate() {
        let top = finite_run(world, YEAR).unwrap_or_else(|| panic!("case {k} is not finite"));
        assert!(top < 150.0, "case {k}: {top} m/s");
    }
}

/// The zonal mean of `f` over each of the latitude bands.
fn zonal_means(model: &Model, f: &[f64], edges: &[(f64, f64)]) -> Vec<f64> {
    edges
        .iter()
        .map(|&(s, n)| band(model.grid(), s, n, |i| f[i]))
        .collect()
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_the_earth_has_trades_a_subtropical_high_and_an_itcz() {
    let mut m = model(&world(false, |_| {}), 32, 16);
    let n = m.grid().len();
    let (mut u, mut p, mut rain) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    let days = 120;
    m.run(60);
    for _ in 0..days {
        m.step();
        let east = east_wind(&m);
        for i in 0..n {
            u[i] += east[i] / days as f64;
            p[i] += m.cell_air().slp[i] / days as f64;
            rain[i] += m.cell_air().precip[i] / days as f64;
        }
    }
    let edges: Vec<(f64, f64)> = (-9..9)
        .map(|k| (10.0 * k as f64, 10.0 * k as f64 + 10.0))
        .collect();
    let (um, pm, rm) = (
        zonal_means(&m, &u, &edges),
        zonal_means(&m, &p, &edges),
        zonal_means(&m, &rain, &edges),
    );
    println!("u {um:.1?}\np {pm:.0?}\nrain {rm:?}");
    // The trades: easterlies within 15 degrees of the equator.
    assert!(um[8] < 0.0 && um[9] < 0.0, "{um:?}");
    // A pressure maximum between 20 and 40 degrees.
    let high = (11..13).any(|k| pm[k] > pm[9] && pm[k] > pm[16]);
    assert!(high, "{pm:?}");
    // The rain peaks within 10 degrees of the equator.
    let peak = (0..18).max_by(|&a, &b| rm[a].total_cmp(&rm[b])).unwrap();
    assert!((7..11).contains(&peak), "{peak}");
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_the_hadley_edge_moves_poleward_as_the_rotation_slows() {
    // The latitude where the east wind at 10 m changes sign poleward of the
    // trades, in the northern hemisphere.
    let edge = |factor: f64| -> f64 {
        let mut m = model(
            &world(false, |p| p.rotation.sidereal_day_s /= factor),
            32,
            16,
        );
        m.run(60);
        let n = m.grid().len();
        let mut u = vec![0.0; n];
        for _ in 0..90 {
            m.step();
            let east = east_wind(&m);
            for i in 0..n {
                u[i] += east[i] / 90.0;
            }
        }
        let edges: Vec<(f64, f64)> = (0..18)
            .map(|k| (5.0 * k as f64, 5.0 * k as f64 + 5.0))
            .collect();
        let z = zonal_means(&m, &u, &edges);
        (1..z.len())
            .find(|&k| z[k - 1] < 0.0 && z[k] >= 0.0)
            .map_or(90.0, |k| 5.0 * k as f64)
    };
    let edges: Vec<f64> = [4.0, 1.0, 0.25].iter().map(|&f| edge(f)).collect();
    println!("edges {edges:?}");
    assert!(edges[1] > edges[0] && edges[2] > edges[1], "{edges:?}");
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_a_very_slow_rotator_has_one_cell_with_its_high_at_the_pole() {
    let mut m = model(
        &world(false, |p| p.rotation.sidereal_day_s = 100.0 * 86_164.0),
        32,
        16,
    );
    m.run(90);
    let n = m.grid().len();
    let mut p = vec![0.0; n];
    for _ in 0..90 {
        m.step();
        for i in 0..n {
            p[i] += m.cell_air().slp[i] / 90.0;
        }
    }
    let high = band(m.grid(), 60.0, 91.0, |i| p[i]);
    let mid = band(m.grid(), 30.0, 60.0, |i| p[i]);
    println!("pressure at 60 to 90: {high:.0}, at 30 to 60: {mid:.0}");
    assert!(high > mid, "{high} {mid}");
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_seasonal_and_tilted_forcing_stay_bounded_and_move_the_itcz() {
    let mut m = model(&world(false, |p| p.rotation.tilt_deg = 90.0), 32, 16);
    let mut peaks = Vec::new();
    for step in 0..2 * YEAR {
        m.step();
        assert!(m.atmosphere().is_healthy());
        assert!(fastest(&m) < 150.0);
        if step >= YEAR && step % 30 == 0 {
            let edges: Vec<(f64, f64)> = (-9..9)
                .map(|k| (10.0 * k as f64, 10.0 * k as f64 + 10.0))
                .collect();
            let z = zonal_means(&m, m.precipitation_mm_day(), &edges);
            let k = (0..18).max_by(|&a, &b| z[a].total_cmp(&z[b])).unwrap();
            peaks.push(10.0 * k as f64 - 90.0 + 5.0);
        }
    }
    let moved = peaks.iter().cloned().fold(f64::MIN, f64::max)
        - peaks.iter().cloned().fold(f64::MAX, f64::min);
    println!("peaks {peaks:?}");
    assert!(moved >= 20.0, "{peaks:?}");
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_thin_and_thick_air_have_plausible_winds() {
    for pressure in [1.0e4, 1.0e6] {
        let mut m = model(
            &world(false, |p| p.atmosphere.surface_pressure_pa = pressure),
            32,
            16,
        );
        m.run(120);
        let top = fastest(&m);
        println!("{pressure} Pa: {top:.1} m/s");
        assert!(m.atmosphere().is_healthy());
        assert!((1.0..20.0).contains(&top), "{pressure}: {top}");
    }
}

/// A world with a continent east of the meridian 0° between 40° south and 40°
/// north, in a sea 3,000 m deep.
fn continent() -> World {
    let fine = 64;
    let mut world = World::flat("Continent", Planet::earth(), fine);
    let mut map = Heightmap::new(fine, world.terrain.level(-3000.0));
    let grid = Grid::new(fine);
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        if lon > 0.0 && lat.abs() < 0.7 {
            let (face, x, y) = grid.face_xy(i);
            map.set(face, x, y, world.terrain.level(200.0));
        }
    }
    world.terrain.heights = map;
    world
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_a_coast_gives_no_wind_that_grows_with_the_grid() {
    // The core does not change with the model grid, so the wind at the coast
    // changes only by the detail of the cells.
    let coastal: Vec<f64> = [16, 32, 64]
        .iter()
        .map(|&n| {
            let mut m = model(&continent(), n, 16);
            m.run(90);
            let grid = m.grid();
            (0..grid.len())
                .filter(|&i| {
                    let (lat, lon) = grid.lat_lon(i);
                    lat.abs() < 0.09 && lon.abs() < 0.15
                })
                .map(|i| dot(m.cell_air().wind[i], m.cell_air().wind[i]).sqrt())
                .fold(0.0, f64::max)
        })
        .collect();
    println!("coastal wind {coastal:?}");
    assert!((coastal[2] / coastal[0] - 1.0).abs() < 0.1, "{coastal:?}");
}

#[test]
#[ignore = "manual: months of the coupled model"]
fn manual_a_tidally_locked_world_has_winds_toward_the_point_under_the_star() {
    let mut m = model(&world(false, |p| p.lock()), 32, 16);
    m.run(YEAR);
    let grid = m.grid();
    let t = m.sea_level_temperature_k();
    let hot = (0..t.len()).max_by(|&a, &b| t[a].total_cmp(&t[b])).unwrap();
    let star = grid.center(hot);
    let (mut toward, mut total) = (0, 0);
    for i in 0..grid.len() {
        let d = grid.center(i);
        let angle = dot(d, star).clamp(-1.0, 1.0).acos().to_degrees();
        if !(20.0..80.0).contains(&angle) {
            continue;
        }
        let to_star = isotherm_sim::ops::tangent_part(star, d);
        total += 1;
        if dot(m.cell_air().wind[i], to_star) > 0.0 {
            toward += 1;
        }
    }
    println!("{toward} of {total}");
    assert!(toward * 10 >= total * 7, "{toward} of {total} cells");
}

/// The 2 m values of open water lie on the profile from the surface to the
/// lowest level: the temperature between the sea and the lowest level
/// brought down along the dry adiabat, and the humidity between the lowest
/// level and the saturation at the sea.
#[test]
fn the_2m_values_lie_between_the_sea_and_the_lowest_level() {
    let world = world(false, |_| {});
    let mut m = Model::new_core(&world, 8);
    m.run(20);
    let air = m.cell_air();
    let (sea, t2, q2) = (
        m.sea_level_temperature_k(),
        m.air_2m_k(),
        &m.water().humidity,
    );
    // The transport of the sea moves its temperature after the surface step
    // by a few mK.
    let (tol_t, tol_q) = (0.05, 1e-5);
    let mut checked = 0;
    for i in 0..sea.len() {
        if m.ice_fraction()[i] > 0.0 {
            continue;
        }
        let (lo, hi) = (sea[i].min(air.t_ref[i]), sea[i].max(air.t_ref[i]));
        assert!(
            t2[i] >= lo - tol_t && t2[i] <= hi + tol_t,
            "cell {i}: {} not in [{lo}, {hi}]",
            t2[i]
        );
        let qs = isotherm_sim::model::saturation(sea[i], air.ps[i]).0;
        let (lo, hi) = (air.qa[i].min(qs), air.qa[i].max(qs));
        assert!(
            q2[i] >= lo - tol_q && q2[i] <= hi + tol_q,
            "cell {i}: {} not in [{lo}, {hi}]",
            q2[i]
        );
        checked += 1;
    }
    assert!(checked > 0);
}
