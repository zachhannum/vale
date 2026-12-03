//! A run of the climate model: inline for tests, or on a worker thread that
//! steps while the run goes on. The state of the
//! run, the capsule that shows it, and the maps that the globe shows.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::Instant;

use isotherm_fields::{Field, Means, Output, Period};
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::{
    Grid, Model, Params, RunEnd, RunState, STEPS_PER_MONTH, STEPS_PER_YEAR, Stepper, YearSummary,
};
use isotherm_world::World;
use vale_shell::files::Files;
use vale_shell::workcopy::WorkCopy;

use crate::worlds::IsothermWorld;

/// The steps of each frame of an inline run: one model month.
const INLINE_STEPS: u64 = STEPS_PER_MONTH as u64;

/// The state of the run of the open world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The world has no run.
    None,
    Running,
    Paused,
    /// The run stopped because the yearly global mean stopped changing.
    Stable,
    /// The run stopped with a value that is not finite or not physical.
    Failed,
}

/// What the run capsule shows. A year is the count of finished model
/// years.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapsuleState {
    NoRun,
    Running(u64),
    Paused(u64),
    Stable(u64),
    /// The settings changed after the run.
    OutOfDate,
    Failed,
}

impl CapsuleState {
    /// The state of the capsule for a run in `phase` at `year`. `stale`:
    /// the settings differ from the settings of the run.
    pub fn of(phase: Phase, year: u64, stale: bool) -> CapsuleState {
        if stale && phase != Phase::None {
            return CapsuleState::OutOfDate;
        }
        match phase {
            Phase::None => CapsuleState::NoRun,
            Phase::Running => CapsuleState::Running(year),
            Phase::Paused => CapsuleState::Paused(year),
            Phase::Stable => CapsuleState::Stable(year),
            Phase::Failed => CapsuleState::Failed,
        }
    }

    /// The text of the capsule.
    pub fn text(self) -> String {
        match self {
            CapsuleState::NoRun => "Run climate".to_owned(),
            CapsuleState::Running(year) => format!("Year {year}"),
            CapsuleState::Paused(year) => format!("Paused · year {year}"),
            CapsuleState::Stable(year) => format!("Stable · year {year}"),
            CapsuleState::OutOfDate => "Run".to_owned(),
            CapsuleState::Failed => "Run failed".to_owned(),
        }
    }

    /// The text of the capsule on a compact screen.
    pub fn short_text(self) -> String {
        match self {
            CapsuleState::Running(year) | CapsuleState::Paused(year) => format!("Year {year}"),
            CapsuleState::Stable(_) => "Stable".to_owned(),
            CapsuleState::Failed => "Failed".to_owned(),
            _ => self.text(),
        }
    }
}

/// The monthly and yearly maps of each output that the globe shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    pub outputs: Vec<Output>,
    pub fields: Vec<Field>,
}

impl Maps {
    /// The maps of a run: the mean of the last years of a stable run, else
    /// the last finished year. `None` before the first year ends.
    pub fn of(means: &Means, end: Option<RunEnd>) -> Option<Maps> {
        let fields = isotherm_sim::result_fields(means, end)?;
        Some(Maps {
            outputs: means.outputs().to_vec(),
            fields,
        })
    }

    /// The newest mean of each month of `means`, also of a year that has
    /// not ended.
    pub fn latest(means: &Means) -> Maps {
        Maps {
            outputs: means.outputs().to_vec(),
            fields: means.fields().to_vec(),
        }
    }

    /// The field of an output, if the run makes it.
    pub fn field(&self, output: Output) -> Option<&Field> {
        let i = self.outputs.iter().position(|&o| o == output)?;
        self.fields.get(i)
    }

    /// The face size of the maps.
    pub fn face_size(&self) -> Option<usize> {
        self.fields.first().map(|f| f.face_size)
    }

    /// A copy of the maps of `outputs` that the run makes.
    pub fn only(&self, outputs: &[Output]) -> Maps {
        let (outputs, fields) = (outputs.iter())
            .filter_map(|&o| Some((o, self.field(o)?.clone())))
            .unzip();
        Maps { outputs, fields }
    }
}

/// What the run gives at the end of a model year.
struct YearReport {
    summary: Option<YearSummary>,
    maps: Option<Maps>,
}

/// What the run tells the app after a model month.
struct Report {
    step: u64,
    /// The time of one step, in milliseconds.
    ms_per_step: f64,
    year: Option<YearReport>,
    end: Option<RunEnd>,
    /// Why a run that failed failed.
    failure: Option<String>,
}

/// The reason of a run whose climate went out of range.
pub const OUT_OF_RANGE: &str = "The climate of the run went out of range.";
/// The reason of a run whose thread stopped with no message.
pub const STOPPED: &str = "The run stopped unexpectedly.";

/// The first line of `text`, at most 160 characters long, as a reason in
/// the Run panel.
fn reason(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(STOPPED)
        .trim();
    match line.char_indices().nth(160) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

/// The message of a panic.
fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| STOPPED.to_owned())
}

enum Job {
    Resume,
    Pause,
    Snapshot,
}

enum Reply {
    Report(Report),
    Snapshot(Box<RunState>),
}

struct Worker {
    jobs: Option<Sender<Job>>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Engine {
    Inline(Box<dyn Stepper>),
    Worker(Worker),
}

/// Runs up to `steps` steps, at most to the end of the month, and gives the
/// report. A panic of the model ends the run with its message.
fn advance(model: &mut dyn Stepper, steps: u64) -> Report {
    let start = Instant::now();
    let before = model.step_count();
    let per_month = u64::from(STEPS_PER_MONTH);
    let to_month_end = per_month - before % per_month;
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        model.run(steps.min(to_month_end))
    }));
    let took = match ran {
        Ok(took) => took,
        Err(panic) => {
            let text = panic_text(panic.as_ref());
            eprintln!("isotherm run failed: {text}");
            return Report {
                step: before,
                ms_per_step: 0.0,
                year: None,
                end: Some(RunEnd::Failed),
                failure: Some(reason(&text)),
            };
        }
    };
    let ms_per_step = start.elapsed().as_secs_f64() * 1000.0 / took.max(1) as f64;
    let per_year = u64::from(STEPS_PER_YEAR);
    let year_ended = model.step_count() / per_year != before / per_year;
    let end = model.end();
    let year = (year_ended || end == Some(RunEnd::Stable)).then(|| YearReport {
        summary: model.years().last().copied(),
        maps: Maps::of(model.means(), end),
    });
    let failure = (end == Some(RunEnd::Failed)).then(|| {
        model.failure().map_or_else(
            || OUT_OF_RANGE.to_owned(),
            |text| {
                eprintln!("isotherm run failed: {text}");
                reason(&text)
            },
        )
    });
    Report {
        step: model.step_count(),
        ms_per_step,
        year,
        end,
        failure,
    }
}

/// The run of a model that did not build. It has failed and takes no step.
struct Broken {
    face_size: usize,
    means: isotherm_fields::Means,
    key: u64,
}

impl Broken {
    fn new(face_size: usize) -> Broken {
        Broken {
            face_size,
            means: isotherm_fields::Means::new(2, &isotherm_fields::Output::ALL),
            key: 0,
        }
    }
}

impl Stepper for Broken {
    fn run(&mut self, _steps: u64) -> u64 {
        0
    }
    fn end(&self) -> Option<RunEnd> {
        Some(RunEnd::Failed)
    }
    fn years(&self) -> &[YearSummary] {
        &[]
    }
    fn means(&self) -> &isotherm_fields::Means {
        &self.means
    }
    fn step_count(&self) -> u64 {
        0
    }
    fn face_size(&self) -> usize {
        self.face_size
    }
    fn settings_key(&self) -> u64 {
        self.key
    }
    fn set_settings_key(&mut self, key: u64) {
        self.key = key;
    }
    fn iterations(&self) -> usize {
        0
    }
    fn snapshot(&mut self) -> RunState {
        unreachable!("a failed run has no state")
    }
}

/// A run of the model and its controls.
pub struct Simulation {
    phase: Phase,
    face_size: usize,
    settings_key: u64,
    step: u64,
    ms_per_step: f64,
    years: Vec<YearSummary>,
    /// The maps of a year that ended, until the app takes them.
    news: Option<Maps>,
    on_gpu: bool,
    /// Why the run failed, once it failed.
    failure: Option<String>,
    engine: Engine,
}

impl Simulation {
    /// A new paused run at face size `face_size`, from the fixed initial
    /// state of the world. `settings_key`: the key of the settings of the
    /// world. `threaded`: the steps run on a worker thread. `gpu`: the
    /// steps run on this GPU, or on the CPU if the GPU model does not
    /// start.
    pub fn new(
        world: &World,
        face_size: usize,
        settings_key: u64,
        threaded: bool,
        gpu: Option<&Gpu>,
    ) -> Simulation {
        Simulation::new_with_core(world, face_size, settings_key, threaded, gpu, None)
    }

    /// The same with the core grid `core` of the CPU model, or its default
    /// if `None`.
    pub fn new_with_core(
        world: &World,
        face_size: usize,
        settings_key: u64,
        threaded: bool,
        gpu: Option<&Gpu>,
        core: Option<usize>,
    ) -> Simulation {
        let mut failure = None;
        // With no core grid, the face size picks the air, as on the CPU.
        let (mut model, on_gpu): (Box<dyn Stepper>, bool) = match gpu.map(|gpu| match core {
            Some(_) => GpuModel::with_core(gpu, world, face_size, core),
            None => GpuModel::new(gpu, world, face_size),
        }) {
            Some(Ok(model)) => (Box::new(model), true),
            failed => {
                if let Some(Err(error)) = failed {
                    eprintln!("The GPU model did not start: {error}");
                }
                // A world with no number in a parameter can panic in
                // the first state.
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match core {
                    Some(core) => Model::with_core(world, face_size, Params::earth(), core),
                    None => Model::new(world, face_size),
                }));
                match built {
                    Ok(model) => (Box::new(model) as Box<dyn Stepper>, false),
                    Err(panic) => {
                        let text = panic_text(panic.as_ref());
                        eprintln!("isotherm run failed: {text}");
                        failure = Some(OUT_OF_RANGE.to_owned());
                        (Box::new(Broken::new(face_size)), false)
                    }
                }
            }
        };
        model.set_settings_key(settings_key);
        let mut sim = Simulation::with_model(model, on_gpu, threaded);
        sim.failure = failure;
        sim
    }

    /// A paused run that continues a saved state, on `gpu` if it is given
    /// and the GPU model starts.
    pub fn restore(
        world: &World,
        state: RunState,
        threaded: bool,
        gpu: Option<&Gpu>,
    ) -> Result<Simulation, String> {
        Simulation::restore_with_core(world, state, threaded, gpu, None)
    }

    /// The same with the core grid `core` of the CPU model.
    pub fn restore_with_core(
        world: &World,
        state: RunState,
        threaded: bool,
        gpu: Option<&Gpu>,
        core: Option<usize>,
    ) -> Result<Simulation, String> {
        if let Some(Ok(model)) =
            gpu.map(|gpu| GpuModel::restore_with_core(gpu, world, state.clone(), core))
        {
            return Ok(Simulation::with_model(Box::new(model), true, threaded));
        }
        Ok(Simulation::with_model(
            Box::new(Model::restore_with_core(world, state, core)?),
            false,
            threaded,
        ))
    }

    fn with_model(model: Box<dyn Stepper>, on_gpu: bool, threaded: bool) -> Simulation {
        let phase = match model.end() {
            Some(RunEnd::Stable) => Phase::Stable,
            Some(RunEnd::Failed) => Phase::Failed,
            None => Phase::Paused,
        };
        let news = Maps::of(model.means(), model.end());
        let sim = Simulation {
            phase,
            face_size: model.face_size(),
            settings_key: model.settings_key(),
            step: model.step_count(),
            ms_per_step: 0.0,
            years: model.years().to_vec(),
            news,
            on_gpu,
            failure: None,
            engine: Engine::Inline(model),
        };
        if threaded { sim.threaded() } else { sim }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn face_size(&self) -> usize {
        self.face_size
    }

    /// True if the steps run on the GPU.
    pub fn on_gpu(&self) -> bool {
        self.on_gpu
    }

    /// The key of the settings that the run started with.
    pub fn settings_key(&self) -> u64 {
        self.settings_key
    }

    pub fn step_count(&self) -> u64 {
        self.step
    }

    /// The count of finished model years.
    pub fn year(&self) -> u64 {
        self.step / u64::from(STEPS_PER_YEAR)
    }

    pub fn ms_per_step(&self) -> f64 {
        self.ms_per_step
    }

    /// The global means of each finished year.
    pub fn years(&self) -> &[YearSummary] {
        &self.years
    }

    /// Continues a paused run.
    pub fn resume(&mut self) {
        if self.phase != Phase::Paused {
            return;
        }
        self.phase = Phase::Running;
        if let Engine::Worker(worker) = &self.engine {
            send(worker, Job::Resume);
        }
    }

    /// Pauses a running run. A worker ends its step first.
    pub fn pause(&mut self) {
        if self.phase != Phase::Running {
            return;
        }
        self.phase = Phase::Paused;
        if let Engine::Worker(worker) = &self.engine {
            send(worker, Job::Pause);
        }
    }

    /// Takes the reports of the worker, or steps an inline run by one month
    /// while it runs.
    pub fn frame(&mut self) {
        let running = self.phase == Phase::Running;
        let mut reports = Vec::new();
        match &mut self.engine {
            Engine::Inline(model) => {
                if running {
                    reports.push(advance(model.as_mut(), INLINE_STEPS));
                }
            }
            Engine::Worker(worker) => loop {
                match worker.replies.try_recv() {
                    Ok(Reply::Report(report)) => reports.push(report),
                    Ok(Reply::Snapshot(_)) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if running {
                            self.phase = Phase::Failed;
                            self.failure.get_or_insert_with(|| STOPPED.to_owned());
                        }
                        break;
                    }
                }
            },
        }
        for report in reports {
            self.take_report(report);
        }
    }

    fn take_report(&mut self, report: Report) {
        self.step = report.step;
        self.ms_per_step = report.ms_per_step;
        if let Some(year) = report.year {
            if let Some(summary) = year.summary
                && self.years.len() < (self.step / u64::from(STEPS_PER_YEAR)) as usize
            {
                self.years.push(summary);
            }
            if year.maps.is_some() {
                self.news = year.maps;
            }
        }
        match report.end {
            Some(RunEnd::Stable) => self.phase = Phase::Stable,
            Some(RunEnd::Failed) => {
                self.phase = Phase::Failed;
                self.failure = Some(report.failure.unwrap_or_else(|| OUT_OF_RANGE.to_owned()));
            }
            None => {}
        }
    }

    /// Why the run failed, once it failed.
    pub fn failure(&self) -> Option<&str> {
        self.failure
            .as_deref()
            .filter(|_| self.phase == Phase::Failed)
    }

    /// Runs up to `steps` steps, or to the end of the run, and waits for
    /// them. The run is paused after.
    pub fn run_steps(&mut self, steps: u64) {
        let target = self.step + steps;
        if self.phase == Phase::Paused {
            self.phase = Phase::Running;
        }
        while self.phase == Phase::Running && self.step < target {
            let left = target - self.step;
            let report = match &mut self.engine {
                Engine::Inline(model) => Some(advance(model.as_mut(), left)),
                Engine::Worker(worker) => {
                    // A worker runs whole months, so it can pass the target.
                    send(worker, Job::Resume);
                    loop {
                        match worker.replies.recv() {
                            Ok(Reply::Report(report)) => break Some(report),
                            Ok(Reply::Snapshot(_)) => {}
                            Err(_) => break None,
                        }
                    }
                }
            };
            match report {
                Some(report) => self.take_report(report),
                None => {
                    self.phase = Phase::Failed;
                    self.failure.get_or_insert_with(|| STOPPED.to_owned());
                }
            }
        }
        if self.phase == Phase::Running {
            self.pause();
        }
    }

    /// The same run on a worker thread.
    pub fn threaded(self) -> Simulation {
        match self.engine {
            Engine::Inline(model) => {
                let worker = spawn(model);
                if self.phase == Phase::Running {
                    send(&worker, Job::Resume);
                }
                Simulation {
                    engine: Engine::Worker(worker),
                    ..self
                }
            }
            Engine::Worker(_) => self,
        }
    }

    /// The maps of a year that ended since the last call.
    pub fn take_maps(&mut self) -> Option<Maps> {
        self.news.take()
    }

    /// The state of the run. Waits for the step of a worker to end.
    pub fn snapshot(&mut self) -> Result<RunState, String> {
        let lost = || "The model stopped.".to_owned();
        let worker = match &mut self.engine {
            Engine::Inline(model) => return Ok(model.snapshot()),
            Engine::Worker(worker) => worker,
        };
        if !send(worker, Job::Snapshot) {
            return Err(lost());
        }
        let mut reports = Vec::new();
        let state = loop {
            match worker.replies.recv().map_err(|_| lost())? {
                Reply::Report(report) => reports.push(report),
                Reply::Snapshot(state) => break *state,
            }
        };
        for report in reports {
            self.take_report(report);
        }
        Ok(state)
    }
}

/// The area-weighted global mean of the yearly mean temperature, and the
/// mean within 10° of the equator minus the mean poleward of 70°, in °C.
/// `None` before the first year ends.
pub fn summary(maps: &Maps) -> Option<(f64, f64)> {
    let field = maps.field(Output::Temperature)?;
    let year = field.get(Period::Year)?;
    let grid = Grid::new(field.face_size);
    let (mut all, mut eq, mut pole) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    for (i, &t) in year.iter().enumerate() {
        let (lat, _) = grid.lat_lon(i);
        let (a, t) = (grid.area(i), f64::from(t));
        let lat = lat.to_degrees().abs();
        for (sum, take) in [
            (&mut all, true),
            (&mut eq, lat < 10.0),
            (&mut pole, lat > 70.0),
        ] {
            if take {
                sum[0] += a * t;
                sum[1] += a;
            }
        }
    }
    let mean = |s: [f64; 2]| s[0] / s[1];
    Some((mean(all), mean(eq) - mean(pole)))
}

/// The run of the open world, and the database that a save writes. The
/// app and the save of the iOS life cycle share it.
#[derive(Default)]
pub struct Run {
    pub sim: Option<Simulation>,
    /// The open database: the world file, or its working copy.
    pub path: Option<PathBuf>,
    /// The working copy of a world file in iCloud Drive.
    pub work: Option<WorkCopy>,
}

impl Run {
    /// Writes the state of the run to the world file. A run of a world with
    /// no file is not saved.
    pub fn save(&mut self) -> Result<(), String> {
        let (Some(sim), Some(path)) = (self.sim.as_mut(), &self.path) else {
            return Ok(());
        };
        let state = sim.snapshot()?;
        isotherm_store::RunFile::open(path)
            .and_then(|mut file| file.save_run(&state))
            .map_err(|e| format!("Could not save the run: {e}."))?;
        self.changed();
        Ok(())
    }

    /// Notes a change of the working copy.
    pub fn changed(&mut self) {
        if let Some(work) = &mut self.work {
            work.mark_changed(Instant::now());
        }
    }

    /// True if the working copy waits long enough for its write back.
    pub fn write_back_due(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.due(Instant::now()))
    }

    /// Copies the changed working copy to the world file.
    pub fn write_back(&mut self, files: &dyn Files) -> Result<(), String> {
        let Some(work) = &mut self.work else {
            return Ok(());
        };
        work.write_back(files, &IsothermWorld)
            .map_err(|e| format!("Could not save the world to iCloud Drive: {e}."))
    }
}

fn send(worker: &Worker, job: Job) -> bool {
    worker
        .jobs
        .as_ref()
        .is_some_and(|jobs| jobs.send(job).is_ok())
}

/// The thread of a run. While the run goes on, it steps with no wait, reads
/// its jobs between two steps, and sends a report at the end of each month.
/// It stops at the end of the run.
fn spawn(mut model: Box<dyn Stepper>) -> Worker {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (outbox, replies) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("isotherm-model".to_owned())
        .spawn(move || {
            let mut resumed = false;
            // The report of the last step, before the month ends, and the
            // time of the steps of the month so far.
            let mut pending: Option<Report> = None;
            let (mut month_ms, mut month_steps) = (0.0, 0u32);
            loop {
                let job = if resumed {
                    match inbox.try_recv() {
                        Ok(job) => Some(job),
                        Err(TryRecvError::Empty) => None,
                        Err(TryRecvError::Disconnected) => break,
                    }
                } else {
                    match inbox.recv() {
                        Ok(job) => Some(job),
                        Err(_) => break,
                    }
                };
                let mut replies = Vec::new();
                match job {
                    Some(Job::Resume) => resumed = model.end().is_none(),
                    Some(Job::Pause) => resumed = false,
                    Some(Job::Snapshot) => {}
                    None => {
                        let report = advance(model.as_mut(), 1);
                        month_ms += report.ms_per_step;
                        month_steps += 1;
                        if report.end.is_some() {
                            resumed = false;
                        }
                        pending = Some(report);
                    }
                }
                // A month that ends, a pause, or a snapshot sends the
                // report of the steps so far.
                let send_report = match job {
                    None => pending.as_ref().is_some_and(|r| {
                        r.end.is_some() || r.step.is_multiple_of(u64::from(STEPS_PER_MONTH))
                    }),
                    Some(Job::Resume) => false,
                    Some(Job::Pause | Job::Snapshot) => true,
                };
                if send_report && let Some(mut report) = pending.take() {
                    report.ms_per_step = month_ms / f64::from(month_steps);
                    (month_ms, month_steps) = (0.0, 0);
                    replies.push(Reply::Report(report));
                }
                if matches!(job, Some(Job::Snapshot)) {
                    replies.push(Reply::Snapshot(Box::new(model.snapshot())));
                }
                if replies.into_iter().any(|reply| outbox.send(reply).is_err()) {
                    break;
                }
            }
        })
        .ok();
    Worker {
        jobs: Some(jobs),
        replies,
        thread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isotherm_world::Planet;
    use std::time::Duration;

    fn world() -> World {
        World::flat("Sim", Planet::earth(), 8)
    }

    /// A run that fails in its first step: by a panic, by an error of its
    /// device, or by a climate out of range.
    struct Faulty {
        kind: u8,
        means: isotherm_fields::Means,
        end: Option<RunEnd>,
    }

    impl Stepper for Faulty {
        fn run(&mut self, _steps: u64) -> u64 {
            if self.kind == 0 {
                panic!("the buffer does not map\nmore detail");
            }
            self.end = Some(RunEnd::Failed);
            1
        }
        fn end(&self) -> Option<RunEnd> {
            self.end
        }
        fn years(&self) -> &[YearSummary] {
            &[]
        }
        fn means(&self) -> &isotherm_fields::Means {
            &self.means
        }
        fn step_count(&self) -> u64 {
            0
        }
        fn face_size(&self) -> usize {
            2
        }
        fn settings_key(&self) -> u64 {
            0
        }
        fn set_settings_key(&mut self, _key: u64) {}
        fn iterations(&self) -> usize {
            0
        }
        fn snapshot(&mut self) -> RunState {
            unreachable!()
        }
        fn failure(&self) -> Option<String> {
            (self.kind == 1).then(|| "The GPU was lost (Unknown). Ended".to_owned())
        }
    }

    fn faulty(kind: u8, threaded: bool) -> Simulation {
        let model = Faulty {
            kind,
            means: isotherm_fields::Means::new(2, &isotherm_fields::Output::ALL),
            end: None,
        };
        Simulation::with_model(Box::new(model), kind == 1, threaded)
    }

    #[test]
    fn a_failed_run_gives_its_reason() {
        let cases = [
            (0, "the buffer does not map"),
            (1, "The GPU was lost (Unknown). Ended"),
            (2, OUT_OF_RANGE),
        ];
        for threaded in [false, true] {
            for (kind, reason) in cases {
                let mut sim = faulty(kind, threaded);
                assert_eq!(sim.failure(), None);
                sim.run_steps(30);
                assert_eq!(sim.phase(), Phase::Failed, "{kind} {threaded}");
                assert_eq!(sim.failure(), Some(reason), "{kind} {threaded}");
            }
        }
    }

    #[test]
    fn a_reason_is_one_short_line() {
        assert_eq!(reason("\n  first line \nsecond"), "first line");
        assert_eq!(reason(&"x".repeat(300)).chars().count(), 161);
        assert_eq!(reason(""), STOPPED);
    }

    #[test]
    fn a_worker_and_an_inline_run_give_the_same_state() {
        let world = world();
        let mut worker = Simulation::new(&world, 4, 7, true, None);
        worker.resume();
        while worker.step_count() < 40 {
            worker.frame();
            std::thread::yield_now();
        }
        worker.pause();
        let b = worker.snapshot().unwrap();
        assert_eq!(worker.step_count(), b.step);
        // The worker can pause in the middle of a month.
        let mut inline = Simulation::new(&world, 4, 7, false, None);
        inline.run_steps(b.step);
        assert_eq!(inline.snapshot().unwrap(), b);
        assert_eq!(b.settings_key, 7);
    }

    /// Polls `sim` every `interval` until it has `years` finished years.
    fn poll_years(sim: &mut Simulation, years: usize, interval: Duration) {
        let start = Instant::now();
        while sim.years().len() < years {
            assert!(
                start.elapsed() < Duration::from_secs(600),
                "the run is too slow"
            );
            std::thread::sleep(interval);
            sim.frame();
        }
    }

    #[test]
    fn a_worker_steps_with_no_frames() {
        let mut sim = Simulation::new(&world(), 4, 0, true, None);
        sim.resume();
        sim.frame();
        let before = sim.step_count();
        // The worker steps while the test waits, with no frame between.
        let want = before + 2 * u64::from(STEPS_PER_MONTH);
        let start = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(100));
            sim.frame();
            if sim.step_count() >= want {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "{before} {}",
                sim.step_count()
            );
        }
    }

    #[test]
    fn a_run_gives_the_same_years_at_each_frame_rate() {
        let world = world();
        let mut fast = Simulation::new(&world, 4, 0, true, None);
        let mut slow = Simulation::new(&world, 4, 0, true, None);
        fast.resume();
        slow.resume();
        poll_years(&mut fast, 2, Duration::ZERO);
        poll_years(&mut slow, 2, Duration::from_millis(100));
        assert_eq!(fast.years()[..2], slow.years()[..2]);
    }

    #[test]
    fn a_paused_run_does_not_advance() {
        let mut sim = Simulation::new(&world(), 4, 0, false, None);
        sim.frame();
        assert_eq!(sim.step_count(), 0);
        assert_eq!(sim.phase(), Phase::Paused);
        sim.resume();
        sim.frame();
        assert_eq!(sim.step_count(), u64::from(STEPS_PER_MONTH));
        sim.pause();
        sim.frame();
        assert_eq!(sim.step_count(), u64::from(STEPS_PER_MONTH));
    }

    #[test]
    fn the_maps_change_at_the_end_of_each_year() {
        let mut sim = Simulation::new(&world(), 4, 0, false, None);
        assert!(sim.take_maps().is_none());
        sim.run_steps(u64::from(STEPS_PER_YEAR) - 1);
        assert!(sim.take_maps().is_none());
        sim.run_steps(1);
        let maps = sim.take_maps().expect("the maps of year 1");
        assert!(
            maps.field(Output::Temperature)
                .unwrap()
                .get(Period::Year)
                .is_some()
        );
        assert_eq!(sim.years().len(), 1);
        assert_eq!(sim.year(), 1);
        assert_eq!(sim.phase(), Phase::Paused);
    }

    #[test]
    fn the_capsule_text_of_each_state() {
        let cases = [
            (Phase::None, false, "Run climate"),
            (Phase::Running, false, "Year 14"),
            (Phase::Paused, false, "Paused · year 14"),
            (Phase::Stable, false, "Stable · year 14"),
            (Phase::Failed, false, "Run failed"),
            (Phase::Stable, true, "Run"),
            (Phase::None, true, "Run climate"),
        ];
        for (phase, stale, text) in cases {
            assert_eq!(CapsuleState::of(phase, 14, stale).text(), text);
        }
    }
}
