//! The time of a model year of the Earth preset at the grids 32, 64, and
//! 128, on the CPU and on the GPU of this device. Each measure runs one
//! month that it does not time, then times one month, times 12.

use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use isotherm_sim::preview::PreviewModel;
use isotherm_sim::{Params, STEPS_PER_MONTH, STEPS_PER_YEAR};
use isotherm_world::World;

pub const GRIDS: [usize; 3] = [32, 64, 128];

/// The lines of the last measure. The last line of a measure that ended is
/// [`DONE`].
pub static LINES: LazyLock<Arc<Mutex<Vec<String>>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

pub const DONE: &str = "Done";

/// The seconds of a year from the seconds of one month.
fn year(month_s: f64) -> f64 {
    month_s * f64::from(STEPS_PER_YEAR / STEPS_PER_MONTH)
}

/// The line of the CPU at the grid `n`.
fn cpu_line(world: &World, n: usize) -> String {
    let mut model = PreviewModel::with_params(world, n, Params::earth());
    model.run(u64::from(STEPS_PER_MONTH));
    let start = Instant::now();
    model.run(u64::from(STEPS_PER_MONTH));
    format!(
        "{n} CPU: {:.1} s per year",
        year(start.elapsed().as_secs_f64())
    )
}

/// The line of the GPU at the grid `n`.
fn gpu_line(gpu: &isotherm_gpu::Gpu, world: &World, n: usize) -> String {
    use isotherm_gpu::preview::GpuPreviewModel;
    let mut model = match GpuPreviewModel::with_params(gpu, world, n, Params::earth()) {
        Ok(m) => m,
        Err(e) => return format!("{n} GPU: {e}"),
    };
    for _ in 0..STEPS_PER_MONTH {
        model.step();
    }
    // Reading the state waits for the GPU.
    let _ = model.try_state();
    let start = Instant::now();
    for _ in 0..STEPS_PER_MONTH {
        model.step();
    }
    let _ = model.try_state();
    format!(
        "{n} GPU: {:.1} s per year",
        year(start.elapsed().as_secs_f64())
    )
}

/// Whether a measure runs.
pub fn busy() -> bool {
    let lines = LINES.lock().unwrap();
    lines.last().is_some_and(|l| l != DONE)
}

/// Starts a measure on a thread. The lines go to [`LINES`] as they come.
pub fn start() {
    LINES.lock().unwrap().clear();
    std::thread::spawn(|| {
        let push = |line: String| LINES.lock().unwrap().push(line);
        push("Timing the Earth…".to_owned());
        match isotherm_import::earth() {
            Ok(world) => {
                let gpu = isotherm_gpu::Gpu::new(false);
                for n in GRIDS {
                    push(cpu_line(&world, n));
                    match &gpu {
                        Some(gpu) => push(gpu_line(gpu, &world, n)),
                        None => push(format!("{n} GPU: no GPU")),
                    }
                }
            }
            Err(e) => push(e.to_string()),
        }
        push(DONE.to_owned());
    });
}
