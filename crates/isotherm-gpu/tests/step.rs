//! The solve and the step on the GPU against the CPU reference.

use std::sync::OnceLock;

use isotherm_gpu::solve::{CYCLES, TOLERANCE};
use isotherm_gpu::{Gpu, GpuModel, GpuSolver};
use isotherm_sim::ops::Stencil;
use isotherm_sim::solver::Solver;
use isotherm_sim::{Grid, Model};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

/// A system like the step of the model: a large diagonal, a `w` near
/// `c_p`, and a right side that varies.
fn system(grid: &Grid) -> (Vec<f64>, Vec<f64>, Vec<f64>, f64) {
    let n = grid.len();
    let diag = (0..n)
        .map(|i| 120.0 + 2300.0 * f64::from(u8::from(grid.center(i)[0] > 0.2)))
        .collect();
    let w = (0..n).map(|i| 1100.0 + 200.0 * grid.center(i)[2]).collect();
    let b = (0..n)
        .map(|i| {
            let [x, y, z] = grid.center(i);
            100.0 * (5.0 * x).sin() * y + 40.0 * z + ((i * 7919) % 101) as f64 / 10.0
        })
        .collect();
    // `p_s D / (g R²)` of the Earth.
    (diag, w, b, 101_325.0 * 0.88e6 / (9.81 * 6.371e6 * 6.371e6))
}

/// The residual of `x` relative to `b`, in f64.
fn residual(
    grid: &Grid,
    factors: [f64; 2],
    diag: &[f64],
    w: &[f64],
    c: f64,
    b: &[f64],
    x: &[f64],
) -> f64 {
    let mut stencil = Stencil::new(grid);
    stencil.set_hemispheres(factors[0], factors[1]);
    let wx: Vec<f64> = w.iter().zip(x).map(|(w, x)| w * x).collect();
    let mut lap = vec![0.0; x.len()];
    stencil.apply(&wx, &mut lap);
    let (mut rr, mut bb) = (0.0, 0.0);
    for i in 0..x.len() {
        let r = b[i] - (diag[i] * x[i] - c * lap[i]);
        rr += r * r;
        bb += b[i] * b[i];
    }
    (rr / bb).sqrt()
}

#[test]
#[ignore = "gpu"]
fn the_gpu_solve_meets_its_tolerance_and_agrees_with_the_cpu() {
    let gpu = gpu();
    let mut cycles = Vec::new();
    for n in [16, 32, 64, 128] {
        let grid = Grid::new(n);
        let (diag, w, b, c) = system(&grid);
        let factors = [1.7, 0.6];
        let solver = GpuSolver::new(gpu, &grid, c).unwrap();
        let (x, stats) = solver.solve(gpu, &diag, &w, &b, factors);
        let x: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
        let relative = residual(&grid, factors, &diag, &w, c, &b, &x);
        let mut cpu = Solver::new(&grid);
        cpu.set_hemispheres(factors[0], factors[1]);
        let mut reference = vec![0.0; grid.len()];
        cpu.solve(&grid, &diag, c, &w, &b, &mut reference);
        let size = reference.iter().map(|v| v * v).sum::<f64>().sqrt();
        let error = x
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        eprintln!(
            "n={n}: {} cycles, residual {relative:.2e}, gpu residual {:.2e}, error {:.2e}",
            stats.cycles,
            stats.residual / stats.limit * TOLERANCE,
            error / size
        );
        assert!(relative < 2.0 * f64::from(TOLERANCE), "{n}: {relative:.2e}");
        assert!(
            error < 10.0 * f64::from(TOLERANCE) * size,
            "{n}: {error:.2e}"
        );
        assert!(stats.cycles < CYCLES, "{n}: {}", stats.cycles);
        cycles.push(stats.cycles);
    }
    // The cycles do not grow with the grid from 32 on.
    assert!(
        cycles[1..].iter().all(|&k| k <= cycles[1] + 2),
        "{cycles:?}"
    );
}

fn earth() -> isotherm_world::World {
    isotherm_import::earth().expect("the Earth preset")
}

#[test]
#[ignore = "gpu"]
fn manual_gpu_model_runs() {
    let gpu = gpu();
    let world = earth();
    let mut model = GpuModel::new(gpu, &world, 32).unwrap();
    let mut cpu = Model::new(&world, 32);
    use isotherm_sim::Stepper;
    model.run(30);
    cpu.run(30);
    let g = model.state();
    let c = cpu.state();
    let max = g
        .temperature
        .iter()
        .zip(&c.temperature)
        .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
    eprintln!(
        "max temperature difference after a month {max:.4} K, cycles {}",
        model.iterations()
    );
}
