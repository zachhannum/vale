//! Runs a job of the workload, logs each step, and posts a notification at
//! the end.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use isotherm_gpu::Gpu;
use isotherm_world::World;

use crate::log::{self, Row};
use crate::platform;
use crate::workload::{self, Job, Outcome};

static WORLD: OnceLock<World> = OnceLock::new();
static GPU: OnceLock<Option<Gpu>> = OnceLock::new();

/// Set to stop the foreground run.
pub static STOP_FOREGROUND: AtomicBool = AtomicBool::new(false);
/// Whether the foreground run stops when the app leaves the foreground.
pub static PAUSE_ON_RESIGN: AtomicBool = AtomicBool::new(false);
/// Whether a run goes on, and its last state, for the UI.
pub static STATE: Mutex<String> = Mutex::new(String::new());

static NEXT_RUN: AtomicU64 = AtomicU64::new(0);

fn world() -> &'static World {
    WORLD.get_or_init(workload::world)
}

/// The model GPU. The app makes it in the foreground, before any task.
pub fn gpu() -> Option<&'static Gpu> {
    GPU.get_or_init(|| Gpu::new(false)).as_ref()
}

/// A new number for a run, from the time.
pub fn next_run() -> u64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    NEXT_RUN.fetch_max(unix, Ordering::Relaxed);
    NEXT_RUN.fetch_add(1, Ordering::Relaxed) + 1
}

fn set_state(text: String) {
    if let Ok(mut state) = STATE.lock() {
        *state = text;
    }
}

/// Runs `job` on this thread. `kind` is "foreground", "continued", or
/// "processing". `progress` gets the count of steps done.
pub fn execute(
    run: u64,
    kind: &str,
    job: Job,
    stop: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Outcome {
    let engine = job.engine.name();
    let row = |step: u64, step_ms: f64, event: &str| {
        log::write(Row {
            run,
            kind,
            engine,
            grid: job.grid,
            step,
            step_ms,
            event,
        })
    };
    row(0, 0.0, &format!("start {} steps", job.steps));
    set_state(format!(
        "Run {run} ({kind}, {engine}, {}): building",
        job.grid
    ));
    let built = workload::model(job, world(), gpu());
    let mut model = match built {
        Ok(model) => model,
        Err(err) => {
            row(0, 0.0, &format!("failed to build: {err}"));
            set_state(format!("Run {run}: {err}"));
            return Outcome::Failed(0, err);
        }
    };
    row(0, 0.0, "built");
    let outcome = workload::run(job, model.as_mut(), stop, |done, ms| {
        row(done, ms, "");
        progress(done);
        if done % 10 == 0 {
            set_state(format!(
                "Run {run} ({kind}, {engine}, {}): {done} of {} steps, {ms:.0} ms",
                job.grid, job.steps
            ));
        }
    });
    let sound = workload::sound(model.as_mut());
    let (step, text) = match &outcome {
        Outcome::Done => (job.steps, "done".to_owned()),
        Outcome::Stopped(done) => (*done, "stopped".to_owned()),
        Outcome::Failed(done, why) => (*done, format!("failed: {why}")),
    };
    row(step, 0.0, &format!("{text}; state sound: {sound}"));
    set_state(format!(
        "Run {run} ({kind}): {text} after {step} steps; state sound: {sound}"
    ));
    let body = format!(
        "{} steps of {} at {} ({kind}). State sound: {sound}.",
        step, engine, job.grid
    );
    let title = match outcome {
        Outcome::Done => "Run finished",
        Outcome::Stopped(_) => "Run stopped",
        Outcome::Failed(..) => "Run failed",
    };
    platform::notify(title, &body);
    outcome
}

/// Logs a change of the state of the app, and stops the foreground run if
/// the user asked for that.
pub fn app_changed(event: &str) {
    if event == "will resign active" && PAUSE_ON_RESIGN.load(Ordering::Acquire) {
        STOP_FOREGROUND.store(true, Ordering::Release);
    }
    log::write(Row {
        run: 0,
        kind: "app",
        engine: "",
        grid: 0,
        step: 0,
        step_ms: 0.0,
        event,
    });
}
