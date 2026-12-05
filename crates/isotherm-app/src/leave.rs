//! The save of the run when the app leaves the foreground. iOS sends two
//! notifications for one leave, and ends an app whose main thread waits
//! too long. The main thread takes the state of the run once for each
//! leave, and another thread writes it.

use crate::run::{Phase, Run, Write};

/// The state of one leave of the foreground.
#[derive(Debug, Default)]
pub struct Leave {
    /// The state of the run of this leave is taken.
    taken: bool,
    /// The leave paused a run on the GPU.
    paused: bool,
}

impl Leave {
    /// Takes the state of the run at the first call of a leave. iOS does
    /// not allow GPU work in the background, so a running run on the GPU
    /// pauses first, at the end of its step. `None`: the state of this
    /// leave is taken already, or the run has nothing to save.
    pub fn leave(&mut self, run: &mut Run) -> Result<Option<Write>, String> {
        if self.taken {
            return Ok(None);
        }
        if let Some(sim) = run.sim.as_mut()
            && sim.on_gpu()
            && sim.phase() == Phase::Running
        {
            sim.pause();
            self.paused = true;
        }
        self.taken = true;
        run.take_save()
    }

    /// The app is active again. A run that the leave paused continues.
    pub fn back(&mut self, run: &mut Run) {
        self.taken = false;
        if std::mem::take(&mut self.paused)
            && let Some(sim) = run.sim.as_mut()
        {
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
        let mut leave = Leave::default();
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
        leave.back(&mut run);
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
        let mut leave = Leave::default();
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
        leave.back(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run_past(&mut run, step);
    }

    #[test]
    fn a_run_on_the_cpu_goes_on_when_the_app_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let path = world_file(dir.path());
        let sim = Simulation::new(&world(), 4, 0, false, None).threaded();
        let mut run = run(sim, &path);
        run.sim.as_mut().unwrap().resume();
        run_past(&mut run, 0);
        let mut leave = Leave::default();
        let write = leave.leave(&mut run).unwrap().expect("a state to write");
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run_past(&mut run, write.step());
        leave.back(&mut run);
        assert_eq!(run.sim.as_ref().unwrap().phase(), Phase::Running);
        run.sim.as_mut().unwrap().pause();
    }
}
