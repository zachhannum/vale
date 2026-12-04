//! The climate of the free air core on the GPU against the CPU. A free core
//! is chaotic, so the runs agree in their means and not step by step.
//!
//! Run it with `DISPLAY=:99 cargo test -p isotherm-gpu --test climate -- --ignored --nocapture`.

use std::f64::consts::PI;

use isotherm_fields::Output;
use isotherm_gpu::{Gpu, GpuModel};

use isotherm_sim::atmos::atmosphere::PHYSICS_STEP;
use isotherm_sim::atmos::tracer_steps;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR, Stepper};

const FACE: usize = 64;
const CORE: usize = 16;
/// The bands of latitude of the zonal means, 30 degrees each.
const BANDS: usize = 6;

/// The tolerances of year 2 on the GPU against year 2 on the CPU.
const MEAN_K: f64 = 0.6;
const ZONAL_K: f64 = 2.0;
const CYCLE_SHARE: f64 = 0.15;

struct Climate {
    mean_c: f64,
    zonal: [f64; BANDS],
    /// The standard deviation of the monthly global means.
    cycle: f64,
}

fn climate(model: &mut dyn Stepper) -> Climate {
    model.run(2 * u64::from(STEPS_PER_YEAR));
    assert_eq!(model.end(), None, "{:?}", model.failure());
    assert_eq!(model.years().len(), 2);
    let grid = Grid::new(model.face_size());
    let t = model.means().field(Output::Temperature);
    let mut bands = [[0.0; 2]; BANDS];
    let mut months = [0.0; 12];
    for (m, month) in months.iter_mut().enumerate() {
        let mut sum = 0.0;
        for i in 0..grid.len() {
            let a = grid.area(i);
            let v = a * f64::from(t.months[m][i]);
            sum += v;
            let band =
                (((grid.lat_lon(i).0 + PI / 2.0) / PI * BANDS as f64) as usize).min(BANDS - 1);
            bands[band][0] += v;
            bands[band][1] += a;
        }
        *month = sum / (4.0 * PI);
    }
    let mean = months.iter().sum::<f64>() / 12.0;
    let cycle = (months.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / 12.0).sqrt();
    Climate {
        mean_c: model.years()[1].mean_c,
        zonal: bands.map(|[s, w]| s / w),
        cycle,
    }
}

#[test]
#[ignore = "gpu"]
fn the_climate_of_year_two_at_64_matches_the_cpu() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let start = std::time::Instant::now();
    let cpu = climate(&mut Model::with_core(&world, FACE, Params::earth(), CORE));
    let cpu_time = start.elapsed();
    let start = std::time::Instant::now();
    let on_gpu = climate(&mut GpuModel::with_core(&gpu, &world, FACE, Some(CORE)).unwrap());
    eprintln!("time: cpu {cpu_time:.1?}, gpu {:.1?}", start.elapsed());
    eprintln!(
        "global mean: cpu {:.2} gpu {:.2}",
        cpu.mean_c, on_gpu.mean_c
    );
    eprintln!(
        "monthly spread: cpu {:.3} gpu {:.3}",
        cpu.cycle, on_gpu.cycle
    );
    for b in 0..BANDS {
        eprintln!(
            "band {} to {}: cpu {:.2} gpu {:.2}",
            b as i32 * 30 - 90,
            b as i32 * 30 - 60,
            cpu.zonal[b],
            on_gpu.zonal[b]
        );
    }
    assert!((cpu.mean_c - on_gpu.mean_c).abs() < MEAN_K);
    for b in 0..BANDS {
        assert!((cpu.zonal[b] - on_gpu.zonal[b]).abs() < ZONAL_K, "band {b}");
    }
    assert!((on_gpu.cycle / cpu.cycle - 1.0).abs() < CYCLE_SHARE);
}

/// The GPU moves the tracers once in each block of physics, as the CPU
/// does, and not once in each tracer step of the parameters.
#[test]
#[ignore = "gpu"]
fn the_tracers_move_once_in_each_block_as_on_the_cpu() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let mut model = GpuModel::with_core(&gpu, &world, FACE, Some(CORE)).unwrap();
    model.run(3);
    let core = model.as_core().unwrap().core();
    let dt = core.step_length();
    let block = ((PHYSICS_STEP / dt).round() as usize).max(1);
    assert_eq!(core.tracer_setting(), tracer_steps(block));
}

/// The global and tropical means of each output of year 2, CPU against GPU,
/// to find which part of the climate differs.
fn means_of(model: &mut dyn Stepper) -> Vec<(Output, f64, f64)> {
    model.run(2 * u64::from(STEPS_PER_YEAR));
    let grid = Grid::new(model.face_size());
    let mut out = Vec::new();
    for o in Output::ALL {
        let f = model.means().field(o);
        let (mut g, mut gw, mut t, mut tw) = (0.0, 0.0, 0.0, 0.0);
        for i in 0..grid.len() {
            let a = grid.area(i);
            let v: f64 = (0..12).map(|m| f64::from(f.months[m][i])).sum::<f64>() / 12.0;
            g += a * v;
            gw += a;
            if grid.lat_lon(i).0.abs() < PI / 6.0 {
                t += a * v;
                tw += a;
            }
        }
        out.push((o, g / gw, t / tw));
    }
    out
}

#[test]
#[ignore = "manual"]
fn manual_climate_outputs() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let cpu = means_of(&mut Model::with_core(&world, FACE, Params::earth(), CORE));
    let on_gpu = means_of(&mut GpuModel::with_core(&gpu, &world, FACE, Some(CORE)).unwrap());
    for (c, g) in cpu.iter().zip(&on_gpu) {
        eprintln!(
            "{:?}: global cpu {:.3} gpu {:.3}; tropics cpu {:.3} gpu {:.3}",
            c.0, c.1, g.1, c.2, g.2
        );
    }
}

/// One coupled step from the same saved state on the CPU and on the GPU:
/// the difference of the saved state of the core, by block.
#[test]
#[ignore = "manual"]
fn manual_coupled_step_from_one_state() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let mut start = Model::with_core(&world, FACE, Params::earth(), CORE);
    start.run(60);
    let saved = start.snapshot();
    let cells = 6 * CORE * CORE;
    let l = start.as_core().unwrap().atmosphere().levels();
    let blocks = [
        ("ps", 0, cells),
        ("u", cells, 2 * cells * l),
        ("t", cells + 2 * cells * l, cells * l),
        ("q", cells + 2 * cells * l + cells * l, cells * l),
    ];
    for steps in [1u64, 10] {
        let mut c = Model::restore_with_core(&world, saved.clone(), Some(CORE)).unwrap();
        let mut g = GpuModel::restore_with_core(&gpu, &world, saved.clone(), Some(CORE)).unwrap();
        c.run(steps);
        g.run(steps);
        let a = c.snapshot().air;
        let st = g.as_core().unwrap().core().read_state();
        let b: Vec<f64> = [st.ps, st.u, st.t, st.q].concat();
        for (name, off, len) in blocks {
            let (mut d2, mut r2, mut dm) = (0.0f64, 0.0f64, 0.0f64);
            let (mut sa, mut sb) = (0.0f64, 0.0f64);
            for i in off..off + len {
                let d = a[i] - b[i];
                d2 += d * d;
                r2 += a[i] * a[i];
                dm = dm.max(d.abs());
                sa += a[i];
                sb += b[i];
            }
            eprintln!(
                "{steps} steps {name}: rms diff/rms {:.2e}, max {:.2e}, mean cpu {:.6e} gpu {:.6e}",
                (d2 / r2).sqrt(),
                dm,
                sa / len as f64,
                sb / len as f64
            );
        }
    }
}

/// Twenty steps of the drift of a compact pack on the GPU match the drift of
/// the CPU from the same state and the same wind.
#[test]
#[ignore = "gpu"]
fn the_drift_of_a_compact_pack_matches_the_cpu() {
    use isotherm_sim::ice_drift::{Drift, DriftParams, melt_at_once};
    use isotherm_sim::model::SNOW_BANDS;

    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let mut model = GpuModel::with_core(&gpu, &world, FACE, Some(CORE)).unwrap();
    model.run(u64::from(STEPS_PER_YEAR) / 36);
    let core = model.as_core().unwrap();
    let grid = Grid::new(FACE);
    let setup = core.setup().clone();
    let p = &setup.params;
    let mut state = core.state();
    for i in 0..grid.len() {
        let lat = grid.center(i)[2].asin().to_degrees();
        if !setup.land[i] && lat.abs() > 55.0 {
            state.ice[i] = 2.0 + 0.05 * (lat.abs() - 55.0);
            state.ice_fraction[i] = p.max_ice_fraction;
            state.snow[i * SNOW_BANDS] = 300.0;
            state.ground[i] = 260.0;
            state.temperature[i] = p.freezing_k;
        }
    }
    core.set_state(&state);
    let (wind, _) = core.wind_and_pressure();
    let drift = DriftParams {
        factor: p.ice_drift_factor,
        angle: p.ice_drift_angle_deg.to_radians(),
        max_fraction: p.max_ice_fraction,
        radius_m: setup.radius_m,
    };
    let mut cpu = Drift::default();
    for _ in 0..20 {
        core.drift_only();
        cpu.step(
            &grid,
            &setup.land,
            &wind,
            &drift,
            setup.dt,
            &mut state.ice,
            &mut state.ice_fraction,
            &mut state.snow,
            SNOW_BANDS,
            &mut state.ground,
        );
        for i in 0..grid.len() {
            if state.ice[i] <= 0.0 {
                continue;
            }
            if let Some(t) = melt_at_once(
                state.temperature[i],
                state.ice[i],
                state.ice_fraction[i] * state.snow[i * SNOW_BANDS],
                p.freezing_k,
                p.ocean_capacity,
                p.ice_density * p.fusion,
                p.fusion,
            ) {
                state.temperature[i] = t;
                state.ice[i] = 0.0;
                state.ice_fraction[i] = 0.0;
                state.snow[i * SNOW_BANDS] = 0.0;
            }
        }
    }
    let on_gpu = core.state();
    let area = |s: &isotherm_sim::State| -> (f64, f64) {
        (0..grid.len())
            .map(|i| (grid.area(i) * s.ice[i], grid.area(i) * s.ice_fraction[i]))
            .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
    };
    let (vc, ac) = area(&state);
    let (vg, ag) = area(&on_gpu);
    let mut worst = [0.0f64; 3];
    for i in 0..grid.len() {
        worst[0] = worst[0].max((state.ice[i] - on_gpu.ice[i]).abs());
        worst[1] = worst[1].max((state.ice_fraction[i] - on_gpu.ice_fraction[i]).abs());
        // The mass of the snow per area of the cell, as a film of ice in
        // f32 flushes to zero.
        let mass = |s: &isotherm_sim::State| s.ice_fraction[i] * s.snow[i * SNOW_BANDS];
        let d = (mass(&state) - mass(&on_gpu)).abs() / 300.0;
        worst[2] = worst[2].max(d);
    }
    eprintln!("volume: cpu {vc:.6} gpu {vg:.6}; cover: cpu {ac:.6} gpu {ag:.6}");
    eprintln!(
        "worst: ice {:.2e} m, share {:.2e}, snow {:.2e}",
        worst[0], worst[1], worst[2]
    );
    assert!(worst[0] < 1e-3 && worst[1] < 1e-3 && worst[2] < 1e-3);
}
