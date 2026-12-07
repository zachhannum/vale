//! A run that the app can step on any device.

use isotherm_fields::Means;

use crate::model::{Model, RunState};
use crate::progress::{RunEnd, YearSummary};

/// A run of the model, on the CPU or on the GPU.
pub trait Stepper: Send {
    /// Advances the run by up to `steps` steps, and stops early when the
    /// run ends. Returns the steps that it took.
    fn run(&mut self, steps: u64) -> u64;
    /// Why the run stopped, or `None` while it goes on.
    fn end(&self) -> Option<RunEnd>;
    /// The global means of each finished year.
    fn years(&self) -> &[YearSummary];
    fn means(&self) -> &Means;
    fn step_count(&self) -> u64;
    fn face_size(&self) -> usize;
    /// The key of the settings that the run started with.
    fn settings_key(&self) -> u64;
    fn set_settings_key(&mut self, key: u64);
    /// The iterations of the last linear solve.
    fn iterations(&self) -> usize;
    fn snapshot(&mut self) -> RunState;
    /// The reason of the end of a failed run, if the model knows it.
    fn failure(&self) -> Option<String> {
        None
    }
    /// The times of the parts of the steps so far, if the model times them.
    fn timing(&self) -> Option<&crate::Timing> {
        None
    }
}

impl Stepper for Model {
    fn run(&mut self, steps: u64) -> u64 {
        Model::run(self, steps)
    }

    fn end(&self) -> Option<RunEnd> {
        Model::end(self)
    }

    fn failure(&self) -> Option<String> {
        Model::failure(self)
    }

    fn timing(&self) -> Option<&crate::Timing> {
        Some(Model::timing(self))
    }

    fn years(&self) -> &[YearSummary] {
        Model::years(self)
    }

    fn means(&self) -> &Means {
        Model::means(self)
    }

    fn step_count(&self) -> u64 {
        Model::step_count(self)
    }

    fn face_size(&self) -> usize {
        self.grid().n()
    }

    fn settings_key(&self) -> u64 {
        Model::settings_key(self)
    }

    fn set_settings_key(&mut self, key: u64) {
        Model::set_settings_key(self, key);
    }

    fn iterations(&self) -> usize {
        Model::iterations(self)
    }

    fn snapshot(&mut self) -> RunState {
        Model::snapshot(self)
    }
}
