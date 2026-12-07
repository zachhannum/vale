//! The change of a moist tracer field when the tracers move every `k`
//! steps of the core, at cs32 with 16 levels and a step of 1200 s. The
//! start is the Held–Suarez state after 100 days. Run with
//! `cargo test --release -p isotherm-sim --test tracer_every_manual -- --ignored --nocapture`.

use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::HeldSuarez;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;

const DT: f64 = 1200.0;
const DAY: f64 = 86400.0;

fn threads() -> usize {
    std::env::var("THREADS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(8)
}

#[test]
#[ignore = "manual"]
fn manual_the_tracer_step_changes_a_moist_field_little() {
    let grid = Grid::new(32);
    let make = |every: usize| {
        let params = Params {
            threads: threads(),
            t_ref: 330.0,
            tracer_every: every,
            ..Params::earth()
        };
        Core::new(
            &grid,
            Levels::plan(16, 1.0e5),
            params,
            vec![0.0; grid.len()],
        )
    };
    let hs = HeldSuarez::new();
    let mut core = make(1);
    let (nc, l) = (core.mesh.cells, core.levels());
    for k in 0..l {
        for i in 0..nc {
            let (lat, lon) = lat_lon(core.mesh.cell_center[i]);
            let t = core.vert.terms(k, 1e5);
            core.s.t[k * nc + i] =
                hs.equilibrium(lat, t.up + 0.5 * t.dp) + 0.5 * (4.0 * lon).sin() * lat.cos();
        }
    }
    let t0 = Instant::now();
    for _ in 0..(100.0 * DAY / DT) as usize {
        core.step(DT);
        hs.apply(&mut core, DT);
    }
    println!(
        "spin-up {:.0} s, max wind {:.1} m/s",
        t0.elapsed().as_secs_f64(),
        core.max_wind()
    );
    let start = core.save();
    let mut results: Vec<(usize, Vec<f64>, f64, f64)> = Vec::new();
    for every in 1..=4 {
        let mut c = make(every);
        c.restore(&start).unwrap();
        // A moist field: wet near the ground and the equator.
        for k in 0..l {
            for i in 0..nc {
                let (lat, lon) = lat_lon(c.mesh.cell_center[i]);
                let t = c.vert.terms(k, 1e5);
                let sigma = (t.up + 0.5 * t.dp) / 1e5;
                c.s.q[k * nc + i] = 0.018
                    * sigma.powi(3)
                    * (0.3 + 0.7 * lat.cos().powi(2))
                    * (1.0 + 0.3 * (3.0 * lon).sin());
            }
        }
        let m0 = c.tracer_mass();
        let mut tracer_time = 0.0;
        let t0 = Instant::now();
        for _ in 0..(10.0 * DAY / DT) as usize {
            c.step(DT);
            hs.apply(&mut c, DT);
        }
        c.flush_tracers();
        let wall = t0.elapsed().as_secs_f64();
        tracer_time += c.phase_time[5] + c.phase_time[6];
        let change = c.tracer_mass() / m0 - 1.0;
        let lowest = c.s.q.iter().cloned().fold(f64::INFINITY, f64::min);
        println!(
            "k={every}: {wall:.1} s for 10 days, tracer {tracer_time:.1} s, mass change {change:.1e}, min q {lowest:.1e}"
        );
        results.push((every, c.s.q.clone(), tracer_time, wall));
    }
    let area = |x: usize| core.mesh.cell_area[x % nc];
    let base = &results[0].1;
    for (every, q, _, _) in &results[1..] {
        let (mut num, mut den, mut worst) = (0.0, 0.0, 0.0_f64);
        for x in 0..l * nc {
            num += area(x) * (q[x] - base[x]).powi(2);
            den += area(x) * base[x].powi(2);
            worst = worst.max((q[x] - base[x]).abs());
        }
        println!(
            "k={every}: l2 difference to k=1 {:.2e} (relative), max difference {worst:.2e} kg/kg",
            (num / den).sqrt()
        );
    }
}
