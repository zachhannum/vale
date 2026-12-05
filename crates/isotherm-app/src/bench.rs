//! Experiment: the time of a model year of the statistical-dynamical air at
//! the grids 32, 64, and 128, on the CPU and on the GPU.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use isotherm_sim::preview::{PreviewModel, profile};
use isotherm_sim::{Params, STEPS_PER_MONTH};
use isotherm_world::World;

pub const GRIDS: [usize; 3] = [32, 64, 128];

/// The steps that a measure times, after one month that it does not time.
const TIMED_STEPS: u64 = STEPS_PER_MONTH as u64;

/// The line of the CPU at the grid `n`: the time of a model year and its
/// split.
pub fn cpu_line(world: &World, n: usize) -> String {
    let mut model = PreviewModel::with_params(world, n, Params::earth());
    model.run(u64::from(STEPS_PER_MONTH));
    let before = profile::seconds();
    let start = Instant::now();
    model.run(TIMED_STEPS);
    let total = start.elapsed().as_secs_f64();
    let after = profile::seconds();
    let scale = f64::from(isotherm_sim::STEPS_PER_YEAR) / TIMED_STEPS as f64;
    let parts: Vec<String> = profile::NAMES
        .iter()
        .zip(before.iter().zip(after))
        .map(|(name, (b, a))| format!("{name} {:.2}", (a - b) * scale))
        .collect();
    format!("{n} CPU {:.2} s/year ({})", total * scale, parts.join(", "))
}

/// The line of the GPU at the grid `n`.
pub fn gpu_line(gpu: &isotherm_gpu::Gpu, world: &World, n: usize) -> String {
    let mut model =
        match isotherm_gpu::preview::GpuPreviewModel::with_params(gpu, world, n, Params::earth()) {
            Ok(m) => m,
            Err(e) => return format!("{n} GPU: {e}"),
        };
    for _ in 0..STEPS_PER_MONTH {
        model.step();
    }
    let _ = model.try_state();
    let start = Instant::now();
    for _ in 0..TIMED_STEPS {
        model.step();
    }
    let _ = model.try_state();
    let total = start.elapsed().as_secs_f64();
    let scale = f64::from(isotherm_sim::STEPS_PER_YEAR) / TIMED_STEPS as f64;
    format!("{n} GPU {:.2} s/year", total * scale)
}

/// Starts the measure on a thread. The lines go to `out` as they come.
/// The world of the measure is the Earth preset.
pub fn start(out: Arc<Mutex<Vec<String>>>) {
    std::thread::spawn(move || {
        let push = |line: String| out.lock().unwrap().push(line);
        push("Timing the Earth…".to_owned());
        let world = match isotherm_import::earth() {
            Ok(w) => w,
            Err(e) => return push(format!("{e}")),
        };
        let gpu = isotherm_gpu::Gpu::new(false);
        for n in GRIDS {
            push(cpu_line(&world, n));
            match &gpu {
                Some(gpu) => push(gpu_line(gpu, &world, n)),
                None => push(format!("{n} GPU: no adapter")),
            }
        }
        push("Done".to_owned());
    });
}

/// The lines of the last measure.
pub static LINES: std::sync::LazyLock<Arc<Mutex<Vec<String>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));
