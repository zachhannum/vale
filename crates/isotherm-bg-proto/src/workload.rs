//! The workload: steps of the model of Isotherm, on the GPU or on the CPU,
//! at one grid.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::{Model, Stepper};
use isotherm_world::World;

/// The device that runs the steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Gpu,
    Cpu,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::Gpu => "gpu",
            Engine::Cpu => "cpu",
        }
    }
}

/// One run of the workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub engine: Engine,
    /// The cells on each face.
    pub grid: usize,
    /// The steps to run. A model year has 360 steps.
    pub steps: u64,
}

/// What a run of the workload did.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It ran all the steps.
    Done,
    /// The stop flag ended it after this count of steps.
    Stopped(u64),
    /// The model or the device failed after this count of steps.
    Failed(u64, String),
}

/// The world of the workload: a flat world with the planet of the Earth, as
/// for the measure of the GPU in the app. A step costs the same on any
/// terrain at a grid.
pub fn world() -> World {
    World::flat("Background", isotherm_world::Planet::earth(), 8)
}

/// A model at rest for `job`. The model has no spin-up, so it starts fast,
/// and each step costs as much as a step of a run.
pub fn model(job: Job, world: &World, gpu: Option<&Gpu>) -> Result<Box<dyn Stepper>, String> {
    match job.engine {
        Engine::Gpu => {
            let gpu = gpu.ok_or("No GPU")?;
            Ok(Box::new(GpuModel::unspun(gpu, world, job.grid)?))
        }
        Engine::Cpu => {
            let core = isotherm_sim::atmos::default_core(job.grid);
            Ok(Box::new(Model::unspun(world, job.grid, core)))
        }
    }
}

/// Runs the steps of `job` on `model` until the end or until `stop` is
/// set. `each` gets the count of steps done and the time of the last step
/// in milliseconds.
pub fn run(
    job: Job,
    model: &mut dyn Stepper,
    stop: &AtomicBool,
    mut each: impl FnMut(u64, f64),
) -> Outcome {
    for done in 0..job.steps {
        if stop.load(Ordering::Acquire) {
            return Outcome::Stopped(done);
        }
        let start = Instant::now();
        let took = model.run(1);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if took < 1 {
            let why = model
                .failure()
                .or_else(|| model.end().map(|end| format!("{end:?}")))
                .unwrap_or_else(|| "The step did not run".to_owned());
            return Outcome::Failed(done, why);
        }
        each(done + 1, ms);
    }
    Outcome::Done
}

/// Whether the state of `model` holds only temperatures in a range that a
/// planet can have. A GPU that the system stops in the background can leave
/// zeros or values that are not finite. The snapshot reads the GPU, so it
/// fails if the device is lost.
pub fn sound(model: &mut dyn Stepper) -> bool {
    let Ok(state) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.snapshot()))
    else {
        return false;
    };
    state.step > 0
        && state
            .temperature_k
            .iter()
            .chain(&state.ground_k)
            .all(|t| (100.0..400.0).contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cpu_job_runs_its_steps() {
        let world = world();
        let job = Job {
            engine: Engine::Cpu,
            grid: 16,
            steps: 2,
        };
        let mut model = model(job, &world, None).unwrap();
        let mut seen = Vec::new();
        let outcome = run(job, model.as_mut(), &AtomicBool::new(false), |done, _| {
            seen.push(done)
        });
        assert_eq!(outcome, Outcome::Done);
        assert_eq!(seen, [1, 2]);
        assert!(sound(model.as_mut()));
    }

    #[test]
    fn the_stop_flag_ends_a_job() {
        let world = world();
        let job = Job {
            engine: Engine::Cpu,
            grid: 16,
            steps: 5,
        };
        let mut model = model(job, &world, None).unwrap();
        let stop = AtomicBool::new(true);
        assert_eq!(
            run(job, model.as_mut(), &stop, |_, _| {}),
            Outcome::Stopped(0)
        );
    }
}
