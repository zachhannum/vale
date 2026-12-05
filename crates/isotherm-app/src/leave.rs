//! The save of the run when the app leaves the foreground. iOS sends two
//! notifications for one leave, and ends an app whose main thread waits
//! too long. The main thread takes the state of the run once for each
//! leave, and another thread writes it.

use std::cell::Cell;

use crate::run::{Phase, Run, Write};

/// The state of one leave of the foreground. The notifications change it
/// with no borrow, so a frame that holds the run does not lose a return.
#[derive(Debug, Default)]
pub struct Leave {
    /// The state of the run of this leave is taken.
    taken: Cell<bool>,
    /// The leave paused the run.
    paused: Cell<bool>,
    /// The app is active again, and the paused run waits to continue.
    back: Cell<bool>,
}

impl Leave {
    /// Takes the state of the run at the first call of a leave. iOS does
    /// not allow GPU work in the background, so a running run on the GPU,
    /// or a running run whose model still builds, pauses first, at the end
    /// of its step. `None`: the state of this leave is taken already, or
    /// the run has nothing to save.
    pub fn leave(&self, run: &mut Run) -> Result<Option<Write>, String> {
        self.back.set(false);
        if self.taken.get() {
            return Ok(None);
        }
        if let Some(sim) = run.sim.as_mut()
            && (sim.on_gpu() || !sim.ready())
            && sim.phase() == Phase::Running
        {
            sim.pause();
            self.paused.set(true);
        }
        let write = run.take_save()?;
        self.taken.set(true);
        Ok(write)
    }

    /// The app is active again. The next leave takes the state again, and
    /// [`Leave::resume`] continues a run that the leave paused.
    pub fn back(&self) {
        self.taken.set(false);
        if self.paused.get() {
            self.back.set(true);
        }
    }

    /// Continues the run that the leave paused, once the app is active
    /// again. Call it at the return and at each frame.
    pub fn resume(&self, run: &mut Run) {
        if !self.back.take() {
            return;
        }
        self.paused.set(false);
        if let Some(sim) = run.sim.as_mut() {
            sim.resume();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use isotherm_store::WorldFile;
    use isotherm_world::{Planet, World};

    use super::*;
    use crate::run::Simulation;

    fn world() -> World {
        World::flat("Leave", Planet::earth(), 8)
    }

    fn world_file(dir: &Path) -> PathBuf {
        let path = dir.join("world.gpkg");
        WorldFile::create(&path, &world(), "").unwrap();
        path
    }

    fn run(sim: Simulation, path: &Path) -> Run {
        Run {
            sim: Some(sim),
            path: Some(path.to_path_buf()),
            work: None,
        }
    }

    /// Takes the reports of a running run until it passes `step`.
    fn run_past(run: &mut Run, step: u64) {
        let sim = run.sim.as_mut().unwrap();
        let start = Instant::now();
        while sim.step_count() <= step {
            assert!(start.elapsed() < Duration::from_secs(120));
            std::thread::sleep(Duration::from_millis(10));
            sim.frame();
        }
    }

    fn saved_step(path: &Path) -> Option<u64> {
        let (file, _) = WorldFile::open(path).unwrap();
        file.load_run().unwrap().map(|state| state.step)
    }

    #[test]
    fn a_leave_takes_the_state_once_and_another_thread_writes_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = world_file(dir.path());
        let mut run = run(Simulation::new(&world(), 4, 0, false, None), &path);
        run.sim.as_mut().unwrap().run_steps(3);
        let leave = Leave::default();
        // The notifications "will resign active" and "did enter background".
        let write = leave.leave(&mut run).unwrap().expect("a state to write");
        assert!(leave.leave(&mut run).unwrap().is_none());
        assert_eq!(write.step(), 3);
        std::thread::spawn(move || write.run())
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(saved_step(&path), Some(3));
        // The next leave takes the state again.
        leave.back();
        leave.resume(&mut run);
        run.sim.as_mut().unwrap().run_steps(2);
        let write = leave.leave(&mut run).unwrap().expect("a state to write");
        assert_eq!(write.step(), 5);
    }

    #[test]
    fn a_leave_pauses_a_run_on_the_gpu_and_the_return_continues_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = world_file(dir.path());
        let sim = Simulation::new(&world(), 4, 0, false, None).marked_on_gpu();
        let mut run = run(sim.threaded(), &path);
        run.sim.as_mut().unwrap().resume();
        run_past(&mut run, 0);
        let leave = Leave::default();
        let write = leave.leave(&mut run).unwrap().expect("a state to write");
        let sim = run.sim.as_mut().unwrap();
        assert_eq!(sim.phase(), Phase::Paused);
        // The paused run makes no steps, so the state holds all its work.
        let step = sim.step_count();
        assert_eq!(write.step(), step);
        std::thread::sleep(Duration::from_millis(200));
        sim.frame();
        assert_eq!(sim.step_count(), step);
        write.run().unwrap();
        assert_eq!(saved_step(&path), Some(step));
        // A frame that holds the run at the return continues it later.
        leave.back();
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Paused);
        leave.resume(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run_past(&mut run, step);
        // A later frame does not continue a run that the user paused.
        run.sim.as_mut().unwrap().pause();
        leave.resume(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Paused);
    }

    #[test]
    fn a_leave_pauses_a_run_whose_model_still_builds() {
        let dir = tempfile::tempdir().unwrap();
        let path = world_file(dir.path());
        let mut run = run(Simulation::new(&world(), 4, 0, true, None), &path);
        run.sim.as_mut().unwrap().resume();
        let leave = Leave::default();
        assert!(!run.sim.as_ref().unwrap().ready());
        assert!(leave.leave(&mut run).unwrap().is_none());
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Paused);
        leave.back();
        leave.resume(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run_past(&mut run, 0);
    }

    #[test]
    fn a_run_on_the_cpu_goes_on_when_the_app_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let path = world_file(dir.path());
        let sim = Simulation::new(&world(), 4, 0, false, None).threaded();
        let mut run = run(sim, &path);
        run.sim.as_mut().unwrap().resume();
        run_past(&mut run, 0);
        let leave = Leave::default();
        let write = leave.leave(&mut run).unwrap().expect("a state to write");
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run_past(&mut run, write.step());
        leave.back();
        leave.resume(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run.sim.as_mut().unwrap().pause();
    }
}
