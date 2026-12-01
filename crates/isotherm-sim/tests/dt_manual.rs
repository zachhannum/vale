//! The stability of the core with the forcing of Held and Suarez at cs32 with
//! 16 levels for steps of 1200 to 3000 s over 300 days: the largest wind,
//! the largest zonal mean wind over the last 100 days, and the step that the
//! rule of the plan gives for that wind. Run with
//! `cargo test --release -p isotherm-sim --test dt_manual -- --ignored --nocapture`.
//! `DT` holds a comma list of steps, `THREADS` the threads.

#![allow(clippy::needless_range_loop)]

use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::HeldSuarez;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::grid::{cross, dot, normalize};

const DAY: f64 = 86400.0;
const BANDS: usize = 45;

/// The step of the plan for a wind `u`, on the Earth at cs32.
fn rule(u: f64) -> f64 {
    let dx = 226.0e3;
    (0.43 * dx / u).min(0.6 / (2.0_f64.sqrt() * u / dx + 2.0 * 7.292e-5))
}

fn run(dt: f64, threads: usize) {
    let grid = Grid::new(32);
    let params = Params {
        threads,
        t_ref: 330.0,
        ..Params::earth()
    };
    let mut core = Core::new(
        &grid,
        Levels::plan(16, 1.0e5),
        params,
        vec![0.0; grid.len()],
    );
    let hs = HeldSuarez::new();
    let amp: f64 = std::env::var("AMP")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(0.5);
    let (nc, l) = (core.mesh.cells, core.levels());
    for k in 0..l {
        for i in 0..nc {
            let (lat, lon) = lat_lon(core.mesh.cell_center[i]);
            let t = core.vert.terms(k, 1e5);
            core.s.t[k * nc + i] =
                hs.equilibrium(lat, t.up + 0.5 * t.dp) + amp * (4.0 * lon).sin() * lat.cos();
        }
    }
    let east: Vec<_> = (0..nc)
        .map(|i| normalize(cross([0.0, 0.0, 1.0], core.mesh.cell_center[i])))
        .collect();
    let band: Vec<usize> = (0..nc)
        .map(|i| {
            let lat = lat_lon(core.mesh.cell_center[i]).0;
            (((lat / std::f64::consts::PI + 0.5) * BANDS as f64) as usize).min(BANDS - 1)
        })
        .collect();
    let mut count = vec![0.0; BANDS];
    for &b in &band {
        count[b] += 1.0;
    }
    let mut mean = vec![vec![0.0; BANDS]; l];
    let mut samples = 0.0;
    let (mut peak, mut peak_day, mut iterations) = (0.0_f64, 0.0, 0);
    let steps = (300.0 * DAY / dt) as usize;
    let t0 = Instant::now();
    let mut verdict = "stable".to_string();
    for s in 0..steps {
        core.step(dt);
        hs.apply(&mut core, dt);
        iterations = iterations.max(core.iterations);
        let day = (s + 1) as f64 * dt / DAY;
        if s % (6.0 * 3600.0 / dt).round().max(1.0) as usize == 0 {
            let w = core.max_wind();
            if s % (10.0 * DAY / dt) as usize == 0 {
                println!(
                    "  day {day:.0}: wind {w:.1}, iterations {}, {:.0} s",
                    core.iterations,
                    t0.elapsed().as_secs_f64()
                );
            }
            if !w.is_finite()
                || w > 300.0
                || core.iterations >= 200
                || !core.s.t.iter().all(|t| t.is_finite())
            {
                verdict = format!("blew up on day {day:.1} (wind {w:.0} m/s)");
                break;
            }
            if w > peak {
                (peak, peak_day) = (w, day);
            }
            if day > 200.0 {
                for k in 0..l {
                    let v = core.wind(k);
                    for i in 0..nc {
                        mean[k][band[i]] += dot(v[i], east[i]) / count[band[i]];
                    }
                }
                samples += 1.0;
            }
        }
    }
    let mut jet = (0.0_f64, 0, 0);
    if samples > 0.0 {
        for k in 0..l {
            for b in 0..BANDS {
                let u = mean[k][b] / samples;
                if u > jet.0 {
                    jet = (u, k, b);
                }
            }
        }
    }
    println!(
        "dt {dt:.0} s: {verdict}; peak wind {peak:.1} m/s on day {peak_day:.0}, rule {:.0} s at that wind; \
         jet {:.1} m/s at level {} and {:.0} deg; most GMRES iterations {iterations}; {:.0} s",
        rule(peak.max(1.0)),
        jet.0,
        jet.1,
        (jet.2 as f64 + 0.5) * 180.0 / BANDS as f64 - 90.0,
        t0.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "manual"]
fn manual_the_largest_stable_step() {
    let threads = std::env::var("THREADS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(4);
    let list = std::env::var("DT").unwrap_or("1200,1800,2400,3000".into());
    for dt in list.split(',').filter_map(|x| x.trim().parse::<f64>().ok()) {
        run(dt, threads);
    }
}
