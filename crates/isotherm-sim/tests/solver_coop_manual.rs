//! The time of one solve of mode 0, serial and on threads. Run with
//! `cargo test --release -p isotherm-sim --test solver_coop_manual -- --ignored --nocapture`.
//! `C` sets the coefficient of the operator, `N` the face size.

use isotherm_sim::Grid;
use isotherm_sim::dycore::horizontal::helmholtz_stencil;
use isotherm_sim::dycore::parallel::Pool;
use isotherm_sim::solver::{CoopSolver, Solver};

#[test]
#[ignore = "manual"]
fn manual_time_of_a_solve() {
    let env = |name: &str, default: f64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let grid = Grid::new(env("N", 32.0) as usize);
    let cells = grid.len();
    let b: Vec<f64> = (0..cells)
        .map(|i| (i as f64 * 0.37).sin() + 0.1 * (i as f64 * 0.011).cos())
        .collect();
    let ones = vec![1.0; cells];
    let c = env("C", 3000.0);
    let guess: Vec<f64> = b.iter().map(|v| 0.2 * v).collect();
    let mut solver = Solver::with_operator(&grid, helmholtz_stencil);
    let mut best = f64::INFINITY;
    let mut its = 0;
    for _ in 0..40 {
        let mut x = guess.clone();
        let t = std::time::Instant::now();
        (_, its) = solver.solve_gmres(&grid, &ones, c, &ones, &b, &mut x, 1e-8, 200);
        best = best.min(t.elapsed().as_secs_f64());
    }
    eprintln!("serial: {:.2} ms, {its} iterations", best * 1e3);
    for threads in [1, 2, 4, 8] {
        let mut solver = Solver::with_operator(&grid, helmholtz_stencil);
        let mut co = CoopSolver::new(&solver, threads);
        let pool = Pool::new(threads);
        let mut best = f64::INFINITY;
        for _ in 0..40 {
            let mut x = guess.clone();
            let job = co.job(&mut solver, &grid, &ones, c, &ones, &b, &mut x, 1e-8, 200);
            let t = std::time::Instant::now();
            pool.run(&|t| {
                job.run(t);
            });
            best = best.min(t.elapsed().as_secs_f64());
        }
        eprintln!("coop {threads} threads: {:.2} ms", best * 1e3);
    }
}
