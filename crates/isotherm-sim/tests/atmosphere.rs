#![allow(clippy::needless_range_loop)]
//! The atmosphere with a prescribed surface: the core, the physics, and the
//! fixers together, at cs16.

mod atmosphere_support;

use atmosphere_support::*;
use isotherm_sim::atmos::{Atmosphere, TILES, max_step};
use isotherm_sim::coupling::SurfaceBlocks;
use isotherm_sim::grid::dot;
use isotherm_sim::{Grid, Setup};

const N: usize = 16;

/// The sea surface of the Earth, warmest at the equator, and the mean
/// insolation of the year.
fn earth_surface(setup: &Setup, grid: &Grid) -> SurfaceBlocks {
    sea_surface(
        setup,
        grid,
        |lat, _| 273.15 + 27.0 * (1.0 - lat.sin().powi(2)).max(0.0) + 2.0,
        |lat, _| annual_insolation(lat),
    )
}

fn earth() -> (Grid, Setup) {
    let grid = Grid::new(N);
    let setup = setup_of(&ocean_world(|_| {}), &grid);
    (grid, setup)
}

/// A land tile over the cells within `radius` radians of a point, with the
/// temperature `ts`.
fn land_patch(grid: &Grid, s: &mut SurfaceBlocks, lat0: f64, lon0: f64, radius: f64, ts: f64) {
    let c = |lat: f64, lon: f64| [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
    let p = c(lat0, lon0);
    for i in 0..grid.len() {
        if dot(grid.center(i), p).clamp(-1.0, 1.0).acos() < radius {
            for t in 0..TILES {
                s.share[i * TILES + t] = if t == 0 { 1.0 } else { 0.0 };
            }
            let j = i * TILES;
            s.ts[j] = ts;
            s.albedo[2 * j] = 0.25;
            s.albedo[2 * j + 1] = 0.25;
            s.wetness[j] = 0.1;
            s.ln_z0[j] = (0.1_f64).ln();
            s.capacity[j] = 1e14;
        }
    }
}

#[test]
fn the_step_length_follows_the_wind() {
    // The values of PLAN 3.3 at cs32 on the Earth.
    let dx = 6.371_229e6 * 0.035_5;
    let cap = 1800.0;
    let omega = 7.292e-5;
    let rule = |u: f64| max_step(u, dx, omega, cap);
    assert!(rule(10.0) <= cap);
    assert!((rule(93.0) - 825.0).abs() < 25.0, "{}", rule(93.0));
    assert!((rule(120.0) - 670.0).abs() < 25.0, "{}", rule(120.0));
    assert!(rule(179.0) < rule(120.0));
}

#[test]
fn a_strong_wind_shortens_the_step() {
    let (grid, setup) = earth();
    let surface = earth_surface(&setup, &grid);
    let mut calm = Atmosphere::with_core(&grid, &setup, N);
    calm.rest_columns(&setup, &surface, 5.0);
    let mut windy = Atmosphere::with_core(&grid, &setup, N);
    windy.rest_columns(&setup, &surface, 5.0);
    let ne = windy.core.mesh.edges;
    for k in 0..windy.levels() {
        for e in 0..ne {
            let m = windy.core.mesh.edge_mid[e];
            let east = isotherm_sim::grid::normalize(isotherm_sim::grid::cross([0.0, 0.0, 1.0], m));
            windy.core.s.u[k * ne + e] = 140.0 * dot(east, windy.core.mesh.edge_t[e]);
        }
    }
    calm.step(&setup, &surface, setup.dt);
    windy.step(&setup, &surface, setup.dt);
    let (a, b) = (calm.diagnostics(), windy.diagnostics());
    assert!(b.dt < 0.7 * a.dt, "calm {} windy {}", a.dt, b.dt);
    assert!(b.max_wind > 130.0);
    for _ in 0..3 {
        windy.step(&setup, &surface, setup.dt);
    }
    assert!(windy.is_healthy());
}

#[test]
fn a_30_day_run_is_finite_and_closes_water_and_energy() {
    let (grid, setup) = earth();
    let surface = earth_surface(&setup, &grid);
    let mut atm = Atmosphere::with_core(&grid, &setup, N);
    atm.rest_columns(&setup, &surface, 30.0);
    let mut worst_energy: f64 = 0.0;
    let mut water = Vec::new();
    let (mut rain, mut evaporation) = (0.0, 0.0);
    let area = 4.0 * std::f64::consts::PI * setup.radius_m * setup.radius_m;
    let before = atm.total_water() / area;
    for s in 0..30 {
        atm.step(&setup, &surface, setup.dt);
        let means = atm.means();
        assert!(means.is_finite());
        let d = atm.diagnostics();
        // The first step after the rest state has the error of the cold
        // start (0.84 W/m²); the steps after it stay under 0.2.
        assert!(d.energy_residual.abs() < 1.5, "step {s}");
        if s >= 3 {
            worst_energy = worst_energy.max(d.energy_residual.abs());
        }
        if s >= 10 {
            water.push(d.water_residual.abs());
        }
        let ev: Vec<f64> = (0..grid.len())
            .map(|i| means.evaporation[i * TILES + 1])
            .collect();
        evaporation += global_mean(&grid, &ev) * setup.dt;
        rain += global_mean(&grid, &means.precip) * setup.dt;
    }
    assert!(atm.is_healthy());
    assert!(worst_energy < 0.5, "energy residual {worst_energy} W/m²");
    let worst_water = water.iter().cloned().fold(0.0, f64::max);
    // The rain of a day is about 3 kg/m².
    assert!(worst_water < 1e-3, "water residual {worst_water} kg/m²");
    // The air keeps what the sea gives and the rain does not take.
    let gained = atm.total_water() / area - before;
    assert!(
        (gained - (evaporation - rain)).abs() < 0.05,
        "gained {gained} evaporation {evaporation} rain {rain} kg/m²"
    );
    assert!(rain / (30.0 * setup.dt) * DAY > 1.0, "rain {rain}");
}

#[test]
fn a_restored_state_gives_the_same_next_step() {
    let (grid, setup) = earth();
    let surface = earth_surface(&setup, &grid);
    let mut a = Atmosphere::with_core(&grid, &setup, N);
    a.rest_columns(&setup, &surface, 5.0);
    for _ in 0..4 {
        a.step(&setup, &surface, setup.dt);
    }
    let saved = a.state();
    assert_eq!(saved.len(), a.state().len());
    let mut b = Atmosphere::with_core(&grid, &setup, N);
    b.set_state(&saved).unwrap();
    a.step(&setup, &surface, setup.dt);
    b.step(&setup, &surface, setup.dt);
    assert!(a.state() == b.state(), "the states differ");
    assert!(a.means() == b.means(), "the means differ");
    assert_eq!(a.diagnostics().dt, b.diagnostics().dt);
    assert!(b.set_state(&saved[1..]).is_err());
}

#[test]
fn the_state_does_not_depend_on_the_thread_count() {
    let (grid, setup) = earth();
    let surface = earth_surface(&setup, &grid);
    let run = |threads: usize| {
        let config = isotherm_sim::atmos::Config {
            core_n: Some(N),
            threads,
            ..Default::default()
        };
        let mut a = Atmosphere::with_config(&grid, &setup, config);
        a.rest_columns(&setup, &surface, 3.0);
        for _ in 0..3 {
            a.step(&setup, &surface, setup.dt);
        }
        a.state()
    };
    assert!(run(1) == run(3), "one thread and three threads differ");
}

#[test]
fn the_state_length_is_what_state_returns() {
    let (grid, setup) = earth();
    let atm = Atmosphere::new(&grid, &setup);
    assert_eq!(atm.state().len(), Atmosphere::state_len(N));
    assert_eq!(atm.ratio(), 1);
    assert_eq!(atm.core_grid().n(), N);
    assert!(Atmosphere::bytes(16) > Atmosphere::bytes(8));
    assert!(atm.heap_bytes() > 0);
}

#[test]
fn uniform_sea_and_no_rotation_leave_the_air_at_rest() {
    let grid = Grid::new(N);
    let world = ocean_world(|p| p.rotation.sidereal_day_s = f64::INFINITY);
    let setup = setup_of(&world, &grid);
    let surface = sea_surface(&setup, &grid, |_, _| 300.0, |_, _| S0 / 4.0);
    let mut atm = Atmosphere::with_core(&grid, &setup, N);
    atm.perturbation = 0.0;
    atm.rest_insolation = Some(S0 / 4.0);
    atm.rest_columns(&setup, &surface, 20.0);
    let mut worst: f64 = 0.0;
    // A uniform world with no rotation has a state of radiative-convective
    // equilibrium that grows noise at the grid scale (about 1e-3 m/s after 14
    // days, 0.3 m/s after 20); the test covers the days before it.
    for _ in 0..12 {
        atm.step(&setup, &surface, setup.dt);
        worst = worst.max(atm.core.max_wind());
        let m = atm.means();
        // The 10 m wind and the stress of the resting air are 0.
        let top = m.wind10.iter().fold(0.0_f64, |a, w| a.max(w.abs()));
        assert!(top < 0.02, "wind at 10 m {top}");
        let top = m.stress.iter().fold(0.0_f64, |a, w| a.max(w.abs()));
        assert!(top < 1e-4, "stress {top}");
    }
    // The solve has a tolerance of 1e-8, so a stratified air that is
    // uniform in the horizontal gets a pressure force of about 1e-8 m/s².
    assert!(worst < 0.1, "wind after 12 days {worst} m/s");
}

#[test]
fn a_warm_land_patch_has_a_low_and_a_cold_one_has_a_high() {
    let (grid, setup) = earth();
    let (lat0, lon0, radius) = (10.0_f64.to_radians(), 1.5, 0.5);
    let sst = |lat: f64| 273.15 + 27.0 * (1.0 - lat.sin().powi(2)).max(0.0) + 2.0;
    let mut result = Vec::new();
    for (name, shift) in [("warm", 20.0), ("cold", -20.0)] {
        // The air starts at rest over the surface without the patch, so the
        // patch heats or cools the air through the boundary layer.
        let mut surface = earth_surface(&setup, &grid);
        let mut atm = Atmosphere::with_core(&grid, &setup, N);
        atm.rest_columns(&setup, &surface, 20.0);
        land_patch(&grid, &mut surface, lat0, lon0, radius, sst(lat0) + shift);
        let mut slp = vec![0.0; grid.len()];
        let days = 60;
        for s in 0..days {
            atm.step(&setup, &surface, setup.dt);
            let r = atm.diagnostics().energy_residual;
            // The free diffusion responds to the jump of the surface in the
            // first steps with a residual of up to 1.3 W/m².
            let bound = if s < 5 { 1.5 } else { 1.0 };
            assert!(r.abs() < bound, "{name} {s}: {r}");
            let m = atm.means();
            if s >= days - 30 {
                for i in 0..grid.len() {
                    slp[i] += m.slp[i] / 30.0;
                }
            }
        }
        // The patch against the ring around it, at the same latitudes.
        let p = [lat0.cos() * lon0.cos(), lat0.cos() * lon0.sin(), lat0.sin()];
        let (mut inside, mut ring, mut wi, mut wr) = (0.0, 0.0, 0.0, 0.0);
        for i in 0..grid.len() {
            let d = dot(grid.center(i), p).clamp(-1.0, 1.0).acos();
            if d < radius {
                inside += slp[i] * grid.area(i);
                wi += grid.area(i);
            } else if d > 1.5 * radius && d < 2.5 * radius {
                ring += slp[i] * grid.area(i);
                wr += grid.area(i);
            }
        }
        result.push((name, (inside / wi - ring / wr) / 100.0));
    }
    eprintln!("patch minus ring, hPa: {result:?}");
    assert!(result[0].1 < -2.0, "warm patch {} hPa", result[0].1);
    assert!(result[1].1 > 2.0, "cold patch {} hPa", result[1].1);
}

#[test]
fn a_locked_world_starts_with_air_in_a_sane_range() {
    let grid = Grid::new(N);
    let setup = setup_of(&ocean_world(|p| p.lock()), &grid);
    // One-sided light: the sun stands over the cell at lon 0, lat 0.
    let surface = sea_surface(
        &setup,
        &grid,
        |_, _| 288.0,
        |lat, lon| 1361.0 * (lat.cos() * lon.cos()).max(0.0),
    );
    let mut atm = Atmosphere::with_core(&grid, &setup, N);
    atm.rest_columns(&setup, &surface, 30.0);
    let (lo, hi) = atm
        .core
        .s
        .t
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &t| (a.min(t), b.max(t)));
    assert!(lo > 150.0 && hi < 350.0, "air from {lo} to {hi} K");
}

#[test]
fn a_slow_world_with_a_hot_day_side_starts_without_a_storm() {
    let grid = Grid::new(N);
    let setup = setup_of(
        &ocean_world(|p| p.rotation.sidereal_day_s = 100.0 * 86_400.0),
        &grid,
    );
    let day = |lat: f64, lon: f64| (lat.cos() * lon.cos()).max(0.0);
    let surface = sea_surface(
        &setup,
        &grid,
        |lat, lon| 240.0 + 90.0 * day(lat, lon),
        |lat, lon| 1361.0 * day(lat, lon),
    );
    let mut atm = Atmosphere::with_core(&grid, &setup, N);
    atm.rest_columns(&setup, &surface, 30.0);
    // Half a day of the dry core from the start, at a step that the wind
    // allows.
    let mut worst: f64 = 0.0;
    for _ in 0..72 {
        atm.core.step(600.0);
        worst = worst.max(atm.core.max_wind());
    }
    assert!(worst < 60.0, "wind {worst} m/s");
}

#[test]
fn a_locked_earth_spins_up_without_boiling_the_air() {
    let grid = Grid::new(N);
    let setup = setup_of(&ocean_world(|p| p.lock()), &grid);
    // The local balance of the sun with no transport.
    let day = |lat: f64, lon: f64| (lat.cos() * lon.cos()).max(0.0);
    let surface = sea_surface(
        &setup,
        &grid,
        |lat, lon| 240.0 + 159.0 * day(lat, lon),
        |lat, lon| 1361.0 * day(lat, lon),
    );
    let mut atm = Atmosphere::with_core(&grid, &setup, N);
    atm.spin_up(&setup, &surface);
    assert!(atm.is_healthy());
    let q_max = atm.core.s.q.iter().fold(0.0_f64, |a, &q| a.max(q));
    assert!(q_max < 0.1, "humidity up to {q_max} kg/kg");
}

#[test]
fn the_spin_up_surface_of_the_earth_is_the_surface() {
    let (grid, setup) = earth();
    let surface = earth_surface(&setup, &grid);
    let atm = Atmosphere::with_core(&grid, &setup, N);
    assert_eq!(atm.spin_up_surface(&setup, &surface), surface);
    let locked = setup_of(&ocean_world(|p| p.lock()), &grid);
    assert_ne!(atm.spin_up_surface(&locked, &surface), surface);
}
