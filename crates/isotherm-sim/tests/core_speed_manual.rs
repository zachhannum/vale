//! The time of a core step and of an Earth model year, dry with the
//! forcing of Held and Suarez. Run with
//! `cargo test --release -p isotherm-sim --test core_speed_manual -- --ignored --nocapture`.

use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::HeldSuarez;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;

/// A model year of the Earth: 360 steps of one day of 1.0146 times the
/// length of the day.
const YEAR: f64 = 360.0 * 86400.0 * 1.0146;

fn levels(l: usize) -> Levels {
    match l {
        20 => Levels::equal_sigma(20, 1.0e5),
        _ => Levels::plan(l, 1.0e5),
    }
}

/// The step of the plan: 2400 s at cs16, 1200 s at cs32, 600 s at cs64.
fn step_length(n: usize) -> f64 {
    2400.0 * 16.0 / n as f64
}

/// Seconds per step, over `steps` steps after a warm-up.
fn time_step(n: usize, l: usize, threads: usize, steps: usize) -> f64 {
    let grid = Grid::new(n);
    let params = Params {
        threads,
        t_ref: 330.0,
        ..Params::earth()
    };
    let cells = grid.len();
    let mut core = Core::new(&grid, levels(l), params, vec![0.0; cells]);
    let hs = HeldSuarez::new();
    let nc = core.mesh.cells;
    for k in 0..l {
        for i in 0..nc {
            let (lat, lon) = lat_lon(core.mesh.cell_center[i]);
            let t = core.vert.terms(k, 1e5);
            core.s.t[k * nc + i] = hs.equilibrium(lat, t.up + 0.5 * t.dp) + (4.0 * lon).sin();
        }
    }
    let dt = step_length(n);
    for _ in 0..6 {
        core.step(dt);
        hs.apply(&mut core, dt);
    }
    core.phase_time = Default::default();
    // The least of five batches, so that other work on the machine counts
    // less.
    let mut per = f64::INFINITY;
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..steps {
            core.step(dt);
            hs.apply(&mut core, dt);
        }
        per = per.min(t.elapsed().as_secs_f64() / steps as f64);
    }
    if std::env::var("SPEED_PHASES").is_ok() {
        let total: f64 = core.phase_time.iter().sum();
        for (name, x) in isotherm_sim::dycore::step::PHASES
            .iter()
            .zip(core.phase_time)
        {
            println!("  {name}: {:.1}%", 100.0 * x / total);
        }
    }
    per
}

#[test]
#[ignore = "manual"]
fn manual_time_per_step_and_per_year() {
    // `SPEED_N`, `SPEED_L`, and `SPEED_THREADS` hold comma lists.
    let list = |name: &str, default: &[usize]| -> Vec<usize> {
        match std::env::var(name) {
            Ok(v) => v.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            Err(_) => default.to_vec(),
        }
    };
    println!("n\tL\tthreads\tms per step\tsteps per year\ts per year");
    for n in list("SPEED_N", &[16, 32, 64]) {
        for l in list("SPEED_L", &[12, 16, 20]) {
            for threads in list("SPEED_THREADS", &[1, 4, 8]) {
                let steps = match n {
                    16 => 20,
                    32 => 10,
                    _ => 4,
                };
                let s = time_step(n, l, threads, steps);
                let per_year = YEAR / step_length(n);
                println!(
                    "{n}\t{l}\t{threads}\t{:.2}\t{per_year:.0}\t{:.0}",
                    s * 1e3,
                    s * per_year
                );
            }
        }
    }
}
