//! The air model: the flux operator of the damped mode, the solve, the
//! zonal model, and the mode D on the grids.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::grid::{cross, dot, scale, sub};
use isotherm_sim::ops::Stencil;
use isotherm_sim::{Grid, Vector};

/// A smooth field that is not an eigenfunction of the Laplacian.
fn smooth(grid: &Grid) -> Vec<f64> {
    (0..grid.len())
        .map(|i| {
            let [x, y, z] = grid.center(i);
            (2.0 * x + 0.5).sin() * y + z * z * z - 0.3 * x * y * z
        })
        .collect()
}

/// A field that is not smooth, from a fixed generator.
fn random(grid: &Grid) -> Vec<f64> {
    let mut s = 12345_u64;
    (0..grid.len())
        .map(|_| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        })
        .collect()
}

fn coefficients(grid: &Grid) -> (Vec<f64>, Vec<f64>) {
    let a = (0..grid.len())
        .map(|i| 2.0 + grid.center(i)[2] * grid.center(i)[0])
        .collect();
    let b = (0..grid.len())
        .map(|i| 3.0 * grid.center(i)[2] - grid.center(i)[1])
        .collect();
    (a, b)
}

#[test]
fn the_rows_of_the_flux_operator_sum_to_zero() {
    for n in [8, 16] {
        let grid = Grid::new(n);
        let (a, b) = coefficients(&grid);
        let stencil = Stencil::damped(&grid, &a, &b, 1.0);
        let ones = vec![1.0; grid.len()];
        let mut out = vec![0.0; grid.len()];
        stencil.apply(&ones, &mut out);
        let worst = out.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-12, "n {n}: {worst}");
    }
}

#[test]
fn the_flux_operator_conserves_the_sum_of_its_field() {
    for n in [8, 16] {
        let grid = Grid::new(n);
        let (a, b) = coefficients(&grid);
        let stencil = Stencil::damped(&grid, &a, &b, 1.0);
        let q = random(&grid);
        let mut out = vec![0.0; grid.len()];
        stencil.apply(&q, &mut out);
        let sum: f64 = (0..grid.len()).map(|i| grid.area(i) * out[i]).sum();
        let size: f64 = (0..grid.len()).map(|i| grid.area(i) * out[i].abs()).sum();
        assert!(sum.abs() < 1e-12 * size, "n {n}: {}", sum / size);
    }
}

#[test]
fn a_constant_b_gives_no_divergence_of_the_rotated_gradient() {
    for n in [8, 16, 32, 64] {
        let grid = Grid::new(n);
        let ones = vec![1.0; grid.len()];
        let zeros = vec![0.0; grid.len()];
        let q = smooth(&grid);
        let (mut rotated, mut plain) = (vec![0.0; grid.len()], vec![0.0; grid.len()]);
        Stencil::damped(&grid, &zeros, &ones, 1.0).apply(&q, &mut rotated);
        Stencil::damped(&grid, &ones, &zeros, 1.0).apply(&q, &mut plain);
        let size = plain.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        let worst = rotated.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-10 * size, "n {n}: {}", worst / size);
    }
}

/// The gradient of the field of `smooth`, as a tangent vector.
fn smooth_gradient([x, y, z]: Vector) -> Vector {
    let g = [
        2.0 * (2.0 * x + 0.5).cos() * y - 0.3 * y * z,
        (2.0 * x + 0.5).sin() - 0.3 * x * z,
        3.0 * z * z - 0.3 * x * y,
    ];
    sub(g, scale([x, y, z], dot(g, [x, y, z])))
}

#[test]
fn the_b_part_of_a_varying_coefficient_converges_to_the_advective_form() {
    // ∇·(B k×∇q) = (k×∇q)·∇B, with B = z, so ∇B is the tangent part of
    // the unit vector up. The cells on the edge of a face are left out:
    // there, the mean of the cells at a cube corner is first order.
    let mut errors = Vec::new();
    for n in [16, 32, 64] {
        let grid = Grid::new(n);
        let b: Vec<f64> = (0..grid.len()).map(|i| grid.center(i)[2]).collect();
        let zeros = vec![0.0; grid.len()];
        let q = smooth(&grid);
        let mut out = vec![0.0; grid.len()];
        Stencil::damped(&grid, &zeros, &b, 1.0).apply(&q, &mut out);
        let (mut worst, mut size) = (0.0_f64, 0.0_f64);
        for (i, &got) in out.iter().enumerate() {
            let c = grid.center(i);
            let grad_b = sub([0.0, 0.0, 1.0], scale(c, c[2]));
            let exact = dot(cross(c, smooth_gradient(c)), grad_b);
            size = size.max(exact.abs());
            let (_, x, y) = grid.face_xy(i);
            if x.min(y).min(n - 1 - x).min(n - 1 - y) > 0 {
                worst = worst.max((got - exact).abs());
            }
        }
        errors.push(worst / size);
    }
    assert!(
        errors[2] < 0.01 && errors[2] < errors[0] / 8.0,
        "{errors:?}"
    );
}

mod zonal {
    use isotherm_sim::zonal::{BANDS, Planet, STATE_LEN, Zonal, ZonalForcing};
    use std::f64::consts::PI;

    pub const YEAR_STEP_S: f64 = 365.25 * 86_400.0 / 360.0;

    pub fn earth(omega_factor: f64) -> Planet {
        Planet {
            radius_m: 6.371e6,
            omega: 7.292e-5 * omega_factor,
            gravity: 9.80665,
            surface_pressure_pa: 101_325.0,
            gas_constant: 287.053,
            cp: 1004.0,
            lapse: 0.0065,
            reference_temperature_k: 288.15,
            eddy_diffusivity: [0.88e6; 2],
        }
    }

    pub fn lat(k: usize) -> f64 {
        Zonal::band_lat(k)
    }

    pub fn equinox() -> [f64; BANDS] {
        std::array::from_fn(|k| 300.0 - 45.0 * lat(k).sin().powi(2))
    }

    /// Steps `steps` steps of one year/360 each.
    pub fn run(z: &mut Zonal, forcing: impl Fn(usize) -> [f64; BANDS], steps: usize) {
        let land = [0.0; BANDS];
        for step in 0..steps {
            let t = forcing(step);
            z.step(
                &ZonalForcing {
                    temperature_k: &t,
                    land: &land,
                },
                YEAR_STEP_S,
            );
        }
    }

    /// The latitude of the first local maximum of `x` poleward of `from`
    /// degrees in the northern hemisphere, or the largest value if the
    /// values only rise.
    pub fn first_high(x: &[f64; BANDS], from: f64) -> f64 {
        for k in BANDS / 2 + 1..BANDS - 1 {
            if lat(k).to_degrees() > from && x[k] > x[k - 1] && x[k] >= x[k + 1] {
                return lat(k).to_degrees();
            }
        }
        f64::NAN
    }

    /// The latitude where `u2` changes sign poleward of the trades, in
    /// degrees, in the northern hemisphere.
    pub fn sign_change(u2: &[f64; BANDS]) -> f64 {
        for k in BANDS / 2..BANDS - 1 {
            if u2[k] < 0.0 && u2[k + 1] >= 0.0 {
                let w = u2[k] / (u2[k] - u2[k + 1]);
                return (lat(k) + w * (lat(k + 1) - lat(k))).to_degrees();
            }
        }
        f64::NAN
    }

    #[test]
    fn a_uniform_temperature_gives_no_circulation() {
        let mut z = Zonal::new(&earth(1.0));
        run(&mut z, |_| [288.0; BANDS], 30);
        let o = z.output();
        for x in [&o.u1, &o.u2, &o.v2, &o.slp_pa, &o.wstar] {
            assert!(x.iter().all(|v| v.abs() < 1e-9), "{:?}", &x[..3]);
        }
    }

    #[test]
    fn the_state_and_the_outputs_keep_the_planet_symmetric_at_the_equinox() {
        let mut z = Zonal::new(&earth(1.0));
        run(&mut z, |_| equinox(), 360);
        let o = z.output();
        for k in 0..BANDS / 2 {
            let m = BANDS - 1 - k;
            assert!((o.u2[k] - o.u2[m]).abs() < 1e-10, "{k}");
            assert!((o.u1[k] - o.u1[m]).abs() < 1e-10, "{k}");
            assert!((o.slp_pa[k] - o.slp_pa[m]).abs() < 1e-8, "{k}");
            assert!((o.v2[k] + o.v2[m]).abs() < 1e-10, "{k}");
        }
    }

    #[test]
    fn the_earth_at_the_equinox_has_trades_a_subtropical_high_and_an_itcz() {
        let mut z = Zonal::new(&earth(1.0));
        run(&mut z, |_| equinox(), 360);
        let o = z.output();
        for k in 0..BANDS {
            if lat(k).abs() < 15f64.to_radians() {
                assert!(o.u2[k] < 0.0, "{}: {}", lat(k).to_degrees(), o.u2[k]);
            }
        }
        let high = first_high(&o.slp_pa, 10.0);
        let u1 = o.u1.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        println!(
            "high {high}, max |u1| {u1}, sign change {}",
            sign_change(&o.u2)
        );
        assert!((25.0..=40.0).contains(&high), "{high}");
        assert!(u1 < 80.0, "{u1}");
        assert!(o.convergence[BANDS / 2] > 0.0 && o.convergence[BANDS / 2 - 1] > 0.0);
    }

    #[test]
    fn the_hadley_edge_moves_poleward_as_the_rotation_slows() {
        let edges: Vec<f64> = [4.0, 1.0, 0.25]
            .iter()
            .map(|&f| {
                let mut z = Zonal::new(&earth(f));
                run(&mut z, |_| equinox(), 360);
                sign_change(&z.output().u2)
            })
            .collect();
        println!("sign changes {edges:?}");
        assert!(
            edges[1] >= edges[0] + 3.0 && edges[2] >= edges[1] + 3.0,
            "{edges:?}"
        );
    }

    #[test]
    fn a_very_slow_rotator_has_one_cell_with_its_high_at_the_pole() {
        let mut z = Zonal::new(&earth(0.01));
        run(&mut z, |_| equinox(), 360);
        let o = z.output();
        let high = (BANDS / 2..BANDS)
            .map(|k| (o.slp_pa[k], lat(k).to_degrees()))
            .fold((f64::MIN, 0.0), |m, x| if x.0 > m.0 { x } else { m })
            .1;
        println!("high at {high}, w* at the equator {}", o.wstar[BANDS / 2]);
        assert!(o.wstar[BANDS / 2] > 0.0);
        assert!(high > 60.0, "{high}");
    }

    #[test]
    fn seasonal_and_tilted_forcing_stay_bounded_and_move_the_itcz() {
        for (amplitude, tilt, years) in [(18.0, 0.0, 3), (45.0, 1.0, 3)] {
            let mut z = Zonal::new(&earth(1.0));
            let forcing = |step: usize, phase: f64| -> [f64; BANDS] {
                let s = (2.0 * PI * step as f64 / 360.0 + phase).sin();
                std::array::from_fn(|k| {
                    let sn = lat(k).sin();
                    if tilt > 0.0 {
                        275.0 + amplitude * sn * s - 10.0 * sn * sn
                    } else {
                        300.0 - 45.0 * sn * sn + amplitude * sn * s
                    }
                })
            };
            let mut itcz = Vec::new();
            for step in 0..360 * years {
                run(&mut z, |_| forcing(step, 0.0), 1);
                if step >= 360 * (years - 1) && step % 90 == 0 {
                    let o = z.output();
                    let k = (0..BANDS)
                        .max_by(|&a, &b| o.convergence[a].total_cmp(&o.convergence[b]))
                        .unwrap();
                    itcz.push(lat(k).to_degrees());
                    let fastest =
                        o.u1.iter()
                            .chain(&o.u2)
                            .fold(0.0_f64, |m, x| m.max(x.abs()));
                    assert!(fastest < 100.0, "{fastest}");
                }
            }
            assert!(z.is_healthy());
            let moved = itcz.iter().cloned().fold(f64::MIN, f64::max)
                - itcz.iter().cloned().fold(f64::MAX, f64::min);
            println!("itcz {itcz:?}");
            assert!(moved >= 8.0, "{itcz:?}");
        }
    }

    #[test]
    fn the_sub_steps_follow_the_courant_limit() {
        let z = Zonal::new(&earth(1.0));
        // 0.45 Δy / (c + 20 m/s) for a slow wind, with c = sqrt(g' H / 4) and
        // g' = g H / (θ0 s).
        let dy = 6.371e6 * PI / BANDS as f64;
        let theta0 = 300.0 - 45.0 / 3.0;
        let g_prime: f64 = 9.80665 * 10_000.0 / (theta0 * 140.0);
        let longest = 0.45 * dy / ((g_prime * 10_000.0 / 4.0).sqrt() + 20.0);
        let expected = (YEAR_STEP_S / longest).ceil() as usize;
        let t = equinox();
        let land = [0.0; BANDS];
        let mut z = z;
        z.step(
            &ZonalForcing {
                temperature_k: &t,
                land: &land,
            },
            YEAR_STEP_S,
        );
        println!("sub-steps {}, formula {expected}", z.substeps(YEAR_STEP_S));
        assert!(z.substeps(YEAR_STEP_S).abs_diff(expected) <= 2);
    }

    /// Runs a year of the equinox over land or sea, and returns whether
    /// the state stays finite and the fastest wind.
    fn finite_year(planet: &Planet, land: f64) -> (bool, f64) {
        let mut z = Zonal::new(planet);
        let t = equinox();
        let land = [land; BANDS];
        let f = ZonalForcing {
            temperature_k: &t,
            land: &land,
        };
        for _ in 0..360 {
            z.step(&f, YEAR_STEP_S);
            if !z.is_healthy() {
                return (false, f64::NAN);
            }
        }
        let o = z.output();
        let fastest =
            o.u1.iter()
                .chain(&o.u2)
                .fold(0.0_f64, |m, u| m.max(u.abs()));
        (true, fastest)
    }

    #[test]
    fn a_fast_rotator_and_a_thin_air_over_land_stay_finite() {
        for factor in [15.0, 30.0] {
            let (finite, fastest) = finite_year(&earth(factor), 0.0);
            println!("{factor} × Ω: fastest {fastest:.1} m/s");
            assert!(finite && fastest < 150.0, "{factor}: {fastest}");
        }
        let thin = Planet {
            surface_pressure_pa: 300.0,
            ..earth(1.0)
        };
        let (finite, fastest) = finite_year(&thin, 1.0);
        println!("300 Pa over land: fastest {fastest:.1} m/s");
        assert!(finite && fastest < 150.0, "{fastest}");
    }

    #[test]
    fn thin_and_thick_air_have_plausible_winds() {
        for pressure in [600.0, 1.0e6] {
            let planet = Planet {
                surface_pressure_pa: pressure,
                ..earth(1.0)
            };
            let mut z = Zonal::new(&planet);
            run(&mut z, |_| equinox(), 360);
            assert!(z.is_healthy());
            let o = z.output();
            let surface = o.u2.iter().fold(0.0_f64, |m, u| m.max(u.abs()));
            let upper = o.u1.iter().fold(0.0_f64, |m, u| m.max(u.abs()));
            println!("{pressure} Pa: fastest u2 {surface:.1} m/s, u1 {upper:.1} m/s");

            assert!((1.0..40.0).contains(&surface), "{pressure}: {surface}");
            assert!(upper < 120.0, "{pressure}: {upper}");
        }
    }

    #[test]
    fn the_state_has_one_attractor() {
        let forcing = equinox();
        let land = [0.0; BANDS];
        let f = ZonalForcing {
            temperature_k: &forcing,
            land: &land,
        };
        let mut a = Zonal::new(&earth(1.0));
        let mut b = Zonal::new(&earth(1.0));
        let mut state = b.state();
        for k in 0..BANDS {
            state[BANDS + k] = 5.0 * (3.0 * lat(k)).sin();
        }
        b.set_state(&state).unwrap();
        // The upper layer has no drag, so a difference decays in about a
        // year.
        for _ in 0..720 {
            a.step(&f, 86_400.0);
            b.step(&f, 86_400.0);
        }
        let (oa, ob) = (a.output(), b.output());
        for k in 0..BANDS {
            let (du, dp) = (
                (oa.u2[k] - ob.u2[k]).abs(),
                (oa.slp_pa[k] - ob.slp_pa[k]).abs(),
            );
            assert!(du < 1e-3 && dp < 1e-2, "{k}: {du} {dp}");
        }
    }

    /// The zonal means of the Earth by month and band: the share of land
    /// and the sea-level temperature, in K. `ISOTHERM_ZONAL_FORCING` names
    /// the folder of `obs_zonal.txt` and `obs_tfit.txt`.
    fn earth_forcing() -> Option<(Vec<[f64; BANDS]>, [f64; BANDS])> {
        let dir = std::env::var("ISOTHERM_ZONAL_FORCING").ok()?;
        let read = |name: &str| std::fs::read_to_string(format!("{dir}/{name}")).ok();
        let (zonal, fit) = (read("obs_zonal.txt")?, read("obs_tfit.txt")?);
        let mut land = [0.0; BANDS];
        for line in zonal.lines().filter(|l| !l.starts_with('#')) {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|x| x.parse().unwrap())
                .collect();
            land[v[0] as usize] += v[3] / 12.0;
        }
        let mut t = vec![[0.0; BANDS]; 12];
        for line in fit.lines() {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|x| x.parse().unwrap())
                .collect();
            t[v[1] as usize][v[0] as usize] = 273.15 + v[2];
        }
        Some((t, land))
    }

    /// Prints the yearly means of the fifth year of the Earth forcing, for
    /// a comparison with the prototype of the zonal model.
    #[test]
    #[ignore = "manual"]
    fn manual_zonal_means_of_the_earth_forcing() {
        let Some((months, land)) = earth_forcing() else {
            println!("Set ISOTHERM_ZONAL_FORCING.");
            return;
        };
        let mut planet = earth(1.0);
        let d: f64 = std::env::var("ISOTHERM_EDDY")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(2.0e6);
        planet.eddy_diffusivity = [d; 2];
        let mut z = Zonal::new(&planet);
        let years = 5;
        let mut mean = [[0.0; 4]; BANDS];
        for day in 0..360 * years {
            let x = (day as f64 - 15.0).rem_euclid(360.0) / 30.0;
            let (m0, w) = (x.floor() as usize % 12, x - x.floor());
            let t: [f64; BANDS] =
                std::array::from_fn(|k| (1.0 - w) * months[m0][k] + w * months[(m0 + 1) % 12][k]);
            let f = ZonalForcing {
                temperature_k: &t,
                land: &land,
            };
            z.step(&f, 86_400.0);
            if day >= 360 * (years - 1) {
                let o = z.output();
                for k in 0..BANDS {
                    let v = [o.u2[k], o.v2[k], o.slp_pa[k] / 100.0, o.u1[k]];
                    for i in 0..4 {
                        mean[k][i] += v[i] / 360.0;
                    }
                }
            }
        }
        println!("  lat     u2     v2    slp     u1");
        for k in (0..BANDS).step_by(3) {
            let m = mean[k];
            println!(
                "{:5.0} {:6.2} {:6.2} {:6.1} {:6.1}",
                lat(k).to_degrees(),
                m[0],
                m[1],
                m[2],
                m[3]
            );
        }
    }

    #[test]
    fn a_restored_state_gives_the_same_next_step() {
        let forcing = equinox();
        let land = [0.0; BANDS];
        let f = ZonalForcing {
            temperature_k: &forcing,
            land: &land,
        };
        let mut a = Zonal::new(&earth(1.0));
        for _ in 0..20 {
            a.step(&f, YEAR_STEP_S);
        }
        let mut b = Zonal::new(&earth(1.0));
        let state = a.state();
        assert_eq!(state.len(), STATE_LEN);
        b.set_state(&state).unwrap();
        a.step(&f, YEAR_STEP_S);
        b.step(&f, YEAR_STEP_S);
        assert_eq!(a.state(), b.state());
        assert!(b.set_state(&state[1..]).is_err());
    }
}

mod mode {
    use std::f64::consts::{PI, TAU};

    use isotherm_sim::air::{Air, Bands, TOLERANCE};
    use isotherm_sim::grid::dot;
    use isotherm_sim::zonal::BANDS;
    use isotherm_sim::{Grid, Ops, Params, Setup};
    use isotherm_world::{Planet, World};

    /// A world of sea, as a `Setup` that the test can edit.
    pub fn setup(n: usize, edit: impl FnOnce(&mut Setup)) -> (Grid, Setup) {
        let mut world = World::flat("Ocean", Planet::earth(), 16);
        world.terrain.sea_level_m = 100.0;
        let grid = Grid::new(n);
        let mut setup = Setup::new(&world, &grid, Params::earth());
        edit(&mut setup);
        (grid, setup)
    }

    /// The temperature at sea level that has `anomaly(lat, lon)` K, in
    /// degrees, over a zonal mean of the Earth.
    pub fn temperature(grid: &Grid, anomaly: impl Fn(f64, f64) -> f64) -> Vec<f64> {
        (0..grid.len())
            .map(|i| {
                let (lat, lon) = grid.lat_lon(i);
                let base = 300.0 - 45.0 * lat.sin().powi(2);
                base + anomaly(lat.to_degrees(), lon.to_degrees())
            })
            .collect()
    }

    pub fn air(grid: &Grid, setup: &Setup, t: &[f64]) -> Air {
        let mut air = Air::new(grid, setup);
        air.spin_up(grid, setup, t);
        air
    }

    pub fn lon_distance(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    fn waves(lat: f64, lon: f64) -> f64 {
        8.0 * lat.to_radians().cos().powi(2) * (2.0 * lon.to_radians()).sin()
            + 5.0 * lat.to_radians().cos() * lon.to_radians().cos()
    }

    #[test]
    fn the_solve_meets_its_residual_after_a_spin_up_and_after_a_step() {
        for n in [16, 32] {
            for omega in [1.0, 0.01, 5.0, 10.0] {
                let (grid, setup) = setup(n, |s| s.omega *= omega);
                let t = temperature(&grid, waves);
                let mut air = air(&grid, &setup, &t);
                let first = air.residual();
                // The forcing of the next step is the one of the step before,
                // moved by the change of a day.
                let t2 = temperature(&grid, |la, lo| waves(la, lo + 0.5));
                air.step(&grid, &setup, &t2);
                println!("n {n} omega {omega}: {first:e} {:e}", air.residual());
                assert!(first < TOLERANCE, "n {n} omega {omega}: {first}");
                assert!(
                    air.residual() < TOLERANCE,
                    "n {n} omega {omega}: {}",
                    air.residual()
                );
            }
        }
    }

    #[test]
    fn the_mode_has_no_zonal_mean() {
        let (grid, setup) = setup(32, |_| {});
        let t = temperature(&grid, waves);
        let air = air(&grid, &setup, &t);
        let grid_d = air.dynamics_grid();
        let bands = Bands::with_count(grid_d, 64);
        let means = bands.raw_means(grid_d.areas(), air.eta());
        let size = air.eta().iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(size > 1.0, "{size}");
        let worst = means.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        assert!(worst < 1e-12 * size, "{worst} {size}");
    }

    #[test]
    fn a_warm_patch_on_the_equator_gives_the_response_of_gill() {
        let (grid, setup) = setup(32, |_| {});
        let t = temperature(&grid, |la, lo| {
            5.0 * (-(la / 10.0).powi(2) - (lo / 20.0).powi(2)).exp()
        });
        let air = air(&grid, &setup, &t);
        let grid_d = air.dynamics_grid();
        let (wind, pressure) = air.mode_fields();
        let at = |lat: f64, lon: f64| {
            (0..grid_d.len())
                .min_by(|&a, &b| {
                    let d = |i: usize| {
                        let (la, lo) = grid_d.lat_lon(i);
                        (la.to_degrees() - lat).powi(2) + lon_distance(lo.to_degrees(), lon).powi(2)
                    };
                    d(a).total_cmp(&d(b))
                })
                .unwrap()
        };
        let low = (0..grid_d.len())
            .min_by(|&a, &b| pressure[a].total_cmp(&pressure[b]))
            .unwrap();
        let (la, lo) = grid_d.lat_lon(low);
        println!(
            "lowest pressure at {:.1} {:.1}",
            la.to_degrees(),
            lo.to_degrees()
        );
        // Within one and a half e-foldings of the patch.
        assert!(la.to_degrees().abs() < 15.0 && lo.to_degrees().abs() < 30.0);
        let u = |lat: f64, lon: f64| {
            let i = at(lat, lon);
            dot(
                wind[i],
                isotherm_sim::circulation::east_north(grid_d.center(i)).0,
            )
        };
        let (east_of, west_of) = (u(0.0, 40.0), u(0.0, -40.0));
        println!("u east of the patch {east_of}, west of it {west_of}");
        assert!(east_of < 0.0 && west_of > 0.0);
        for lat in [15.0, -15.0] {
            let (off, on) = (pressure[at(lat, -40.0)], pressure[at(0.0, -40.0)]);
            println!("pressure at {lat} {off}, at the equator {on}");
            assert!(off < on, "{lat}: {off} {on}");
        }
    }

    /// The speeds of the wind of a world with a half-sphere of land from
    /// the longitude 0° to 180°, which is warmer by 10 K than the sea at the
    /// equator: the largest speed, the largest speed of the coast within 5°
    /// of the equator, and the mean speed of the open sea there.
    fn coast(n: usize) -> [f64; 3] {
        let land = |i: usize, grid: &Grid| grid.lat_lon(i).1 > 0.0;
        let (grid, setup) = setup(n, |s| {
            let grid = Grid::new(n);
            s.land = (0..grid.len()).map(|i| land(i, &grid)).collect();
        });
        let t = temperature(&grid, |la, lo| {
            10.0 * la.to_radians().cos() * if lo > 0.0 { 1.0 } else { -1.0 }
        });
        let mut air = air(&grid, &setup, &t);
        for _ in 0..3 {
            air.step(&grid, &setup, &t);
        }
        let speed = |i: usize| dot(air.wind()[i], air.wind()[i]).sqrt();
        let (mut largest, mut coastal, mut open) = (0.0_f64, 0.0_f64, (0.0, 0.0));
        for i in 0..grid.len() {
            let (la, lo) = grid.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees());
            largest = largest.max(speed(i));
            if la.abs() < 5.0 {
                let from_coast = lon_distance(lo, 0.0).min(lon_distance(lo, 180.0));
                if from_coast < 5.0 {
                    coastal = coastal.max(speed(i));
                } else if lo < 0.0 && from_coast > 20.0 {
                    open.0 += speed(i) * grid.area(i);
                    open.1 += grid.area(i);
                }
            }
        }
        [largest, coastal, open.0 / open.1]
    }

    #[test]
    fn a_coast_gives_no_wind_that_grows_with_the_grid() {
        let speeds: Vec<[f64; 3]> = [32, 64, 128, 256].iter().map(|&n| coast(n)).collect();
        println!("largest, coastal, open sea: {speeds:?}");
        for (s, limit) in speeds.iter().zip([16.5, 16.0, 16.0, 16.0]) {
            // The plan gives 15 m/s. The trades of the zonal model add about
            // 1 m/s at the coast.
            assert!(s[0] < limit, "{speeds:?}");
            assert!(s[1] < 3.0 * s[2], "{speeds:?}");
        }
        assert!(
            (speeds[3][0] / speeds[1][0] - 1.0).abs() < 0.1,
            "{speeds:?}"
        );
    }

    /// The mean of the pressure of the mode over the cells of a patch.
    fn patch_pressure(anomaly: f64) -> f64 {
        let (grid, setup) = setup(32, |_| {});
        let t = temperature(&grid, |la, lo| {
            if (20.0..40.0).contains(&la) && (70.0..110.0).contains(&lo) {
                anomaly
            } else {
                0.0
            }
        });
        let air = air(&grid, &setup, &t);
        let grid_d = air.dynamics_grid();
        let (_, pressure) = air.mode_fields();
        let (mut sum, mut weight) = (0.0, 0.0);
        for i in 0..grid_d.len() {
            let (la, lo) = grid_d.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees());
            if (22.0..38.0).contains(&la) && (72.0..108.0).contains(&lo) {
                sum += pressure[i] * grid_d.area(i);
                weight += grid_d.area(i);
            }
        }
        sum / weight
    }

    #[test]
    fn the_pressure_of_the_mode_gives_its_wind_in_the_middle_latitudes() {
        use isotherm_sim::grid::{cross, scale};
        use isotherm_sim::ops::{gradient, tangent_part};
        let (grid, setup) = setup(32, |_| {});
        let t = temperature(&grid, waves);
        let air = air(&grid, &setup, &t);
        let g = air.dynamics_grid();
        let (wind, pressure) = air.mode_fields();
        let mut grad = vec![[0.0; 3]; g.len()];
        gradient(g, pressure, &mut grad);
        let density = air.density();
        let (mut num, mut den) = (0.0, 0.0);
        for i in 0..g.len() {
            let c = g.center(i);
            if !(35.0..60.0).contains(&c[2].asin().to_degrees().abs()) {
                continue;
            }
            let f = 2.0 * setup.omega * c[2];
            let gp = scale(tangent_part(grad[i], c), 1.0 / setup.radius_m);
            let geostrophic = scale(cross(c, gp), 1.0 / (density * f));
            let w = scale(wind[i], 1.0 / isotherm_sim::air::SURFACE_FACTOR);
            num += dot(geostrophic, w);
            den += dot(w, w);
        }
        println!(
            "geostrophic wind of the pressure over the wind: {}",
            num / den
        );
        assert!((num / den - 1.0).abs() < 0.15, "{}", num / den);
    }

    #[test]
    fn a_warm_land_patch_has_a_low_and_a_cold_one_has_a_high() {
        let (warm, cold) = (patch_pressure(10.0), patch_pressure(-10.0));
        println!("warm {warm}, cold {cold}");
        assert!(warm < 0.0 && cold > 0.0);
    }

    #[test]
    fn a_tidally_locked_world_has_winds_toward_the_point_under_the_star() {
        let (grid, setup) = setup(32, |s| s.omega = TAU / (20.0 * 86_400.0));
        let star = [1.0, 0.0, 0.0];
        let t: Vec<f64> = (0..grid.len())
            .map(|i| 260.0 + 30.0 * dot(grid.center(i), star))
            .collect();
        let air = air(&grid, &setup, &t);
        let (mut toward, mut total) = (0, 0);
        for i in 0..grid.len() {
            let c = grid.center(i);
            let angle = dot(c, star).clamp(-1.0, 1.0).acos();
            if !(0.3..PI - 0.3).contains(&angle) {
                continue;
            }
            total += 1;
            if dot(air.wind()[i], isotherm_sim::ops::tangent_part(star, c)) > 0.0 {
                toward += 1;
            }
        }
        let mut divergence = vec![0.0; grid.len()];
        Ops::new(&grid).divergence(air.wind(), &mut divergence);
        let point = (0..grid.len())
            .max_by(|&a, &b| dot(grid.center(a), star).total_cmp(&dot(grid.center(b), star)))
            .unwrap();
        println!("{toward} of {total}, divergence {:e}", divergence[point]);
        assert!(toward * 10 >= total * 9, "{toward} of {total}");
        assert!(divergence[point] < 0.0);
    }

    #[test]
    fn at_the_size_of_the_mode_the_model_takes_its_values() {
        let (grid, setup) = setup(32, |_| {});
        let t = temperature(&grid, waves);
        let air = air(&grid, &setup, &t);
        let bands = Bands::new(&grid);
        let (wind, pressure) = air.mode_fields();
        let zonal = air.zonal();
        for i in 0..grid.len() {
            let p = air.pressure()[i]
                - setup.atmosphere.surface_pressure_pa
                - bands.value(i, &zonal.slp_pa);
            assert!((p - pressure[i]).abs() < 1e-9, "{i}");
            let (east, north) = isotherm_sim::circulation::east_north(grid.center(i));
            let u = dot(air.wind()[i], east) - 0.8 * bands.value(i, &zonal.u2) - dot(wind[i], east);
            let v =
                dot(air.wind()[i], north) - bands.value(i, &zonal.v_surface) - dot(wind[i], north);
            assert!(u.abs() < 1e-9 && v.abs() < 1e-9, "{i}");
        }
        assert_eq!(BANDS, 90);
    }
}

mod heat {
    use isotherm_sim::grid::{cross, scale};
    use isotherm_sim::heat::Heat;
    use isotherm_sim::{Air, Grid, Vector};

    const RADIUS: f64 = 6.371e6;
    const DAY: f64 = 86_400.0;
    const CAPACITY: f64 = 1.0e7;

    /// Runs the advection of `t` for `days` steps of one day, with the wind
    /// `wind(i)`.
    fn run(grid: &Grid, air: &Air, days: usize, wind: impl Fn(usize) -> Vector, t: &mut [f64]) {
        let mut heat = Heat::new(grid);
        for _ in 0..days {
            heat.prepare(grid, RADIUS, DAY, &wind, |_| 1.0);
            heat.advect(grid, air, DAY, |_| CAPACITY, t);
        }
    }

    fn energy(grid: &Grid, t: &[f64]) -> f64 {
        (0..grid.len())
            .map(|i| grid.area(i) * CAPACITY * t[i])
            .sum()
    }

    #[test]
    fn a_uniform_rotation_carries_an_anomaly_at_the_speed_of_the_wind_and_keeps_the_heat() {
        let (grid, setup) = super::mode::setup(32, |_| {});
        let air = Air::new(&grid, &setup);
        let anomaly = |lat: f64, lon: f64| {
            let d2 = (lat - 30.0).powi(2) + super::mode::lon_distance(lon, 0.0).powi(2);
            5.0 * (-d2 / (2.0 * 12.0f64.powi(2))).exp()
        };
        let mut t: Vec<f64> = (0..grid.len())
            .map(|i| {
                let (lat, lon) = grid.lat_lon(i);
                280.0 + anomaly(lat.to_degrees(), lon.to_degrees())
            })
            .collect();
        let before = energy(&grid, &t);
        // 10 m/s at the equator, to the east.
        let wind = |i: usize| scale(cross([0.0, 0.0, 1.0], grid.center(i)), 10.0);
        let days = 5;
        run(&grid, &air, days, wind, &mut t);
        let after = energy(&grid, &t);
        assert!(
            ((after - before) / before).abs() < 1e-12,
            "{before} {after}"
        );
        // The centroid of the anomaly, by the mean of its unit vectors.
        let (mut x, mut y) = (0.0, 0.0);
        for i in 0..grid.len() {
            let lon = grid.lat_lon(i).1;
            let w = grid.area(i) * (t[i] - 280.0);
            x += w * lon.cos();
            y += w * lon.sin();
        }
        let moved = y.atan2(x).to_degrees();
        let expected = (10.0 * days as f64 * DAY / RADIUS).to_degrees();
        assert!((moved - expected).abs() < 2.0, "{moved} {expected}");
        let peak = t.iter().cloned().fold(f64::MIN, f64::max) - 280.0;
        assert!(peak > 2.0 && peak < 5.1, "{peak}");
    }

    #[test]
    fn the_advection_does_not_change_the_zonal_mean() {
        let (grid, setup) = super::mode::setup(32, |_| {});
        let air = Air::new(&grid, &setup);
        let mut t = super::mode::temperature(&grid, |_, _| 0.0);
        let start = t.clone();
        // A wind to the north, 5 m/s at the equator.
        let wind = |i: usize| {
            let c = grid.center(i);
            let east = scale(cross([0.0, 0.0, 1.0], c), 1.0);
            scale(cross(c, east), 5.0)
        };
        run(&grid, &air, 1, wind, &mut t);
        let worst = t
            .iter()
            .zip(&start)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(worst < 0.05, "{worst}");
    }
}
