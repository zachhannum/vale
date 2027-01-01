//! The erode brush of the globe. A worker thread computes the steps of a
//! stroke, so the brush does not wait for them.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use std::f64::consts::FRAC_PI_2;

use vale_terrain::{
    ChannelShape, CoarseHeights, ErodeBrush, ErodeGrid, ErodeStep, Erosion, FineErosion, FlowMap,
    Heightmap, HotspotLine, HotspotWindows, IslandErosion, Limits, MarginPlan, OuterFlow,
    ParticleBrush, Rain, RangeLine, RangeSpec, RisingStroke, RockMap, RunWater, Stamp, Strata,
    TrenchLine, WINDOW_CELLS, Window, WindowHeights, erode_hotspot, erode_islands, erode_margin,
    erode_range, erode_trench,
};

use super::math::V3;
use super::particle_gpu::ParticleGpu;

/// The radius of a range brush is this number of cells of its window or more,
/// if the texels of the heightmap are small enough. With fewer cells, the
/// valleys of the erosion are too wide for the brush.
const BRUSH_RADIUS_CELLS: f64 = 32.0;

/// The same for the erode mode and the uplift mode, which need finer valleys.
const STROKE_RADIUS_CELLS: f64 = 64.0;

/// The number of cells along one side of the window of an erode or an uplift
/// stroke, so that the brush keeps its distance from the sides with the finer
/// cells.
const STROKE_WINDOW_CELLS: usize = 2 * WINDOW_CELLS;

/// A window moves when the brush of its stroke is nearer to its side than
/// this number of brush radii.
const BRUSH_WINDOW_ROOM: f64 = 3.0;

/// The window of the cells of a brush around `center`. `radius` is the
/// radius of the brush, in radians. The cell is the largest that keeps
/// `BRUSH_RADIUS_CELLS` cells in the radius, and it is not larger than a
/// cell of the coarse copy.
pub fn brush_window(center: V3, radius: f64, face_size: usize) -> Window {
    sized_window(center, radius, face_size, BRUSH_RADIUS_CELLS, WINDOW_CELLS)
}

/// The window of the cells of an erode or an uplift stroke around `center`. It is as
/// `brush_window`, with finer cells and more of them.
pub fn stroke_window(center: V3, radius: f64, face_size: usize) -> Window {
    sized_window(
        center,
        radius,
        face_size,
        STROKE_RADIUS_CELLS,
        STROKE_WINDOW_CELLS,
    )
}

/// The room around the brush in the window of a stroke with particles, in
/// brush radii.
const PARTICLE_ROOM: f64 = 0.35;

/// The window of an erode stroke with particles.
pub fn particle_window(center: V3, radius: f64, face_size: usize, world_km: f64) -> Window {
    let reach = (1.0 + PARTICLE_ROOM) * radius;
    Window::of_particles(center, reach, face_size, world_km)
}

/// Whether the circle of the brush leaves the window of a stroke with
/// particles.
pub fn leaves_window(window: &Window, center: V3, radius: f64) -> bool {
    let Some((u, v)) = window.place(center) else {
        return true;
    };
    let cells = window.cells as f64;
    let reach = 1.05 * radius * window.face_size as f64 / FRAC_PI_2 / window.cell as f64;
    // A window as wide as a face cannot give more room.
    let reach = reach.min(cells / 2.0 / (1.0 + PARTICLE_ROOM));
    u.min(v).min(cells - u).min(cells - v) < reach
}

/// The window of `brush_window` with at least `radius_cells` cells in the
/// radius and `window_cells` cells along one side.
fn sized_window(
    center: V3,
    radius: f64,
    face_size: usize,
    radius_cells: f64,
    window_cells: usize,
) -> Window {
    let n = face_size;
    let texels = radius * n as f64 / FRAC_PI_2;
    let global = n / CoarseHeights::size_for(n);
    let mut cell = 1;
    while 2 * cell <= global && texels / (2 * cell) as f64 >= radius_cells {
        cell *= 2;
    }
    let cells = window_cells.min(n / cell);
    Window::centered(center, n, cell, cells).within_reach()
}

/// The cells of a range have at least this number of cells from one ridge
/// to the next, if the texels of the heightmap are small enough.
const RIDGE_CELLS: f64 = 6.0;

/// The window of the cells of a range stroke around `center`. It is the
/// window of the brush, with smaller cells for close ridges. A stroke that
/// lays rock layers has cells of half the width.
pub fn range_window(center: V3, spec: &RangeSpec, face_size: usize, lays: bool) -> Window {
    let radius = spec
        .radius
        .min(BRUSH_RADIUS_CELLS / RIDGE_CELLS * spec.spacing);
    if lays {
        stroke_window(center, radius, face_size)
    } else {
        brush_window(center, radius, face_size)
    }
}

/// Whether a brush at `center` is too near to the side of the window of its
/// stroke, or outside the window. A brush in the middle half of the
/// window is not too near.
pub fn near_side(window: &Window, center: V3, radius: f64) -> bool {
    let Some((u, v)) = window.place(center) else {
        return true;
    };
    let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
    let cells = window.cells as f64;
    let room = (BRUSH_WINDOW_ROOM * radius / cell).min(cells / 4.0);
    u.min(v).min(cells - u).min(cells - v) < room
}

/// The window of the cells of an erode stroke with a brush at `center`, or
/// `None` for a stroke on the cells of the view. `view` is the window of the
/// view, and a far view has none. The stroke has the window of the brush if
/// a cell of that window is smaller than a cell of the view.
pub fn erode_window(
    view: Option<Window>,
    center: V3,
    radius: f64,
    face_size: usize,
) -> Option<Window> {
    let window = stroke_window(center, radius, face_size);
    let global = face_size / CoarseHeights::size_for(face_size);
    let cell = view.map_or(global, |view| view.cell);
    (window.cell < cell).then_some(window)
}

/// The cells that a stroke lowers.
pub enum Ground {
    /// The cells of the coarse copy of a heightmap with this face size.
    Global {
        heights: CoarseHeights,
        face_size: usize,
    },
    /// The cells of a window. `global` gives the rivers that come into the
    /// window from outside.
    Window {
        heights: WindowHeights,
        global: CoarseHeights,
    },
    /// The cells of a window that no river comes into from outside.
    Alone(WindowHeights),
    /// The cells of a window in the ground of a view. The water of that
    /// ground comes into the window from outside. `view` has the cells of
    /// the window of the view. Without it, the ground of the view is the
    /// cells of `global`.
    Nested {
        heights: WindowHeights,
        view: Option<WindowHeights>,
        global: CoarseHeights,
    },
    /// The cells of a window in the ground of the view of the stroke. The
    /// stroke began on `Nested` ground.
    Follow(WindowHeights),
    /// The cells of the parts of the windows of a hotspot track, in the
    /// order of the parts. Only a `Lift::Hotspot` erodes them.
    Islands(HotspotWindows, Vec<WindowHeights>),
}

/// The cells of the erosion of a stroke.
enum Cells {
    One(Box<Erosion>),
    Islands(IslandErosion),
}

/// The erosion of a stroke.
struct Work {
    erosion: Cells,
    /// The flow of the ground of the view at the start of the stroke.
    /// `Some`: its water comes into the window of the stroke.
    outer: Option<OuterFlow>,
    /// `Some`: a fine pass follows the stroke.
    fine: Option<Fine>,
}

/// The ground and the steps of an erode stroke, for its fine pass.
struct Fine {
    /// The ground from before the stroke.
    before: Heightmap,
    /// The ground from before the stroke, with the steps before `sum`.
    map: Heightmap,
    /// The sum of the last steps. They have the same cells.
    sum: Option<ErodeStep>,
    steps: FineErosion,
    /// The global map from before the stroke, for the water that comes into
    /// the windows of the fine pass if the stroke has no `outer`.
    global: Option<CoarseHeights>,
    /// The width of a cell of the stroke, in texels.
    cell: usize,
}

impl Fine {
    fn new(map: Heightmap, ground: &Ground) -> Fine {
        let global = match ground {
            Ground::Global { heights, .. } => Some(heights),
            Ground::Window { global, .. } => Some(global),
            _ => None,
        };
        Fine {
            before: map.snapshot(),
            map,
            sum: None,
            steps: FineErosion::default(),
            global: global.cloned(),
            cell: 1,
        }
    }

    /// Adds a step of the stroke.
    fn push(&mut self, brushes: &[ErodeBrush], rate: f64, step: &ErodeStep) {
        let face_size = self.map.face_size();
        self.steps.push(brushes, rate);
        self.cell = match step.grid() {
            ErodeGrid::Global { size } => face_size / size,
            ErodeGrid::Window(window) => window.cell,
        };
        if step.is_empty() || self.sum.as_mut().is_some_and(|sum| sum.merge(step)) {
            return;
        }
        self.settle();
        self.sum = Some(step.clone());
    }

    /// Puts the steps of `sum` into the ground.
    fn settle(&mut self) {
        if let Some(sum) = self.sum.take() {
            self.map.erode(&sum);
        }
    }
}

impl Ground {
    fn begin(&self) -> Work {
        let outer = match self {
            Ground::Nested {
                view: Some(view),
                global,
                ..
            } => Some(OuterFlow::window(view, &FlowMap::new(global))),
            Ground::Nested {
                heights,
                view: None,
                global,
            } => Some(OuterFlow::global(global, heights.window().face_size)),
            _ => None,
        };
        let erosion = match (self, &outer) {
            (Ground::Islands(windows, parts), _) => {
                return Work {
                    erosion: Cells::Islands(IslandErosion::new(windows, parts)),
                    outer,
                    fine: None,
                };
            }
            (Ground::Global { heights, face_size }, _) => Erosion::global(heights, *face_size),
            (Ground::Window { heights, global }, _) => {
                Erosion::window(heights, &FlowMap::new(global))
            }
            (Ground::Nested { heights, .. }, Some(outer)) => Erosion::window_in(heights, outer),
            (
                Ground::Alone(heights) | Ground::Follow(heights) | Ground::Nested { heights, .. },
                _,
            ) => Erosion::window_alone(heights),
        };
        Work {
            erosion: Cells::One(Box::new(erosion)),
            outer,
            fine: None,
        }
    }

    /// Starts a stroke. With `map`, the ground from before the stroke, a fine
    /// pass can follow it.
    fn begin_with(&self, map: Option<Heightmap>) -> Work {
        Work {
            fine: map.map(|map| Fine::new(map, self)),
            ..self.begin()
        }
    }

    /// Gives this ground to a stroke that goes on. If the stroke has the
    /// cells of a window, and this ground is `Alone` or `Follow`, the cells
    /// of the stroke keep their heights. On `Follow` ground, the water of
    /// the view of the stroke still comes in.
    fn move_work(&self, work: &mut Work) {
        let window = match &work.erosion {
            Cells::One(erosion) if matches!(erosion.grid(), ErodeGrid::Window(_)) => Some(erosion),
            _ => None,
        };
        match (self, window) {
            (Ground::Alone(heights), Some(erosion)) => {
                work.erosion = Cells::One(Box::new(erosion.moved(heights, None)));
                work.outer = None;
            }
            (Ground::Follow(heights), Some(erosion)) => {
                work.erosion = Cells::One(Box::new(erosion.moved(heights, work.outer.as_ref())));
            }
            _ => {
                let fine = work.fine.take();
                *work = Work {
                    fine,
                    ..self.begin()
                };
            }
        }
    }
}

/// One request, with the number of its stroke.
enum Job {
    /// The heightmap from before the stroke is there if a fine pass follows.
    Begin(u64, Ground, Option<Box<Heightmap>>),
    /// The stroke goes on with this ground.
    Move(u64, Ground),
    /// The stroke goes on with the cells of this window, on its own ground.
    Follow(u64, Window),
    /// The brushes, the rate, the lift, and the settings of one step.
    Step(u64, Vec<ErodeBrush>, f64, Lift, StepSettings),
    /// The fine pass of the stroke.
    Fine(u64, StepSettings),
    /// The rock from before an uplift or a range stroke.
    Strata(u64, Box<Strata>),
    /// The stroke raises its rock.
    Raise(u64, Rise),
    /// The rock after the stroke, for this ground.
    Rock(u64, Box<Heightmap>),
    /// Starts a stroke that raises land and erodes it with particles.
    BeginRising(u64, Box<RisingStroke>),
    /// The next work of that stroke.
    Rising(u64, Rising, Device),
}

/// The GPU that runs the particles. `None`: the CPU.
type Device = Option<Arc<dyn RunWater>>;

/// The next work of a stroke that raises land and erodes it with particles.
/// The flag is true for the last work of the stroke.
pub enum Rising {
    Stamps(Vec<Stamp>, bool),
    /// The line with all its points so far.
    Range(Arc<RangeLine>, bool),
}

impl Rising {
    /// Does the work, and gives `send` each result. It stops if `send` returns
    /// `false`. The last work of an uplift also gives the ground.
    fn run(
        self,
        rising: &mut RisingStroke,
        strata: Option<&mut Strata>,
        device: Device,
        number: u64,
        mut send: impl FnMut(Done) -> bool,
    ) {
        let _span = tracing::info_span!("erode.rising").entered();
        rising.set_device(device);
        let mut more = true;
        let mut each = |step| {
            more = send(Done::Step(number, Arc::new(step), false));
            more
        };
        let last_uplift = matches!(self, Rising::Stamps(_, true));
        match self {
            Rising::Stamps(stamps, last) => rising.uplift(&stamps, last, strata, &mut each),
            Rising::Range(line, last) => rising.range(&line, last, strata, &mut each),
        }
        if more && last_uplift {
            more = send(Done::Ground(number, Box::new(rising.ground().snapshot())));
        }
        if more {
            send(Done::End(number));
        }
    }
}

/// What raises the rock of a stroke.
pub enum Rise {
    /// The next stamps of an uplift.
    Stamps(Vec<Stamp>),
    /// The range at the distances along the line.
    Range(Arc<RangeLine>, Range<f64>),
}

impl Rise {
    fn raise(self, strata: &mut Strata) {
        let _span = tracing::info_span!("strata.raise").entered();
        match self {
            Rise::Stamps(stamps) => strata.uplift(&stamps),
            Rise::Range(line, u) => strata.range(&line, u),
        }
    }
}

/// The rock after a stroke, for the ground `after`.
fn last_rock(strata: Strata, after: &Heightmap) -> RockMap {
    let _span = tracing::info_span!("strata.finish").entered();
    strata.finish(after)
}

/// The settings of one step that do not change in a stroke.
#[derive(Clone)]
struct StepSettings {
    limits: Limits,
    rain: Rain,
    channel: ChannelShape,
    /// The seed and the branching of the flow noise.
    branching: (u32, f64),
    /// The deposition of a request with no lift.
    deposition: f64,
    /// `Some`: a request with no lift erodes with particles.
    particles: Option<ParticleBrush>,
    /// The GPU that runs the particles. `None`: the CPU.
    water: Option<Arc<dyn RunWater>>,
    /// The rock layers that the steps read. `None`: they are off.
    rock: Option<RockMap>,
}

impl StepSettings {
    /// Gives a request with a lift the raised rock of its stroke.
    fn raised(self, lift: &Lift, strata: Option<&Strata>) -> StepSettings {
        match lift {
            Lift::None => self,
            _ => StepSettings {
                rock: strata.map(|strata| strata.rock().clone()),
                ..self
            },
        }
    }
}

/// What a request does to the cells before its steps.
pub enum Lift {
    /// Nothing. The request is one step.
    None,
    /// The brushes raise their cells with the strength and the noise of this
    /// uplift stamp.
    Raise(Box<Stamp>),
    /// The cells under the distances along the line take the levels of the
    /// range, as `erode_range`. The rate of the request is the erosion
    /// setting, and the request has no brushes.
    Range(Arc<RangeLine>, Range<f64>),
    /// The cells under the stamps of the plans take the margin, and the
    /// steps erode it, as `erode_margin`. The rate of the request is the
    /// erosion setting, and the request has no brushes. The ground of the
    /// stroke is the ground from before the margin.
    Margin(Arc<Vec<MarginPlan>>),
    /// The cells under the islands of the finished line take the chain, and
    /// the steps erode it, as `erode_hotspot`. On `Islands` ground, the
    /// islands erode as `erode_islands`, on a thread for each core. The rate
    /// of the request is the erosion setting, and the request has no
    /// brushes. The ground of the stroke is the ground from before the
    /// stroke.
    Hotspot(Arc<HotspotLine>),
    /// The cells under the volcanoes of the arc of the finished trench take
    /// the arc, and the steps erode it, as `erode_trench`. The rest is as
    /// for a hotspot track.
    Trench(Arc<TrenchLine>),
}

/// A result of the worker, with the number of its stroke.
enum Done {
    /// A step. More results of the request follow if the flag is false.
    Step(u64, Arc<ErodeStep>, bool),
    /// The end of a request with no more steps.
    End(u64),
    /// The rock after the stroke.
    Rock(u64, RockMap),
    /// The ground after an uplift with particles.
    Ground(u64, Box<Heightmap>),
}

pub struct Eroder {
    /// A request computes its result on the thread that asks, so the result
    /// is ready at the next poll. A change applies from the next stroke.
    sync: bool,
    /// The erosion of a stroke that began in the sync mode.
    work: Option<Work>,
    /// The path to the worker. `None`: the worker did not start yet.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Sender<Done>,
    results: mpsc::Receiver<Done>,
    /// The number of the stroke of the last `begin`.
    stroke: u64,
    /// The number of steps of the stroke that did not arrive yet.
    waiting: usize,
    /// The rain of each later request.
    rain: Rain,
    /// The channels of each later request.
    channel: ChannelShape,
    /// The seed and the branching of the flow noise of each later request.
    branching: (u32, f64),
    /// The deposition of each later request with no lift.
    deposition: f64,
    /// The particles of each later request with no lift.
    particles: Option<ParticleBrush>,
    /// The rock layers of each later request with no lift.
    rock: Option<RockMap>,
    /// The rock of a stroke that began in the sync mode.
    strata: Option<Strata>,
    /// The rock after the stroke, before `poll_rock` takes it.
    last_rock: Option<RockMap>,
    /// The stroke with particles that began in the sync mode.
    rising: Option<RisingStroke>,
    /// The ground after an uplift with particles, before `take_ground` takes
    /// it.
    ground: Option<Heightmap>,
    /// The number of the newest stroke, for the worker. Long work of an older
    /// stroke stops.
    newest: Arc<AtomicU64>,
    pub(super) particle_gpu: ParticleGpu,
}

/// The number of steps that lower the cells after an uplift.
const UPLIFT_STEPS: usize = 4;

/// Without a lift, lowers the cells under the brushes one time. With an
/// uplift, raises those cells and then lowers them `UPLIFT_STEPS` times.
/// The cells and the step keep `limits`, and the step has `rain`, `channel`,
/// and the flow noise of `branching`. Only a step with no lift and with a
/// rate has the deposition of `settings`. A range keeps the limits of its
/// line. A margin and a hotspot track set their own
/// limits.
#[tracing::instrument(name = "erode.step", skip_all, fields(rate = rate))]
fn step(
    erosion: &mut Cells,
    brushes: &[ErodeBrush],
    rate: f64,
    lift: Lift,
    settings: StepSettings,
) -> ErodeStep {
    let erosion = match erosion {
        Cells::One(erosion) => erosion,
        Cells::Islands(islands) => {
            let Lift::Hotspot(line) = lift else {
                unreachable!("only a hotspot track erodes the cells of islands");
            };
            islands.set_limits(settings.limits);
            islands.set_rain(settings.rain);
            islands.set_channel(settings.channel);
            let (seed, branching) = settings.branching;
            islands.set_branching(seed, branching);
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            return erode_islands(islands, &line, rate, threads);
        }
    };
    erosion.set_limits(settings.limits);
    erosion.set_rain(settings.rain);
    erosion.set_channel(settings.channel);
    let (seed, branching) = settings.branching;
    erosion.set_branching(seed, branching);
    let deposition = match lift {
        Lift::None if rate > 0.0 => settings.deposition,
        _ => 0.0,
    };
    erosion.set_deposition(deposition);
    erosion.set_rock(settings.rock);
    match lift {
        Lift::None if let Some(particles) = &settings.particles => {
            erosion.set_water_device(settings.water);
            erosion.particle_step(brushes, particles)
        }
        Lift::Raise(stamp) if stamp.strength > 0.0 => {
            erosion.uplift(brushes, &stamp);
            erosion.steps(brushes, rate, UPLIFT_STEPS)
        }
        Lift::Range(line, u) => erode_range(erosion, &line, u, rate),
        Lift::Margin(plans) => erode_margin(erosion, &plans, rate),
        Lift::Hotspot(line) => erode_hotspot(erosion, &line, rate),
        Lift::Trench(line) => erode_trench(erosion, &line, rate),
        _ => erosion.brush_step(brushes, rate),
    }
}

impl Work {
    /// One step of the stroke.
    fn step(
        &mut self,
        brushes: &[ErodeBrush],
        rate: f64,
        lift: Lift,
        settings: StepSettings,
    ) -> ErodeStep {
        // The fine pass of the particles counts the time and not the rate.
        let time = settings
            .particles
            .map(|brush| brush.runs as f64 * f64::from(brush.settings.time));
        let step = step(&mut self.erosion, brushes, rate, lift, settings);
        if let Some(fine) = &mut self.fine {
            fine.push(brushes, time.unwrap_or(rate), &step);
        }
        step
    }

    /// Moves the cells of a stroke with a fine pass to `window`. The cells have
    /// the ground that the stroke left.
    fn follow(&mut self, window: Window) {
        let Some(fine) = &mut self.fine else {
            return;
        };
        let _span = tracing::info_span!("erode.follow").entered();
        fine.settle();
        let heights = WindowHeights::new(&fine.map, window);
        Ground::Follow(heights).move_work(self);
    }

    /// Runs the fine pass of the stroke, and gives `send` the step of each of
    /// its windows. It stops if `send` returns false.
    fn refine(&mut self, settings: StepSettings, mut send: impl FnMut(ErodeStep) -> bool) {
        let Some(mut fine) = self.fine.take() else {
            return;
        };
        // The cells take no more steps, so the rock and the water that they
        // read can go.
        if let Cells::One(erosion) = &mut self.erosion {
            erosion.set_rock(None);
            erosion.end_water();
        }
        let face_size = fine.map.face_size();
        let (parts, tiles) = match settings.particles {
            Some(brush) => {
                let tiles = fine.steps.tiles(fine.cell, face_size, brush.world_km);
                (Vec::new(), tiles)
            }
            None => (fine.steps.parts(fine.cell, face_size), Vec::new()),
        };
        if parts.is_empty() && tiles.is_empty() {
            return;
        }
        fine.settle();
        let global = fine.global.as_ref();
        let global = global.map(|global| OuterFlow::global(global, face_size));
        let outer = self.outer.as_ref().or(global.as_ref());
        let erosion = |map: &Heightmap, window: Window| {
            let heights = WindowHeights::new(map, window);
            let mut erosion = match outer {
                Some(outer) => Erosion::window_in(&heights, outer),
                None => Erosion::window_alone(&heights),
            };
            erosion.set_limits(settings.limits);
            erosion.set_rain(settings.rain);
            erosion.set_channel(settings.channel);
            erosion.set_branching(settings.branching.0, settings.branching.1);
            erosion.set_deposition(settings.deposition);
            erosion.set_rock(settings.rock.clone());
            erosion.set_water_device(settings.water.clone());
            erosion
        };
        for tile in &tiles {
            let brush = settings.particles.as_ref().expect("the particles");
            let window = tile.window();
            let _span = tracing::info_span!("erode.fine", cells = window.cells).entered();
            let before = WindowHeights::new(&fine.before, window);
            let step = erosion(&fine.map, window).fine_tile(tile, &before, brush);
            fine.map.erode(&step);
            if !send(step) {
                return;
            }
        }
        for part in &parts {
            let _span = tracing::info_span!("erode.fine", cells = part.window().cells).entered();
            let step = erosion(&fine.map, part.window()).fine(part);
            fine.map.erode(&step);
            if !send(step) {
                return;
            }
        }
    }
}

/// Computes each job in the order of the requests until the sender is gone.
/// The erosion keeps the heights of its stroke from one step to the next.
fn work(jobs: mpsc::Receiver<Job>, done: mpsc::Sender<Done>, newest: &AtomicU64) {
    let mut work: Option<(u64, Work)> = None;
    let mut strata: Option<(u64, Strata)> = None;
    let mut rising: Option<(u64, Box<RisingStroke>)> = None;
    for job in jobs {
        match job {
            Job::Begin(stroke, ground, map) => {
                let _span = tracing::info_span!("erode.begin").entered();
                work = Some((stroke, ground.begin_with(map.map(|map| *map))));
            }
            Job::Move(stroke, ground) => {
                if let Some((_, work)) = work.as_mut().filter(|(id, _)| *id == stroke) {
                    ground.move_work(work);
                }
            }
            Job::Follow(stroke, window) => {
                if let Some((_, work)) = work.as_mut().filter(|(id, _)| *id == stroke) {
                    work.follow(window);
                }
            }
            Job::Step(stroke, brushes, rate, lift, settings) => {
                let Some((_, work)) = work.as_mut().filter(|(id, _)| *id == stroke) else {
                    continue;
                };
                let rock = strata.as_ref().filter(|(id, _)| *id == stroke);
                let settings = settings.raised(&lift, rock.map(|(_, strata)| strata));
                let step = work.step(&brushes, rate, lift, settings);
                if done.send(Done::Step(stroke, Arc::new(step), true)).is_err() {
                    return;
                }
            }
            Job::Fine(stroke, settings) => {
                if let Some((_, work)) = work.as_mut().filter(|(id, _)| *id == stroke) {
                    work.refine(settings, |step| {
                        newest.load(Ordering::Relaxed) == stroke
                            && done.send(Done::Step(stroke, Arc::new(step), false)).is_ok()
                    });
                }
                if done.send(Done::End(stroke)).is_err() {
                    return;
                }
            }
            Job::BeginRising(stroke, new) => rising = Some((stroke, new)),
            Job::Rising(stroke, work, device) => {
                let Some((_, rising)) = rising.as_mut().filter(|(id, _)| *id == stroke) else {
                    continue;
                };
                let rock = strata.as_mut().filter(|(id, _)| *id == stroke);
                let rock = rock.map(|(_, strata)| strata);
                work.run(rising, rock, device, stroke, |result| {
                    newest.load(Ordering::Relaxed) == stroke && done.send(result).is_ok()
                });
            }
            Job::Strata(stroke, new) => strata = Some((stroke, *new)),
            Job::Raise(stroke, rise) => {
                if let Some((_, strata)) = strata.as_mut().filter(|(id, _)| *id == stroke) {
                    rise.raise(strata);
                }
            }
            Job::Rock(stroke, after) => {
                let Some((_, strata)) = strata.take().filter(|(id, _)| *id == stroke) else {
                    continue;
                };
                let rock = last_rock(strata, &after);
                if done.send(Done::Rock(stroke, rock)).is_err() {
                    return;
                }
            }
        }
    }
}

impl Eroder {
    pub fn new(sync: bool) -> Eroder {
        let (done, results) = mpsc::channel();
        Eroder {
            sync,
            work: None,
            jobs: None,
            done,
            results,
            stroke: 0,
            waiting: 0,
            rain: Rain::default(),
            channel: ChannelShape::default(),
            branching: (0, 0.0),
            deposition: 0.0,
            particles: None,
            rock: None,
            strata: None,
            last_rock: None,
            rising: None,
            ground: None,
            newest: Arc::default(),
            particle_gpu: ParticleGpu::default(),
        }
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// Sets the rain of each later request.
    pub fn set_rain(&mut self, rain: Rain) {
        self.rain = rain;
    }

    /// Sets the seed and the branching of the flow noise of each later
    /// request.
    pub fn set_branching(&mut self, seed: u32, branching: f64) {
        self.branching = (seed, branching);
    }

    /// Sets the deposition of each later request with no lift or with an
    /// uplift.
    pub fn set_deposition(&mut self, deposition: f64) {
        self.deposition = deposition;
    }

    /// Sets the particles of each later request with no lift. `None`: the
    /// request erodes with the stream power.
    pub fn set_particles(&mut self, particles: Option<ParticleBrush>) {
        self.particles = particles;
    }

    /// Sets the rock layers of each later request with no lift. The other
    /// requests do not read them.
    pub fn set_rock(&mut self, rock: Option<RockMap>) {
        self.rock = rock;
    }

    /// Sets the channels of each later request.
    pub fn set_channel(&mut self, channel: ChannelShape) {
        self.channel = channel;
    }

    fn send(&mut self, job: Job) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, receiver) = mpsc::channel();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            std::thread::Builder::new()
                .name("vale-erode".to_string())
                .spawn(move || work(receiver, done, &newest))
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send(job);
    }

    /// Stops the stroke. A step of a request before this call does not
    /// arrive.
    pub fn cancel(&mut self) {
        self.stroke += 1;
        self.newest.store(self.stroke, Ordering::Relaxed);
        self.waiting = 0;
        self.work = None;
        self.rising = None;
        self.ground = None;
        self.strata = None;
        self.last_rock = None;
    }

    /// Starts a stroke that raises land and erodes it with particles. A step
    /// of the stroke before it does not arrive.
    pub fn begin_rising(&mut self, rising: RisingStroke) {
        self.cancel();
        if self.sync {
            self.rising = Some(rising);
        } else {
            self.send(Job::BeginRising(self.stroke, Box::new(rising)));
        }
    }

    /// Asks for the next work of the stroke of `begin_rising`. It gives a step
    /// for each part of the work, and the rock of the stroke goes up with it.
    /// After the last work of an uplift, `take_ground` has the ground.
    pub fn request_rising(&mut self, work: Rising) {
        self.waiting += 1;
        let device = self.particle_gpu.get(self.sync);
        let stroke = self.stroke;
        match &mut self.rising {
            Some(rising) => {
                let done = &self.done;
                work.run(rising, self.strata.as_mut(), device, stroke, |result| {
                    done.send(result).is_ok()
                });
            }
            None => self.send(Job::Rising(stroke, work, device)),
        }
    }

    /// The ground after an uplift with particles, after it arrived.
    pub fn take_ground(&mut self) -> Option<Heightmap> {
        self.ground.take()
    }

    /// Gives the stroke the rock from before it. The later requests of the
    /// stroke with a lift read the rock with the uplift of `raise`. Call it
    /// after `begin`, or after `cancel` for a stroke with no steps.
    pub fn begin_strata(&mut self, strata: Strata) {
        if self.sync {
            self.strata = Some(strata);
        } else {
            self.send(Job::Strata(self.stroke, Box::new(strata)));
        }
    }

    /// Raises the rock of the stroke. Call it before the request with the
    /// same uplift.
    pub fn raise(&mut self, rise: Rise) {
        match &mut self.strata {
            Some(strata) => rise.raise(strata),
            None => self.send(Job::Raise(self.stroke, rise)),
        }
    }

    /// Asks for the rock after the stroke. `after` has the ground of the
    /// stroke with its erosion. Call it one time, after the last step.
    pub fn request_rock(&mut self, after: Heightmap) {
        self.waiting += 1;
        match self.strata.take() {
            Some(strata) => {
                let rock = last_rock(strata, &after);
                let _ = self.done.send(Done::Rock(self.stroke, rock));
            }
            None => self.send(Job::Rock(self.stroke, Box::new(after))),
        }
    }

    /// The rock of `request_rock`, after it arrived.
    pub fn poll_rock(&mut self) -> Option<RockMap> {
        // The rock follows the last step of the stroke.
        let _ = self.poll();
        self.last_rock.take()
    }

    /// Starts a stroke on this ground. A step of the stroke before it does
    /// not arrive.
    pub fn begin(&mut self, ground: Ground) {
        self.begin_with(ground, None);
    }

    /// The same as `begin`, for a stroke that ends with `request_fine`. `map`
    /// is the heightmap from before the stroke.
    pub fn begin_fine(&mut self, ground: Ground, map: Heightmap) {
        self.begin_with(ground, Some(map));
    }

    fn begin_with(&mut self, ground: Ground, map: Option<Heightmap>) {
        self.cancel();
        if self.sync {
            self.work = Some(ground.begin_with(map));
        } else {
            self.send(Job::Begin(self.stroke, ground, map.map(Box::new)));
        }
    }

    /// Gives the stroke new ground. The steps of the requests after this
    /// call have the cells of that ground. If the old ground is a window
    /// and the new ground is `Alone` or `Follow`, a cell of the old window
    /// keeps the height that the stroke gave it. On `Follow` ground, the
    /// water of the view of the stroke still comes in.
    pub fn move_to(&mut self, ground: Ground) {
        match &mut self.work {
            Some(work) => ground.move_work(work),
            None => self.send(Job::Move(self.stroke, ground)),
        }
    }

    /// Moves the cells of a stroke of `begin_fine` to `window`. The worker reads
    /// the ground, so the caller does not wait.
    pub fn follow(&mut self, window: Window) {
        match &mut self.work {
            Some(work) => work.follow(window),
            None => self.send(Job::Follow(self.stroke, window)),
        }
    }

    /// Asks for one step of the stroke. The step starts from the heights
    /// that the step before it left, after `lift`. The lift and the step do
    /// not move a cell across a limit. The step has the rain of the last
    /// `set_rain` and the channels of the last `set_channel`.
    pub fn request(&mut self, brushes: Vec<ErodeBrush>, rate: f64, lift: Lift, limits: Limits) {
        self.waiting += 1;
        let settings = self.settings(limits);
        match &mut self.work {
            Some(work) => {
                let settings = settings.raised(&lift, self.strata.as_ref());
                let step = work.step(&brushes, rate, lift, settings);
                let _ = self
                    .done
                    .send(Done::Step(self.stroke, Arc::new(step), true));
            }
            None => self.send(Job::Step(self.stroke, brushes, rate, lift, settings)),
        }
    }

    /// Asks for the fine pass of a stroke of `begin_fine`, after its last
    /// step. The pass cuts the small valleys under the brushes of the stroke.
    /// It gives a step for each of its windows, or no step if the cells of the
    /// stroke are small.
    pub fn request_fine(&mut self, limits: Limits) {
        self.waiting += 1;
        let (stroke, settings) = (self.stroke, self.settings(limits));
        self.rock = None;
        match &mut self.work {
            Some(work) => {
                let done = &self.done;
                work.refine(settings, |step| {
                    done.send(Done::Step(stroke, Arc::new(step), false)).is_ok()
                });
                let _ = done.send(Done::End(stroke));
            }
            None => self.send(Job::Fine(stroke, settings)),
        }
    }

    fn settings(&mut self, limits: Limits) -> StepSettings {
        let sync = self.sync;
        let water = self.particles.and_then(|_| self.particle_gpu.get(sync));
        StepSettings {
            water,
            limits,
            rain: self.rain,
            channel: self.channel,
            branching: self.branching,
            deposition: self.deposition,
            particles: self.particles,
            rock: self.rock.clone(),
        }
    }

    /// The oldest step of the stroke that arrived after the last poll.
    pub fn poll(&mut self) -> Option<Arc<ErodeStep>> {
        while let Ok(done) = self.results.try_recv() {
            let (Done::Step(stroke, ..)
            | Done::End(stroke)
            | Done::Rock(stroke, _)
            | Done::Ground(stroke, _)) = done;
            if stroke != self.stroke || self.waiting == 0 {
                continue;
            }
            match done {
                Done::Step(_, step, last) => {
                    self.waiting -= usize::from(last);
                    return Some(step);
                }
                Done::End(_) => self.waiting -= 1,
                Done::Ground(_, ground) => self.ground = Some(*ground),
                Done::Rock(_, rock) => {
                    self.waiting -= 1;
                    self.last_rock = Some(rock);
                }
            }
        }
        None
    }

    /// True until each step that the stroke asked for arrives.
    pub fn pending(&self) -> bool {
        self.waiting > 0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{Elevation, Heightmap, WINDOW_CELLS, Window};

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    const N: usize = 1024;

    /// The lift of an uplift stamp with this strength and an even rate.
    fn uplift(strength: f64) -> Lift {
        let map = Heightmap::new(16, 0);
        let settings = crate::globe::brush::BrushSettings {
            mode: vale_terrain::Mode::Uplift,
            ..Default::default()
        };
        let sample = crate::globe::brush::Sample {
            dir: Some([1.0, 0.0, 0.0]),
            radius: 0.1,
            flow: 1.0,
        };
        let mut out = Vec::new();
        crate::globe::brush::Stroke::default().add_sample(
            &settings,
            map.face_size(),
            sample,
            |_| 0,
            &mut out,
        );
        Lift::Raise(Box::new(Stamp {
            strength,
            relief: 0.0,
            irregularity: 0.0,
            ..out[0]
        }))
    }

    /// A hill on face 0 of a heightmap in the sea.
    fn hill_of(n: usize) -> Heightmap {
        let mut map = Heightmap::new(n, Elevation::default().level(-100.0));
        for y in 0..n {
            for x in 0..n {
                let from_edge = x.min(y).min(n - 1 - x).min(n - 1 - y) as f64;
                let meters = from_edge * 6400.0 / n as f64 - 400.0;
                map.set(0, x, y, Elevation::default().level(meters));
            }
        }
        map
    }

    fn hill() -> Heightmap {
        hill_of(N)
    }

    fn global(map: &Heightmap) -> Ground {
        Ground::Global {
            heights: CoarseHeights::new(map),
            face_size: N,
        }
    }

    /// A brush on the side of the hill, or on the sea at the other side of
    /// the world.
    fn brush(on_land: bool) -> Vec<ErodeBrush> {
        let lon = if on_land { 20.0 } else { 180.0 };
        vec![ErodeBrush {
            center: lonlat_to_dir(lon, 0.0),
            radius: 0.1,
            hardness: 0.5,
            flow: 1.0,
        }]
    }

    /// Polls until a step arrives.
    fn wait(eroder: &mut Eroder) -> Arc<ErodeStep> {
        for _ in 0..4000 {
            if let Some(step) = eroder.poll() {
                return step;
            }
            assert!(eroder.pending());
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the worker gave no result");
    }

    #[test]
    fn the_cells_of_a_particle_stroke_do_not_follow_the_brush() {
        let center = [1.0, 0.0, 0.0];
        for (world_km, face_size) in [(6371.0, 8192), (6371.0, 1024), (1000.0, 8192)] {
            let window = |km: f64| particle_window(center, km / world_km, face_size, world_km);
            let cell = window(20.0).cell;
            for km in [20.0, 60.0, 0.03 * world_km] {
                let window = window(km);
                assert_eq!(window.cell, cell);
                assert!(!leaves_window(&window, center, km / world_km), "{km}");
            }
        }
    }

    #[test]
    fn the_window_of_a_particle_stroke_has_a_limit() {
        for radius in [0.02, 0.1, 0.2, 0.5, 1.0, 1.5] {
            for face_size in [256, 1024, 8192] {
                let window = particle_window([1.0, 0.0, 0.0], radius, face_size, 6371.0);
                assert!(window.cells <= 768, "{radius} {face_size}");
                assert!(window.cells * window.cell <= face_size);
            }
        }
    }

    #[test]
    fn the_worker_gives_each_step_of_the_stroke() {
        let mut eroder = Eroder::new(false);
        assert!(!eroder.pending());
        assert!(eroder.poll().is_none());
        eroder.begin(global(&hill()));
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        // The request returns before the worker has the flow of the world.
        assert!(eroder.pending());
        assert!(eroder.poll().is_none());
        let first = wait(&mut eroder);
        assert!(!eroder.pending());
        assert!(!first.is_empty());
        assert!(eroder.poll().is_none());

        // The second step starts from the heights that the first step left.
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        let second = wait(&mut eroder);
        assert!(!second.is_empty());
        assert!(first.drops() != second.drops());
    }

    #[test]
    fn a_sync_request_is_ready_at_the_next_poll() {
        let map = hill();
        let mut eroder = Eroder::new(true);
        eroder.begin(global(&map));
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        assert!(eroder.pending());
        assert!(!eroder.poll().unwrap().is_empty());
        assert!(!eroder.pending());

        // A window has its own cells.
        let window = Window::centered(lonlat_to_dir(20.0, 0.0), N, 1, WINDOW_CELLS);
        eroder.begin(Ground::Window {
            heights: WindowHeights::new(&map, window),
            global: CoarseHeights::new(&map),
        });
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        let step = eroder.poll().unwrap();
        assert!(!step.is_empty());
        assert_eq!(step.grid(), vale_terrain::ErodeGrid::Window(window));
    }

    #[test]
    fn a_request_with_uplift_raises_the_cells_before_the_step() {
        // The sea floor is flat, so a step without uplift lowers nothing.
        let map = Heightmap::new(N, Elevation::default().level(-100.0));
        let mut eroder = Eroder::new(true);
        eroder.begin(global(&map));
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        assert!(eroder.poll().unwrap().is_empty());
        eroder.request(brush(true), 1.0, uplift(5000.0), Limits::default());
        assert!(!eroder.poll().unwrap().is_empty());
    }

    /// Rock layers under face 0 of the map, as from one stroke.
    fn layers(map: &Heightmap) -> Option<RockMap> {
        let n = map.face_size();
        let mut new = Heightmap::new(n, map.base());
        new.set_rock_detail(Some(4));
        new.begin_stroke_with(vale_terrain::RockRule::New, 1, 0.003);
        for i in 0..n * n {
            let (x, y) = (i % n, i / n);
            new.set(0, x, y, map.get(0, x as i64, y as i64));
        }
        new.end_stroke();
        new.rock().cloned()
    }

    #[test]
    fn a_step_with_a_lift_does_not_read_the_rock_of_the_map() {
        let map = hill();
        let rock = layers(&map);
        let window = particle_window(brush(true)[0].center, 0.1, N, 6371.0);
        let step = |rock: Option<RockMap>, lift: fn() -> Lift, particles: bool| {
            let mut eroder = Eroder::new(true);
            eroder.set_rock(rock);
            eroder.set_particles(particles.then(|| ParticleBrush {
                settings: vale_terrain::ParticleSettings::default(),
                world_km: 6371.0,
                runs: 2,
            }));
            // The particles need the cells of a window.
            eroder.begin(if particles {
                Ground::Alone(WindowHeights::new(&map, window))
            } else {
                global(&map)
            });
            eroder.request(brush(true), 1.0, lift(), Limits::default());
            eroder.poll().unwrap().drops().to_vec()
        };
        let [none, raise]: [fn() -> Lift; 2] = [|| Lift::None, || uplift(2000.0)];
        assert!(rock.is_some());
        for particles in [false, true] {
            let step = |rock: &Option<RockMap>, lift| step(rock.clone(), lift, particles);
            assert!(step(&rock, none) != step(&None, none));
            assert!(step(&rock, raise) == step(&None, raise));
        }
    }

    /// The rock of a stroke that keeps the rock layers of the hill.
    fn strata(map: &Heightmap) -> Strata {
        let mut map = map.snapshot();
        map.set_rock(layers(&map));
        let shape = vale_terrain::StrataShape::Dome(1500.0);
        Strata::new(map, shape, 0.1, 1, false).unwrap()
    }

    fn rise(lift: &Lift) -> Rise {
        let Lift::Raise(stamp) = lift else {
            unreachable!()
        };
        Rise::Stamps(vec![**stamp])
    }

    #[test]
    fn an_uplift_reads_the_raised_rock_of_its_stroke() {
        let map = hill();
        let drops = |rock: bool| {
            let mut eroder = Eroder::new(true);
            eroder.begin(global(&map));
            let lift = uplift(2000.0);
            if rock {
                eroder.begin_strata(strata(&map));
                eroder.raise(rise(&lift));
            }
            eroder.request(brush(true), 1.0, lift, Limits::default());
            eroder.poll().unwrap().drops().to_vec()
        };
        assert!(drops(true) != drops(false));
    }

    #[test]
    fn the_worker_gives_the_rock_after_the_stroke() {
        let map = hill();
        let mut both = [true, false].map(|sync| {
            let mut eroder = Eroder::new(sync);
            eroder.begin(global(&map));
            eroder.begin_strata(strata(&map));
            let lift = uplift(2000.0);
            eroder.raise(rise(&lift));
            eroder.request(brush(true), 1.0, lift, Limits::default());
            let step = wait(&mut eroder);
            let mut after = map.snapshot();
            after.erode(&step);
            eroder.request_rock(after);
            let start = std::time::Instant::now();
            loop {
                if let Some(rock) = eroder.poll_rock() {
                    assert!(!eroder.pending());
                    break Some(rock);
                }
                assert!(start.elapsed() < Duration::from_secs(60));
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let [a, b] = both.each_mut().map(Option::take);
        assert!(a.is_some() && a == b);
        // The rock of a stroke that stopped does not arrive.
        let mut eroder = Eroder::new(true);
        eroder.begin(global(&map));
        eroder.begin_strata(strata(&map));
        eroder.request_rock(map.snapshot());
        eroder.cancel();
        assert!(eroder.poll_rock().is_none());
    }

    /// A stroke with particles on the hill, with its rock.
    fn begin_rising(eroder: &mut Eroder, map: &Heightmap) {
        let spec = vale_terrain::RisingSpec {
            settings: vale_terrain::ParticleSettings::default(),
            erosion: 0.5,
            branching: (3, 0.5),
            limits: Limits::default(),
            world_km: 6371.0,
        };
        eroder.begin_rising(RisingStroke::new(map.snapshot(), spec));
        eroder.begin_strata(strata(map));
    }

    /// Uplift stamps along the hill.
    fn rising_stamps() -> Vec<Stamp> {
        let Lift::Raise(stamp) = uplift(1000.0) else {
            unreachable!()
        };
        let center = |k: i32| lonlat_to_dir(f64::from(k), 0.0);
        let stamp = |k| Stamp {
            center: center(k),
            ..*stamp
        };
        (0..10).map(stamp).collect()
    }

    fn rising_range() -> Arc<RangeLine> {
        let spec = RangeSpec {
            radius: 0.1,
            height: 12000.0,
            spacing: 0.04,
            uniformity: 0.0,
            seed: 7,
            limits: Limits::default(),
        };
        let mut line = RangeLine::new(spec, N);
        for k in 0..20 {
            line.push(lonlat_to_dir(f64::from(k), 0.0), 1.0);
        }
        Arc::new(line)
    }

    /// The steps up to the end of the work.
    fn rising_steps(eroder: &mut Eroder) -> Vec<Arc<ErodeStep>> {
        let start = std::time::Instant::now();
        let mut steps = Vec::new();
        loop {
            // The work can end between a poll with no step and the look at
            // `pending`.
            let pending = eroder.pending();
            while let Some(step) = eroder.poll() {
                steps.push(step);
            }
            if !pending {
                return steps;
            }
            assert!(start.elapsed() < Duration::from_secs(120));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn face(map: &Heightmap) -> Vec<u16> {
        let rect = vale_terrain::TexelRect {
            x0: 0,
            y0: 0,
            x1: N,
            y1: N,
        };
        let mut out = Vec::new();
        map.read_rect(0, rect, &mut out);
        out
    }

    fn rock_of(eroder: &mut Eroder, after: Heightmap) -> RockMap {
        eroder.request_rock(after);
        let start = std::time::Instant::now();
        loop {
            if let Some(rock) = eroder.poll_rock() {
                return rock;
            }
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_sync_stroke_and_a_worker_stroke_with_particles_are_equal() {
        let map = hill();
        let [a, b] = [true, false].map(|sync| {
            let mut eroder = Eroder::new(sync);
            begin_rising(&mut eroder, &map);
            let stamps = rising_stamps();
            eroder.request_rising(Rising::Stamps(stamps[..3].to_vec(), false));
            eroder.request_rising(Rising::Stamps(stamps[3..].to_vec(), true));
            let steps = rising_steps(&mut eroder);
            let ground = eroder.take_ground().unwrap();
            assert!(eroder.take_ground().is_none());
            let levels = face(&ground);
            (steps, levels, rock_of(&mut eroder, ground))
        });
        assert!(!a.0.is_empty() && a.0.len() == b.0.len());
        assert!(a.0.iter().zip(&b.0).all(|(a, b)| a.drops() == b.drops()));
        assert!(a.1 == b.1 && a.1 != face(&map));
        assert!(a.2 == b.2);
    }

    #[test]
    fn a_sync_range_and_a_worker_range_with_particles_are_equal() {
        let map = hill();
        let line = rising_range();
        let [a, b] = [true, false].map(|sync| {
            let mut eroder = Eroder::new(sync);
            begin_rising(&mut eroder, &map);
            eroder.request_rising(Rising::Range(line.clone(), false));
            eroder.request_rising(Rising::Range(line.clone(), true));
            let steps = rising_steps(&mut eroder);
            assert!(eroder.take_ground().is_none());
            (steps, rock_of(&mut eroder, map.snapshot()))
        });
        assert!(!a.0.is_empty() && a.0.len() == b.0.len());
        assert!(a.0.iter().zip(&b.0).all(|(a, b)| a.drops() == b.drops()));
        assert!(a.1 == b.1);
    }

    #[test]
    fn a_cancelled_stroke_with_particles_gives_nothing() {
        let map = hill();
        for sync in [true, false] {
            let mut eroder = Eroder::new(sync);
            begin_rising(&mut eroder, &map);
            eroder.request_rising(Rising::Stamps(rising_stamps(), true));
            eroder.cancel();
            assert!(!eroder.pending());
            // The next stroke gets only its own work.
            begin_rising(&mut eroder, &map);
            assert!(rising_steps(&mut eroder).is_empty());
            assert!(eroder.take_ground().is_none());
            eroder.request_rising(Rising::Stamps(Vec::new(), true));
            assert!(rising_steps(&mut eroder).iter().all(|step| step.is_empty()));
            let ground = eroder.take_ground().unwrap();
            assert!(face(&ground) == face(&map));
        }
    }

    #[test]
    fn the_work_of_a_cancelled_stroke_stops() {
        let map = hill();
        let spec = vale_terrain::RisingSpec {
            settings: vale_terrain::ParticleSettings::default(),
            erosion: 0.5,
            branching: (3, 0.5),
            limits: Limits::default(),
            world_km: 6371.0,
        };
        let mut rising = RisingStroke::new(map, spec);
        let mut sent = 0;
        let work = Rising::Stamps(rising_stamps(), true);
        work.run(&mut rising, None, None, 1, |_| {
            sent += 1;
            false
        });
        assert_eq!(sent, 1);
    }

    #[test]
    fn the_window_of_an_uplift_has_finer_cells_and_the_same_room() {
        let center = lonlat_to_dir(10.0, 5.0);
        let texel = FRAC_PI_2 / 8192.0;
        for (radius, cell) in [(10.0, 1), (127.0, 1), (129.0, 2), (255.0, 2), (600.0, 8)] {
            let radius = radius * texel;
            let window = stroke_window(center, radius, 8192);
            assert_eq!((window.cell, window.cells), (cell, STROKE_WINDOW_CELLS));
            // The whole brush is in the window until the window moves.
            assert!(!near_side(&window, center, radius));
            let room = STROKE_WINDOW_CELLS as f64 / 4.0 * cell as f64 * texel;
            assert!(room >= radius);
        }
    }

    #[test]
    fn the_window_of_a_brush_follows_the_radius_of_the_brush() {
        let center = lonlat_to_dir(10.0, 5.0);
        let texel = FRAC_PI_2 / 8192.0;
        let cases = [
            (10.0, 1),
            (63.0, 1),
            (65.0, 2),
            (100.0, 2),
            (255.0, 4),
            (600.0, 16),
        ];
        for (radius, cell) in cases {
            let window = brush_window(center, radius * texel, 8192);
            assert_eq!((window.cell, window.cells), (cell, WINDOW_CELLS));
            let (u, v) = window.place(center).unwrap();
            assert!((u - 256.0).abs() < 1.0 && (v - 256.0).abs() < 1.0);
            assert!(!near_side(&window, center, radius * texel));
            let side = window.cell_dir((2 * radius as usize / cell).min(100), 256);
            assert!(near_side(&window, side, radius * texel));
            assert!(near_side(
                &window,
                lonlat_to_dir(180.0, 0.0),
                radius * texel
            ));
        }
        // The window stays less than half a face past the edge of its face.
        let corner = brush_window(lonlat_to_dir(44.0, 34.0), 0.001, N);
        let (first, last) = (-(N as i64 / 2), (N + N / 2) as i64);
        for x0 in [corner.x0, corner.y0] {
            assert!(x0 > first && x0 + (corner.cells * corner.cell) as i64 <= last);
        }
    }

    #[test]
    fn a_stroke_that_moves_keeps_its_heights_in_the_new_window() {
        let map = Heightmap::new(N, Elevation::default().level(-100.0));
        let ground = |lon: f64| {
            let window = brush_window(lonlat_to_dir(lon, 0.0), 0.02, N);
            Ground::Alone(WindowHeights::new(&map, window))
        };
        let at = |lon: f64| {
            vec![ErodeBrush {
                center: lonlat_to_dir(lon, 0.0),
                radius: 0.02,
                hardness: 0.5,
                flow: 1.0,
            }]
        };
        for sync in [true, false] {
            let mut eroder = Eroder::new(sync);
            eroder.begin(ground(0.0));
            eroder.request(at(8.0), 1.0, uplift(5000.0), Limits::default());
            assert!(!wait(&mut eroder).is_empty());
            // The hill at 8 degrees is in the new window, so a step without
            // uplift lowers it there.
            eroder.move_to(ground(15.0));
            eroder.request(at(8.0), 1.0, Lift::None, Limits::default());
            let step = wait(&mut eroder);
            assert!(!step.is_empty());
            let ErodeGrid::Window(window) = step.grid() else {
                panic!("the step has no window");
            };
            assert!(!near_side(&window, lonlat_to_dir(15.0, 0.0), 0.02));
        }
    }

    #[test]
    fn an_erode_stroke_has_the_window_of_the_brush_if_its_cells_are_smaller() {
        let n = 8192;
        let center = lonlat_to_dir(10.0, 5.0);
        let texel = FRAC_PI_2 / n as f64;
        // A cell of the global map is 16 texels wide.
        assert_eq!(n / CoarseHeights::size_for(n), 16);
        let near = Window::centered(center, n, 4, WINDOW_CELLS);
        // The view, the radius of the brush in texels, and the cell of the
        // window of the brush.
        let cases = [
            (None, 100.0, Some(1)),
            (None, 1023.0, Some(8)),
            (None, 1025.0, None),
            (None, 1200.0, None),
            (Some(near), 31.0, Some(1)),
            (Some(near), 255.0, Some(2)),
            (Some(near), 257.0, None),
            (Some(near), 600.0, None),
        ];
        for (view, radius, cell) in cases {
            let window = erode_window(view, center, radius * texel, n);
            assert_eq!(window.map(|window| window.cell), cell, "{radius}");
            if let Some(window) = window {
                assert_eq!(window, stroke_window(center, radius * texel, n));
            }
        }
    }

    #[test]
    fn the_fine_pass_follows_the_steps_of_the_stroke() {
        let n = 2048;
        let mut map = Heightmap::new(n, Elevation::default().level(-100.0));
        for y in 0..n {
            for x in 0..n {
                let meters = 200.0 + x as f64 + 60.0 * (y as f64 / 40.0).sin();
                map.set(0, x, y, Elevation::default().level(meters));
            }
        }
        let center = lonlat_to_dir(0.0, 0.0);
        let run = |radius_texels: f64, sync: bool, rock: Option<RockMap>| {
            let radius = radius_texels * FRAC_PI_2 / n as f64;
            let window = erode_window(None, center, radius, n).unwrap();
            let mut eroder = Eroder::new(sync);
            let ground = Ground::Nested {
                heights: WindowHeights::new(&map, window),
                view: None,
                global: CoarseHeights::new(&map),
            };
            eroder.set_rock(rock);
            eroder.begin_fine(ground, map.snapshot());
            let brush = ErodeBrush {
                center,
                radius,
                hardness: 0.5,
                flow: 1.0,
            };
            eroder.request(vec![brush], 4.0, Lift::None, Limits::default());
            assert_eq!(wait(&mut eroder).grid(), ErodeGrid::Window(window));
            eroder.request_fine(Limits::default());
            // No later request of the stroke reads the rock.
            assert!(eroder.rock.is_none());
            let mut steps = Vec::new();
            while eroder.pending() {
                steps.extend(eroder.poll());
                std::thread::sleep(Duration::from_millis(1));
            }
            (window.cell, steps)
        };
        let (cell, now) = run(200.0, true, None);
        let (_, later) = run(200.0, false, None);
        assert_eq!((cell, now.len(), later.len()), (2, 1, 1));
        let ErodeGrid::Window(fine) = now[0].grid() else {
            panic!("the fine pass has no window");
        };
        assert_eq!(fine.cell, 1);
        assert!(!now[0].is_empty());
        assert_eq!(now[0].drops(), later[0].drops());
        let (_, on_rock) = run(200.0, true, layers(&map));
        assert!(on_rock[0].drops() != now[0].drops());
        // The cells of a small brush are texels, so it has no fine pass.
        let (cell, steps) = run(60.0, true, None);
        assert_eq!((cell, steps.len()), (1, 0));
    }

    #[test]
    fn a_large_stroke_with_particles_has_a_fine_pass_on_each_worker() {
        let n = 2048;
        let map = hill_of(n);
        let center = lonlat_to_dir(0.0, 0.0);
        let particles = ParticleBrush {
            settings: vale_terrain::ParticleSettings::default(),
            // A texel is 1.2 km wide.
            world_km: 1564.0,
            runs: 1,
        };
        let run = |radius_texels: f64, sync: bool| {
            let radius = radius_texels * FRAC_PI_2 / n as f64;
            let window = particle_window(center, radius, n, particles.world_km);
            let mut eroder = Eroder::new(sync);
            let ground = Ground::Nested {
                heights: WindowHeights::new(&map, window),
                view: None,
                global: CoarseHeights::new(&map),
            };
            eroder.begin_fine(ground, map.snapshot());
            eroder.set_particles(Some(particles));
            let brush = ErodeBrush {
                center,
                radius,
                hardness: 0.5,
                flow: 1.0,
            };
            eroder.request(vec![brush], 4.0, Lift::None, Limits::default());
            wait(&mut eroder);
            eroder.request_fine(Limits::default());
            let fine = rising_steps(&mut eroder);
            (window.cell, fine)
        };
        let [(cell, now), (_, later)] = [true, false].map(|sync| run(400.0, sync));
        assert!(cell > 1 && !now.is_empty() && now.len() == later.len());
        assert!(now.iter().any(|step| !step.is_empty()));
        for (now, later) in now.iter().zip(&later) {
            let ErodeGrid::Window(window) = now.grid() else {
                panic!("the fine pass has no window");
            };
            assert_eq!(window.cell, 1);
            assert!(now.drops() == later.drops() && now.rises() == later.rises());
        }
        let (cell, steps) = run(60.0, true);
        assert_eq!((cell, steps.len()), (1, 0));
    }

    /// The sum of the drops of a step.
    fn sum(step: &ErodeStep) -> u64 {
        step.drops().iter().map(|&drop| u64::from(drop)).sum()
    }

    #[test]
    fn a_stroke_on_the_window_of_the_brush_keeps_its_heights_and_the_water_of_the_view() {
        // The window of the brush covers a quarter of a face.
        const N: usize = 2048;
        let map = hill_of(N);
        let radius = 0.02;
        let window = |lon: f64| stroke_window(lonlat_to_dir(lon, 0.0), radius, N);
        let heights = |lon: f64| WindowHeights::new(&map, window(lon));
        // The window of a near view has cells of 4 texels.
        let near = Window::centered(lonlat_to_dir(30.0, 0.0), N, 4, WINDOW_CELLS);
        let nested = |lon: f64, view: Option<Window>| Ground::Nested {
            heights: heights(lon),
            view: view.map(|view| WindowHeights::new(&map, view)),
            global: CoarseHeights::new(&map),
        };
        let at = |lon: f64| {
            vec![ErodeBrush {
                center: lonlat_to_dir(lon, 0.0),
                radius,
                hardness: 0.5,
                flow: 1.0,
            }]
        };
        let grid = |lon: f64| ErodeGrid::Window(window(lon));
        assert_eq!(window(30.0).cell, 1);
        for (sync, view) in [(true, None), (true, Some(near)), (false, Some(near))] {
            // The first step of a stroke in the second window.
            let mut eroder = Eroder::new(sync);
            eroder.begin(nested(34.0, view));
            eroder.request(at(30.0), 1.0, Lift::None, Limits::default());
            let fresh = sum(&wait(&mut eroder));

            // A stroke that moves from the first window to the second one.
            // The result is the sums of the drops of 2 steps after the move:
            // a step at the place of the stroke, and a weak step on new
            // ground near the high side of the window.
            let mut moved = |ground: Ground| {
                eroder.begin(nested(30.0, view));
                eroder.request(at(30.0), 1.0e6, Lift::None, Limits::default());
                let first = wait(&mut eroder);
                assert!(!first.is_empty());
                assert_eq!(first.grid(), grid(30.0));
                eroder.move_to(ground);
                eroder.request(at(30.0), 1.0, Lift::None, Limits::default());
                let again = wait(&mut eroder);
                assert_eq!(again.grid(), grid(34.0));
                eroder.request(at(18.0), 0.02, Lift::None, Limits::default());
                (sum(&again), sum(&wait(&mut eroder)))
            };
            let (again, wet) = moved(Ground::Follow(heights(34.0)));
            let (_, dry) = moved(Ground::Alone(heights(34.0)));
            eprintln!("fresh {fresh}, again {again}, wet {wet}, dry {dry}");
            // The first step left the ground under the brush flat, so the
            // step after the move lowers it less than a first step.
            assert!(fresh > 0 && 4 * again < fresh, "{again} {fresh}");
            // The water of the view makes the step on new ground stronger.
            assert!(4 * wet > 5 * dry, "{wet} {dry}");
        }
    }

    /// Run with `--release --ignored --nocapture` for the time of the start
    /// of a stroke on the window of a brush, and the time of one step.
    /// `RADIUS` sets the radius of the brush, in texels.
    #[test]
    #[ignore]
    fn manual_step_time_on_the_window_of_a_brush() {
        let n = 8192;
        let mut map = Heightmap::new(n, Elevation::default().level(-100.0));
        for y in 0..n {
            for x in 0..n {
                let from_edge = x.min(y).min(n - 1 - x).min(n - 1 - y) as f64;
                let waves = ((x / 40) as f64).sin() + ((y / 56) as f64).cos();
                let meters = from_edge * 6400.0 / n as f64 - 400.0 + 60.0 * waves;
                map.set(0, x, y, Elevation::default().level(meters));
            }
        }
        let center = lonlat_to_dir(20.0, 0.0);
        let texels: f64 = std::env::var("RADIUS").map_or(20.0, |r| r.parse().unwrap());
        let radius = texels * FRAC_PI_2 / n as f64;
        let view = Window::centered(center, n, 16, WINDOW_CELLS);
        let window = erode_window(Some(view), center, radius, n).unwrap();
        assert_eq!(window.cells, STROKE_WINDOW_CELLS);
        let ground = Ground::Nested {
            heights: WindowHeights::new(&map, window),
            view: Some(WindowHeights::new(&map, view)),
            global: CoarseHeights::new(&map),
        };
        let brushes = [ErodeBrush {
            center,
            radius,
            hardness: 0.5,
            flow: 1.0,
        }];
        let Ground::Nested {
            heights,
            view,
            global,
        } = &ground
        else {
            unreachable!();
        };
        let start = std::time::Instant::now();
        let flow = FlowMap::new(global);
        eprintln!("the flow of the global map {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let outer = OuterFlow::window(view.as_ref().unwrap(), &flow);
        eprintln!("the flow of the view {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let mut erosion = Erosion::window_in(heights, &outer);
        eprintln!("the erosion of the window {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let mut work = ground.begin();
        eprintln!("the start of the stroke {:?}", start.elapsed());
        for _ in 0..6 {
            let start = std::time::Instant::now();
            let step = erosion.brush_step(&brushes, 1.0);
            let lowered = step.drops().iter().filter(|&&drop| drop > 0).count();
            eprintln!("lowered cells {lowered}, step {:?}", start.elapsed());
            assert!(lowered > 0);
        }
        let moved = stroke_window(lonlat_to_dir(20.5, 0.0), radius, n);
        let heights = WindowHeights::new(&map, moved);
        let start = std::time::Instant::now();
        Ground::Follow(heights).move_work(&mut work);
        eprintln!("the move of the window {:?}", start.elapsed());
    }

    #[test]
    fn a_step_of_an_old_stroke_does_not_arrive() {
        let map = hill();
        let mut eroder = Eroder::new(false);
        eroder.begin(global(&map));
        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        // The brush of the new stroke is on the sea, so its step is empty.
        eroder.begin(global(&map));
        assert!(!eroder.pending());
        eroder.request(brush(false), 1.0, Lift::None, Limits::default());
        assert!(wait(&mut eroder).is_empty());
        assert!(!eroder.pending());
        assert!(eroder.poll().is_none());

        eroder.request(brush(true), 1.0, Lift::None, Limits::default());
        eroder.cancel();
        assert!(!eroder.pending());
        // The worker ends the step after the wait.
        std::thread::sleep(Duration::from_millis(300));
        assert!(eroder.poll().is_none());
    }

    #[test]
    fn each_step_has_the_limits_of_its_request() {
        let map = hill();
        let limits = Limits {
            floor: Elevation::default().level(0.0),
            ceiling: Elevation::default().level(2000.0),
        };
        let window = |lon: f64| {
            let window = brush_window(lonlat_to_dir(lon, 0.0), 0.1, N);
            WindowHeights::new(&map, window)
        };
        for sync in [true, false] {
            let mut eroder = Eroder::new(sync);
            eroder.begin(Ground::Alone(window(20.0)));
            eroder.request(brush(true), 1.0, Lift::None, limits);
            assert_eq!(wait(&mut eroder).limits(), limits);
            // The stroke keeps its cells in a new window.
            eroder.move_to(Ground::Alone(window(22.0)));
            eroder.request(brush(true), 1.0, Lift::None, limits);
            assert_eq!(wait(&mut eroder).limits(), limits);
            // The stroke gets new cells.
            eroder.move_to(global(&map));
            eroder.request(brush(true), 1.0, Lift::None, limits);
            assert_eq!(wait(&mut eroder).limits(), limits);
            // A new stroke has the limits of its own requests.
            eroder.begin(global(&map));
            eroder.request(brush(true), 1.0, Lift::None, Limits::default());
            assert_eq!(wait(&mut eroder).limits(), Limits::default());
            eroder.request(brush(true), 1.0, Lift::None, limits);
            assert_eq!(wait(&mut eroder).limits(), limits);
        }
    }

    /// A range from north to south across longitude 20, with sea at each
    /// side.
    fn range() -> Heightmap {
        let mut map = Heightmap::new(N, Elevation::default().level(-100.0));
        let middle = (N as f64 * (0.5 + 0.5 * 20f64.to_radians().tan())) as usize;
        for y in N / 4..3 * N / 4 {
            for x in 0..N {
                let across = (x as f64 - middle as f64).abs();
                if across < 120.0 {
                    let ribs = 100.0 * ((y as f64 * 0.2).sin() + 1.0);
                    let meters = 100.0 + 2400.0 * (1.0 - across / 120.0) + ribs;
                    map.set(0, x, y, Elevation::default().level(meters));
                }
            }
        }
        map
    }

    #[test]
    fn each_step_has_the_rain_of_the_eroder() {
        let map = range();
        let west = Rain {
            wind: 270.0,
            shadow: 1.0,
        };
        for sync in [true, false] {
            let mut eroder = Eroder::new(sync);
            eroder.begin(global(&map));
            eroder.request(brush(true), 1.0, Lift::None, Limits::default());
            let even = wait(&mut eroder);
            assert!(!even.is_empty());
            // A new stroke from the same ground has the new rain.
            eroder.set_rain(west);
            eroder.begin(global(&map));
            eroder.request(brush(true), 1.0, Lift::None, Limits::default());
            let shadow = wait(&mut eroder);
            assert!(!shadow.is_empty());
            assert!(even.drops() != shadow.drops());
        }
    }

    #[test]
    fn a_step_with_no_lift_has_the_deposition_of_the_eroder() {
        let map = range();
        for lift in [0.0, 5000.0] {
            let run = |deposition: f64| {
                let mut eroder = Eroder::new(true);
                eroder.set_deposition(deposition);
                eroder.begin(global(&map));
                let lift = if lift > 0.0 { uplift(lift) } else { Lift::None };
                eroder.request(brush(true), 1.0, lift, Limits::default());
                let step = wait(&mut eroder);
                (step.drops().to_vec(), step.rises().to_vec())
            };
            // An uplift has no deposition.
            assert_eq!(run(0.0) != run(0.5), lift == 0.0, "{lift}");
            assert!(run(0.5) == run(0.5), "{lift}");
        }
    }
}
