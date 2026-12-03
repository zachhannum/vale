//! Runs of the coupled model that a person looks at. Run them with
//! `cargo test --release -p isotherm-sim --test air_manual -- --ignored --nocapture`.
//! `ISOTHERM_SIZES` gives the face sizes, `ISOTHERM_YEARS` the years, and
//! `ISOTHERM_WORLD` a part of the name of the one world to run.

use std::time::Instant;

use isotherm_sim::air::Air;
use isotherm_sim::grid::dot;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR, Setup};
use isotherm_world::{Planet, World};

fn sizes(default: &[usize]) -> Vec<usize> {
    std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(default.to_vec())
}

/// A world of sea with the Earth planet that `edit` changes, and with land
/// over the whole surface if `land`.
fn world(land: bool, edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Flat", planet, 16);
    world.terrain.sea_level_m = if land { -100.0 } else { 100.0 };
    world
}

#[test]
#[ignore = "manual"]
fn manual_other_worlds_stay_finite_with_a_wind_below_150_m_s() {
    let years: u64 = std::env::var("ISOTHERM_YEARS")
        .map(|s| s.parse().unwrap())
        .unwrap_or(10);
    let worlds: Vec<(&str, World)> = vec![
        ("earth", world(false, |_| {})),
        (
            "rotation x4",
            world(false, |p| p.rotation.sidereal_day_s /= 4.0),
        ),
        (
            "day of 100 days",
            world(false, |p| p.rotation.sidereal_day_s = 100.0 * 86_164.0),
        ),
        (
            "locked, orbit of 20 days",
            world(false, |p| {
                let a = p.orbit.semi_major_m;
                let period = p.orbital_period_s();
                p.orbit.semi_major_m = a * (20.0 * 86_400.0 / period).powf(2.0 / 3.0);
                p.lock();
            }),
        ),
        (
            "tilt of 90 degrees",
            world(false, |p| p.rotation.tilt_deg = 90.0),
        ),
        (
            "0.1 bar",
            world(false, |p| p.atmosphere.surface_pressure_pa = 1.0e4),
        ),
        (
            "10 bar",
            world(false, |p| p.atmosphere.surface_pressure_pa = 1.0e6),
        ),
        ("aquaplanet", world(false, |_| {})),
        ("all land", world(true, |_| {})),
    ];
    let mut failures = Vec::new();
    for n in sizes(&[32, 64]) {
        for (name, world) in &worlds {
            if let Ok(only) = std::env::var("ISOTHERM_WORLD")
                && !name.contains(only.as_str())
            {
                continue;
            }
            let mut model = Model::new(world, n);
            let start = Instant::now();
            let (mut fastest, mut aloft) = (0.0_f64, 0.0_f64);
            for _ in 0..years * u64::from(STEPS_PER_YEAR) {
                model.step();
                for w in &model.cell_air().wind {
                    fastest = fastest.max(dot(*w, *w).sqrt());
                }
                aloft = aloft.max(model.atmosphere().diagnostics().max_wind);
                if !model.atmosphere().is_healthy() {
                    failures.push(format!(
                        "{name} at {n}: not finite in step {}",
                        model.step_count(),
                    ));
                    break;
                }
            }
            let seconds = start.elapsed().as_secs_f64() / years as f64;
            let mean = model.global_mean(model.sea_level_temperature_k()) - 273.15;
            let rain = model.global_mean(model.precipitation_mm_day());
            println!(
                "{name} at {n}: fastest wind at 10 m {fastest:.1} m/s (aloft {aloft:.1}), mean {mean:.1} C, rain {rain:.2} mm/day, {seconds:.2} s per year"
            );
            if !(fastest.is_finite() && fastest < 150.0) {
                failures.push(format!("{name} at {n}: {fastest:.1} m/s"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

/// The time of one step of the air alone at each grid, in ms.
#[test]
#[ignore = "manual"]
fn manual_time_of_a_step_of_the_air() {
    for n in sizes(&[32, 64, 128, 256]) {
        let world = world(false, |_| {});
        let grid = Grid::new(n);
        let setup = Setup::new(&world, &grid, Params::earth());
        let temperature = |shift: f64| -> Vec<f64> {
            (0..grid.len())
                .map(|i| {
                    let (la, lo) = grid.lat_lon(i);
                    300.0 - 45.0 * la.sin().powi(2) + 8.0 * la.cos() * (2.0 * lo + shift).sin()
                })
                .collect()
        };
        let mut air = Air::new(&grid, &setup);
        air.spin_up(&grid, &setup, &temperature(0.0));
        let steps = 40;
        let fields: Vec<Vec<f64>> = (0..steps).map(|k| temperature(0.002 * k as f64)).collect();
        let start = Instant::now();
        for t in &fields {
            air.step(&grid, &setup, t);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / steps as f64;
        println!(
            "n = {n}: {ms:.2} ms per step of the air, {:.2} s per year",
            ms * 0.36
        );
    }
}

/// The residual and the iterations of the solve of the damped mode after a
/// spin-up and after steps, on worlds of sea with fast and slow rotation.
#[test]
#[ignore = "manual"]
fn manual_residual_of_the_solve_of_the_damped_mode() {
    let cases: Vec<(&str, World)> = vec![
        ("1 × Ω", world(false, |_| {})),
        ("5 × Ω", world(false, |p| p.rotation.sidereal_day_s /= 5.0)),
        (
            "10 × Ω",
            world(false, |p| p.rotation.sidereal_day_s /= 10.0),
        ),
        (
            "locked, 20 days",
            world(false, |p| {
                let a = p.orbit.semi_major_m;
                let period = p.orbital_period_s();
                p.orbit.semi_major_m = a * (20.0 * 86_400.0 / period).powf(2.0 / 3.0);
                p.lock();
            }),
        ),
        (
            "day of 100 days",
            world(false, |p| p.rotation.sidereal_day_s = 100.0 * 86_164.0),
        ),
        (
            "10 bar",
            world(false, |p| p.atmosphere.surface_pressure_pa = 1.0e6),
        ),
    ];
    for n in sizes(&[32]) {
        for (name, world) in &cases {
            let grid = Grid::new(n);
            let setup = Setup::new(world, &grid, Params::earth());
            let star = [1.0, 0.0, 0.0];
            let temperature = |shift: f64| -> Vec<f64> {
                (0..grid.len())
                    .map(|i| {
                        let (la, lo) = grid.lat_lon(i);
                        if name.starts_with("locked") {
                            260.0 + 30.0 * dot(grid.center(i), star)
                        } else {
                            300.0 - 45.0 * la.sin().powi(2)
                                + 8.0 * la.cos() * (2.0 * lo + shift).sin()
                        }
                    })
                    .collect()
            };
            let mut air = Air::new(&grid, &setup);
            let start = Instant::now();
            air.spin_up(&grid, &setup, &temperature(0.0));
            let spin = (air.residual(), air.iterations());
            let (mut worst, mut most) = (0.0_f64, 0);
            for k in 1..=10 {
                air.step(&grid, &setup, &temperature(0.02 * k as f64));
                worst = worst.max(air.residual());
                most = most.max(air.iterations());
            }
            println!(
                "{name} at {n}: spin-up {:.1e} in {}, steps worst {worst:.1e}, most {most} iterations, {:.2} s",
                spin.0,
                spin.1,
                start.elapsed().as_secs_f64()
            );
        }
    }
}
