//! The cooperative GMRES solve agrees with the serial one and does not
//! depend on the number of threads.

use std::sync::atomic::{AtomicUsize, Ordering};

use isotherm_sim::Grid;
use isotherm_sim::dycore::horizontal::helmholtz_stencil;
use isotherm_sim::dycore::parallel::Pool;
use isotherm_sim::solver::{CoopSolver, Solver};

fn right_side(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| (i as f64 * 0.37).sin() + 0.1 * (i as f64 * 0.011).cos())
        .collect()
}

fn coop(grid: &Grid, threads: usize, c: f64, b: &[f64], guess: &[f64]) -> (Vec<f64>, usize) {
    let mut solver = Solver::with_operator(grid, helmholtz_stencil);
    let mut co = CoopSolver::new(&solver, threads);
    let pool = Pool::new(threads);
    let ones = vec![1.0; b.len()];
    let mut x = guess.to_vec();
    let job = co.job(&mut solver, grid, &ones, c, &ones, b, &mut x, 1e-8, 200);
    let its = AtomicUsize::new(0);
    pool.run(&|t| {
        let (_, it) = job.run(t);
        its.store(it, Ordering::Relaxed);
    });
    (x, its.into_inner())
}

#[test]
fn the_cooperative_solve_matches_the_serial_solve_on_any_number_of_threads() {
    for n in [8, 16, 32] {
        let grid = Grid::new(n);
        let cells = grid.len();
        let b = right_side(cells);
        let ones = vec![1.0; cells];
        for c in [0.3, 40.0, 3000.0] {
            let guess: Vec<f64> = b.iter().map(|v| 0.2 * v).collect();
            let mut serial = guess.clone();
            let mut solver = Solver::with_operator(&grid, helmholtz_stencil);
            let (_, its) = solver.solve_gmres(&grid, &ones, c, &ones, &b, &mut serial, 1e-8, 200);
            let (first, first_its) = coop(&grid, 1, c, &b, &guess);
            let scale = serial.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
            let diff = serial
                .iter()
                .zip(&first)
                .fold(0.0_f64, |m, (a, b)| m.max((a - b).abs()));
            assert!(diff <= 1e-7 * scale, "n {n} c {c}: diff {diff} of {scale}");
            assert_eq!(its, first_its, "n {n} c {c}");
            for threads in [2, 3, 8] {
                let (x, it) = coop(&grid, threads, c, &b, &guess);
                assert_eq!(it, first_its);
                assert_eq!(x, first, "n {n} c {c} threads {threads}");
            }
        }
    }
}
