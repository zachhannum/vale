//! The solve and the step on the GPU against the CPU reference.

use std::sync::OnceLock;

use isotherm_gpu::preview::solve::GpuSolver;
use isotherm_gpu::preview::solve::{CYCLES, TOLERANCE};
use isotherm_gpu::{Gpu, GpuPreviewModel};
use isotherm_sim::Grid;
use isotherm_sim::ops::Stencil;
use isotherm_sim::preview::PreviewModel;
use isotherm_sim::solver::Solver;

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
fn manual_year_times() {
    use isotherm_sim::Stepper;
    let world = earth();
    let sizes: Vec<usize> = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![32]);
    for n in sizes {
        let mut model = GpuPreviewModel::new(gpu(), &world, n).unwrap();
        model.run(u64::from(isotherm_sim::STEPS_PER_MONTH));
        let start = std::time::Instant::now();
        model.run(u64::from(isotherm_sim::STEPS_PER_YEAR));
        let s = start.elapsed().as_secs_f64();
        let [reduce, dynamics, upload] = model.air_seconds();
        eprintln!(
            "n={n}: {} MB on the GPU, {s:.2} s for a year; air: {reduce:.2} s reduction and readback, \
             {dynamics:.2} s dynamics, {upload:.2} s upload",
            model.gpu_bytes() / 1_000_000
        );
    }
}

#[test]
#[ignore = "gpu"]
fn manual_step_times() {
    use isotherm_sim::Stepper;
    let gpu = gpu();
    let world = earth();
    for n in [32, 64, 128, 256] {
        let mut model = GpuPreviewModel::new(gpu, &world, n).unwrap();
        model.run(30);
        let start = std::time::Instant::now();
        model.run(30);
        let ms = start.elapsed().as_secs_f64() * 1000.0 / 30.0;
        eprintln!(
            "n={n}: {ms:.2} ms per step, {} cycles, {} ocean iterations, {} sub-steps of \
             the humidity, {} MB on the GPU",
            model.iterations(),
            model.ocean_iterations(),
            model.humidity_substeps(),
            model.gpu_bytes() >> 20
        );
    }
}

/// The CPU model after a year, in January, with sea ice and snow.
fn winter(n: usize) -> PreviewModel {
    let mut model = PreviewModel::new(&earth(), n);
    model.run(u64::from(isotherm_sim::STEPS_PER_YEAR));
    model
}

/// The GPU model at the saved run of `cpu`: its state, its ledger, its air,
/// and the state that its step carries to the next step.
fn gpu_at(cpu: &PreviewModel) -> GpuPreviewModel {
    GpuPreviewModel::restore(gpu(), &earth(), cpu.snapshot()).unwrap()
}

/// The share of the values of `gpu` that differ from `cpu` by more than
/// `abs + rel · |cpu|`, and the largest difference.
fn misses(gpu: &[f64], cpu: &[f64], abs: f64, rel: f64) -> (f64, f64) {
    let mut bad = 0;
    let mut max: f64 = 0.0;
    for (g, c) in gpu.iter().zip(cpu) {
        let d = (g - c).abs();
        max = max.max(d);
        if d > abs + rel * c.abs() {
            bad += 1;
        }
    }
    (f64::from(bad) / gpu.len() as f64, max)
}

/// Makes sure that the wind and the pressure of the last step of `model`
/// are those of `cpu` to 0.01 m/s plus 0.5 % and 0.05 hPa.
fn check_air(n: usize, model: &GpuPreviewModel, cpu: &PreviewModel) {
    let (wind, pressure) = model.wind_and_pressure();
    let mut miss = 0;
    let mut wind_max: f64 = 0.0;
    for (g, c) in wind.iter().zip(cpu.air().wind()) {
        let d = ((g[0] - c[0]).powi(2) + (g[1] - c[1]).powi(2) + (g[2] - c[2]).powi(2)).sqrt();
        let speed = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        wind_max = wind_max.max(d);
        miss += usize::from(d > 0.01 + 0.005 * speed);
    }
    let pressure_max = pressure
        .iter()
        .zip(cpu.air().pressure())
        .fold(0.0f64, |m, (g, c)| m.max((g - c).abs()));
    eprintln!(
        "n={n} wind: {miss} cells off, max {wind_max:.2e} m/s; pressure: max {:.2e} hPa",
        pressure_max / 100.0
    );
    assert_eq!(miss, 0, "n={n} wind");
    assert!(pressure_max < 5.0, "n={n} pressure {pressure_max} Pa");
}

#[test]
#[ignore = "gpu"]
fn the_wind_and_the_pressure_with_the_spline_match_the_cpu() {
    for n in [64, 128] {
        let mut cpu = PreviewModel::new(&earth(), n);
        let mut model = GpuPreviewModel::new(gpu(), &earth(), n).unwrap();
        cpu.step();
        model.step();
        check_air(n, &model, &cpu);
    }
}

#[test]
#[ignore = "gpu"]
fn a_gpu_step_matches_the_cpu_step() {
    for n in [16, 32] {
        let mut cpu = winter(n);
        let ice_cells = cpu.state().ice.iter().filter(|&&x| x > 0.0).count();
        let snow_cells = cpu.state().snow.iter().filter(|&&x| x > 0.0).count();
        assert!(ice_cells > 0 && snow_cells > 0, "{ice_cells} {snow_cells}");
        let mut model = gpu_at(&cpu);
        cpu.step();
        model.step();
        check_air(n, &model, &cpu);
        let substeps = cpu.advection().substeps();
        eprintln!("n={n} heat transport: {substeps} sub-steps");
        assert_eq!(model.heat_substeps(), substeps, "n={n} heat sub-steps");
        let (g, c) = (model.state(), cpu.state());
        let fields = [
            ("temperature", &g.temperature, &c.temperature, 0.01, 0.0),
            ("deep", &g.deep, &c.deep, 0.01, 0.0),
            ("ground", &g.ground, &c.ground, 0.01, 0.0),
            ("ice", &g.ice, &c.ice, 1e-3, 1e-3),
            ("ice fraction", &g.ice_fraction, &c.ice_fraction, 1e-3, 1e-3),
            ("snow", &g.snow, &c.snow, 0.01, 1e-3),
        ];
        let (gw, cw) = (model.water(), cpu.water());
        let [gp, gc] = model.precipitation_and_cloud();
        let (share, max) = misses(&gp, cpu.precipitation_mm_day(), 0.1, 0.02);
        eprintln!(
            "n={n} precipitation: {:.3} % off, max {max:.2e}",
            share * 100.0
        );
        assert!(share <= 0.005, "n={n} precipitation: {share}");
        let cloud = gc
            .iter()
            .zip(cpu.cloud_cover())
            .map(|(g, c)| (g - c).abs())
            .sum::<f64>()
            / gc.len() as f64;
        eprintln!("n={n} cloud: mean difference {cloud:.2e}");
        assert!(cloud < 0.02, "n={n} cloud: {cloud}");
        let water = [
            ("humidity", &gw.humidity, &cw.humidity, 1e-5, 5e-3),
            ("soil water", &gw.soil, &cw.soil, 0.1, 1e-3),
            ("leaves", &gw.lai, &cw.lai, 1e-3, 1e-3),
            ("canopy", &gw.canopy, &cw.canopy, 1e-3, 1e-3),
        ];
        for (name, g, c, abs, rel) in fields.into_iter().chain(water) {
            let (share, max) = misses(g, c, abs, rel);
            eprintln!("n={n} {name}: {:.3} % off, max {max:.2e}", share * 100.0);
            assert!(share <= 0.005, "n={n} {name}: {share}");
        }
        let mean = |t: &[f64]| {
            let grid = cpu.grid();
            t.iter()
                .enumerate()
                .map(|(i, t)| t * grid.area(i))
                .sum::<f64>()
        };
        let d = (mean(&g.temperature) - mean(&c.temperature)).abs() / (4.0 * std::f64::consts::PI);
        assert!(d < 1e-3, "n={n}: global mean {d}");
        let [gn, gs] = model.diffusivity();
        let [cn, cs] = cpu.diffusivity();
        assert!((gn / cn - 1.0).abs() < 1e-3 && (gs / cs - 1.0).abs() < 1e-3);
    }
}

/// The largest and the mean difference of the mean of `month` of `output`.
fn month_diff(
    a: &isotherm_fields::Means,
    b: &isotherm_fields::Means,
    output: isotherm_fields::Output,
    month: usize,
) -> (f64, f64) {
    let (a, b) = (
        &a.field(output).months[month],
        &b.field(output).months[month],
    );
    let diffs: Vec<f64> = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from((x - y).abs()))
        .collect();
    let max = diffs.iter().fold(0.0f64, |m, &d| m.max(d));
    (max, diffs.iter().sum::<f64>() / diffs.len() as f64)
}

/// The tolerances of the monthly means of the GPU against the CPU from the
/// same state and circulation: the largest and the mean difference. The
/// temperature takes 0.05 K. The pressure takes 0.03 hPa and the wind takes
/// 0.02 m/s, several times the difference that the f32 sums and the spline
/// give. The currents of a month come from the same
/// solve on the CPU, so they differ only by the f32 of the sums.
fn tolerance(output: isotherm_fields::Output) -> (f64, f64) {
    use isotherm_fields::Output;
    match output {
        Output::Temperature | Output::SeaSurfaceTemperature => (0.05, 1e-3),
        Output::IceCover => (0.1, 0.01),
        Output::Pressure => (0.03, 1e-3),
        Output::WindEast | Output::WindNorth => (0.02, 1e-3),
        Output::CurrentEast | Output::CurrentNorth => (1e-6, 1e-8),
        Output::Humidity => (0.05, 2e-3),
        Output::CloudCover => (0.1, 0.02),
        Output::Precipitation | Output::Snowfall | Output::Runoff => (0.5, 0.02),
        Output::SoilWater => (0.5, 0.02),
        Output::Vegetation => (0.01, 1e-3),
    }
}

/// A cell whose ice cover differs by more than this between the engines, or
/// that has ice in the month, is at the freezing point, where a small
/// difference of the heat moves the ice.
const ICE_APART: f32 = 0.01;
/// The temperature tolerance of such a cell, in K.
const MELT_TEMPERATURE_K: f64 = 0.2;

#[test]
#[ignore = "gpu"]
fn a_gpu_month_matches_the_cpu() {
    use isotherm_fields::Output;
    use isotherm_sim::Stepper;
    for n in [16, 32] {
        let mut cpu = winter(n);
        let mut model = gpu_at(&cpu);
        let steps = u64::from(isotherm_sim::STEPS_PER_MONTH);
        cpu.run(steps);
        model.run(steps);
        assert_eq!(model.step_count(), cpu.step_count());
        let (a, b) = (Stepper::means(&model), cpu.means());
        let (ice_a, ice_b) = (
            &a.field(Output::IceCover).months[0],
            &b.field(Output::IceCover).months[0],
        );
        for output in [Output::Temperature, Output::SeaSurfaceTemperature] {
            let (t_a, t_b) = (&a.field(output).months[0], &b.field(output).months[0]);
            for i in 0..t_a.len() {
                let icy = ice_a[i] > 0.0 || ice_b[i] > 0.0;
                let limit = if icy || (ice_a[i] - ice_b[i]).abs() > ICE_APART {
                    MELT_TEMPERATURE_K
                } else {
                    tolerance(output).0
                };
                let d = f64::from((t_a[i] - t_b[i]).abs());
                assert!(d < limit, "n={n} {output:?} of cell {i}: {d}");
            }
        }
        for output in Output::ALL {
            let (max, mean) = month_diff(a, b, output, 0);
            eprintln!("n={n} {output:?}: max {max:.2e}, mean {mean:.2e}");
            if matches!(output, Output::Temperature | Output::SeaSurfaceTemperature) {
                assert!(mean < tolerance(output).1, "n={n} {output:?}: {mean}");
                continue;
            }
            let (max_limit, mean_limit) = tolerance(output);
            assert!(
                max < max_limit && mean < mean_limit,
                "n={n} {output:?}: {max} {mean}"
            );
        }
    }
}

/// The tolerances of the monthly means of the circulation of the Earth
/// preset on the GPU against the CPU over the first months of a run. From
/// the second month, the currents come from the mean winds of the month
/// before, which differ by the tolerance of the wind, so the currents take
/// a share of their own size. The rain and the clouds start where the air
/// passes a threshold, so a cell near one takes a larger difference of the
/// wind.
fn earth_tolerance(output: isotherm_fields::Output) -> (f64, f64) {
    use isotherm_fields::Output;
    match output {
        Output::CurrentEast | Output::CurrentNorth => (1e-3, 1e-5),
        Output::WindEast | Output::WindNorth => (0.05, 1e-3),
        _ => tolerance(output),
    }
}

#[test]
#[ignore = "gpu"]
fn the_circulation_of_the_earth_on_the_gpu_matches_the_cpu() {
    use isotherm_fields::Output;
    use isotherm_sim::Stepper;
    let n = 32;
    let months = 3;
    let mut cpu = PreviewModel::new(&earth(), n);
    let mut model = GpuPreviewModel::new(gpu(), &earth(), n).unwrap();
    let steps = u64::from(isotherm_sim::STEPS_PER_MONTH) * months as u64;
    cpu.run(steps);
    model.run(steps);
    let currents = cpu.circulation().current();
    let fastest = currents
        .iter()
        .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt())
        .fold(0.0, f64::max);
    assert!(fastest > 0.05, "the currents flow: {fastest}");
    for month in 0..months {
        let (a, b) = (Stepper::means(&model), cpu.means());
        let (ice_a, ice_b) = (
            &a.field(Output::IceCover).months[month],
            &b.field(Output::IceCover).months[month],
        );
        for output in Output::ALL {
            let (max, mean) = month_diff(a, b, output, month);
            eprintln!("month {month} {output:?}: max {max:.2e}, mean {mean:.2e}");
            let (max_limit, mean_limit) = earth_tolerance(output);
            if matches!(output, Output::Temperature | Output::SeaSurfaceTemperature) {
                // A cell at the freezing point, with ice in the month, takes
                // a larger difference of the temperature.
                let (t_a, t_b) = (
                    &a.field(output).months[month],
                    &b.field(output).months[month],
                );
                for i in 0..t_a.len() {
                    let limit = if ice_a[i].max(ice_b[i]) > 0.0 {
                        MELT_TEMPERATURE_K
                    } else {
                        max_limit
                    };
                    let d = f64::from((t_a[i] - t_b[i]).abs());
                    assert!(d < limit, "month {month} {output:?} of cell {i}: {d}");
                }
                assert!(mean < mean_limit, "month {month} {output:?}: {mean}");
                continue;
            }
            assert!(
                max < max_limit && mean < mean_limit,
                "month {month} {output:?}: {max} {mean}"
            );
        }
    }
    let (a, b) = (
        cpu.circulation().streamfunction(),
        model.circulation().streamfunction(),
    );
    let size = a.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let error = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
    eprintln!("streamfunction: max {size:.3e}, error {error:.3e}");
    assert!(size > 0.0 && error < 1e-3 * size, "{error} {size}");
}

#[test]
#[ignore = "gpu"]
fn a_restored_gpu_run_continues_like_an_unbroken_run() {
    use isotherm_fields::Output;
    use isotherm_sim::Stepper;
    let n = 32;
    let world = earth();
    let month = u64::from(isotherm_sim::STEPS_PER_MONTH);
    let mut unbroken = GpuPreviewModel::new(gpu(), &world, n).unwrap();
    unbroken.run(3 * month);
    // One break in the middle of a month and one at the end of a month.
    let mut model = GpuPreviewModel::new(gpu(), &world, n).unwrap();
    model.run(month + month / 2);
    for steps in [month / 2, month] {
        let saved = model.snapshot();
        model = GpuPreviewModel::restore(gpu(), &world, saved).unwrap();
        model.run(steps);
    }
    assert_eq!(model.step_count(), unbroken.step_count());
    // The broken run reads back its sums in two parts, so its f32 sums
    // differ in their last bits.
    for m in 0..3 {
        for output in Output::ALL {
            let (max, _) = month_diff(model.means(), unbroken.means(), output, m);
            let size = unbroken.means().field(output).months[m]
                .iter()
                .fold(0.0f64, |s, v| s.max(f64::from(v.abs())));
            eprintln!("month {m} {output:?}: max {max:.2e} of {size:.2e}");
            assert!(max <= 1e-4 * size.max(1.0), "month {m} {output:?}: {max}");
        }
    }
    let (a, b) = (
        model.circulation().streamfunction(),
        unbroken.circulation().streamfunction(),
    );
    let size = b.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let error = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
    assert!(error <= 1e-4 * size, "{error} {size}");
}

#[test]
#[ignore = "gpu"]
fn a_state_that_is_not_finite_ends_the_run_with_its_value_and_place() {
    use isotherm_sim::{RunEnd, Stepper};
    let cpu = winter(16);
    let mut model = gpu_at(&cpu);
    let mut state = cpu.state().clone();
    let snow = state.snow.len() / 2;
    state.snow[snow] = f64::NAN;
    model.set_state(&state);
    model.run(u64::from(isotherm_sim::STEPS_PER_MONTH));
    assert_eq!(model.end(), Some(RunEnd::Failed));
    let text = model.failure().expect("a reason");
    assert!(text.starts_with("On the GPU, the "), "{text}");
    assert!(text.contains("not finite at "), "{text}");
}

#[test]
#[ignore = "gpu"]
fn the_memory_of_a_gpu_run_matches_its_estimate() {
    use isotherm_sim::Stepper;
    for n in [16, 32] {
        // A world of sea has no factors of the gyres, and so no rows in them.
        let mut world = isotherm_world::World::flat("Ocean", isotherm_world::Planet::earth(), 16);
        world.terrain.sea_level_m = 100.0;
        let mut model = GpuPreviewModel::new(gpu(), &world, n).unwrap();
        // One step makes the buffers that the first step allocates.
        model.run(1);
        let (gpu, estimate) = (model.gpu_bytes(), GpuPreviewModel::bytes(n));
        assert!(
            gpu.abs_diff(estimate) * 100 < estimate,
            "n={n}: {gpu} {estimate}"
        );
        // The factors of the gyres and the row of each of their cells.
        let m = isotherm_sim::gyre::face_size(n);
        let heap = model.heap_bytes() + isotherm_sim::gyre::factor_bytes(n) + (24 * m * m) as u64;
        let estimate = GpuPreviewModel::host_bytes(n);
        eprintln!("n={n}: {heap} bytes on the heap, {estimate} estimated");
        assert!(heap.abs_diff(estimate) * 2000 < estimate, "n={n}");
    }
    for n in [32, 64, 128, 256] {
        eprintln!(
            "n={n}: {} bytes on the GPU, {} on the CPU",
            GpuPreviewModel::bytes(n),
            GpuPreviewModel::host_bytes(n)
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_radiation_of_a_gpu_year_matches_the_cpu() {
    use isotherm_sim::Stepper;
    let mut cpu = winter(16);
    let mut model = gpu_at(&cpu);
    let steps = u64::from(isotherm_sim::STEPS_PER_YEAR);
    cpu.run(steps);
    model.run(steps);
    let a = model.ledger().clear.radiation.expect("a year on the GPU");
    let b = cpu.ledger().clear.radiation.expect("a year on the CPU");
    eprintln!("GPU {a:?}\nCPU {b:?}");
    for (x, y) in [
        (a.incoming_w, b.incoming_w),
        (a.absorbed_w, b.absorbed_w),
        (a.outgoing_w, b.outgoing_w),
        (a.clear_absorbed_w, b.clear_absorbed_w),
        (a.clear_outgoing_w, b.clear_outgoing_w),
    ] {
        assert!((x - y).abs() < 0.5, "{a:?} {b:?}");
    }
}

/// The state that the step of a saved run of face size `n` carries to the
/// next step, in four parts: the rain heat, the supply, the anvils, and the
/// streamfunction of the damped mode.
fn carried(saved: isotherm_sim::RunState, n: usize) -> [Vec<f64>; 4] {
    let mut air = saved.air;
    let carry = isotherm_sim::preview::untag_air(&mut air, n);
    assert_eq!(
        carry.len(),
        isotherm_sim::preview::carry_len(n),
        "the carried state"
    );
    let cells = 6 * n * n;
    let bands = isotherm_sim::preview::RAIN_BANDS;
    let (rain, rest) = carry.split_at(cells);
    let (supply, rest) = rest.split_at(cells);
    let (anvils, psi) = rest.split_at(bands);
    [rain, supply, anvils, psi].map(<[f64]>::to_vec)
}

/// The largest difference of each part of two carried states over the
/// largest value of the part of `b`.
fn carry_misses(a: &[Vec<f64>; 4], b: &[Vec<f64>; 4]) -> [f64; 4] {
    std::array::from_fn(|k| {
        let size = b[k].iter().fold(0.0f64, |m, x| m.max(x.abs()));
        assert!(size > 0.0, "part {k} of the carried state is not 0");
        let d = a[k]
            .iter()
            .zip(&b[k])
            .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
        d / size
    })
}

#[test]
#[ignore = "gpu"]
fn a_warm_state_moves_between_the_engines_with_its_carried_state() {
    use isotherm_sim::Stepper;
    let n = 16;
    let mut cpu = winter(n);
    // The CPU state goes to the GPU, and the GPU keeps its carried state.
    let mut model = gpu_at(&cpu);
    let start = carry_misses(&carried(model.snapshot(), n), &carried(cpu.snapshot(), n));
    eprintln!("carried state after the restore: {start:?}");
    assert!(start.iter().all(|&d| d < 1e-6), "{start:?}");
    // The step of each engine carries the same state.
    cpu.step();
    model.step();
    let step = carry_misses(&carried(model.snapshot(), n), &carried(cpu.snapshot(), n));
    eprintln!("carried state after a step: {step:?}");
    assert!(step.iter().all(|&d| d < 1e-3), "{step:?}");
    // The GPU state goes back to the CPU, and the two CPU runs go on alike.
    let mut back = PreviewModel::restore(&earth(), model.snapshot()).unwrap();
    back.step();
    cpu.step();
    let (a, b) = (back.state(), cpu.state());
    let (share, max) = misses(&a.temperature, &b.temperature, 0.01, 0.0);
    eprintln!(
        "temperature after the return: {:.3} % off, max {max:.2e}",
        share * 100.0
    );
    assert!(share <= 0.005, "{share}");
    let (share, max) = misses(&back.water().humidity, &cpu.water().humidity, 1e-5, 5e-3);
    eprintln!(
        "humidity after the return: {:.3} % off, max {max:.2e}",
        share * 100.0
    );
    assert!(share <= 0.005, "{share}");
    let back_carry = carry_misses(&carried(back.snapshot(), n), &carried(cpu.snapshot(), n));
    eprintln!("carried state after the return: {back_carry:?}");
    assert!(back_carry.iter().all(|&d| d < 1e-3), "{back_carry:?}");
}

#[test]
#[ignore = "gpu"]
fn the_timing_counts_the_cpu_parts_of_each_step_and_the_gpu_sections_of_each_tenth_step() {
    use isotherm_sim::Stepper;
    let gpu = gpu();
    let mut model = GpuPreviewModel::new(gpu, &earth(), 32).unwrap();
    let month = u64::from(isotherm_sim::STEPS_PER_MONTH);
    let start = std::time::Instant::now();
    model.run(month);
    let wall = start.elapsed().as_secs_f64();
    let timing = model.timing();
    let cpu: Vec<_> = timing.parts().iter().filter(|p| !p.gpu).collect();
    let names: Vec<&str> = cpu.iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        [
            "Wait for the GPU",
            "Air",
            "Commands",
            "Readback",
            "Ocean currents"
        ]
    );
    for part in &cpu {
        let count = if part.per_year == 12 { 1 } else { month };
        assert_eq!(part.count, count, "{}", part.name);
    }
    let timed: f64 = cpu.iter().map(|p| p.seconds).sum();
    assert!(timed > 0.0 && timed <= wall, "{timed} s of {wall} s");
    let sections: Vec<_> = timing.parts().iter().filter(|p| p.gpu).collect();
    if gpu.timestamps {
        let names: Vec<&str> = sections.iter().map(|p| p.name).collect();
        assert_eq!(names, isotherm_gpu::preview::SECTIONS);
        for part in &sections {
            assert_eq!(part.count, month / 10, "{}", part.name);
            assert!(part.seconds >= 0.0);
        }
    } else {
        assert!(sections.is_empty());
    }
}
