//! The brush suite: it paints with brush modes through the app on a device
//! of its own, and makes sure that each brush works. It does not measure the
//! look of a brush.
//!
//! The suite runs the UI of the app in an offscreen window, with no test
//! harness. Thus a test and the app itself can run it.

mod cases;
mod ground;
mod replay;
mod stage;

use std::fmt;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use vale_globe::math::{V3, add, angle, dot, normalize, scale};
use vale_terrain::{Heightmap, Mode};

pub use cases::{Case, Ground, MODES, Pass, all, case, one_of_each_pass};
use replay::{Difference, difference};
use stage::Stage;

use crate::settings::GraphicsBackend;

/// The face size of a run that is fast enough for each mode.
pub const SMALL: usize = 512;
/// The face size of a large heightmap.
pub const LARGE: usize = 8192;

/// The texels past the reach of a stroke that can change, because the edge
/// of a brush ends in a texel.
const EDGE_TEXELS: f64 = 1.5;

/// The process has one trace and one pass timer, so one suite runs at a time.
static RUNNING: Mutex<()> = Mutex::new(());

/// The settings of a run.
pub struct Options {
    /// The folder of the project file and of the trace of the run.
    pub dir: PathBuf,
    /// The backend on Windows, as in the settings of the app.
    pub backend: GraphicsBackend,
    pub face_size: usize,
}

impl Options {
    /// The radius of the world. A small heightmap has a small world, so a
    /// brush covers enough texels.
    fn world_km(&self) -> f64 {
        6371.0 * (self.face_size as f64 / LARGE as f64).max(0.15)
    }
}

/// What the suite makes sure of for each mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The mode runs to its end.
    Run,
    /// The heightmap changes.
    Heightmap,
    /// The picture of the globe changes.
    Picture,
    /// The ground outside the area of the stroke does not change.
    Outside,
    /// The levels are those of the CPU, within the tolerance of the mode.
    Cpu,
    /// The heightmap on the GPU has the same texels as the heightmap.
    Copy,
    /// One undo puts back the ground and the picture from before the stroke.
    Undo,
    /// One redo puts back the result and its picture.
    Redo,
    /// The project file holds the same tiles as the heightmap.
    File,
    /// Two equal strokes give equal results.
    Repeat,
    /// The device reports no error.
    Device,
}

impl Check {
    fn text(self) -> &'static str {
        match self {
            Check::Run => "the mode runs to its end",
            Check::Heightmap => "the heightmap changes",
            Check::Picture => "the picture changes",
            Check::Outside => "the ground outside the stroke stays",
            Check::Cpu => "the GPU matches the CPU",
            Check::Copy => "the GPU holds the heightmap",
            Check::Undo => "one undo puts back the ground",
            Check::Redo => "one redo puts back the stroke",
            Check::File => "the file holds the heightmap",
            Check::Repeat => "two equal strokes are equal",
            Check::Device => "the device reports no error",
        }
    }
}

/// A check that a mode did not pass.
#[derive(Clone, Debug)]
pub struct Failure {
    pub mode: Mode,
    pub check: Check,
    pub adapter: String,
    pub backend: String,
    /// The count of the wrong texels.
    pub wrong: usize,
    /// More about the failure, for example the error of the device.
    pub note: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{:?}: failed \"{}\" on {} ({}), {} wrong texels",
            self.mode,
            self.check.text(),
            self.adapter,
            self.backend,
            self.wrong
        )?;
        match self.note.as_str() {
            "" => Ok(()),
            note => write!(f, ": {note}"),
        }
    }
}

/// The result of one mode.
#[derive(Clone, Debug)]
pub struct ModeReport {
    pub mode: Mode,
    /// The count of the texels that the stroke changed.
    pub changed: usize,
    /// The distance from the stroke to the farthest texel that changed, in
    /// brush radii.
    pub reach: f64,
    /// The largest difference between the GPU and the CPU, in levels.
    pub largest: u16,
    pub seconds: f64,
    pub failures: Vec<Failure>,
}

/// The result of a run.
#[derive(Clone, Debug)]
pub struct Report {
    pub adapter: String,
    pub backend: String,
    pub driver: String,
    pub face_size: usize,
    /// The count of the devices that the run made. The modes share one
    /// device. After a panic or a lost device, the next mode gets a new one.
    pub devices: usize,
    /// The time of the run, with the start of the device.
    pub seconds: f64,
    /// The trace of the run, with the time of each GPU pass. `None`: the
    /// device has no timestamp queries, or the process has another
    /// subscriber.
    pub trace: Option<PathBuf>,
    pub modes: Vec<ModeReport>,
}

impl Report {
    pub fn failures(&self) -> impl Iterator<Item = &Failure> {
        self.modes.iter().flat_map(|mode| &mode.failures)
    }

    pub fn passed(&self) -> bool {
        self.failures().next().is_none()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(
            f,
            "Brush suite on {} ({}, driver {}), face size {}, {} modes in {:.1} s",
            self.adapter,
            self.backend,
            self.driver,
            self.face_size,
            self.modes.len(),
            self.seconds
        )?;
        for mode in &self.modes {
            writeln!(
                f,
                "{} {:?}: {} texels changed, reach {:.2} radii, GPU within {} levels, {:.1} s",
                if mode.failures.is_empty() {
                    "ok  "
                } else {
                    "FAIL"
                },
                mode.mode,
                mode.changed,
                mode.reach,
                mode.largest,
                mode.seconds
            )?;
        }
        self.failures()
            .try_for_each(|failure| writeln!(f, "{failure}"))
    }
}

/// Paints with each case and returns the results. An error means that the
/// device or the project file did not open.
///
/// The pass timers of the process time the device of the suite after this
/// call. Without a trace that runs, the suite records its own trace.
pub fn run(options: &Options, cases: &[Case]) -> Result<Report, String> {
    let _only = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    let start = Instant::now();
    std::fs::create_dir_all(&options.dir).map_err(|e| e.to_string())?;
    let open = || {
        Stage::new(
            &options.dir,
            options.backend,
            options.face_size,
            options.world_km(),
        )
    };
    crate::trace::install();
    let own_trace = crate::trace::running_seconds().is_none();
    let trace = crate::trace::start(&options.dir).ok();
    let result = open().map(|stage| {
        let info = stage.adapter();
        let mut report = Report {
            backend: format!("{:?}", info.backend),
            driver: crate::gpu_info::GpuInfo::new(&info).driver,
            adapter: info.name,
            face_size: options.face_size,
            devices: 1,
            seconds: 0.0,
            trace: trace.filter(|_| vale_gpu_time::supported()),
            modes: Vec::new(),
        };
        let mut stage = Some(stage);
        for case in cases {
            let mut run = Run::new(case, &report);
            if stage.is_none() {
                match open() {
                    Ok(new) => {
                        report.devices += 1;
                        stage = Some(new);
                    }
                    Err(e) => run.fail(Check::Run, 0, e),
                }
            }
            if let Some(open) = &mut stage
                && !run.paint(open)
            {
                stage = None;
            }
            report.modes.push(run.end());
        }
        report.seconds = start.elapsed().as_secs_f64();
        report
    });
    if own_trace {
        crate::trace::stop();
    }
    result
}

/// The work on one mode.
struct Run<'a> {
    case: &'a Case,
    adapter: String,
    backend: String,
    start: Instant,
    report: ModeReport,
}

impl Run<'_> {
    fn new<'a>(case: &'a Case, report: &Report) -> Run<'a> {
        Run {
            case,
            adapter: report.adapter.clone(),
            backend: report.backend.clone(),
            start: Instant::now(),
            report: ModeReport {
                mode: case.mode,
                changed: 0,
                reach: 0.0,
                largest: 0,
                seconds: 0.0,
                failures: Vec::new(),
            },
        }
    }

    fn end(mut self) -> ModeReport {
        self.report.seconds = self.start.elapsed().as_secs_f64();
        self.report
    }

    fn fail(&mut self, check: Check, wrong: usize, note: impl Into<String>) {
        self.report.failures.push(Failure {
            mode: self.case.mode,
            check,
            adapter: self.adapter.clone(),
            backend: self.backend.clone(),
            wrong,
            note: note.into(),
        });
    }

    /// Fails the check if texels are wrong.
    fn expect(&mut self, check: Check, found: Difference, note: &str) {
        if found.wrong > 0 {
            let note = match note {
                "" => format!("off by up to {} levels", found.largest),
                note => format!("{note}, off by up to {} levels", found.largest),
            };
            self.fail(check, found.wrong, note);
        }
    }

    /// Runs the case and catches a panic. Returns `false` if the stage
    /// cannot run another case.
    fn paint(&mut self, stage: &mut Stage) -> bool {
        let work = AssertUnwindSafe(|| self.checks(stage));
        let ended = std::panic::catch_unwind(work);
        let good = matches!(ended, Ok(Ok(())));
        match ended {
            Ok(Ok(())) => {}
            Ok(Err(e)) => self.fail(Check::Run, 0, e),
            Err(panic) => {
                let text = panic.downcast_ref::<String>().cloned();
                let text = text.or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
                self.fail(Check::Run, 0, text.unwrap_or_else(|| "a panic".to_string()));
            }
        }
        let errors = stage.take_errors();
        for error in &errors {
            self.fail(Check::Device, 0, error);
        }
        if !self.report.failures.is_empty() {
            stage.spoil();
        }
        good && errors.is_empty()
    }

    fn checks(&mut self, stage: &mut Stage) -> Result<(), String> {
        let case = self.case;
        stage.prepare(case)?;
        let before = stage.map().snapshot();
        let empty = stage.picture()?;

        let cpu = stage.stroke_and_replay(case)?;
        let after = stage.map().snapshot();
        let painted = stage.picture()?;
        self.area(&before, &after, &stage.places(case), stage.world_km());
        if painted == empty {
            self.fail(Check::Picture, 0, "");
        }
        let found = cpu.difference(&after, case.tolerance, self.report.changed);
        self.report.largest = found.largest;
        self.expect(Check::Cpu, found, "");
        self.expect(Check::Copy, stage.gpu_difference()?, "after the stroke");
        let file = stage.file_map()?;
        self.expect(
            Check::File,
            difference(&after, &file, 0),
            "after the stroke",
        );
        if self.report.changed == 0 {
            // The undo would take back the ground.
            return Ok(());
        }

        self.step(stage, false, &before, &empty)?;
        self.step(stage, true, &after, &painted)?;
        self.step(stage, false, &before, &empty)?;

        stage.stroke(case)?;
        self.expect(Check::Repeat, difference(&after, stage.map(), 0), "");
        self.expect(
            Check::Copy,
            stage.gpu_difference()?,
            "after the second stroke",
        );
        stage.step(false)
    }

    /// Makes sure that the stroke changes the ground near it and no other
    /// ground.
    fn area(&mut self, before: &Heightmap, after: &Heightmap, places: &[V3], world_km: f64) {
        let changed = replay::changed(before, after);
        self.report.changed = changed.len();
        if changed.is_empty() {
            self.fail(Check::Heightmap, 0, "");
            return;
        }
        let radius = self.case.radius_km / world_km;
        let texel = std::f64::consts::FRAC_PI_2 / before.face_size() as f64;
        let limit = self.case.reach * radius + EDGE_TEXELS * texel;
        let (mut wrong, mut farthest) = (0, 0.0f64);
        for (face, x, y) in changed {
            let away = path_distance(places, before.texel_dir(face, x, y));
            farthest = farthest.max(away);
            wrong += usize::from(away > limit);
        }
        self.report.reach = farthest / radius;
        if wrong > 0 {
            let note = format!("up to {:.2} radii from the stroke", self.report.reach);
            self.fail(Check::Outside, wrong, note);
        }
    }

    /// Takes back the stroke or puts it back, and compares the ground with
    /// `ground` and the picture with `picture`.
    fn step(
        &mut self,
        stage: &mut Stage,
        redo: bool,
        ground: &Heightmap,
        picture: &[u8],
    ) -> Result<(), String> {
        let check = if redo { Check::Redo } else { Check::Undo };
        let name = if redo {
            "after the redo"
        } else {
            "after the undo"
        };
        stage.step(redo)?;
        self.expect(check, difference(ground, stage.map(), 0), "");
        if stage.picture()? != picture {
            self.fail(check, 0, "the picture differs");
        }
        self.expect(Check::Copy, stage.gpu_difference()?, name);
        let file = stage.file_map()?;
        self.expect(Check::File, difference(ground, &file, 0), name);
        Ok(())
    }
}

/// The distance from `p` to the line through `places`, in radians. The parts
/// of the line are short, so a chord stands for the arc.
fn path_distance(places: &[V3], p: V3) -> f64 {
    let sub = |a: V3, b: V3| add(a, scale(b, -1.0));
    let to_part = |pair: &[V3]| {
        let along = sub(pair[1], pair[0]);
        let t = dot(sub(p, pair[0]), along) / dot(along, along).max(1e-30);
        angle(p, normalize(add(pair[0], scale(along, t.clamp(0.0, 1.0)))))
    };
    places.windows(2).map(to_part).fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_a_radius_that_the_app_allows() {
        for case in all() {
            for face_size in [SMALL, LARGE] {
                let options = Options {
                    dir: PathBuf::new(),
                    backend: GraphicsBackend::default(),
                    face_size,
                };
                let world_km = options.world_km();
                let most = crate::globe::brush::max_radius(case.mode, world_km);
                assert!(case.radius_km / world_km <= most, "{:?}", case.mode);
            }
        }
    }
}
