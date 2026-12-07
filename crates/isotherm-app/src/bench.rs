//! The time of a model year of the Earth preset as a run of the app takes
//! it: the SD model at the simulation grid on the CPU and on the GPU, plus
//! the finishing step of each quality that fits in memory. Each step
//! measure runs one month that it does not time, then times one month,
//! times 12. The finishing step times the month that the step measure
//! timed, times 12.

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use crate::app::QUALITY_NAMES;
use crate::finish::Finishing;
use crate::memory::{self, Engine, SIM_GRID};

use isotherm_fields::Means;
use isotherm_sim::{Model, Params, STEPS_PER_MONTH, STEPS_PER_YEAR, Stepper};
use isotherm_world::World;

/// The lines of the last measure. The last line of a measure that ended is
/// [`DONE`].
pub static LINES: LazyLock<Arc<Mutex<Vec<String>>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Vec::new())));

pub const DONE: &str = "Done";
pub const NO_MEMORY: &str = "not enough memory";
pub const NO_GPU: &str = "no GPU";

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

/// The seconds of a model year of the step of `model`. A copy of the state
/// waits for the GPU.
fn step_year(model: &mut dyn Stepper) -> f64 {
    let month = u64::from(STEPS_PER_MONTH);
    model.run(month);
    let _ = model.snapshot();
    let start = Instant::now();
    model.run(month);
    let _ = model.snapshot();
    year(start.elapsed().as_secs_f64())
}

/// The seconds of a model year of the finishing step of `world` at the
/// quality `quality`, from the second month of `means`.
fn finishing_year(world: &World, quality: usize, means: &Means) -> f64 {
    if quality == SIM_GRID {
        return 0.0;
    }
    let finishing = Finishing::new(world, SIM_GRID, quality);
    let mut maps = finishing.empty();
    let start = Instant::now();
    finishing.month_of(means, 1, &mut maps);
    year(start.elapsed().as_secs_f64())
}

/// The name of the quality `quality`.
fn quality_name(quality: usize) -> &'static str {
    QUALITY_NAMES
        .iter()
        .find(|&&(n, _)| n == quality)
        .map_or("", |&(_, name)| name)
}

/// One line for each quality and engine: the seconds of a year of the step
/// on the engine, or why it has none, plus the seconds of the finishing
/// step of the quality.
pub fn quality_lines(
    steps: &[(&str, Result<f64, &str>)],
    finishing: &[(usize, f64)],
) -> Vec<String> {
    let mut out = Vec::new();
    for &(quality, finish_s) in finishing {
        for (engine, step) in steps {
            let value = match step {
                Ok(step_s) => format!("{:.1} s per year", step_s + finish_s),
                Err(why) => (*why).to_owned(),
            };
            out.push(format!("{} {engine}: {value}", quality_name(quality)));
        }
    }
    out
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
/// fixed budget for `None`. The lines go to [`LINES`] when the measure
/// ends.
pub fn start(budget: Option<u64>) {
    spawn(move || match isotherm_import::earth() {
        Ok(world) => {
            let n = SIM_GRID;
            let mut steps = Vec::new();
            let mut means = None;
            if memory::fits(Engine::Cpu, n, budget) {
                let mut model = Model::with_params(&world, n, Params::earth());
                steps.push(("CPU", Ok(step_year(&mut model))));
                means = Some(model.means().clone());
            } else {
                steps.push(("CPU", Err(NO_MEMORY)));
            }
            let gpu = isotherm_gpu::Gpu::new(false);
            let gpu_step = match &gpu {
                None => Err(NO_GPU),
                Some(_) if !memory::fits(Engine::Gpu, n, budget) => Err(NO_MEMORY),
                Some(gpu) => {
                    use isotherm_gpu::preview::GpuPreviewModel;
                    match GpuPreviewModel::with_params(gpu, &world, n, Params::earth()) {
                        Ok(mut model) => {
                            let s = step_year(&mut model);
                            means.get_or_insert_with(|| model.means().clone());
                            Ok(s)
                        }
                        Err(e) => {
                            push(format!("GPU: {e}"));
                            Err(NO_GPU)
                        }
                    }
                }
            };
            steps.push(("GPU", gpu_step));
            let finishing: Vec<(usize, f64)> = memory::qualities(budget)
                .into_iter()
                .map(|q| {
                    (
                        q,
                        means.as_ref().map_or(0.0, |m| finishing_year(&world, q, m)),
                    )
                })
                .collect();
            for line in quality_lines(&steps, &finishing) {
                push(line);
            }
        }
        Err(e) => push(e.to_string()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_quality_has_a_line_for_each_engine_with_its_finishing_step() {
        let steps = [("CPU", Ok(10.0)), ("GPU", Err(NO_GPU))];
        let lines = quality_lines(&steps, &[(32, 0.0), (256, 4.5)]);
        assert_eq!(
            lines,
            [
                "Coarse CPU: 10.0 s per year",
                "Coarse GPU: no GPU",
                "Finest CPU: 14.5 s per year",
                "Finest GPU: no GPU",
            ]
        );
    }

    #[test]
    fn the_finishing_step_of_coarse_takes_no_time_and_a_finer_quality_takes_some() {
        let world = World::flat("Ocean", isotherm_world::Planet::earth(), 16);
        let mut model = Model::new(&world, SIM_GRID);
        model.run(2 * u64::from(STEPS_PER_MONTH));
        assert_eq!(finishing_year(&world, SIM_GRID, model.means()), 0.0);
        assert!(finishing_year(&world, 64, model.means()) > 0.0);
    }

    #[test]
    fn a_measure_that_panics_ends() {
        let thread = spawn(|| panic!("a panic in the measure"));
        assert!(thread.join().is_err());
        assert!(!busy());
        assert_eq!(lines().last().map(String::as_str), Some(DONE));
    }
}
