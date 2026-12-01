//! The baroclinic test of Jablonowski and Williamson (2006): the balanced
//! state stays steady, and the perturbed state grows a wave.

#![allow(clippy::needless_range_loop)]

use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::Mesh;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::{jw_initial, jw_orography};
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::grid::{cross, dot, normalize};

const DAY: f64 = 86400.0;

fn jw_core(n: usize, levels: Levels, threads: usize, perturbed: bool) -> Core {
    let grid = Grid::new(n);
    let params = Params {
        a: 6.371229e6,
        t_ref: 320.0,
        threads,
        ..Params::earth()
    };
    let phis = jw_orography(&Mesh::new(&grid));
    let mut c = Core::new(&grid, levels, params, phis);
    jw_initial(&mut c, perturbed);
    c
}

/// The zonal wind of the cells of level `k`.
fn zonal(c: &Core, k: usize) -> Vec<f64> {
    let v = c.wind(k);
    (0..c.mesh.cells)
        .map(|i| {
            let x = c.mesh.cell_center[i];
            dot(v[i], normalize(cross([0.0, 0.0, 1.0], x)))
        })
        .collect()
}

/// The root mean square difference of the winds of level `k` from a
/// reference, weighted by the area.
fn l2(c: &Core, k: usize, reference: &[Vec<[f64; 3]>]) -> f64 {
    let v = c.wind(k);
    let (mut sum, mut area) = (0.0, 0.0);
    for i in 0..c.mesh.cells {
        let d = [
            v[i][0] - reference[k][i][0],
            v[i][1] - reference[k][i][1],
            v[i][2] - reference[k][i][2],
        ];
        sum += c.mesh.cell_area[i] * dot(d, d);
        area += c.mesh.cell_area[i];
    }
    (sum / area).sqrt()
}

/// The largest difference of the zonal mean of level `k` from its mirror
/// image about the equator.
fn asymmetry(c: &Core, k: usize) -> f64 {
    let u = zonal(c, k);
    let bands = 36;
    let mut sum = vec![0.0; bands];
    let mut count = vec![0.0; bands];
    for i in 0..c.mesh.cells {
        let lat = lat_lon(c.mesh.cell_center[i]).0;
        let b = (((lat / std::f64::consts::PI + 0.5) * bands as f64) as usize).min(bands - 1);
        sum[b] += u[i];
        count[b] += 1.0;
    }
    (0..bands / 2)
        .map(|b| (sum[b] / count[b] - sum[bands - 1 - b] / count[bands - 1 - b]).abs())
        .fold(0.0, f64::max)
}

fn winds(c: &Core) -> Vec<Vec<[f64; 3]>> {
    (0..c.levels()).map(|k| c.wind(k)).collect()
}

#[test]
fn the_balanced_state_of_jw06_stays_steady_for_5_days_at_cs16() {
    let mut c = jw_core(16, Levels::plan(16, 1.0e5), 2, false);
    let start = winds(&c);
    let t0 = c.s.t.clone();
    let dt = 2400.0;
    let steps = (5.0 * DAY / dt) as usize;
    let t = Instant::now();
    for _ in 0..steps {
        c.step(dt);
    }
    let l = c.levels();
    let errors: Vec<f64> = (0..l).map(|k| l2(&c, k, &start)).collect();
    let mid = (0..l)
        .min_by(|&a, &b| {
            let s = |k: usize| (c.vert.terms(k, 1e5).up + 0.5 * c.vert.terms(k, 1e5).dp) / 1e5;
            (s(a) - 0.5).abs().total_cmp(&(s(b) - 0.5).abs())
        })
        .unwrap();
    let worst = errors.iter().cloned().fold(0.0, f64::max);
    let dt_err =
        c.s.t
            .iter()
            .zip(&t0)
            .fold(0.0_f64, |m, (a, b)| m.max((a - b).abs()));
    let asym = asymmetry(&c, mid);
    println!(
        "JW06 steady, cs16, 5 days: l2 of the wind {:.3} m/s at level {mid}, worst level {worst:.3} m/s, max T change {dt_err:.2} K, asymmetry {asym:.3} m/s, {:.1} s",
        errors[mid],
        t.elapsed().as_secs_f64()
    );
    assert!(errors[mid] < 1.0, "{}", errors[mid]);
    assert!(asym < 1.0, "{asym}");
}

/// The largest tendency of the temperature of the balanced state, in K per
/// day, which is 0 for the exact equations.
fn largest_heating(n: usize) -> f64 {
    let mut c = jw_core(n, Levels::plan(16, 1.0e5), 2, false);
    let (_, nt) = c.tendencies();
    nt.iter().fold(0.0, |m: f64, x| m.max(x.abs())) * DAY
}

#[test]
fn the_heating_of_the_balanced_state_shrinks_with_the_cells() {
    let (coarse, fine) = (largest_heating(16), largest_heating(32));
    println!("JW06 balanced state: largest heating {coarse:.3} K/day at cs16, {fine:.3} at cs32");
    assert!(fine < 0.7 * coarse, "{coarse} {fine}");
    assert!(fine < 0.5, "{fine}");
}

fn ps_extremes(c: &Core) -> (f64, f64) {
    let lo = c.s.ps.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = c.s.ps.iter().cloned().fold(0.0, f64::max);
    (lo / 100.0, hi / 100.0)
}

/// Runs the wave and prints the extremes of the surface pressure at days 6
/// to 10.
fn wave(n: usize, levels: Levels, threads: usize, dt: f64) {
    let t = Instant::now();
    let mut c = jw_core(n, levels, threads, true);
    let mut day = 0;
    let steps = (10.0 * DAY / dt).round() as usize;
    for s in 1..=steps {
        c.step(dt);
        let d = (s as f64 * dt / DAY).round() as usize;
        if d > day && (s as f64 * dt / DAY - d as f64).abs() < 0.5 * dt / DAY {
            day = d;
            if day >= 6 {
                let (lo, hi) = ps_extremes(&c);
                println!(
                    "JW06 wave cs{n} L{}: day {day}: ps min {lo:.1} hPa, max {hi:.1} hPa, max wind {:.1}",
                    c.levels(),
                    c.max_wind()
                );
            }
        }
    }
    println!("{:.0} s", t.elapsed().as_secs_f64());
}

#[test]
#[ignore = "manual"]
fn manual_jw06_wave() {
    wave(32, Levels::plan(16, 1.0e5), 8, 1200.0);
    wave(32, Levels::equal_sigma(20, 1.0e5), 8, 1200.0);
    wave(64, Levels::plan(16, 1.0e5), 8, 600.0);
}

#[test]
#[ignore = "manual"]
fn manual_jw06_steady_30_days_at_cs32() {
    let mut c = jw_core(32, Levels::plan(16, 1.0e5), 8, false);
    let start = winds(&c);
    let dt = 1200.0;
    for s in 1..=(30.0 * DAY / dt) as usize {
        c.step(dt);
        if s % 144 == 0 {
            let l = c.levels();
            let worst = (0..l).map(|k| l2(&c, k, &start)).fold(0.0, f64::max);
            println!("day {}: worst level l2 {worst:.3} m/s", s as f64 * dt / DAY);
        }
    }
}
