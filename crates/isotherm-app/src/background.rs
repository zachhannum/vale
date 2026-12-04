//! A run that continues in the background, in a continued processing task of
//! iOS 26. The task keeps the app alive, and the system shows its progress.
//! The app also posts notifications, updates a Live Activity, and logs each
//! model month to `isotherm-background.csv` in the Documents folder.

#[cfg(target_os = "ios")]
mod ios;
pub mod log;

use isotherm_sim::progress::{STABLE_K, STABLE_YEARS};
use isotherm_sim::trend;

use crate::explore::celsius_text;
use crate::run::{Phase, Simulation};

/// What the system offers for a continued processing task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Support {
    /// The OS has no continued processing task.
    #[default]
    Missing,
    /// The OS has the task. `gpu` tells whether it offers the GPU to it.
    Available { gpu: bool },
}

/// The steps of the expected length of a run, 30 model years, as the first
/// total of the progress of a task.
pub const EXPECTED_STEPS: i64 = 30 * isotherm_sim::STEPS_PER_YEAR as i64;

/// The progress of a task at `step` of the run, and its total, from the
/// last total. iOS ends a task whose progress goes back or reaches its
/// total, so the progress is the step, and the total grows by 5 model years
/// before the step reaches it.
pub fn progress_units(step: u64, total: i64) -> (i64, i64) {
    let done = step as i64;
    let mut total = total.max(EXPECTED_STEPS);
    while done >= total - 1 {
        total += 5 * isotherm_sim::STEPS_PER_YEAR as i64;
    }
    (done, total)
}
/// The seconds between two changes of the progress of a task.
const PROGRESS_SECS: f64 = 1.0;
/// The seconds between two changes of the Live Activity.
const LIVE_SECS: f64 = 5.0;

/// How close a run is to stable, from 0 to 1: the share of the years that
/// the test of stability needs, times the share of the trend that is left
/// above the limit.
pub fn closeness(means: &[f64], month: u32) -> f64 {
    let years = (means.len() as f64 + f64::from(month) / 12.0) / STABLE_YEARS as f64;
    let flat = trend(means).map_or(1.0, |slope| (STABLE_K / slope.abs()).min(1.0));
    (years.min(1.0) * flat).clamp(0.0, 1.0)
}

/// The subtitle of the progress of a task, for example
/// "Year 12 · 45 s left in year · 14.2 °C · nearly stable". `left`: the time
/// left in the year, in seconds.
pub fn subtitle(
    year: u64,
    means: &[f64],
    phase: Phase,
    closeness: f64,
    left: Option<f64>,
) -> String {
    let mut text = format!("Year {year}");
    if let (Phase::Running, Some(left)) = (phase, left) {
        text.push_str(" · ");
        text.push_str(&crate::app::duration_text(left));
        text.push_str(" left in year");
    }
    if let Some(mean) = means.last() {
        text.push_str(" · ");
        text.push_str(&celsius_text(*mean as f32));
    }
    match phase {
        Phase::Stable => text.push_str(" · stable"),
        Phase::Failed => text.push_str(" · failed"),
        _ if closeness >= 0.5 => text.push_str(" · nearly stable"),
        _ => {}
    }
    text
}

/// The seconds over which the pace of the progress of a task follows a
/// change of the speed of the run.
const PACE_SECS: f64 = 300.0;

/// The progress that a task shows, in steps of the run. iOS asks the user
/// whether to continue a task whose progress is slower than expected, so
/// the progress moves at a steady pace: it follows a change of the speed of
/// the run over [`PACE_SECS`], it grows at each update, and it stays at
/// most one model year ahead of the run.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    shown: f64,
    /// Steps per second.
    rate: f64,
    last: Option<(u64, f64)>,
}

impl Pace {
    /// The progress at `step` of the run at `now`, in seconds. `ms_per_step`:
    /// the time of a step that the run measured, for the first pace.
    pub fn advance(&mut self, step: u64, now: f64, ms_per_step: f64) -> u64 {
        let Some((last_step, last_at)) = self.last else {
            self.last = Some((step, now));
            self.shown = step as f64;
            self.rate = if ms_per_step > 0.0 {
                1000.0 / ms_per_step
            } else {
                0.0
            };
            return step;
        };
        let dt = now - last_at;
        if dt <= 0.0 {
            return self.shown as u64;
        }
        let measured = step.saturating_sub(last_step) as f64 / dt;
        self.rate += (measured - self.rate) * (1.0 - (-dt / PACE_SECS).exp());
        self.last = Some((step, now));
        let ahead = step as f64 + f64::from(isotherm_sim::STEPS_PER_YEAR);
        self.shown = (self.shown + (self.rate * dt).max(1.0)).min(ahead.max(self.shown + 1.0));
        self.shown as u64
    }
}

/// The rows that the Run panel shows for a run in the background.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rows {
    /// The button "Continue in background", and whether it is on.
    pub continue_button: Option<bool>,
    /// The result line while a task runs.
    pub in_background: bool,
    /// The warning that the device does not offer the GPU.
    pub no_gpu: bool,
    /// The button "Move run to CPU", and whether it is on.
    pub move_to_cpu: Option<bool>,
}

/// The rows of the Run panel for `support`, the phase of the run, whether
/// the run is on the GPU, and whether a task runs.
pub fn rows(support: Support, phase: Phase, on_gpu: bool, task: bool) -> Rows {
    let Support::Available { gpu } = support else {
        return Rows::default();
    };
    if task {
        return Rows {
            in_background: true,
            ..Rows::default()
        };
    }
    let no_gpu = on_gpu && !gpu;
    Rows {
        continue_button: Some(phase == Phase::Running),
        in_background: false,
        no_gpu,
        move_to_cpu: no_gpu.then_some(phase != Phase::None),
    }
}

/// The state of the background run. Only the main thread has it.
#[derive(Default)]
pub struct State {
    pub support: Support,
    /// Whether the user tapped the button and the task did not end.
    pub task: bool,
    /// Whether the system ended the last task, and the run waits to
    /// continue in a new one.
    pub expired: bool,
    /// Whether the app paused a run on the GPU when it left the foreground
    /// with no task.
    pub paused_on_leave: bool,
    /// Whether the app asked for notifications.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    asked: bool,
    /// When the progress of the task and the Live Activity last changed.
    progress_at: Option<std::time::Instant>,
    live_at: Option<std::time::Instant>,
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pace: Pace,
    phase: Option<Phase>,
    /// The engine and the grid of the run, for the log.
    engine: &'static str,
    grid: usize,
    world: String,
    gpu: Option<isotherm_gpu::Gpu>,
    gpu_error: bool,
    #[cfg(target_os = "ios")]
    handle: Option<ios::Task>,
}

impl State {
    /// The state of a new app. `support` comes from the system on iOS.
    pub fn new() -> State {
        State {
            #[cfg(target_os = "ios")]
            support: ios::support(),
            ..State::default()
        }
    }

    /// Takes the months and the years of `sim` after a frame or a report:
    /// logs them, and updates the task, the Live Activity, and the
    /// notifications.
    #[cfg_attr(not(target_os = "ios"), allow(unused_variables))]
    pub fn after_frame(&mut self, sim: &mut Simulation) {
        #[cfg(target_os = "ios")]
        ios::install_ping(sim);
        self.engine = if sim.on_gpu() { "gpu" } else { "cpu" };
        self.grid = sim.face_size();
        let task = if self.task { "yes" } else { "no" };
        let months = sim.take_months();
        for month in &months {
            log::write(log::Row {
                kind: "month",
                step: month.step,
                ms_per_step: month.ms_per_step,
                engine: self.engine,
                grid: self.grid,
                task,
                event: "",
            });
        }
        if !self.gpu_error
            && let Some(error) = self.gpu.as_ref().and_then(isotherm_gpu::Gpu::error)
        {
            self.gpu_error = true;
            self.event(&format!("GPU error: {error}"));
        }
        let phase = sim.phase();
        if self.phase != Some(phase) {
            self.phase = Some(phase);
            let text = match sim.failure() {
                Some(why) => format!("phase {phase:?}: {why}"),
                None => format!("phase {phase:?}"),
            };
            self.event(&text);
        }
        if !self.task {
            return;
        }
        // The task and the Live Activity change once a month, and at the
        // end of the run.
        // iOS ends a task whose progress does not move, so the progress
        // changes each second. The Live Activity changes each few seconds.
        let now = std::time::Instant::now();
        let ended = phase != Phase::Running;
        let due = |last: Option<std::time::Instant>, every: f64| {
            last.is_none_or(|t| now.duration_since(t).as_secs_f64() >= every)
        };
        if !ended && !due(self.progress_at, PROGRESS_SECS) {
            return;
        }
        self.progress_at = Some(now);
        let live = ended || due(self.live_at, LIVE_SECS);
        if live {
            self.live_at = Some(now);
        }
        let step = sim.step_count();
        let means: Vec<f64> = sim.years().iter().map(|y| y.mean_c).collect();
        let day = crate::run::Progress::of_step(step).day;
        let year_part = f64::from(day) / f64::from(isotherm_sim::STEPS_PER_YEAR);
        let close = if phase == Phase::Stable {
            1.0
        } else {
            closeness(&means, day / isotherm_sim::STEPS_PER_MONTH)
        };
        let left = sim.year_left_secs();
        let text = subtitle(sim.year(), &means, phase, close, left);
        #[cfg(target_os = "ios")]
        {
            let grew = self.handle.as_mut().and_then(|handle| {
                let shown = self.pace.advance(step, log::now(), sim.ms_per_step());
                handle.progress(shown, &self.world, &text)
            });
            if let Some(total) = grew {
                self.event(&format!("progress total {total} steps"));
            }
            if live {
                ios::live_update(sim.year(), &means, close, year_part, left, phase);
            }
        }
        match phase {
            Phase::Running => {}
            Phase::Stable => {
                let mean = means
                    .last()
                    .map_or_else(String::new, |m| format!(" at {}", celsius_text(*m as f32)));
                let body = format!(
                    "{} is stable after {} years{mean}.",
                    self.world,
                    means.len()
                );
                let last = format!("Stable in year {}", sim.year());
                self.end_task(true, "Run stable", &body, &last);
            }
            Phase::Failed => {
                let body = sim.failure().unwrap_or("The run failed.").to_owned();
                let last = format!("Failed in year {}", sim.year());
                self.end_task(false, "Run failed", &body, &last);
            }
            Phase::Paused | Phase::None => {
                let last = format!("Paused in year {}", sim.year());
                self.end_task(true, "", "ended by pause", &last);
            }
        }
    }

    /// Ends the task, with `last` as the last subtitle of its progress. An
    /// empty `title` posts no notification and logs `body`.
    #[cfg_attr(not(target_os = "ios"), allow(unused_variables))]
    fn end_task(&mut self, success: bool, title: &str, body: &str, last: &str) {
        self.task = false;
        #[cfg(target_os = "ios")]
        {
            if let Some(handle) = self.handle.take() {
                handle.finish(&self.world, last, success);
            }
            if !title.is_empty() {
                ios::notify(title, body);
            }
        }
        let text = if title.is_empty() {
            format!("task {body}")
        } else {
            format!("task completed, success {success}; notified: {title}")
        };
        self.event(&text);
    }

    /// Notes that the user started, continued, or paused the run, so the
    /// app does not continue it by itself.
    pub fn user_changed_run(&mut self) {
        self.expired = false;
        self.paused_on_leave = false;
    }

    /// Logs an event of the run.
    pub fn event(&self, text: &str) {
        log::write(log::Row {
            kind: "event",
            step: 0,
            ms_per_step: 0.0,
            engine: self.engine,
            grid: self.grid,
            task: if self.task { "yes" } else { "no" },
            event: text,
        });
    }

    /// Notes the world and the GPU of the run.
    pub fn set_run(&mut self, world: &str, gpu: Option<&isotherm_gpu::Gpu>) {
        world.clone_into(&mut self.world);
        if self.gpu.is_none() {
            self.gpu = gpu.cloned();
        }
    }
}

#[cfg(target_os = "ios")]
pub use ios::{continue_in_background, finish_in_background, start};

/// Runs `work` on a thread of its own.
#[cfg(not(target_os = "ios"))]
pub fn finish_in_background(work: Box<dyn FnOnce() + Send>) {
    let _ = std::thread::Builder::new()
        .name("isotherm-save".to_owned())
        .spawn(work);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_comes_close_to_stable_with_its_years_and_its_trend() {
        assert_eq!(closeness(&[], 0), 0.0);
        assert!((closeness(&[10.0; 4], 0) - 0.5).abs() < 1e-12);
        assert_eq!(closeness(&[10.0; 8], 0), 1.0);
        // A trend of 0.2 K per year, ten times the limit.
        let drift: Vec<f64> = (0..10).map(|i| 10.0 + 0.2 * i as f64).collect();
        assert!((closeness(&drift, 0) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn the_pace_of_the_progress_changes_slowly_and_only_grows() {
        let mut pace = Pace::default();
        // 10 steps per second, then 4 times slower.
        assert_eq!(pace.advance(0, 0.0, 100.0), 0);
        let mut last = 0;
        for t in 1..=60 {
            last = pace.advance(10 * t, t as f64, 100.0);
        }
        assert!((590..=610).contains(&last), "{last}");
        let mut gains = Vec::new();
        for t in 61..=120 {
            let step = 600 + 2 * (t - 60) + (t - 60) / 2;
            let next = pace.advance(step, t as f64, 400.0);
            assert!(next > last);
            assert!(next as i64 <= step as i64 + 360);
            gains.push(next - last);
            last = next;
        }
        // The pace falls over minutes, not at once.
        assert!(gains[0] >= 9, "{gains:?}");
        assert!(gains[59] < gains[0], "{gains:?}");
    }

    #[test]
    fn the_progress_of_a_task_only_grows_and_stays_below_its_total() {
        assert_eq!(progress_units(0, 0), (0, EXPECTED_STEPS));
        let (done, total) = progress_units(EXPECTED_STEPS as u64 - 1, EXPECTED_STEPS);
        assert_eq!(done, EXPECTED_STEPS - 1);
        assert_eq!(total, EXPECTED_STEPS + 1800);
        let mut last = (0, 0);
        for step in (0..40_000).step_by(7) {
            let next = progress_units(step, last.1);
            assert!(next.0 >= last.0 && next.1 >= last.1 && next.0 < next.1);
            last = next;
        }
    }

    #[test]
    fn the_subtitle_names_the_year_the_mean_and_the_state() {
        let text = subtitle(12, &[14.24], Phase::Running, 0.6, Some(44.0));
        assert_eq!(
            text,
            "Year 12 · 45 s left in year · 14.2 °C · nearly stable"
        );
        assert_eq!(subtitle(0, &[], Phase::Running, 0.0, None), "Year 0");
        assert_eq!(
            subtitle(30, &[-1.0], Phase::Stable, 1.0, Some(5.0)),
            "Year 30 · −1.0 °C · stable"
        );
    }

    #[test]
    fn the_run_panel_offers_a_background_run_only_where_the_system_has_it() {
        let gpu = Support::Available { gpu: true };
        let running = Phase::Running;
        assert_eq!(
            rows(Support::Missing, running, true, false),
            Rows::default()
        );
        assert_eq!(rows(gpu, running, true, false).continue_button, Some(true));
        assert_eq!(
            rows(gpu, Phase::Paused, true, false).continue_button,
            Some(false)
        );
        let task = rows(gpu, running, true, true);
        assert!(task.in_background && task.continue_button.is_none());
        let cpu_only = Support::Available { gpu: false };
        let warned = rows(cpu_only, running, true, false);
        assert!(warned.no_gpu);
        assert_eq!(warned.move_to_cpu, Some(true));
        assert!(!rows(cpu_only, running, false, false).no_gpu);
    }
}
