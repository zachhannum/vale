//! The time of a model year of the Earth preset at the grids 32, 64, and
//! 128, on the CPU and on the GPU of this device. Each measure runs one
//! month that it does not time, then times one month, times 12. A grid
//! whose run does not fit the memory left for the measure is skipped.

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use crate::memory::{self, Engine};

use isotherm_sim::preview::PreviewModel;
use isotherm_sim::{Params, STEPS_PER_MONTH, STEPS_PER_YEAR};
use isotherm_world::World;

pub const GRIDS: [usize; 3] = [32, 64, 128];

/// The lines of the last measure. The last line of a measure that ended is
/// [`DONE`].
pub static LINES: LazyLock<Arc<Mutex<Vec<String>>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

pub const DONE: &str = "Done";
pub const NO_MEMORY: &str = "not enough memory";

/// The lines, also after a thread panicked while it held them.
pub fn lines() -> MutexGuard<'static, Vec<String>> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn push(line: String) {
    lines().push(line);
}

/// Pushes [`DONE`] when it drops, also in a panic.
struct Finish;

impl Drop for Finish {
    fn drop(&mut self) {
        push(DONE.to_owned());
    }
}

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
    lines().last().is_some_and(|l| l != DONE)
}

/// Runs `job` on a thread, after it clears the lines. The lines end with
/// [`DONE`] when the thread ends.
pub fn spawn(job: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    lines().clear();
    push("Timing the Earth…".to_owned());
    std::thread::spawn(move || {
        let _finish = Finish;
        job();
    })
}

/// Starts a measure on a thread, with `budget` bytes for each run, or the
/// fixed budget for `None`. The lines go to [`LINES`] as they come.
pub fn start(budget: Option<u64>) {
    spawn(move || match isotherm_import::earth() {
        Ok(world) => {
            let gpu = isotherm_gpu::Gpu::new(false);
            for n in GRIDS {
                if memory::fits(Engine::Cpu, n, budget) {
                    push(cpu_line(&world, n));
                } else {
                    push(format!("{n} CPU: {NO_MEMORY}"));
                }
                match &gpu {
                    Some(_) if !memory::fits(Engine::Gpu, n, budget) => {
                        push(format!("{n} GPU: {NO_MEMORY}"));
                    }
                    Some(gpu) => push(gpu_line(gpu, &world, n)),
                    None => push(format!("{n} GPU: no GPU")),
                }
            }
        }
        Err(e) => push(e.to_string()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measure_that_panics_ends() {
        let thread = spawn(|| panic!("a panic in the measure"));
        assert!(thread.join().is_err());
        assert!(!busy());
        assert_eq!(lines().last().map(String::as_str), Some(DONE));
    }
}
