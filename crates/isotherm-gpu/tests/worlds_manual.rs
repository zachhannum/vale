//! The air of other worlds: the GPU core at the grids 64, 128 and 256 and the
//! preview at 32 on the CPU, for 3 model years on each world. The Earth
//! terrain and a flat world of land at 0 m are the terrains.
//!
//! Run one world with
//! `DISPLAY=:99 cargo test --release -p isotherm-gpu --test worlds_manual -- --ignored --nocapture earth`.

use std::time::Instant;

use isotherm_fields::Output;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::{Model, RunEnd, STEPS_PER_YEAR, Stepper};
use isotherm_world::{Planet, World};

const YEARS: usize = 3;

fn report(name: &str, grid: usize, engine: &str, model: &mut dyn Stepper) -> bool {
    let start = Instant::now();
    for _ in 0..YEARS {
        model.run(u64::from(STEPS_PER_YEAR));
        if model.end().is_some() {
            break;
        }
    }
    let time = start.elapsed();
    let years: Vec<String> = model
        .years()
        .iter()
        .map(|y| format!("{:.2}", y.mean_c))
        .collect();
    let wind = {
        let (u, v) = (
            model.means().field(Output::WindEast),
            model.means().field(Output::WindNorth),
        );
        let (u, v) = (&u.months[11], &v.months[11]);
        u.iter()
            .zip(v)
            .map(|(a, b)| f64::from(a.hypot(*b)))
            .fold(0.0, f64::max)
    };
    let failed = model.end() == Some(RunEnd::Failed);
    let finite = years
        .iter()
        .all(|y| y != "NaN" && y != "inf" && y != "-inf")
        && wind.is_finite();
    println!(
        "RUN {name} | grid {grid} | {engine} | years {} | means {} | max wind {wind:.1} | failed {failed} ({:?}) | {time:.1?}",
        model.years().len(),
        years.join(" "),
        model.failure()
    );
    !failed && finite && model.years().len() == YEARS
}

fn run_world(name: &str, edit: impl Fn(&mut Planet)) {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let mut ok = true;
    for flat in [false, true] {
        let mut world = if flat {
            World::flat("Flat", Planet::earth(), 64)
        } else {
            isotherm_import::earth().unwrap()
        };
        edit(&mut world.planet);
        let label = format!("{name}{}", if flat { " flat" } else { "" });
        ok &= report(&label, 32, "cpu preview", &mut Model::new(&world, 32));
        for grid in [64, 128, 256] {
            let mut m = GpuModel::with_core(&gpu, &world, grid, None).unwrap();
            ok &= report(&label, grid, "gpu core", &mut m);
        }
    }
    assert!(ok, "a run of {name} failed or is not finite");
}

#[test]
#[ignore = "manual: 3 years of the Earth on the GPU core and the CPU preview"]
fn manual_world_earth() {
    run_world("earth", |_| {});
}

#[test]
#[ignore = "manual: 3 years of a slow rotator, 100 Earth days"]
fn manual_world_slow_rotator() {
    run_world("slow", |p| p.rotation.sidereal_day_s = 100.0 * 86_400.0);
}

#[test]
#[ignore = "manual: 3 years of a tidally locked world"]
fn manual_world_locked() {
    run_world("locked", |p| p.lock());
}

#[test]
#[ignore = "manual: 3 years of a world with a tilt of 90 degrees"]
fn manual_world_tilt_90() {
    run_world("tilt90", |p| p.rotation.tilt_deg = 90.0);
}

#[test]
#[ignore = "manual: 3 years of a world with 0.1 bar"]
fn manual_world_0_1_bar() {
    run_world("0.1bar", |p| p.atmosphere.surface_pressure_pa = 1.0e4);
}

#[test]
#[ignore = "manual: 3 years of a world with 10 bar"]
fn manual_world_10_bar() {
    run_world("10bar", |p| p.atmosphere.surface_pressure_pa = 1.0e6);
}
