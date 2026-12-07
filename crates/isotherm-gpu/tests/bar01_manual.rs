//! The GPU core on the Earth terrain at 0.1 bar. At grid 256 the build, which
//! spins up the air for 60 days with the surface fixed, fails with "The air is
//! not finite." while the CPU core is finite at the same grid. Run with
//! `DISPLAY=:99 cargo test --release -p isotherm-gpu --test bar01_manual -- --ignored --nocapture`.

use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::Stepper;

fn build(grid: usize, edit: impl FnOnce(&mut isotherm_world::Planet)) -> Result<GpuModel, String> {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let mut world = isotherm_import::earth().unwrap();
    edit(&mut world.planet);
    GpuModel::with_core(&gpu, &world, grid, None)
}

#[test]
#[ignore = "manual: the spin-up of the GPU core at 0.1 bar, grid 256"]
fn manual_gpu_01bar_build_256() {
    if let Err(e) = build(256, |p| p.atmosphere.surface_pressure_pa = 1.0e4) {
        panic!("grid 256: {e}");
    }
}

#[test]
#[ignore = "manual: the spin-up of the GPU core on a slow rotator, grid 64"]
fn manual_gpu_slow_build_64() {
    match build(64, |p| p.rotation.sidereal_day_s = 100.0 * 86_400.0) {
        Ok(mut model) => {
            model.run(30);
            assert_eq!(model.end(), None, "{:?}", model.failure());
        }
        Err(e) => panic!("grid 64 slow: {e}"),
    }
}

#[test]
#[ignore = "manual: the spin-up of the GPU core on a tidally locked world, grid 64"]
fn manual_gpu_locked_build_64() {
    match build(64, |p| p.lock()) {
        Ok(mut model) => {
            model.run(30);
            assert_eq!(model.end(), None, "{:?}", model.failure());
        }
        Err(e) => panic!("grid 64 locked: {e}"),
    }
}
