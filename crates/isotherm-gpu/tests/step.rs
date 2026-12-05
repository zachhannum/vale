//! The model step on the GPU: health checks of a run, the restore, and the
//! times. The comparisons with the CPU are in `preview.rs` and `run.rs`.
//!
//! Run them with `DISPLAY=:99 cargo test -p isotherm-gpu --test step -- --ignored`.

use std::sync::OnceLock;

use isotherm_gpu::{Gpu, GpuModel};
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

/// The time of the model steps at each grid.
#[test]
#[ignore = "gpu"]
fn manual_step_times() {
    let world = earth();
    for n in [32, 64] {
        let start = std::time::Instant::now();
        let mut model = GpuModel::new(gpu(), &world, n).unwrap();
        let build = start.elapsed().as_secs_f64();
        model.run(15);
        let start = std::time::Instant::now();
        model.run(u64::from(STEPS_PER_YEAR));
        let s = start.elapsed().as_secs_f64() / f64::from(STEPS_PER_YEAR);
        eprintln!(
            "n={n}: build {build:.1} s, {:.0} ms per step, {:.0} s per model year, {} MB on the GPU",
            s * 1000.0,
            s * f64::from(STEPS_PER_YEAR),
            model.gpu_bytes() >> 20
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_saved_run_with_the_air_of_another_model_restores_with_a_cold_air() {
    let world = earth();
    let mut model = GpuModel::new(gpu(), &world, 16).unwrap();
    model.run(3);
    let saved = model.snapshot();
    let restored = GpuModel::restore(gpu(), &world, saved.clone()).unwrap();
    assert_eq!(restored.step_count(), 3);
    // The air of the retired primitive-equation core had another length
    // and no tag.
    for air in [Vec::new(), vec![1.0; 5000]] {
        let mut state = saved.clone();
        state.air = air;
        let mut restored = GpuModel::restore(gpu(), &world, state).unwrap();
        restored.run(10);
        assert_eq!(restored.end(), None, "{:?}", restored.failure());
        assert_eq!(restored.step_count(), 13);
    }
}
