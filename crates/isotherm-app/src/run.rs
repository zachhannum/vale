//! A run of the climate model: inline for tests, or on a worker thread that
//! steps while the run goes on. The state of the
//! run, the capsule that shows it, and the maps that the globe shows.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use isotherm_fields::{Field, Means, Output, Period};
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::timing::{EACH_MONTH, Lap};
use isotherm_sim::{
    Grid, Model, Params, RunEnd, RunState, STEPS_PER_MONTH, STEPS_PER_YEAR, Stepper, Timing,
    YearSummary,
};
use isotherm_world::World;
use vale_shell::files::Files;
use vale_shell::workcopy::WorkCopy;

use crate::finish::Finishing;
use crate::worlds::IsothermWorld;

/// The longest time between two reports of a worker.
const REPORT_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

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
    /// The run stopped because the yearly global mean stopped changing for
    /// many years, but the radiation is not balanced.
    Unbalanced,
}

/// How far a run is: the count of finished model years, and the model days
/// that are done in the current year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub year: u64,
    pub day: u32,
}

impl Progress {
    /// The progress after `step` steps. A step is one model day.
    pub fn of_step(step: u64) -> Progress {
        let per_year = u64::from(STEPS_PER_YEAR);
        Progress {
            year: step / per_year,
            day: (step % per_year) as u32,
        }
    }

    /// The fraction of the days of the year that are done.
    pub fn fraction(self) -> f32 {
        self.day as f32 / STEPS_PER_YEAR as f32
    }

    /// The current month of the year, from 0 to 11.
    pub fn month(self) -> usize {
        (self.day / STEPS_PER_MONTH).min(11) as usize
    }
}

/// What the run capsule shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapsuleState {
    NoRun,
    /// A run that has no finished model day: the build of the model and
    /// the spin-up.
    Preparing,
    Running(Progress),
    Paused(Progress),
    /// A stable run, with its count of finished years.
    Stable(u64),
    /// The settings changed after the run.
    OutOfDate,
    Failed,
    /// A run whose temperature stopped changing with its radiation not
    /// balanced, with its count of finished years.
    Unbalanced(u64),
}

impl CapsuleState {
    /// The state of the capsule for a run in `phase` after `step` steps.
    /// `stale`: the settings differ from the settings of the run.
    pub fn of(phase: Phase, step: u64, stale: bool) -> CapsuleState {
        if stale && phase != Phase::None {
            return CapsuleState::OutOfDate;
        }
        let progress = Progress::of_step(step);
        match phase {
            Phase::None => CapsuleState::NoRun,
            Phase::Running if step == 0 => CapsuleState::Preparing,
            Phase::Running => CapsuleState::Running(progress),
            Phase::Paused => CapsuleState::Paused(progress),
            Phase::Stable => CapsuleState::Stable(progress.year),
            Phase::Failed => CapsuleState::Failed,
            Phase::Unbalanced => CapsuleState::Unbalanced(progress.year),
        }
    }

    /// The progress through the year that the ring of the capsule shows.
    pub fn progress(self) -> Option<Progress> {
        match self {
            CapsuleState::Running(p) | CapsuleState::Paused(p) => Some(p),
            _ => None,
        }
    }

    /// The text of the capsule.
    pub fn text(self) -> String {
        let month = |p: Progress| crate::app::MONTH_NAMES[p.month()];
        match self {
            CapsuleState::NoRun => "Run climate".to_owned(),
            CapsuleState::Preparing => PREPARING.to_owned(),
            CapsuleState::Running(p) => format!("Year {} · {}", p.year, month(p)),
            CapsuleState::Paused(p) => format!("Paused · year {} · {}", p.year, month(p)),
            CapsuleState::Stable(year) => format!("Stable · year {year}"),
            CapsuleState::OutOfDate => "Run".to_owned(),
            CapsuleState::Failed => "Run failed".to_owned(),
            CapsuleState::Unbalanced(year) => format!("Unbalanced · year {year}"),
        }
    }

    /// The text of the capsule on a compact screen.
    pub fn short_text(self) -> String {
        match self {
            CapsuleState::Running(p) | CapsuleState::Paused(p) => {
                format!("Year {} · {}", p.year, crate::explore::MONTHS[p.month()])
            }
            CapsuleState::Stable(_) => "Stable".to_owned(),
            CapsuleState::Failed => "Failed".to_owned(),
            CapsuleState::Unbalanced(_) => "Unbalanced".to_owned(),
            _ => self.text(),
        }
    }
}

/// The text of the capsule while the model builds and spins up.
pub const PREPARING: &str = "Preparing…";

/// The monthly and yearly maps of each output that the globe shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    pub outputs: Vec<Output>,
    pub fields: Vec<Field>,
    /// The maps of the finishing step, on the finishing grid.
    pub finished: Option<Box<Maps>>,
}

impl Maps {
    /// The maps of a run: the mean of the last years of a stable run, else
    /// the last finished year. `None` before the first year ends.
    pub fn of(means: &Means, end: Option<RunEnd>) -> Option<Maps> {
        let fields = isotherm_sim::result_fields(means, end)?;
        Some(Maps {
            outputs: means.outputs().to_vec(),
            fields,
            finished: None,
        })
    }

    /// The newest mean of each month of `means`, also of a year that has
    /// not ended.
    pub fn latest(means: &Means) -> Maps {
        Maps {
            outputs: means.outputs().to_vec(),
            fields: means.fields().to_vec(),
            finished: None,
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
        Maps {
            outputs,
            fields,
            finished: None,
        }
    }

    /// The maps that a layer of `outputs` reads: the finished maps if they
    /// hold all of `outputs`, else these maps.
    pub fn for_outputs(&self, outputs: &[Output]) -> &Maps {
        match &self.finished {
            Some(f) if !outputs.is_empty() && outputs.iter().all(|o| f.outputs.contains(o)) => f,
            _ => self,
        }
    }
}

/// The part of the Timing list of the finishing step.
pub const FINISHING: &str = "Finishing";

/// The finishing step of a run, and the months of the year that it
/// finished so far.
#[derive(Default)]
struct Finish {
    finishing: Option<Arc<Finishing>>,
    year: Option<Maps>,
    /// The time of the finishing step of each month.
    timing: Timing,
}

impl Finish {
    /// Sets the finishing step, and gives the finished maps of the result
    /// of `model`.
    fn set(&mut self, finishing: Option<Arc<Finishing>>, model: &dyn Stepper) -> Option<Maps> {
        self.finishing = finishing.filter(|f| f.grid() == model.face_size());
        self.year = None;
        let mut maps = Maps::of(model.means(), model.end())?;
        self.attach(&mut maps, model.end());
        Some(maps)
    }

    /// Finishes the month that ended at the last step of `model`.
    fn month_end(&mut self, model: &dyn Stepper) {
        let Some(finishing) = &self.finishing else {
            return;
        };
        let step = model.step_count();
        let per_month = u64::from(STEPS_PER_MONTH);
        if step == 0 || !step.is_multiple_of(per_month) {
            return;
        }
        let mut clock = Lap::start();
        let m = ((step / per_month - 1) % 12) as usize;
        let year = self.year.get_or_insert_with(|| finishing.empty());
        finishing.month_of(model.means(), m, year);
        clock.lap(&mut self.timing, FINISHING, EACH_MONTH);
    }

    /// Puts the finished maps into `maps`, the maps of a year that ended.
    /// The maps of the last year are the months that the step finished.
    /// A stable or unbalanced run shows the mean of its last years, which
    /// the step finishes at once.
    fn attach(&mut self, maps: &mut Maps, end: Option<RunEnd>) {
        let Some(finishing) = &self.finishing else {
            return;
        };
        let year = self.year.as_ref().filter(|y| {
            !matches!(end, Some(RunEnd::Stable | RunEnd::Unbalanced))
                && y.fields.iter().all(|f| f.filled.iter().all(|&m| m))
        });
        let mut clock = Lap::start();
        maps.finished = match year {
            Some(year) => Some(Box::new(year.clone())),
            None => finishing.maps(maps).map(Box::new),
        };
        clock.extend(&mut self.timing, FINISHING, EACH_MONTH);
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
    /// The time of one step with its share of the finishing step, in
    /// milliseconds.
    ms_per_step: f64,
    /// The times of the parts of the steps so far.
    timing: Option<Timing>,
    year: Option<YearReport>,
    end: Option<RunEnd>,
    /// Why a run that failed failed.
    failure: Option<String>,
}

/// The reason of a run whose climate went out of range.
pub const OUT_OF_RANGE: &str = "The climate of the run went out of range.";
/// The reason of a run whose temperature stopped changing with its
/// radiation not balanced.
pub const UNBALANCED_REASON: &str =
    "The temperature stopped changing, but the planet still gains or loses energy.";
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
    /// A new finishing step, or none.
    Finish(Option<Arc<Finishing>>),
}

enum Reply {
    /// The model is built. `on_gpu`: it runs on the GPU. `failure`: why it
    /// did not build.
    Built {
        on_gpu: bool,
        failure: Option<String>,
    },
    Report(Report),
    Snapshot(Box<RunState>),
    /// The maps of the result with the values of a new finishing step.
    Maps(Box<Maps>),
}

/// A model, whether it runs on the GPU, and why it did not build.
type Built = (Box<dyn Stepper>, bool, Option<String>);

struct Worker {
    jobs: Option<Sender<Job>>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
    /// The model of the thread is built.
    built: bool,
}

impl Drop for Worker {
    /// Waits for the thread to end. A thread that still builds its model
    /// ends on its own after the build.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take()
            && self.built
        {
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
fn advance(model: &mut dyn Stepper, steps: u64, finish: &mut Finish) -> Report {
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
                timing: None,
                year: None,
                end: Some(RunEnd::Failed),
                failure: Some(reason(&text)),
            };
        }
    };
    let per_year = u64::from(STEPS_PER_YEAR);
    let year_ended = model.step_count() / per_year != before / per_year;
    let end = model.end();
    if took > 0 && end != Some(RunEnd::Failed) {
        finish.month_end(model);
    }
    let steady = matches!(end, Some(RunEnd::Stable | RunEnd::Unbalanced));
    let year = (year_ended || steady).then(|| YearReport {
        summary: model.years().last().copied(),
        maps: Maps::of(model.means(), end).map(|mut maps| {
            finish.attach(&mut maps, end);
            maps
        }),
    });
    let ms_per_step = start.elapsed().as_secs_f64() * 1000.0 / took.max(1) as f64;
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
        timing: model.timing().map(|t| t.joined(&finish.timing)),
        year,
        end,
        failure,
    }
}

/// The saved state of a run with no model. It keeps its result and takes
/// no step.
struct Kept(RunState);

impl Stepper for Kept {
    fn run(&mut self, _steps: u64) -> u64 {
        0
    }
    fn end(&self) -> Option<RunEnd> {
        self.0.end
    }
    fn years(&self) -> &[YearSummary] {
        &self.0.years
    }
    fn means(&self) -> &isotherm_fields::Means {
        &self.0.means
    }
    fn step_count(&self) -> u64 {
        self.0.step
    }
    fn face_size(&self) -> usize {
        self.0.face_size
    }
    fn settings_key(&self) -> u64 {
        self.0.settings_key
    }
    fn set_settings_key(&mut self, key: u64) {
        self.0.settings_key = key;
    }
    fn iterations(&self) -> usize {
        0
    }
    fn snapshot(&mut self) -> RunState {
        self.0.clone()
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

/// Builds the model of a new run at face size `face_size`, on `gpu` if it is
/// given and the GPU model starts, else on the CPU, with the constants
/// `params`. A model that does not build is a failed run.
fn build(
    world: &World,
    face_size: usize,
    settings_key: u64,
    gpu: Option<&Gpu>,
    params: Params,
) -> Built {
    let mut failure = None;
    let (mut model, on_gpu): (Box<dyn Stepper>, bool) =
        match gpu.map(|gpu| GpuModel::with_params(gpu, world, face_size, params.clone())) {
            Some(Ok(model)) => (Box::new(model), true),
            failed => {
                if let Some(Err(error)) = failed {
                    eprintln!("The GPU model did not start: {error}");
                }
                // A world with no number in a parameter can panic in the first
                // state.
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    Model::with_params(world, face_size, params)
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
    (model, on_gpu, failure)
}

/// The time of the model days of a run, in the current year and in the
/// finished years. The first day of a run is not timed.
#[derive(Default)]
struct YearTiming {
    year_ms: f64,
    year_days: u64,
    /// The timing of the current year started at its start, not after a
    /// restore in the middle of the year.
    from_start: bool,
    done_ms: f64,
    done_days: u64,
}

impl YearTiming {
    /// The timing of a run that starts or continues after `step` steps.
    fn at(step: u64) -> YearTiming {
        YearTiming {
            from_start: step.is_multiple_of(u64::from(STEPS_PER_YEAR)),
            ..YearTiming::default()
        }
    }

    /// Adds the days of the year that ended to the finished years. A year
    /// that the run timed only in part does not count.
    fn end_year(&mut self) {
        if self.from_start {
            self.done_ms += self.year_ms;
            self.done_days += self.year_days;
        }
        (self.year_ms, self.year_days, self.from_start) = (0.0, 0, true);
    }
}

/// The model days over which the pace of a run is a mean.
const PACE_DAYS: f64 = 30.0;

/// A run of the model and its controls.
pub struct Simulation {
    phase: Phase,
    face_size: usize,
    settings_key: u64,
    step: u64,
    ms_per_step: f64,
    /// The time of one step, in milliseconds, as a mean of the last model
    /// days. `None` before the second day.
    pace_ms: Option<f64>,
    timing: YearTiming,
    /// The times of the parts of the steps of the run, as of the last
    /// report.
    parts: Option<Timing>,
    years: Vec<YearSummary>,
    /// The maps of a year that ended, until the app takes them.
    news: Option<Maps>,
    on_gpu: bool,
    /// Why the run failed, once it failed.
    failure: Option<String>,
    engine: Engine,
    /// The finishing step of an inline run.
    finish: Finish,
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
        Simulation::with_params(
            world,
            face_size,
            settings_key,
            threaded,
            gpu,
            Params::earth(),
        )
    }

    /// [`Simulation::new`] with the constants `params` in place of those of
    /// the Earth.
    pub fn with_params(
        world: &World,
        face_size: usize,
        settings_key: u64,
        threaded: bool,
        gpu: Option<&Gpu>,
        params: Params,
    ) -> Simulation {
        if threaded {
            // The build and the spin-up of the model run on the worker, so
            // the window stays live.
            let world = world.copy();
            let gpu = gpu.cloned();
            let worker = spawn(
                Box::new(move || build(&world, face_size, settings_key, gpu.as_ref(), params)),
                Finish::default(),
            );
            return Simulation {
                phase: Phase::Paused,
                face_size,
                settings_key,
                step: 0,
                ms_per_step: 0.0,
                pace_ms: None,
                timing: YearTiming::at(0),
                parts: None,
                years: Vec::new(),
                news: None,
                on_gpu: false,
                failure: None,
                engine: Engine::Worker(worker),
                finish: Finish::default(),
            };
        }
        let (model, on_gpu, failure) = build(world, face_size, settings_key, gpu, params);
        let mut sim = Simulation::with_model(model, on_gpu, false);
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
        if let Some(Ok(model)) = gpu.map(|gpu| GpuModel::restore(gpu, world, state.clone())) {
            return Ok(Simulation::with_model(Box::new(model), true, threaded));
        }
        Ok(Simulation::with_model(
            Box::new(Model::restore(world, state)?),
            false,
            threaded,
        ))
    }

    /// A run that keeps the result of a saved state and takes no step.
    pub fn kept(state: RunState) -> Simulation {
        Simulation::with_model(Box::new(Kept(state)), false, false)
    }

    fn with_model(model: Box<dyn Stepper>, on_gpu: bool, threaded: bool) -> Simulation {
        let phase = match model.end() {
            Some(RunEnd::Stable) => Phase::Stable,
            Some(RunEnd::Failed) => Phase::Failed,
            Some(RunEnd::Unbalanced) => Phase::Unbalanced,
            None => Phase::Paused,
        };
        let news = Maps::of(model.means(), model.end());
        let sim = Simulation {
            phase,
            face_size: model.face_size(),
            settings_key: model.settings_key(),
            step: model.step_count(),
            ms_per_step: 0.0,
            pace_ms: None,
            timing: YearTiming::at(model.step_count()),
            parts: None,
            years: model.years().to_vec(),
            news,
            on_gpu,
            failure: None,
            engine: Engine::Inline(model),
            finish: Finish::default(),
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

    /// Marks an inline run on the CPU as a run on the GPU, for a test of the
    /// life cycle with no GPU.
    #[cfg(test)]
    pub(crate) fn marked_on_gpu(mut self) -> Simulation {
        self.on_gpu = true;
        self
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

    /// The times of the parts of the steps of the run, as of the last
    /// report.
    pub fn parts(&self) -> Option<&Timing> {
        self.parts.as_ref()
    }

    /// The model is built, and the run can take steps.
    pub fn ready(&self) -> bool {
        match &self.engine {
            Engine::Inline(_) => true,
            Engine::Worker(worker) => worker.built,
        }
    }

    /// The mean time of one model year, in seconds, over the finished years
    /// that this run timed. `None` before the first timed year ends.
    pub fn year_secs(&self) -> Option<f64> {
        let t = &self.timing;
        (t.done_days > 0)
            .then(|| t.done_ms / t.done_days as f64 * f64::from(STEPS_PER_YEAR) / 1000.0)
    }

    /// The estimated time to the end of the current model year, in
    /// seconds.
    pub fn year_left_secs(&self) -> Option<f64> {
        let left = STEPS_PER_YEAR - Progress::of_step(self.step).day;
        self.pace_ms.map(|ms| ms * f64::from(left) / 1000.0)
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
        let mut failure = None;
        match &mut self.engine {
            Engine::Inline(model) => {
                if running {
                    reports.push(advance(model.as_mut(), INLINE_STEPS, &mut self.finish));
                }
            }
            Engine::Worker(worker) => loop {
                match worker.replies.try_recv() {
                    Ok(Reply::Built {
                        on_gpu,
                        failure: why,
                    }) => {
                        worker.built = true;
                        self.on_gpu = on_gpu;
                        failure = why;
                    }
                    Ok(Reply::Report(report)) => reports.push(report),
                    Ok(Reply::Snapshot(_)) => {}
                    Ok(Reply::Maps(maps)) => self.news = Some(*maps),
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
        if let Some(why) = failure {
            self.phase = Phase::Failed;
            self.failure = Some(why);
        }
        for report in reports {
            self.take_report(report);
        }
    }

    fn take_report(&mut self, report: Report) {
        let steps = report.step.saturating_sub(self.step);
        // The first day holds a part of the spin-up, so it does not count.
        if steps > 0 && self.step > 0 && report.ms_per_step > 0.0 {
            let ms = report.ms_per_step;
            let weight = 1.0 - (-(steps as f64) / PACE_DAYS).exp();
            self.pace_ms = Some(self.pace_ms.map_or(ms, |pace| pace + weight * (ms - pace)));
            self.timing.year_ms += ms * steps as f64;
            self.timing.year_days += steps;
        }
        // A report ends at the end of a month at the latest, so its steps
        // are in one year.
        let per_year = u64::from(STEPS_PER_YEAR);
        if report.step / per_year > self.step / per_year {
            self.timing.end_year();
        }
        self.step = report.step;
        self.ms_per_step = report.ms_per_step;
        if report.timing.is_some() {
            self.parts = report.timing;
        }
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
            Some(RunEnd::Unbalanced) => self.phase = Phase::Unbalanced,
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
                Engine::Inline(model) => Some(advance(model.as_mut(), left, &mut self.finish)),
                Engine::Worker(worker) => {
                    // A worker runs whole months, so it can pass the target.
                    send(worker, Job::Resume);
                    loop {
                        match worker.replies.recv() {
                            Ok(Reply::Built { on_gpu, failure }) => {
                                worker.built = true;
                                self.on_gpu = on_gpu;
                                if failure.is_some() {
                                    self.phase = Phase::Failed;
                                    self.failure = failure;
                                    break None;
                                }
                            }
                            Ok(Reply::Report(report)) => break Some(report),
                            Ok(Reply::Snapshot(_)) => {}
                            Ok(Reply::Maps(maps)) => self.news = Some(*maps),
                            Err(_) => break None,
                        }
                    }
                }
            };
            match report {
                Some(report) => self.take_report(report),
                None if self.phase == Phase::Failed => {}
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
    pub fn threaded(mut self) -> Simulation {
        match self.engine {
            Engine::Inline(model) => {
                let on_gpu = self.on_gpu;
                let finish = std::mem::take(&mut self.finish);
                let worker = spawn(Box::new(move || (model, on_gpu, None)), finish);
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

    /// Sets the finishing step of the run. The maps of the result then
    /// come again with the finished values. A worker sets it between two
    /// steps.
    pub fn set_finishing(&mut self, finishing: Option<Arc<Finishing>>) {
        match &mut self.engine {
            Engine::Inline(model) => {
                if let Some(maps) = self.finish.set(finishing, model.as_ref()) {
                    self.news = Some(maps);
                }
            }
            Engine::Worker(worker) => {
                send(worker, Job::Finish(finishing));
            }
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
                Reply::Built { on_gpu, .. } => {
                    worker.built = true;
                    self.on_gpu = on_gpu;
                }
                Reply::Report(report) => reports.push(report),
                Reply::Snapshot(state) => break *state,
                Reply::Maps(maps) => self.news = Some(*maps),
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
    /// no file, a run whose model still builds, and a failed run are not
    /// saved.
    pub fn save(&mut self) -> Result<(), String> {
        match self.take_save()? {
            Some(write) => write.run(),
            None => Ok(()),
        }
    }

    /// Takes the state of the run for a write on another thread, like
    /// [`Run::save`]. `None`: the run has nothing to save.
    pub fn take_save(&mut self) -> Result<Option<Write>, String> {
        let (Some(sim), Some(path)) = (self.sim.as_mut(), &self.path) else {
            return Ok(None);
        };
        // A model that still builds has no state to save, and the state of
        // a failed run is not finite. The reports that come with the
        // snapshot can end the run.
        if !sim.ready() || sim.phase() == Phase::Failed {
            return Ok(None);
        }
        let state = sim.snapshot()?;
        if sim.phase() == Phase::Failed {
            return Ok(None);
        }
        let path = path.clone();
        // The working copy is dirty from here, and its copy to iCloud Drive
        // waits for the write.
        self.changed();
        PENDING.fetch_add(1, Ordering::SeqCst);
        let seq = NEXT.fetch_add(1, Ordering::SeqCst);
        Ok(Some(Write { path, state, seq }))
    }

    /// Notes a change of the working copy.
    pub fn changed(&mut self) {
        if let Some(work) = &mut self.work {
            work.mark_changed(Instant::now());
        }
    }

    /// True if the working copy waits long enough for its write back.
    /// A write of the run that waits holds the copy back, so the frame does
    /// not wait for it.
    pub fn write_back_due(&self) -> bool {
        PENDING.load(Ordering::SeqCst) == 0
            && self.work.as_ref().is_some_and(|w| w.due(Instant::now()))
    }

    /// Copies the changed working copy to the world file.
    pub fn write_back(&mut self, files: &dyn Files) -> Result<(), String> {
        let Some(work) = &mut self.work else {
            return Ok(());
        };
        // The copy waits for a write of the run on another thread.
        let _one = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        work.write_back(files, &IsothermWorld)
            .map_err(|e| format!("Could not save the world to iCloud Drive: {e}."))
    }
}

/// Holds one write of the database at a time: a write of the run, or the
/// copy of the working copy to iCloud Drive. It keeps the number of the
/// last state that a write of the run wrote to each file.
static WRITES: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());
/// The number of the next state that the app takes.
static NEXT: AtomicU64 = AtomicU64::new(1);
/// The count of the states that wait for their write.
static PENDING: AtomicUsize = AtomicUsize::new(0);

/// A state of the run that waits for its write to the world file.
pub struct Write {
    path: PathBuf,
    state: RunState,
    /// The order in which the app took the state.
    seq: u64,
}

impl Write {
    /// The step of the state.
    pub fn step(&self) -> u64 {
        self.state.step
    }

    /// Writes the state. Any thread can call it. A state that is older
    /// than the last state written is not written.
    pub fn run(self) -> Result<(), String> {
        let mut written = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        let last = written.entry(self.path.clone()).or_default();
        if self.seq < *last {
            return Ok(());
        }
        isotherm_store::RunFile::open(&self.path)
            .and_then(|mut file| file.save_run(&self.state))
            .map_err(|e| format!("Could not save the run: {e}."))?;
        *last = self.seq;
        Ok(())
    }
}

impl Drop for Write {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Ordering::SeqCst);
    }
}

fn send(worker: &Worker, job: Job) -> bool {
    worker
        .jobs
        .as_ref()
        .is_some_and(|jobs| jobs.send(job).is_ok())
}

/// The thread of a run. It builds the model first. While the run goes on, it
/// steps with no wait, reads its jobs between two steps, and sends a report
/// at the end of each month and at least every [`REPORT_EVERY`].
/// It stops at the end of the run.
fn spawn(build: Box<dyn FnOnce() -> Built + Send>, mut finish: Finish) -> Worker {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (outbox, replies) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("isotherm-model".to_owned())
        .spawn(move || {
            let (mut model, on_gpu, failure) = build();
            if outbox.send(Reply::Built { on_gpu, failure }).is_err() {
                return;
            }
            let mut resumed = false;
            let mut sent = Instant::now();
            // The report of the last step that is not sent, and the time
            // of the steps since the last report.
            let mut pending: Option<Report> = None;
            let (mut part_ms, mut part_steps) = (0.0, 0u32);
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
                    Some(Job::Finish(ref finishing)) => {
                        if let Some(maps) = finish.set(finishing.clone(), model.as_ref()) {
                            replies.push(Reply::Maps(Box::new(maps)));
                        }
                    }
                    None => {
                        let report = advance(model.as_mut(), 1, &mut finish);
                        part_ms += report.ms_per_step;
                        part_steps += 1;
                        if report.end.is_some() {
                            resumed = false;
                        }
                        pending = Some(report);
                    }
                }
                // A month that ends, the first day, a part of a second, a
                // pause, or a snapshot sends the report of the steps so far.
                let send_report = match job {
                    None => pending.as_ref().is_some_and(|r| {
                        r.end.is_some()
                            || r.step == 1
                            || r.step.is_multiple_of(u64::from(STEPS_PER_MONTH))
                            || sent.elapsed() >= REPORT_EVERY
                    }),
                    Some(Job::Resume | Job::Finish(_)) => false,
                    Some(Job::Pause | Job::Snapshot) => true,
                };
                if send_report && let Some(mut report) = pending.take() {
                    report.ms_per_step = part_ms / f64::from(part_steps.max(1));
                    (part_ms, part_steps) = (0.0, 0);
                    sent = Instant::now();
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
        built: false,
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

    #[test]
    fn the_finishing_step_runs_at_the_end_of_each_month() {
        let world = world();
        let mut sim = Simulation::new(&world, 4, 0, false, None);
        sim.set_finishing(Some(Arc::new(Finishing::new(&world, 4, 8))));
        let filled = |sim: &Simulation, m: usize| {
            let year = sim.finish.year.as_ref();
            year.is_some_and(|y| y.fields.iter().all(|f| f.filled[m] && f.face_size == 8))
        };
        sim.run_steps(u64::from(STEPS_PER_MONTH) - 1);
        assert!(!filled(&sim, 0));
        sim.run_steps(1);
        assert!(filled(&sim, 0) && !filled(&sim, 1));
        sim.run_steps(u64::from(STEPS_PER_MONTH));
        assert!(filled(&sim, 1));
    }

    #[test]
    fn the_timing_has_the_finishing_step_once_a_month_and_none_without_it() {
        let world = world();
        let finishing = |sim: &Simulation| {
            let parts = sim.parts().expect("the times of the parts").parts();
            assert!(parts.iter().any(|p| p.name == "Air"));
            parts.iter().find(|p| p.name == FINISHING).cloned()
        };
        let mut sim = Simulation::new(&world, 4, 0, false, None);
        sim.run_steps(u64::from(STEPS_PER_MONTH));
        assert!(finishing(&sim).is_none());
        sim.set_finishing(Some(Arc::new(Finishing::new(&world, 4, 8))));
        sim.run_steps(2 * u64::from(STEPS_PER_MONTH));
        let part = finishing(&sim).expect("the finishing step");
        assert_eq!(
            (part.count, part.per_year, part.gpu),
            (2, EACH_MONTH, false)
        );
        assert!(part.seconds > 0.0);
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

    /// The faulty model has no state to give, so the test also proves that
    /// the save takes no snapshot of a failed run.
    #[test]
    fn a_failed_run_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.gpkg");
        isotherm_store::WorldFile::create(&path, &world(), "").unwrap();
        for threaded in [false, true] {
            let mut sim = faulty(2, threaded);
            sim.run_steps(30);
            assert_eq!(sim.phase(), Phase::Failed, "{threaded}");
            let mut run = Run {
                sim: Some(sim),
                path: Some(path.clone()),
                work: None,
            };
            assert_eq!(run.save(), Ok(()));
            assert!(matches!(run.take_save(), Ok(None)));
            let leave = crate::leave::Leave::default();
            assert!(matches!(leave.leave(&mut run), Ok(None)));
            let (file, _) = isotherm_store::WorldFile::open(&path).unwrap();
            assert!(file.load_run().unwrap().is_none(), "{threaded}");
        }
    }

    #[test]
    fn an_older_state_does_not_replace_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.gpkg");
        isotherm_store::WorldFile::create(&path, &world(), "").unwrap();
        let mut run = Run {
            sim: Some(Simulation::new(&world(), 4, 0, false, None)),
            path: Some(path.clone()),
            work: None,
        };
        run.sim.as_mut().unwrap().run_steps(2);
        let older = run.take_save().unwrap().unwrap();
        run.sim.as_mut().unwrap().run_steps(3);
        let newer = run.take_save().unwrap().unwrap();
        newer.run().unwrap();
        older.run().unwrap();
        let (file, _) = isotherm_store::WorldFile::open(&path).unwrap();
        assert_eq!(file.load_run().unwrap().map(|state| state.step), Some(5));
    }

    #[test]
    fn a_failed_write_does_not_hold_back_an_older_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.gpkg");
        isotherm_store::WorldFile::create(&path, &world(), "").unwrap();
        let mut run = Run {
            sim: Some(Simulation::new(&world(), 4, 0, false, None)),
            path: Some(path.clone()),
            work: None,
        };
        run.sim.as_mut().unwrap().run_steps(2);
        let older = run.take_save().unwrap().unwrap();
        run.sim.as_mut().unwrap().run_steps(3);
        let newer = run.take_save().unwrap().unwrap();
        let read_only = |on| {
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_readonly(on);
            std::fs::set_permissions(&path, permissions).unwrap();
        };
        read_only(true);
        assert!(newer.run().is_err());
        read_only(false);
        older.run().unwrap();
        let (file, _) = isotherm_store::WorldFile::open(&path).unwrap();
        assert_eq!(file.load_run().unwrap().map(|state| state.step), Some(2));
    }

    #[test]
    fn a_saved_unbalanced_run_opens_unbalanced() {
        let mut sim = Simulation::new(&world(), 4, 0, false, None);
        sim.run_steps(2);
        let mut state = sim.snapshot().unwrap();
        state.end = Some(RunEnd::Unbalanced);
        let kept = Simulation::kept(state);
        assert_eq!(kept.phase(), Phase::Unbalanced);
        let capsule = CapsuleState::of(kept.phase(), 2, false);
        assert_eq!(capsule.short_text(), "Unbalanced");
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

    #[test]
    fn the_time_per_year_is_the_mean_of_the_finished_years() {
        let per_year = u64::from(STEPS_PER_YEAR);
        let mut sim = Simulation::new(&world(), 4, 0, false, None);
        sim.run_steps(per_year - 30);
        assert_eq!(sim.year_secs(), None);
        assert!(sim.year_left_secs().is_some());
        sim.run_steps(30);
        let one = sim.year_secs().expect("the time of year 0");
        assert!(one > 0.0);
        sim.run_steps(per_year);
        let t = &sim.timing;
        // The first report holds the spin-up, so it is not timed.
        assert_eq!(t.done_days, 2 * per_year - 30);
        let mean = t.done_ms / t.done_days as f64 * per_year as f64 / 1000.0;
        assert_eq!(sim.year_secs(), Some(mean));
    }

    #[test]
    fn a_year_that_the_run_timed_in_part_does_not_count() {
        let mut timing = YearTiming::at(100);
        (timing.year_ms, timing.year_days) = (100.0, 260);
        timing.end_year();
        assert_eq!(timing.done_days, 0);
        timing.year_days = 360;
        timing.end_year();
        assert_eq!(timing.done_days, 360);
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
        // Year 14, 10 days into June.
        let step = 14 * 360 + 5 * 30 + 10;
        let cases = [
            (Phase::None, step, false, "Run climate"),
            (Phase::Running, 0, false, "Preparing…"),
            (Phase::Running, step, false, "Year 14 · June"),
            (Phase::Paused, step, false, "Paused · year 14 · June"),
            (Phase::Paused, 0, false, "Paused · year 0 · January"),
            (Phase::Stable, step, false, "Stable · year 14"),
            (Phase::Failed, step, false, "Run failed"),
            (Phase::Unbalanced, step, false, "Unbalanced · year 14"),
            (Phase::Stable, step, true, "Run"),
            (Phase::None, step, true, "Run climate"),
        ];
        for (phase, step, stale, text) in cases {
            assert_eq!(CapsuleState::of(phase, step, stale).text(), text);
        }
        let running = CapsuleState::of(Phase::Running, step, false);
        assert_eq!(running.short_text(), "Year 14 · Jun");
        assert_eq!(running.progress().map(|p| p.day), Some(160));
    }
}
