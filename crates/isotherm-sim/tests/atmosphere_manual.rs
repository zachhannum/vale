#![allow(clippy::needless_range_loop)]
//! The long runs of the atmosphere: the aquaplanets of Frierson (2006,
//! 2007) and of the APE (Neale and Hoskins 2000), and the tests of PLAN 6.5
//! that need a free atmosphere over a fixed sea. Run them with
//! `cargo test --release -p isotherm-sim --test atmosphere_manual -- --ignored`.
//! The zonal means go to `target/proto/core/aqua/`.

mod atmosphere_support;

use atmosphere_support::*;
use isotherm_sim::atmos::TILES;
use isotherm_sim::daily_mean_insolation;
use isotherm_sim::grid::{cross, dot, normalize};
use isotherm_sim::ops::gradient;

const THREADS: usize = 4;
const N: usize = 32;
/// 1 mm/day of rain in W/m².
const MM_DAY_W: f64 = 2.5e6 / 86_400.0;

/// The checks of a test, with the number and the criterion of each.
struct Checks(Vec<(String, bool, String)>);

impl Checks {
    fn new() -> Checks {
        Checks(Vec::new())
    }

    fn range(&mut self, name: &str, value: f64, lo: f64, hi: f64) {
        self.0.push((
            name.to_string(),
            value >= lo && value <= hi,
            format!("{value:.3} in [{lo:.3}, {hi:.3}]"),
        ));
    }

    fn truth(&mut self, name: &str, ok: bool, note: String) {
        self.0.push((name.to_string(), ok, note));
    }

    fn finish(self) {
        let mut failed = Vec::new();
        for (name, ok, note) in &self.0 {
            eprintln!("{} {name}: {note}", if *ok { "pass" } else { "FAIL" });
            if !ok {
                failed.push(name.clone());
            }
        }
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}

fn frierson_world() -> isotherm_world::World {
    ocean_world(|p| {
        p.atmosphere.surface_pressure_pa = 1.0e5;
        p.gravity = 9.8;
        p.radius_m = 6.376e6;
    })
}

/// The gray aquaplanet of Frierson et al. (2006, 2007): gray radiation with
/// their optical depth, a transparent-to-light surface of albedo 0.38 with
/// 18% of the light absorbed in the air, no clouds, and a slab of
/// 10⁷ J/(m² K).
fn frierson(threads: usize) -> Experiment {
    let mut e = Experiment::new(N, threads, &frierson_world(), |setup, grid| {
        let mut s = sea_surface(
            setup,
            grid,
            |lat, _| 300.0 - 40.0 * lat.sin().powi(2),
            |lat, _| 1360.0 / 4.0 * (1.0 + 1.4 / 4.0 * (1.0 - 3.0 * lat.sin().powi(2))),
        );
        for i in 0..grid.len() {
            let q = s.insolation[2 * i] + s.insolation[2 * i + 1];
            s.insolation[2 * i] = q;
            s.insolation[2 * i + 1] = 0.0;
            let j = i * TILES + 1;
            s.albedo[2 * j] = 0.38;
            s.capacity[j] = 1.0e7;
        }
        s
    });
    e.slab = true;
    let phys = &mut e.atm.phys;
    phys.clouds = false;
    phys.gray_profile = Some(0.1);
    phys.diffusivity = 1.0;
    phys.pressure_exponent = 0.0;
    phys.r_clear = [0.0, 0.0];
    phys.r_cloud = [0.0, 0.0];
    phys.a_clear = [1.0 - (-0.2_f64).exp(), 0.0];
    phys.a_cloud = [0.0, 0.0];
    e.atm.dry_tau = Some(
        (0..e.grid.len())
            .map(|i| 6.0 + (1.5 - 6.0) * e.grid.lat_lon(i).0.sin().powi(2))
            .collect(),
    );
    e
}

/// The maximum of the mass streamfunction over the levels and the bands
/// within `lat` degrees, in 1e9 kg/s.
fn psi_max(acc: &Acc, a: f64, lat: f64) -> f64 {
    let mut best: f64 = 0.0;
    for b in 0..BANDS {
        if band_lat(b).abs() > lat {
            continue;
        }
        let mut psi = 0.0;
        for k in 0..acc.levels {
            psi += acc.vdp[k][b] / acc.n;
            let v = psi * 2.0 * std::f64::consts::PI * a * band_lat(b).to_radians().cos() / 1e9;
            best = best.max(v.abs());
        }
    }
    best
}

fn table(acc: &Acc) {
    let psi = acc.streamfunction(6.371e6, 0.5);
    eprintln!("lat  precip mm/day  u_low  slp hPa  psi500");
    for b in (0..BANDS).step_by(2) {
        eprintln!(
            "{:4.0} {:8.2} {:8.2} {:9.1} {:8.1}",
            band_lat(b),
            acc.precip[b] / acc.n,
            acc.u_low[b] / acc.n,
            acc.slp[b] / acc.n / 100.0,
            psi[b]
        );
    }
}

#[test]
#[ignore = "manual"]
fn manual_frierson_aquaplanet() {
    let t0 = std::time::Instant::now();
    let mut e = frierson(THREADS);
    e.atm.rest_columns(&e.setup, &e.surface, 30.0);
    e.run(200, |_, _| {});
    eprintln!("spin-up {:?}", t0.elapsed());
    let mut worst: f64 = 0.0;
    e.run(360, |e, _| {
        worst = worst.max(e.atm.diagnostics().energy_residual.abs());
    });
    let acc = average(&mut e, 13, 360);
    let sst = {
        let f: Vec<f64> = (0..e.grid.len())
            .map(|i| e.surface.ts[i * TILES + 1])
            .collect();
        zonal(&e.grid, &f, 5.0)
    };
    eprintln!(
        "total {:?}, worst energy residual {worst:.3} W/m²",
        t0.elapsed()
    );
    write_zonal("frierson", &acc, 6.376e6);
    table(&acc);
    let a = 6.376e6;
    let p = |b: usize| acc.precip[b] / acc.n * MM_DAY_W;
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    // Frierson (2007), Table 1 and Fig. 5, control SBM at T42.
    c.range(
        "precipitation at the equator, W/m² (291)",
        p(BANDS / 2),
        233.0,
        349.0,
    );
    let min = (BANDS / 2 + 3..BANDS / 2 + 7)
        .map(p)
        .fold(f64::INFINITY, f64::min);
    c.range("subtropical minimum, W/m² (88 at 20°)", min, 70.0, 106.0);
    c.range(
        "precipitation at 30°, W/m² (100)",
        p(BANDS / 2 + 6),
        80.0,
        120.0,
    );
    let peak = (0..BANDS).max_by(|&x, &y| p(x).total_cmp(&p(y))).unwrap();
    c.range(
        "latitude of the precipitation peak",
        band_lat(peak).abs(),
        0.0,
        5.0,
    );
    let u_min = (BANDS / 2 + 1..BANDS / 2 + 5)
        .map(|b| acc.u_low[b] / acc.n)
        .fold(f64::INFINITY, f64::min);
    c.range(
        "trade wind at the lowest level, m/s (−9.7)",
        u_min,
        -11.6,
        -7.8,
    );
    let westerly = (BANDS / 2 + 7..BANDS / 2 + 11)
        .map(|b| acc.u_low[b] / acc.n)
        .fold(f64::NEG_INFINITY, f64::max);
    c.range(
        "surface westerly maximum, m/s (9.7 in Frierson 2006)",
        westerly,
        5.0,
        13.0,
    );
    let (mut jet, mut jet_lat) = (0.0, 0.0);
    for k in 0..acc.levels {
        for b in BANDS / 2 + 3..BANDS / 2 + 8 {
            let u = acc.u[k][b] / acc.n;
            if u > jet {
                jet = u;
                jet_lat = band_lat(b);
            }
        }
    }
    c.range("subtropical jet, m/s (30 contour at 25°)", jet, 24.0, 45.0);
    c.range("latitude of the jet", jet_lat, 20.0, 32.0);
    c.range(
        "Hadley circulation, 1e9 kg/s (184)",
        psi_max(&acc, a, 30.0),
        147.0,
        221.0,
    );
    c.range(
        "sea surface at the equator, K (303.5 in Fig. 4)",
        sst[BANDS / 2],
        299.0,
        306.0,
    );
    c.range("worst energy residual, W/m²", worst, 0.0, 0.5);
    c.finish();
}

/// The APE experiment with the sea surface of Qobs and the sun of the
/// equinox, with a fixed sea.
fn ape(threads: usize, edit: impl FnOnce(&mut isotherm_world::Planet)) -> Experiment {
    let world = ocean_world(edit);
    Experiment::new(N, threads, &world, |setup, grid| {
        sea_surface(
            setup,
            grid,
            |lat, _| ape_sst(lat),
            |lat, _| daily_mean_insolation(1365.0, lat, 0.0),
        )
    })
}

fn average(e: &mut Experiment, level: usize, steps: usize) -> Acc {
    let mut acc = Acc::new(&e.atm, &e.grid, level);
    e.run(steps, |e, _| {
        let mut a = std::mem::replace(&mut acc, Acc::new(&e.atm, &e.grid, level));
        a.add(&mut e.atm, &e.grid);
        acc = a;
    });
    acc
}

#[test]
#[ignore = "manual"]
fn manual_ape_qobs_and_its_symmetry_trades_and_geostrophy() {
    let t0 = std::time::Instant::now();
    let mut e = ape(THREADS, |_| {});
    e.atm.rest_columns(&e.setup, &e.surface, 30.0);
    e.run(200, |_, _| {});
    let level = Acc::new(&e.atm, &e.grid, 0).level_near(85_000.0);
    // One year: the first half for the symmetry, the last 180 days for the
    // rest.
    let year = average(&mut e, level, 360);
    let half = average(&mut e, level, 180);
    eprintln!("time {:?}", t0.elapsed());
    write_zonal("ape_qobs", &year, 6.371e6);
    table(&year);
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    // Blackburn et al. (2013), section 5 and Fig. 4, 5, 10.
    let global = {
        let (mut s, mut w) = (0.0, 0.0);
        for b in 0..BANDS {
            s += year.precip[b] / year.n * year.weight[b];
            w += year.weight[b];
        }
        s / w
    };
    c.range(
        "global precipitation, mm/day (about 3, spread 20%)",
        global,
        2.6,
        3.6,
    );
    let (mut s, mut w) = (0.0, 0.0);
    for b in 0..BANDS {
        if band_lat(b).abs() <= 20.0 {
            s += year.precip[b] / year.n * year.weight[b];
            w += year.weight[b];
        }
    }
    c.range(
        "precipitation 20°S–20°N, mm/day (4.5 ± 1.2)",
        s / w,
        3.3,
        5.7,
    );
    let peak = (0..BANDS)
        .map(|b| year.precip[b] / year.n)
        .fold(0.0, f64::max);
    c.range("ITCZ maximum, mm/day (10 to 34)", peak, 10.0, 34.0);
    let (mut jet, mut jet_lat) = (0.0, 0.0);
    for k in 0..year.levels {
        for b in 0..BANDS {
            let u = year.u[k][b] / year.n;
            if u > jet {
                jet = u;
                jet_lat = band_lat(b).abs();
            }
        }
    }
    c.range(
        "jet core, m/s (62 in the multi-model mean)",
        jet,
        35.0,
        90.0,
    );
    c.range("jet latitude (30)", jet_lat, 20.0, 45.0);
    let low_max = (0..BANDS)
        .map(|b| half.u_low[b] / half.n)
        .fold(f64::NEG_INFINITY, f64::max);
    c.range("surface westerly maximum, m/s", low_max, 5.0, 25.0);
    // The two hemispheres.
    let (mut du, mut dp): (f64, f64) = (0.0, 0.0);
    for b in 1..BANDS / 2 {
        let m = BANDS - 1 - b;
        du = du.max(((year.u_low[b] - year.u_low[m]) / year.n).abs());
        dp = dp.max(((year.slp[b] - year.slp[m]) / year.n / 100.0).abs());
    }
    c.range("hemispheres: lowest wind, m/s", du, 0.0, 2.0);
    c.range("hemispheres: sea-level pressure, hPa", dp, 0.0, 2.0);
    // Trades, a subtropical high, the ITCZ (the last 180 days).
    let trades = (BANDS / 2 + 1..BANDS / 2 + 4)
        .map(|b| half.u_low[b] / half.n)
        .sum::<f64>()
        / 3.0;
    c.range("easterlies at 5–15°, m/s", trades, -15.0, -1.0);
    let hi = (BANDS / 2 + 2..BANDS - 3)
        .max_by(|&x, &y| half.slp[x].total_cmp(&half.slp[y]))
        .unwrap();
    c.range("pressure maximum, latitude", band_lat(hi), 20.0, 40.0);
    let itcz = (0..BANDS)
        .max_by(|&x, &y| half.precip[x].total_cmp(&half.precip[y]))
        .unwrap();
    c.range(
        "precipitation peak, latitude",
        band_lat(itcz).abs(),
        0.0,
        10.0,
    );
    // The geostrophic wind of the level near 850 hPa at 40–60°.
    let grid = &e.grid;
    let cells = grid.len();
    let phi = half.mean(&half.cell_phi);
    let ps = half.mean(&half.cell_ps);
    let t = half.mean(&half.cell_t);
    let u = half.mean(&half.cell_u);
    let eff: Vec<f64> = phi.clone();
    let mut g_phi = vec![[0.0; 3]; cells];
    gradient(grid, &eff, &mut g_phi);
    let mut g_ps = vec![[0.0; 3]; cells];
    gradient(grid, &ps, &mut g_ps);
    let a = 6.371e6;
    let omega = e.setup.omega;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for i in 0..cells {
        let lat = grid.lat_lon(i).0;
        if lat.to_degrees().abs() < 40.0 || lat.to_degrees().abs() > 60.0 {
            continue;
        }
        let east = normalize(cross([0.0, 0.0, 1.0], grid.center(i)));
        let north = cross(grid.center(i), east);
        let grad_n = dot(g_phi[i], north) + 287.04 * t[i] / ps[i] * dot(g_ps[i], north);
        xs.push(-grad_n / (a * 2.0 * omega * lat.sin()));
        ys.push(u[i]);
    }
    let corr = pearson(&xs, &ys);
    c.range(
        "geostrophic wind of the 850 hPa level against the wind, correlation",
        corr,
        0.9,
        1.0,
    );
    c.finish();
}

fn pearson(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx).powi(2);
        syy += (b - my).powi(2);
    }
    sxy / (sxx * syy).sqrt()
}

/// The APE with clouds for 60 days. A cloud deck through the troposphere
/// once cooled its top layer by 4 to 8 K/day, which made a cold layer near
/// 180 hPa and jets that grew past 100 m/s.
#[test]
#[ignore = "manual"]
fn manual_the_ape_with_clouds_keeps_its_upper_air_and_its_jets() {
    let mut e = ape(THREADS, |_| {});
    e.atm.rest_columns(&e.setup, &e.surface, 30.0);
    let (mut wind, mut t_min): (f64, f64) = (0.0, f64::INFINITY);
    e.run(60, |e, day| {
        if day >= 30 {
            wind = wind.max(e.atm.core.max_wind());
            t_min = e.atm.core.s.t.iter().fold(t_min, |m, &t| m.min(t));
        }
    });
    eprintln!("days 30-60: wind {wind:.1} m/s, coldest air {t_min:.1} K");
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    c.range("highest wind of days 30-60, m/s", wind, 10.0, 75.0);
    c.range("coldest air of days 30-60, K", t_min, 196.0, 250.0);
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_the_hadley_edge_moves_poleward_as_the_rotation_slows() {
    let mut edges = Vec::new();
    for factor in [1.0, 0.25, 1.0 / 16.0] {
        let mut e = ape(THREADS, |p| p.rotation.sidereal_day_s /= factor);
        e.atm.rest_columns(&e.setup, &e.surface, 30.0);
        e.run(150, |_, _| {});
        let acc = average(&mut e, 13, 180);
        let psi = acc.streamfunction(6.371e6, 0.5);
        let edge = hadley_edge(&psi);
        write_zonal(&format!("ape_omega_{factor:.3}"), &acc, 6.371e6);
        eprintln!(
            "rotation {factor}: edge {edge:.1}°, healthy {}",
            e.atm.is_healthy()
        );
        assert!(e.atm.is_healthy());
        edges.push(edge);
    }
    let mut c = Checks::new();
    c.truth(
        "edge moves poleward",
        edges[0] < edges[1] && edges[1] < edges[2],
        format!("{edges:?}"),
    );
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_a_very_slow_rotator_has_one_cell_with_its_high_at_the_pole() {
    let mut e = ape(THREADS, |p| p.rotation.sidereal_day_s = 100.0 * 86_164.0);
    e.atm.rest_columns(&e.setup, &e.surface, 30.0);
    e.run(150, |_, _| {});
    let acc = average(&mut e, 13, 180);
    write_zonal("ape_slow_rotator", &acc, 6.371e6);
    table(&acc);
    let psi = acc.streamfunction(6.371e6, 0.5);
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    let edge = hadley_edge(&psi);
    c.range(
        "edge of the cell, latitude (one cell: beyond 70°)",
        edge,
        70.0,
        90.0,
    );
    let hi = (0..BANDS)
        .max_by(|&x, &y| acc.slp[x].total_cmp(&acc.slp[y]))
        .unwrap();
    c.range("pressure maximum, latitude", band_lat(hi).abs(), 70.0, 90.0);
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_a_locked_world_has_winds_toward_the_point_under_the_star() {
    let world = ocean_world(|p| p.rotation.sidereal_day_s = 20.0 * 86_400.0);
    let mut e = Experiment::new(N, THREADS, &world, |setup, grid| {
        let cos_theta = |lat: f64, lon: f64| (lat.cos() * lon.cos()).max(0.0);
        sea_surface(
            setup,
            grid,
            |lat, lon| 235.0 + 60.0 * cos_theta(lat, lon),
            |lat, lon| 1361.0 * cos_theta(lat, lon),
        )
    });
    e.dt = 4800.0;
    e.atm.rest_columns(&e.setup, &e.surface, 30.0);
    let per_day = (86_400.0 / e.dt) as usize;
    e.run(100 * per_day, |_, _| {});
    let acc = average(&mut e, 15, 60 * per_day);
    let grid = &e.grid;
    let (u, v) = (acc.mean(&acc.cell_u), acc.mean(&acc.cell_v));
    let sub = [1.0, 0.0, 0.0];
    let (mut s, mut w, mut speed) = (0.0, 0.0, 0.0);
    for i in 0..grid.len() {
        let cc = grid.center(i);
        let theta = dot(cc, sub).clamp(-1.0, 1.0).acos().to_degrees();
        if !(20.0..80.0).contains(&theta) {
            continue;
        }
        let east = normalize(cross([0.0, 0.0, 1.0], cc));
        let north = cross(cc, east);
        let d0 = dot(sub, cc);
        let toward = normalize([
            sub[0] - d0 * cc[0],
            sub[1] - d0 * cc[1],
            sub[2] - d0 * cc[2],
        ]);
        s += (u[i] * dot(east, toward) + v[i] * dot(north, toward)) * grid.area(i);
        speed += (u[i] * u[i] + v[i] * v[i]).sqrt() * grid.area(i);
        w += grid.area(i);
    }
    eprintln!(
        "mean wind toward the substellar point at the lowest level {:.2} m/s (speed {:.2})",
        s / w,
        speed / w
    );
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    c.range("wind toward the substellar point, m/s", s / w, 0.2, 50.0);
    c.range("highest wind, m/s", acc.max_wind, 0.0, 150.0);
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_a_tilt_of_90_degrees_stays_bounded_and_the_itcz_follows_the_sun() {
    let world = ocean_world(|p| p.rotation.tilt_deg = 90.0);
    let mut e = Experiment::new(N, THREADS, &world, |setup, grid| {
        let mut s = sea_surface(
            setup,
            grid,
            |_, _| 290.0,
            |lat, _| daily_mean_insolation(1361.0, lat, 0.0),
        );
        for i in 0..grid.len() {
            s.capacity[i * TILES + 1] = 5.0e7;
        }
        s
    });
    e.slab = true;
    e.atm.rest_columns(&e.setup, &e.surface, 20.0);
    let (mut peaks, mut sun) = (Vec::new(), Vec::new());
    let mut worst_wind: f64 = 0.0;
    e.run(720, |e, step| {
        let lambda = std::f64::consts::TAU * (step as f64 + 1.0) / 360.0;
        let dec = lambda.sin().asin();
        for i in 0..e.grid.len() {
            let lat = e.grid.lat_lon(i).0;
            let q = daily_mean_insolation(1361.0, lat, dec);
            e.surface.insolation[2 * i] = q * e.setup.visible;
            e.surface.insolation[2 * i + 1] = q * (1.0 - e.setup.visible);
        }
        let m = e.atm.means();
        let z = zonal(&e.grid, &m.precip, 5.0);
        if step >= 360 {
            let b = (0..z.len())
                .filter(|&b| z[b].is_finite())
                .max_by(|&x, &y| z[x].total_cmp(&z[y]))
                .unwrap();
            peaks.push(band_lat(b));
            sun.push(dec.to_degrees());
        }
        worst_wind = worst_wind.max(e.atm.core.max_wind());
    });
    let corr = pearson(&peaks, &sun);
    eprintln!("peak latitude against the declination: correlation {corr:.2}, wind {worst_wind:.1}");
    let mut c = Checks::new();
    c.truth("healthy", e.atm.is_healthy(), String::new());
    c.range("highest wind, m/s", worst_wind, 0.0, 150.0);
    c.range(
        "correlation of the precipitation peak with the sun",
        corr,
        0.3,
        1.0,
    );
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_a_fast_rotator_and_a_thin_air_over_land_stay_finite() {
    let mut c = Checks::new();
    for (name, rotation, pressure) in [("rotation x4", 4.0, 1.0e5), ("0.1 bar", 1.0, 1.0e4)] {
        let world = land_world(|p| {
            p.rotation.sidereal_day_s /= rotation;
            p.atmosphere.surface_pressure_pa = pressure;
        });
        let mut e = Experiment::new(N, THREADS, &world, |setup, grid| {
            let mut s = sea_surface(
                setup,
                grid,
                |lat, _| ape_sst(lat) + 5.0,
                |lat, _| daily_mean_insolation(1361.0, lat, 0.0),
            );
            for i in 0..grid.len() {
                let (j, w) = (i * TILES, i * TILES + 1);
                s.share[j] = 1.0;
                s.share[w] = 0.0;
                s.ts[j] = s.ts[w];
                s.albedo[2 * j] = 0.25;
                s.albedo[2 * j + 1] = 0.25;
                s.wetness[j] = 0.3;
                s.ln_z0[j] = (0.1_f64).ln();
                s.capacity[j] = 1e14;
            }
            s
        });
        e.atm.rest_columns(&e.setup, &e.surface, 30.0);
        let mut worst: f64 = 0.0;
        e.run(360, |e, _| worst = worst.max(e.atm.core.max_wind()));
        let d = e.atm.diagnostics();
        eprintln!(
            "{name}: wind {worst:.1} m/s, dt {:.0} s, residual {:.2}",
            d.dt, d.energy_residual
        );
        c.truth(
            &format!("{name} healthy"),
            e.atm.is_healthy(),
            String::new(),
        );
        c.range(&format!("{name} highest wind, m/s"), worst, 0.0, 150.0);
    }
    c.finish();
}

#[test]
#[ignore = "manual"]
fn manual_thin_and_thick_air_have_plausible_winds() {
    let mut c = Checks::new();
    for (name, pressure) in [("0.1 bar", 1.0e4), ("10 bar", 1.0e6)] {
        let mut e = ape(THREADS, |p| p.atmosphere.surface_pressure_pa = pressure);
        e.atm.rest_columns(&e.setup, &e.surface, 30.0);
        e.run(100, |_, _| {});
        let acc = average(&mut e, 13, 100);
        write_zonal(&format!("ape_{}", name.replace(' ', "_")), &acc, 6.371e6);
        let (mut s, mut w) = (0.0, 0.0);
        for b in 0..BANDS {
            s += acc.speed10[b] / acc.n * acc.weight[b];
            w += acc.weight[b];
        }
        eprintln!(
            "{name}: mean wind at 10 m {:.2} m/s, residual {:.2}",
            s / w,
            e.atm.diagnostics().energy_residual
        );
        c.truth(
            &format!("{name} healthy"),
            e.atm.is_healthy(),
            String::new(),
        );
        c.range(&format!("{name} wind at 10 m, m/s"), s / w, 1.0, 20.0);
    }
    c.finish();
}

/// The time of a model year of the whole atmosphere, split in dynamics,
/// physics, and the rest, for the aquaplanet with clouds. Run it alone.
#[test]
#[ignore = "manual"]
fn manual_time_per_earth_year() {
    let steps = 30;
    // CASES="16x4,32x8" picks the grids and the thread counts.
    let cases = std::env::var("CASES").unwrap_or_else(|_| "16x4,16x8,32x4,32x8".into());
    for case in cases.split(',') {
        let (n, threads) = case.split_once('x').expect("CASES has NxT");
        let (n, threads): (usize, usize) = (n.parse().unwrap(), threads.parse().unwrap());
        {
            let world = ocean_world(|_| {});
            let mut e = Experiment::new(n, threads, &world, |setup, grid| {
                sea_surface(
                    setup,
                    grid,
                    |lat, _| ape_sst(lat),
                    |lat, _| daily_mean_insolation(1365.0, lat, 0.0),
                )
            });
            e.atm.rest_columns(&e.setup, &e.surface, 10.0);
            e.run(40, |_, _| {});
            e.atm.profile = true;
            let t0 = e.atm.timers.clone();
            let phase0 = e.atm.core.phase_time;
            let start = std::time::Instant::now();
            e.run(steps, |_, _| {});
            let total = start.elapsed().as_secs_f64();
            let t1 = &e.atm.timers;
            let scale = 360.0 / steps as f64;
            let d = e.atm.diagnostics();
            eprintln!(
                "cs{n} threads {threads}: year {:.0} s = dynamics {:.0} + physics {:.0} + rest {:.0}; dt {:.0} s, {} steps per model step",
                total * scale,
                (t1.dynamics - t0.dynamics) * scale,
                (t1.physics - t0.physics) * scale,
                (t1.other - t0.other) * scale,
                d.dt,
                d.substeps
            );
            let names = isotherm_sim::dycore::step::PHASES;
            let parts: Vec<String> = (0..names.len())
                .map(|k| {
                    format!(
                        "{} {:.0}",
                        names[k],
                        (e.atm.core.phase_time[k] - phase0[k]) * scale
                    )
                })
                .collect();
            eprintln!("   core phases (s per year): {}", parts.join(", "));
            let f = |a: f64, b: f64| (a - b) * scale;
            eprintln!(
                "   physics (s per year): radiation {:.0}, convection {:.0}, condensation {:.0}, boundary {:.0}, column rest {:.0}; gather wind {:.0}, scatter {:.0}; means {:.0}, fixer {:.0}",
                f(t1.radiation, t0.radiation),
                f(t1.convection, t0.convection),
                f(t1.condensation, t0.condensation),
                f(t1.boundary, t0.boundary),
                f(t1.column_rest, t0.column_rest),
                f(t1.gather, t0.gather),
                f(t1.scatter, t0.scatter),
                f(t1.means, t0.means),
                f(t1.fixer, t0.fixer)
            );
        }
    }
}
