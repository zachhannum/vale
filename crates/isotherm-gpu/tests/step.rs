//! The model step on the GPU: health checks of a run, the restore, the
//! memory, and the times. The climate comparisons with the CPU are in
//! another place.
//!
//! Run them with `DISPLAY=:99 cargo test -p isotherm-gpu --test step -- --ignored`.

use std::sync::OnceLock;

use isotherm_gpu::{Gpu, GpuCoreModel, GpuModel};
use isotherm_sim::model::AirKind;
use isotherm_sim::{RunEnd, STEPS_PER_MONTH, STEPS_PER_YEAR, Stepper};

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

fn earth() -> isotherm_world::World {
    isotherm_import::earth().expect("the Earth preset")
}

#[test]
#[ignore = "gpu"]
fn a_gpu_year_of_the_earth_stays_finite() {
    let mut model = GpuModel::new(gpu(), &earth(), 32).unwrap();
    model.run(u64::from(STEPS_PER_YEAR));
    assert_eq!(model.end(), None, "{:?}", model.failure());
    let year = model.years().last().expect("a year");
    eprintln!("global mean {:.2} °C", year.mean_c);
    assert!(year.mean_c.is_finite() && (-10.0..40.0).contains(&year.mean_c));
    assert!(year.absorbed_w.is_finite() && year.outgoing_w.is_finite());
    let state = model.state();
    let water = model.water();
    for v in state
        .temperature
        .iter()
        .chain(&state.ground)
        .chain(&water.soil)
    {
        assert!(v.is_finite());
    }
}

/// The wind of the spin-up grows from rest to over 100 m/s within the first
/// model step. The plan of the core must follow it, or the core at cs32 goes
/// unstable at the edges of the cube.
#[test]
#[ignore = "gpu"]
fn the_core_at_32_follows_the_wind_of_the_spin_up() {
    let mut model = GpuModel::with_core(gpu(), &earth(), 32, Some(32)).expect("a GPU model");
    model.run(10);
    assert_eq!(model.end(), None, "{:?}", model.failure());
    let (energy, water, wind) = model.air_totals().unwrap();
    assert!(energy.is_finite() && water.is_finite());
    assert!(wind < 200.0, "largest wind {wind} m/s");
}

#[test]
#[ignore = "gpu"]
fn a_restored_gpu_run_goes_on_with_its_climate() {
    let world = earth();
    let month = u64::from(STEPS_PER_MONTH);
    let mut model = GpuModel::new(gpu(), &world, 32).unwrap();
    model.run(month + month / 2);
    let saved = model.snapshot();
    let mut model = GpuModel::restore(gpu(), &world, saved).unwrap();
    assert_eq!(model.step_count(), month + month / 2);
    model.run(2 * month);
    assert_eq!(model.end(), None, "{:?}", model.failure());
    assert_eq!(model.step_count(), 3 * month + month / 2);
    let state = model.state();
    let mean = state.temperature.iter().sum::<f64>() / state.temperature.len() as f64;
    assert!((230.0..320.0).contains(&mean), "{mean}");
}

#[test]
#[ignore = "gpu"]
fn a_state_that_is_not_finite_ends_the_run_with_a_reason() {
    let mut model = GpuModel::new(gpu(), &earth(), 16).unwrap();
    let mut state = model.state();
    let snow = state.snow.len() / 2;
    state.snow[snow] = f64::NAN;
    model.set_state(&state);
    model.run(month_steps());
    assert_eq!(model.end(), Some(RunEnd::Failed));
    let text = model.failure().expect("a reason");
    assert!(text.contains("not finite"), "{text}");
}

fn month_steps() -> u64 {
    u64::from(STEPS_PER_MONTH)
}

#[test]
#[ignore = "gpu"]
fn the_memory_of_a_gpu_run_matches_its_estimate() {
    for n in [16, 32] {
        let model = GpuModel::with_core(gpu(), &earth(), n, None).unwrap();
        let (heap, estimate) = (model.heap_bytes(), GpuCoreModel::host_bytes(n));
        eprintln!("n={n}: {heap} bytes on the heap, {estimate} estimated");
        assert!(heap <= estimate && heap * 100 >= estimate * 90, "n={n}");
    }
    for n in [32, 64, 128, 256] {
        eprintln!(
            "n={n}: {} bytes on the GPU, {} on the CPU",
            GpuModel::bytes(n),
            GpuModel::host_bytes(n)
        );
    }
}

/// The time of the model steps after the spin-up at each grid and core.
#[test]
#[ignore = "gpu"]
fn manual_step_times() {
    let world = earth();
    for (n, core) in [
        (64, 16),
        (64, 32),
        (128, 16),
        (128, 32),
        (256, 16),
        (256, 32),
    ] {
        let start = std::time::Instant::now();
        let mut model = GpuModel::with_core(gpu(), &world, n, Some(core)).unwrap();
        let build = start.elapsed().as_secs_f64();
        // Past the careful steps after the spin-up, then one full year.
        model.run(15);
        let start = std::time::Instant::now();
        model.run(u64::from(STEPS_PER_YEAR));
        let s = start.elapsed().as_secs_f64() / f64::from(STEPS_PER_YEAR);
        eprintln!(
            "n={n} core={core}: build {build:.1} s, {:.0} ms per step, {:.0} s per model year, \
             {} core steps, {} MB on the GPU",
            s * 1000.0,
            s * f64::from(STEPS_PER_YEAR),
            model.core_steps(),
            model.gpu_bytes() >> 20
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_face_size_chooses_the_air_and_a_saved_preview_restores_as_a_preview() {
    let world = earth();
    for (n, kind) in [
        (16, AirKind::Preview),
        (32, AirKind::Preview),
        (64, AirKind::Core),
    ] {
        let model = GpuModel::new(gpu(), &world, n).unwrap();
        assert_eq!(model.air_kind(), kind, "n={n}");
        assert_eq!(AirKind::for_face_size(n), kind);
    }
    let core = GpuModel::with_core(gpu(), &world, 16, None).unwrap();
    assert_eq!(core.air_kind(), AirKind::Core);
    let mut preview = GpuModel::new(gpu(), &world, 16).unwrap();
    preview.run(3);
    let saved = preview.snapshot();
    let restored = GpuModel::restore(gpu(), &world, saved.clone()).unwrap();
    assert_eq!(restored.air_kind(), AirKind::Preview);
    assert_eq!(restored.step_count(), 3);
    assert!(GpuModel::restore_with_core(gpu(), &world, saved, Some(16)).is_err());
}

fn range(v: &[f64]) -> (f64, f64) {
    v.iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)))
}

/// The flat world on the CPU core and on the GPU core: the largest wind and
/// the range of the temperature at sea level, each 5 steps.
#[test]
#[ignore = "gpu"]
fn manual_flat_world_cpu_and_gpu() {
    use isotherm_sim::Model;
    use isotherm_sim::model::Params;
    let only = std::env::var("FLAT").unwrap_or_default();
    for (n, core) in [(32, 32), (64, 32), (64, 16)] {
        if !only.is_empty() && only != format!("{n},{core}") {
            continue;
        }
        let world = isotherm_world::World::flat("Flat", isotherm_world::Planet::earth(), n);
        let mut cpu = Model::with_core(&world, n, Params::earth(), core);
        let mut gpu_model = GpuModel::with_core(gpu(), &world, n, Some(core)).unwrap();
        eprintln!("== n={n} core={core}");
        let mut dead = false;
        for step in 1..=60u64 {
            cpu.step();
            if !dead {
                gpu_model.step();
            }
            if step <= 3 || step % 5 == 0 {
                let c = cpu.atmosphere().diagnostics();
                let g = if dead {
                    Err(String::new())
                } else {
                    gpu_model.air_totals()
                };
                let ct = range(&cpu.state().temperature);
                let gt = if dead {
                    (f64::NAN, f64::NAN)
                } else {
                    gpu_model
                        .try_state()
                        .map(|s| range(&s.temperature))
                        .unwrap_or((f64::NAN, f64::NAN))
                };
                eprintln!(
                    "step {step:2}: cpu wind {:6.1} T {:.1}..{:.1} | gpu wind {} T {:.1}..{:.1}",
                    c.max_wind,
                    ct.0,
                    ct.1,
                    g.map_or("NaN".to_owned(), |g| format!("{:6.1}", g.2)),
                    gt.0,
                    gt.1
                );
            }
            if !dead && gpu_model.air_totals().is_err() {
                eprintln!("gpu not finite at step {step}");
                dead = true;
            }
        }
    }
}
