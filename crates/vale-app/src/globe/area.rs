//! The area that the pen paints for a brush mode, as the Polygon brush paints
//! a polygon. Each stroke paints a band, and the band joins the area or cuts
//! into it. A worker thread builds the relief of the newest area while the
//! pen paints.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{BandGrid, FACES, Heightmap, Irregularity, TexelRect};

use super::islands::{ChainTexels, joined, texels_of};
use super::line::{DEFAULT_SMOOTHING, simplify};
use super::math::{V3, scale};
use super::polygon::{MIN_AREA, dirs, overlay, signed_area};
use super::snap::PathVertex;
use super::sweep::{MIN_PRESSURE, inside_rings, sweep};
use crate::mask::trace::trace;

/// The brush radius of the band in the units of `sweep`. The band is as
/// wide on the ground as the brush.
const BAND_POINTS: f32 = 60.0;

/// The rings of an area, with the inside on the left.
pub type Rings = Vec<Vec<PathVertex>>;

/// The band that a brush of `radius` radians covers along the points of a
/// stroke. Each point has its place and its pressure, from 0 to 1. The band
/// fills the loops of the stroke, so it has no holes.
pub fn band(points: &[(V3, f64)], radius: f64) -> Rings {
    let Some(&(first, _)) = points.first() else {
        return Vec::new();
    };
    let samples: Vec<V3> = points.iter().map(|p| p.0).collect();
    let pressure: Vec<f32> = (points.iter())
        .map(|p| (p.1 as f32).clamp(MIN_PRESSURE, 1.0))
        .collect();
    let per_radian = f64::from(BAND_POINTS) / radius.max(1e-9);
    let Some(sweep) = sweep(
        &samples,
        &pressure,
        BAND_POINTS,
        per_radian,
        DEFAULT_SMOOTHING,
    ) else {
        return Vec::new();
    };
    // The middle of a loop is a hole of the sweep, with the inside on the
    // right of its ring.
    let outer: Rings = (sweep.rings.into_iter())
        .filter(|r| signed_area(&dirs(r)) > 0.0)
        .collect();
    let reference = scale(first, -1.0);
    filled(&outer, reference, min_area(radius))
}

/// The band with an irregular edge. It is one piece with no holes.
fn irregular(
    band: &[Vec<PathVertex>],
    points: &[(V3, f64)],
    radius: f64,
    anchor: V3,
    edge: Irregularity,
) -> Rings {
    let points: Vec<(V3, f64)> = (points.iter())
        .map(|p| (p.0, p.1.clamp(f64::from(MIN_PRESSURE), 1.0)))
        .collect();
    let Some(grid) = BandGrid::new(&ring_dirs(band), &points, radius, anchor, edge) else {
        return Vec::new();
    };
    let (nx, ny) = grid.size;
    let rings = trace(&grid.values, nx, ny, 0.0, f32::INFINITY).into_iter();
    // The middle of the band is inside, so the largest ring is around it. The
    // other rings are holes and small spots beside the band.
    let largest = rings
        .map(|ring| {
            // `trace` has the middle of the first sample at 0.5, and the inside
            // on the right in a plane with y up.
            (ring.iter().rev())
                .map(|p| grid.dir_at(p.x - 0.5, p.y - 0.5))
                .collect::<Vec<V3>>()
        })
        .max_by(|a, b| signed_area(a).total_cmp(&signed_area(b)));
    (largest.iter())
        .map(|ring| simplify(ring, 0.2 * grid.cell()))
        .map(|ring| ring.into_iter().map(PathVertex::Free).collect())
        .collect()
}

/// The smallest area of a ring of a band of a brush of `radius` radians.
fn min_area(radius: f64) -> f64 {
    MIN_AREA * (radius / f64::from(BAND_POINTS)).powi(2)
}

/// A point is inside at least one of the rings.
fn inside_any(rings: &[Vec<V3>], p: V3, reference: V3) -> bool {
    rings
        .iter()
        .any(|r| inside_rings(std::slice::from_ref(r), p, reference))
}

/// The outer rings of an area with the inside on the left: the rings that
/// are not holes.
fn outer_rings(rings: &[Vec<PathVertex>]) -> Rings {
    (rings.iter())
        .filter(|r| signed_area(&dirs(r)) > 0.0)
        .cloned()
        .collect()
}

/// The area inside any of the rings, with no holes. A ring inside another
/// one joins it.
fn filled(rings: &[Vec<PathVertex>], reference: V3, min_area: f64) -> Rings {
    if rings.len() < 2 {
        return rings.to_vec();
    }
    let all: Vec<Vec<V3>> = rings.iter().map(|r| dirs(r)).collect();
    let joined = overlay(rings, |p| inside_any(&all, p, reference));
    let joined: Rings = joined
        .into_iter()
        .filter(|r| signed_area(&dirs(r)).abs() > min_area)
        .collect();
    outer_rings(&joined)
}

/// The area with the band of a brush of `radius` radians joined to it, or
/// with the band cut out of it. `anchor` is in the area or near it. Add
/// fills each gap that the band closes, so a hole of the area comes only
/// from Subtract.
pub fn combine(
    area: &[Vec<PathVertex>],
    (band, radius): (&[Vec<PathVertex>], f64),
    subtract: bool,
    anchor: V3,
) -> Rings {
    if band.is_empty() {
        return area.to_vec();
    }
    if area.is_empty() {
        return if subtract { Vec::new() } else { band.to_vec() };
    }
    let (a, b): (Vec<Vec<V3>>, Vec<Vec<V3>>) = (
        area.iter().map(|r| dirs(r)).collect(),
        band.iter().map(|r| dirs(r)).collect(),
    );
    // An area does not reach the far side of the world.
    let reference = scale(anchor, -1.0);
    let min_area = min_area(radius);
    let mut paths = area.to_vec();
    paths.extend(band.iter().cloned());
    let keep = |r: &Vec<PathVertex>| signed_area(&dirs(r)).abs() > min_area;
    let inside = |p: V3| {
        (
            inside_rings(&a, p, reference),
            inside_rings(&b, p, reference),
        )
    };
    if subtract {
        let cut = overlay(&paths, |p| matches!(inside(p), (true, false)));
        return cut.into_iter().filter(keep).collect();
    }
    let joined: Rings = overlay(&paths, |p| {
        let (x, y) = inside(p);
        x || y
    })
    .into_iter()
    .filter(keep)
    .collect();
    // The holes of the area before the band stay where the band does not
    // cover them. Each other gap fills.
    let holes: Rings = (area.iter())
        .filter(|r| signed_area(&dirs(r)) < 0.0)
        .cloned()
        .collect();
    let outer = outer_rings(&joined);
    if holes.is_empty() {
        return filled(&outer, reference, min_area);
    }
    let (o, h): (Vec<Vec<V3>>, Vec<Vec<V3>>) = (
        outer.iter().map(|r| dirs(r)).collect(),
        holes.iter().map(|r| dirs(r)).collect(),
    );
    let mut paths = joined.clone();
    paths.extend(holes.iter().cloned());
    overlay(&paths, |p| {
        let (x, y) = inside(p);
        inside_any(&o, p, reference) && (x || y || !inside_any(&h, p, reference))
    })
    .into_iter()
    .filter(keep)
    .collect()
}

/// The rings of an area as directions.
pub fn ring_dirs(rings: &[Vec<PathVertex>]) -> Vec<Vec<V3>> {
    rings.iter().map(|r| dirs(r)).collect()
}

/// The points of a stroke on an area, for its band and the area with it.
pub struct Outline {
    pub points: Vec<(V3, f64)>,
    pub radius: f64,
    /// The area before the stroke.
    pub before: Rings,
    pub subtract: bool,
    pub anchor: V3,
    pub edge: Irregularity,
}

impl Outline {
    /// The band of the points, and the area with the band.
    pub fn make(&self) -> (Rings, Rings) {
        let mut band = band(&self.points, self.radius);
        if self.edge.amount > 0.0 {
            band = irregular(&band, &self.points, self.radius, self.anchor, self.edge);
        }
        let area = combine(
            &self.before,
            (&band, self.radius),
            self.subtract,
            self.anchor,
        );
        (band, area)
    }
}

/// A result of the outliner: the number of its request, the band, and the
/// area.
type Outlined = (u64, Rings, Rings);

/// Makes the band and the area of a stroke on a thread, so a frame does not
/// wait for them. One request at a time is out.
pub struct Outliner {
    jobs: Option<mpsc::Sender<(u64, Outline)>>,
    done: mpsc::Sender<Outlined>,
    results: mpsc::Receiver<Outlined>,
    /// The number of the last request, and of the last result that arrived.
    request: u64,
    arrived: u64,
}

impl Default for Outliner {
    fn default() -> Outliner {
        let (done, results) = mpsc::channel();
        Outliner {
            jobs: None,
            done,
            results,
            request: 0,
            arrived: 0,
        }
    }
}

impl Outliner {
    /// Asks for the band and the area of `outline`. With `sync`, the
    /// result is ready at the next poll.
    pub fn request(&mut self, outline: Outline, sync: bool) {
        self.request += 1;
        let id = self.request;
        if sync {
            let (band, area) = outline.make();
            let _ = self.done.send((id, band, area));
            return;
        }
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<(u64, Outline)>();
            let done = self.done.clone();
            std::thread::Builder::new()
                .name("vale-outline".to_string())
                .spawn(move || {
                    while let Ok((id, outline)) = queue.recv() {
                        let (band, area) =
                            tracing::info_span!("area.outline").in_scope(|| outline.make());
                        let _ = done.send((id, band, area));
                    }
                })
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send((id, outline));
    }

    /// The band and the area of the last request, if they arrived after
    /// the last poll.
    pub fn poll(&mut self) -> Option<(Rings, Rings)> {
        let mut out = None;
        while let Ok((id, band, area)) = self.results.try_recv() {
            if id == self.request {
                self.arrived = id;
                out = Some((band, area));
            }
        }
        out
    }

    /// True while the result of the last request has not arrived.
    pub fn pending(&self) -> bool {
        self.arrived != self.request
    }

    /// Drops the request that is out. Its result does not arrive.
    pub fn cancel(&mut self) {
        self.request += 1;
        self.arrived = self.request;
    }
}

/// Gives the calling thread a lower priority than the UI thread. The
/// threads that it starts get the same priority, so a build on all cores
/// does not slow the frames.
pub fn background() {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    // SAFETY: the call changes only the class of the calling thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0);
    }
    #[cfg(target_os = "linux")]
    // SAFETY: the call changes only the nice value of the calling thread.
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 10);
    }
}

/// True when no one needs the result of a build any more. It stays true.
pub type Stop<'a> = &'a (dyn Fn() -> bool + Sync);

/// The relief that a worker builds from a painted area.
pub trait AreaBrush: Sized + Send + Sync + 'static {
    /// The painted area with the settings of the brush.
    type Area: Clone + Send + 'static;

    /// Builds the relief of `area` on `ground`, the ground from before the
    /// first stroke. `base` is the relief of the stroke before, if the
    /// relief can grow from it. A build that `stop` ends is `None`.
    fn grow(area: Self::Area, ground: &Heightmap, base: Option<&Self>, stop: Stop) -> Option<Self>;

    /// True if the areas have the same settings.
    fn same_settings(a: &Self::Area, b: &Self::Area) -> bool;

    /// The area of `rings` with the settings of `settings`.
    fn with_rings(settings: &Self::Area, rings: &Self::Area) -> Self::Area;

    /// Lays the relief on `work` over `old`, the relief that `work` holds.
    /// With `fresh`, it lays each part. `ground` holds the ground from
    /// before the first stroke. Returns the texels that changed. A lay
    /// that `stop` ends is `None`, and `work` can then hold a part of it.
    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Self>,
        fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]>;
}

/// The number of strokes whose relief the worker keeps for an undo.
/// An undo past them builds the area again from its first stroke.
pub const KEPT_STROKES: usize = 16;

/// A stroke of the area that an undo can take back.
struct Kept<B: AreaBrush> {
    /// The last area of the stroke, or `None` for an area with no paint.
    area: Option<B::Area>,
    /// The relief of the stroke grew from nothing, after a change of the
    /// settings.
    fresh: bool,
    /// The relief after the stroke, for the last `KEPT_STROKES` strokes.
    relief: Option<Arc<B>>,
}

/// The state of the worker for one area.
struct Build<B: AreaBrush> {
    /// The ground from before the first stroke of the area.
    ground: Heightmap,
    /// The ground with the relief.
    work: Heightmap,
    /// The relief of the last stroke. Each build of a stroke grows from
    /// them, so the builds while the pen paints do not change the result.
    base: Option<Arc<B>>,
    /// The relief of the last build, which `work` holds.
    old: Option<Arc<B>>,
    /// The texels that the builds changed.
    laid: [Option<TexelRect>; FACES],
    /// The strokes of the area, and the strokes that an undo took back.
    strokes: Vec<Kept<B>>,
    redo: Vec<Kept<B>>,
    /// The number of strokes that keep their relief.
    cap: usize,
}

impl<B: AreaBrush> Build<B> {
    fn new(ground: Heightmap, cap: usize) -> Build<B> {
        Build {
            work: ground.snapshot(),
            ground,
            base: None,
            old: None,
            laid: [None; FACES],
            strokes: Vec::new(),
            redo: Vec::new(),
            cap,
        }
    }

    /// Builds the relief of `area` and lays the parts that changed. An
    /// area of `None` puts back the ground. For an undo or a redo, `area`
    /// has the settings of the brush, and the area goes back to the stroke
    /// before, or on to the next stroke. Returns the texels that changed,
    /// or `None` if `stop` ended the build. A `Step::Part` that stops
    /// leaves the state as it was. After another build that stops, the
    /// state is not usable.
    fn run(&mut self, area: Option<B::Area>, step: Step, stop: Stop) -> Option<ChainTexels> {
        match step {
            Step::Undo | Step::Redo => {
                let (from, to) = match step {
                    Step::Undo => (&mut self.strokes, &mut self.redo),
                    _ => (&mut self.redo, &mut self.strokes),
                };
                if let Some(kept) = from.pop() {
                    to.push(kept);
                }
                let target = self.target(area.as_ref(), stop)?;
                self.base = target.clone();
                return self.lay(target, false, stop);
            }
            Step::Part | Step::Last | Step::Fresh => {}
        }
        let Some(area) = area else {
            if step == Step::Last {
                self.push(None, None);
                self.base = None;
            }
            return self.lay(None, false, stop);
        };
        let fresh = step == Step::Fresh;
        let base = self.base.as_deref().filter(|_| !fresh);
        let kept = (step != Step::Part).then(|| area.clone());
        let relief = Arc::new(B::grow(area, &self.ground, base, stop)?);
        match (step, kept) {
            (Step::Last, Some(area)) => self.push(Some(area), Some(relief.clone())),
            (Step::Fresh, Some(area)) => {
                let kept = Kept {
                    area: Some(area),
                    fresh: true,
                    relief: Some(relief.clone()),
                };
                match self.strokes.last_mut() {
                    Some(last) => *last = kept,
                    None => self.strokes.push(kept),
                }
            }
            _ => {}
        }
        if step == Step::Part {
            // The lay changes a copy, so a lay that stops changes nothing.
            let work = self.work.snapshot();
            let texels = self.lay(Some(relief), fresh, stop);
            if texels.is_none() {
                self.work = work;
            }
            return texels;
        }
        let texels = self.lay(Some(relief.clone()), fresh, stop);
        self.base = Some(relief);
        texels
    }

    /// Adds the last state of a stroke. The redo strokes go, and the
    /// strokes past `cap` drop their relief.
    fn push(&mut self, area: Option<B::Area>, relief: Option<Arc<B>>) {
        self.redo.clear();
        self.strokes.push(Kept {
            area,
            fresh: false,
            relief,
        });
        let old = self.strokes.len().saturating_sub(self.cap);
        for kept in &mut self.strokes[..old] {
            kept.relief = None;
        }
    }

    /// The relief after the last stroke, with the settings of
    /// `settings`. A stroke with other settings builds again from nothing.
    /// The outer `None` is a build that `stop` ended.
    fn target(&mut self, settings: Option<&B::Area>, stop: Stop) -> Option<Option<Arc<B>>> {
        let Some(last) = self.strokes.last_mut() else {
            return Some(None);
        };
        if let (Some(area), Some(settings)) = (&last.area, settings)
            && !B::same_settings(area, settings)
        {
            let area = B::with_rings(settings, area);
            let relief = Arc::new(B::grow(area.clone(), &self.ground, None, stop)?);
            *last = Kept {
                area: Some(area),
                fresh: true,
                relief: Some(relief.clone()),
            };
            return Some(Some(relief));
        }
        self.state(self.strokes.len() - 1, stop)
    }

    /// The relief after stroke `k`. A stroke that does not keep it
    /// builds it again from the strokes before it, as it was built. The
    /// outer `None` is a build that `stop` ended.
    fn state(&self, k: usize, stop: Stop) -> Option<Option<Arc<B>>> {
        let kept = &self.strokes[k];
        if let Some(relief) = &kept.relief {
            return Some(Some(relief.clone()));
        }
        let Some(area) = kept.area.clone() else {
            return Some(None);
        };
        let base = if kept.fresh || k == 0 {
            None
        } else {
            self.state(k - 1, stop)?
        };
        let relief = B::grow(area, &self.ground, base.as_deref(), stop)?;
        Some(Some(Arc::new(relief)))
    }

    /// The ground, the ground with the relief of the last build, and that
    /// relief.
    fn lend(&self) -> Option<Lent<B>> {
        Some(Lent {
            ground: self.ground.snapshot(),
            work: self.work.snapshot(),
            relief: self.old.clone()?,
        })
    }

    /// The highest texel of `work` that differs from the ground.
    fn peak(&self) -> Option<u16> {
        (self.laid.iter().enumerate())
            .filter_map(|(face, rect)| self.work.highest_change(&self.ground, face, (*rect)?))
            .max()
    }

    /// Lays `relief`, or the ground with `None`, over the relief that
    /// `work` holds. `fresh` lays each part. Returns the texels that
    /// changed. A lay that `stop` ends is `None`, and only `work` can then
    /// hold a part of it.
    fn lay(&mut self, relief: Option<Arc<B>>, fresh: bool, stop: Stop) -> Option<ChainTexels> {
        let Some(relief) = relief else {
            let laid = std::mem::replace(&mut self.laid, [None; FACES]);
            self.old = None;
            let ground = texels_of(&self.ground, laid);
            for (face, rect, data) in &ground {
                self.work.store_rect(*face, *rect, data);
            }
            return Some(ground);
        };
        let old = self.old.as_deref();
        let rects = relief.lay(&mut self.work, old, fresh, &self.ground, stop)?;
        self.old = Some(relief);
        self.laid = joined(self.laid, rects);
        Some(texels_of(&self.work, rects))
    }
}

/// The kind of a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A build while the pen paints. It grows from the last stroke.
    Part,
    /// The last build of a stroke. Later strokes grow from it.
    Last,
    /// A build of the whole area with new settings, which grows from
    /// nothing and lays each part.
    Fresh,
    /// The area goes back to the stroke before the last one.
    Undo,
    /// The area goes on to the stroke that the last undo took back.
    Redo,
}

/// The state of the last build of an area, for work that reads it.
pub struct Lent<B> {
    /// The ground from before the first stroke of the area.
    pub ground: Heightmap,
    /// The ground with the relief.
    pub work: Heightmap,
    /// The relief of the last build.
    pub relief: Arc<B>,
}

/// A request to the worker. Each has the number of its area.
enum Job<B: AreaBrush> {
    /// The state of the last build of an area.
    Lend(u64, mpsc::Sender<Option<Lent<B>>>),
    /// A new area on this ground.
    Begin(u64, Box<Heightmap>, usize),
    /// The newest area, with the number of the request, its kind, and the
    /// value of `AreaWorker::settled` at the request.
    Build(u64, u64, Option<B::Area>, Step, u64),
}

/// A result of the worker: the number of its area, the number of its
/// request, the texels that changed, the highest level of the relief, and
/// the relief.
type Result<B> = (u64, u64, ChainTexels, Option<u16>, Option<Arc<B>>);

pub struct AreaWorker<B: AreaBrush> {
    /// A request computes its result on the thread that asks, so the result
    /// is ready at the next poll.
    sync: bool,
    /// The build of a sync request.
    build: Option<Build<B>>,
    /// The jobs of the worker. The worker starts at the first request.
    jobs: Option<mpsc::Sender<Job<B>>>,
    done: mpsc::Sender<Result<B>>,
    results: mpsc::Receiver<Result<B>>,
    /// The number of the area. The worker skips a job of an older area.
    newest: Arc<AtomicU64>,
    area: u64,
    /// The number of requests of all areas that are not a `Step::Part`. A
    /// `Step::Part` stops when it changes, as the later request does not
    /// need its result.
    settled: Arc<AtomicU64>,
    /// The number of the last request, and of the last result that arrived.
    request: u64,
    arrived: u64,
    /// The highest level of the relief of the last result that arrived.
    peak: Option<u16>,
    /// The relief of the last result that arrived.
    relief: Option<Arc<B>>,
    /// The area has a ground.
    begun: bool,
    /// The number of strokes that keep their relief.
    cap: usize,
}

impl<B: AreaBrush> AreaWorker<B> {
    pub fn new(sync: bool) -> AreaWorker<B> {
        AreaWorker::with_cap(sync, KEPT_STROKES)
    }

    /// A worker that keeps the relief of the last `cap` strokes.
    pub fn with_cap(sync: bool, cap: usize) -> AreaWorker<B> {
        let (done, results) = mpsc::channel();
        AreaWorker {
            sync,
            build: None,
            jobs: None,
            done,
            results,
            newest: Arc::new(AtomicU64::new(0)),
            area: 0,
            settled: Arc::new(AtomicU64::new(0)),
            request: 0,
            arrived: 0,
            peak: None,
            relief: None,
            begun: false,
            cap,
        }
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// True if a request computes its result on the thread that asks.
    pub fn sync(&self) -> bool {
        self.sync
    }

    /// Starts a new area on `ground`, the ground from before its first
    /// stroke. The results of the area before it do not arrive.
    pub fn begin(&mut self, ground: Heightmap) {
        self.cancel();
        self.begun = true;
        if self.sync {
            self.build = Some(Build::new(ground, self.cap));
        } else {
            self.send(Job::Begin(self.area, Box::new(ground), self.cap));
        }
    }

    /// True after `begin` until `cancel`.
    pub fn begun(&self) -> bool {
        self.begun
    }

    /// Asks for the relief of the newest area, or with
    /// `None`, for the ground back. An undo or a redo gets an area with no
    /// rings and the settings of the brush. The worker skips a `Step::Part` request
    /// when a newer one waits, and the next result holds its changes too. A
    /// request that is not a `Step::Part` also stops the `Step::Part` that
    /// the worker builds.
    pub fn request(&mut self, area: Option<B::Area>, step: Step) {
        if !self.begun {
            return;
        }
        self.request += 1;
        if self.sync {
            if let Some(build) = &mut self.build
                && let Some(texels) = build.run(area, step, &|| false)
            {
                let peak = build.peak();
                let relief = build.old.clone();
                let _ = (self.done).send((self.area, self.request, texels, peak, relief));
            }
            return;
        }
        if step != Step::Part {
            self.settled.fetch_add(1, Ordering::Relaxed);
        }
        let settled = self.settled.load(Ordering::Relaxed);
        self.send(Job::Build(self.area, self.request, area, step, settled));
    }

    fn send(&mut self, job: Job<B>) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Job<B>>();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            let settled = self.settled.clone();
            let work = move || {
                background();
                let mut build: Option<(u64, Build<B>)> = None;
                while let Ok(job) = queue.recv() {
                    let mut batch = vec![job];
                    batch.extend(queue.try_iter());
                    let count = batch.len();
                    for (k, job) in batch.into_iter().enumerate() {
                        match job {
                            Job::Begin(area, ground, cap) => {
                                let current = newest.load(Ordering::Relaxed) == area;
                                build = current.then(|| (area, Build::new(*ground, cap)));
                            }
                            Job::Lend(area, reply) => {
                                let lent = (build.as_ref())
                                    .filter(|(of, _)| *of == area)
                                    .and_then(|(_, b)| b.lend());
                                let _ = reply.send(lent);
                            }
                            // A newer request in the batch holds the
                            // changes of this one.
                            Job::Build(_, _, _, Step::Part, _) if k + 1 < count => {}
                            Job::Build(area, id, wanted, step, at) => {
                                let Some((of, b)) = &mut build else {
                                    continue;
                                };
                                let stop = || {
                                    newest.load(Ordering::Relaxed) != area
                                        || (step == Step::Part
                                            && settled.load(Ordering::Relaxed) != at)
                                };
                                if *of != area || stop() {
                                    continue;
                                }
                                let texels = tracing::info_span!("area.build", stopped = false)
                                    .in_scope(|| {
                                        let texels = b.run(wanted, step, &stop);
                                        tracing::Span::current()
                                            .record("stopped", texels.is_none());
                                        texels
                                    });
                                let Some(texels) = texels else {
                                    continue;
                                };
                                let peak = b.peak();
                                let _ = done.send((area, id, texels, peak, b.old.clone()));
                            }
                        }
                    }
                }
            };
            std::thread::Builder::new()
                .name("vale-area".to_string())
                .spawn(work)
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send(job);
    }

    /// The texels of the next result of the area that arrived after the
    /// last poll. Each result holds the changes after the result before it,
    /// so each one must go to the GPU.
    pub fn poll(&mut self) -> Option<ChainTexels> {
        while let Ok((area, id, texels, peak, relief)) = self.results.try_recv() {
            if area == self.area && self.begun {
                self.arrived = id;
                (self.peak, self.relief) = (peak, relief);
                return Some(texels);
            }
        }
        None
    }

    /// The state of the last build of the area, after the result of the
    /// last request arrived. `None` while a request waits, or with no
    /// area or no build.
    pub fn lend(&mut self) -> Option<Lent<B>> {
        if !self.begun || !self.idle() {
            return None;
        }
        if self.sync {
            return self.build.as_ref()?.lend();
        }
        let (reply, answer) = mpsc::channel();
        self.send(Job::Lend(self.area, reply));
        answer.recv().ok().flatten()
    }

    /// The highest level of the relief in the last result that arrived:
    /// the highest texel that differs from the ground from before the
    /// first stroke, or `None` if no texel differs.
    pub fn peak(&self) -> Option<u16> {
        self.peak
    }

    /// The relief of the last result that arrived. `None` with no area, or
    /// for an area with no paint.
    pub fn relief(&self) -> Option<&B> {
        self.relief.as_deref()
    }

    /// True if the result of the last request arrived.
    pub fn idle(&self) -> bool {
        self.arrived == self.request
    }

    /// Ends the area. Its results do not arrive, and the build of the
    /// worker stops.
    pub fn cancel(&mut self) {
        self.area += 1;
        self.newest.store(self.area, Ordering::Relaxed);
        (self.request, self.arrived) = (0, 0);
        (self.peak, self.relief) = (None, None);
        self.begun = false;
        self.build = None;
    }
}

#[cfg(test)]
mod tests {
    use vale_terrain::{Elevation, Mode};

    use super::*;
    use crate::globe::brush::BrushSettings;
    use crate::globe::island::Relief;
    use crate::globe::math::lonlat_to_dir;
    use crate::globe::relief_area;

    const KM: f64 = 6371.0;

    /// The points of a stroke along the equator, from `from` to `to`
    /// degrees.
    fn stroke(from: f64, to: f64) -> Vec<(V3, f64)> {
        let steps = ((to - from).abs() * 4.0).ceil() as usize;
        (0..=steps)
            .map(|k| {
                let lon = from + (to - from) * k as f64 / steps as f64;
                (lonlat_to_dir(lon, 0.0), 1.0)
            })
            .collect()
    }

    const RADIUS: f64 = 150.0 / KM;

    fn inside_area(rings: &[Vec<PathVertex>], p: V3, reference: V3) -> bool {
        inside_rings(&ring_dirs(rings), p, reference)
    }

    #[test]
    fn the_band_holds_each_point_within_the_radius() {
        let band = band(&stroke(0.0, 8.0), RADIUS);
        assert!(!band.is_empty());
        let reference = lonlat_to_dir(180.0, 0.0);
        let r = RADIUS.to_degrees();
        assert!(inside_area(&band, lonlat_to_dir(4.0, 0.9 * r), reference));
        assert!(inside_area(
            &band,
            lonlat_to_dir(8.0 + 0.9 * r, 0.0),
            reference
        ));
        assert!(!inside_area(&band, lonlat_to_dir(4.0, 1.2 * r), reference));
        // A light pen paints a narrower band.
        let light: Vec<(V3, f64)> = stroke(0.0, 8.0)
            .into_iter()
            .map(|(p, _)| (p, 0.3))
            .collect();
        let narrow = super::band(&light, RADIUS);
        assert!(!inside_area(
            &narrow,
            lonlat_to_dir(4.0, 0.6 * r),
            reference
        ));
    }

    /// The points of a scribble of straight segments that crosses itself
    /// many times, about `size` degrees wide, around `center` degrees of
    /// longitude.
    fn scribble(center: f64, size: f64) -> Vec<(V3, f64)> {
        let corners = [
            (0.0, 0.0),
            (1.0, 0.9),
            (0.1, 0.8),
            (0.9, 0.0),
            (0.5, 1.0),
            (0.2, 0.1),
            (1.0, 0.5),
            (0.0, 0.4),
            (0.8, 1.0),
            (0.6, 0.0),
            (0.0, 1.0),
        ];
        let place = |(x, y): (f64, f64)| (center + size * (x - 0.5), size * (y - 0.5));
        let mut out = Vec::new();
        for w in corners.windows(2) {
            let (a, b) = (place(w[0]), place(w[1]));
            for k in 0..12 {
                let t = f64::from(k) / 12.0;
                let (lon, lat) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                out.push((lonlat_to_dir(lon, lat), 1.0));
            }
        }
        out
    }

    #[test]
    fn a_scribble_and_a_stroke_over_it_give_one_ring_with_no_holes() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let reference = lonlat_to_dir(180.0, 0.0);
        let radius = 30.0 / KM;
        let first = scribble(0.0, 8.0);
        let band = band(&first, radius);
        assert_eq!(band.len(), 1);
        let second = scribble(1.0, 7.0);
        let mut area = combine(&[], (&band, radius), false, anchor);
        area = combine(
            &area,
            (&super::band(&second, radius), radius),
            false,
            anchor,
        );
        assert_eq!(area.len(), 1);
        assert!(area.iter().all(|r| signed_area(&dirs(r)) > 0.0));
        for &(p, _) in first.iter().chain(&second) {
            assert!(inside_area(&area, p, reference));
        }
        // A hole comes from Subtract, and it stays through a later Add.
        let cut = super::band(&[(lonlat_to_dir(0.0, 0.0), 1.0)], radius);
        let holed = combine(&area, (&cut, radius), true, anchor);
        assert_eq!(holed.len(), 2);
        assert!(!inside_area(&holed, lonlat_to_dir(0.0, 0.0), reference));
        let more = super::band(&stroke(3.0, 8.0), radius);
        let grown = combine(&holed, (&more, radius), false, anchor);
        assert!(!inside_area(&grown, lonlat_to_dir(0.0, 0.0), reference));
        assert!(inside_area(&grown, lonlat_to_dir(7.0, 0.0), reference));
    }

    #[test]
    fn add_joins_the_band_and_subtract_cuts_it_out() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let reference = lonlat_to_dir(180.0, 0.0);
        let first = combine(
            &[],
            (&band(&stroke(0.0, 6.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let more = combine(
            &first,
            (&band(&stroke(5.0, 12.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        for lon in [1.0, 6.0, 11.0] {
            assert!(
                inside_area(&more, lonlat_to_dir(lon, 0.0), reference),
                "{lon}"
            );
        }
        let cut = combine(
            &more,
            (&band(&stroke(9.0, 14.0), RADIUS), RADIUS),
            true,
            anchor,
        );
        assert!(inside_area(&cut, lonlat_to_dir(3.0, 0.0), reference));
        assert!(!inside_area(&cut, lonlat_to_dir(11.0, 0.0), reference));
        // Subtract with no area leaves no area, and a cut over the whole
        // area leaves nothing.
        assert!(
            combine(
                &[],
                (&band(&stroke(0.0, 6.0), RADIUS), RADIUS),
                true,
                anchor
            )
            .is_empty()
        );
        let all = combine(
            &first,
            (&band(&stroke(-4.0, 10.0), 2.0 * RADIUS), 2.0 * RADIUS),
            true,
            anchor,
        );
        assert!(all.is_empty());
    }

    /// The heightmaps have the same texels.
    fn same(a: &Heightmap, b: &Heightmap) -> bool {
        let n = a.face_size();
        let all = [Some(TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        }); FACES];
        texels_of(a, all) == texels_of(b, all)
    }

    #[test]
    fn a_part_that_stops_changes_neither_the_last_build_nor_the_undo() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let brush = |mode| BrushSettings {
            mode,
            ..BrushSettings::default()
        };
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let part = combine(
            &first,
            (&band(&stroke(5.0, 8.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let whole = combine(
            &first,
            (&band(&stroke(5.0, 11.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        for (mode, meters) in [
            (Mode::Mountains, 200.0),
            (Mode::Island, -3000.0),
            (Mode::Compress, 3000.0),
            (Mode::Tilt, 200.0),
        ] {
            let ground = Heightmap::new(128, Elevation::default().level(meters));
            let brush = brush(mode);
            let area = |rings: &Rings| {
                let dirs = ring_dirs(rings);
                Some(relief_area(&brush, mode, dirs, anchor, KM, 7))
            };
            let go: Stop = &|| false;
            // The builds with no part.
            let mut direct = Build::<Relief>::new(ground.snapshot(), KEPT_STROKES);
            direct.run(area(&first), Step::Last, go).unwrap();
            let before = direct.work.snapshot();
            direct.run(area(&whole), Step::Last, go).unwrap();

            // The number of times that a part asks if it must stop.
            let calls = AtomicU64::new(0);
            let mut build = Build::<Relief>::new(ground.snapshot(), KEPT_STROKES);
            build.run(area(&first), Step::Last, go).unwrap();
            let count: Stop = &|| {
                calls.fetch_add(1, Ordering::Relaxed);
                false
            };
            build.run(area(&part), Step::Part, count).unwrap();
            let calls = calls.into_inner();
            assert!(calls > 1, "{mode:?}");

            // The last call is after the lay computed its texels.
            for at in [0, calls / 2, calls - 1] {
                let mut build = Build::<Relief>::new(ground.snapshot(), KEPT_STROKES);
                let mut shown = ground.snapshot();
                let mut show = |texels: ChainTexels, build: &Build<Relief>| {
                    for (face, rect, data) in &texels {
                        shown.store_rect(*face, *rect, data);
                    }
                    assert!(same(&shown, &build.work), "{mode:?}, call {at}");
                };
                let texels = build.run(area(&first), Step::Last, go).unwrap();
                show(texels, &build);
                let asked = AtomicU64::new(0);
                let stop: Stop = &|| asked.fetch_add(1, Ordering::Relaxed) >= at;
                let stopped = build.run(area(&part), Step::Part, stop);
                assert!(stopped.is_none(), "{mode:?}, call {at}");
                let texels = build.run(area(&whole), Step::Last, go).unwrap();
                show(texels, &build);
                assert!(same(&build.work, &direct.work), "{mode:?}, call {at}");
                let texels = build.run(area(&Vec::new()), Step::Undo, go).unwrap();
                show(texels, &build);
                assert!(same(&build.work, &before), "{mode:?}, call {at}");
                let texels = build.run(area(&Vec::new()), Step::Undo, go).unwrap();
                show(texels, &build);
                assert!(same(&build.work, &ground), "{mode:?}, call {at}");
            }
        }
    }

    #[test]
    fn the_outliner_makes_the_band_and_the_area_on_its_thread() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let before = band(&stroke(0.0, 4.0), RADIUS);
        let outline = || Outline {
            points: stroke(3.0, 8.0),
            radius: RADIUS,
            before: before.clone(),
            subtract: false,
            anchor,
            edge: Irregularity::default(),
        };
        let wait = |outliner: &mut Outliner| {
            for _ in 0..1000 {
                if let Some(result) = outliner.poll() {
                    return result;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            panic!("the band did not arrive");
        };
        let mut outliner = Outliner::default();
        outliner.request(outline(), false);
        assert!(outliner.pending());
        assert_eq!(wait(&mut outliner), outline().make());
        assert!(!outliner.pending());
        // The result of a request that a cancel dropped does not arrive.
        outliner.request(outline(), false);
        outliner.cancel();
        assert!(!outliner.pending());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(outliner.poll().is_none());
        // A sync request is ready at the next poll.
        outliner.request(outline(), true);
        assert_eq!(outliner.poll(), Some(outline().make()));
    }

    /// The band of a stroke along the equator with an irregular edge.
    fn rough(from: f64, to: f64, irregularity: f64, seed: u32) -> Rings {
        let points = stroke(from, to);
        let edge = Irregularity {
            amount: irregularity,
            seed,
        };
        let smooth = band(&points, RADIUS);
        irregular(&smooth, &points, RADIUS, lonlat_to_dir(0.0, 0.0), edge)
    }

    /// The area of the rings, less their holes, in square radii.
    fn size(rings: &[Vec<PathVertex>]) -> f64 {
        let sum: f64 = rings.iter().map(|r| signed_area(&dirs(r))).sum();
        sum / (RADIUS * RADIUS)
    }

    #[test]
    fn an_irregular_band_stays_in_the_band_of_the_circle() {
        let reference = lonlat_to_dir(180.0, 0.0);
        let smooth = ring_dirs(&band(&stroke(0.0, 8.0), RADIUS));
        for seed in 0..4 {
            for irregularity in [0.1, 0.5, 1.0] {
                let rings = rough(0.0, 8.0, irregularity, seed);
                assert!(!rings.is_empty(), "{irregularity} {seed}");
                assert_eq!(rings, rough(0.0, 8.0, irregularity, seed));
                for p in ring_dirs(&rings).concat() {
                    assert!(inside_rings(&smooth, p, reference), "{irregularity} {seed}");
                }
            }
        }
    }

    #[test]
    fn an_irregular_band_is_one_piece_with_no_holes() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        for seed in 0..20 {
            let rings = rough(-6.0, 12.0, 1.0, seed);
            assert_eq!((rings.len(), outer_rings(&rings).len()), (1, 1), "{seed}");
            assert_ne!(rings, rough(-6.0, 12.0, 1.0, seed + 1));
            // Subtract takes away the same shape.
            let smooth = band(&stroke(-9.0, 15.0), RADIUS);
            let left = combine(&smooth, (&rings, RADIUS), true, anchor);
            assert!((size(&left) + size(&rings) - size(&smooth)).abs() < 0.05);
        }
    }

    #[test]
    fn a_longer_stroke_keeps_the_irregular_edge_behind_the_pen() {
        let reference = lonlat_to_dir(180.0, 0.0);
        let (short, long) = (rough(0.0, 9.0, 0.8, 2), rough(0.0, 14.0, 0.8, 2));
        let (short, long) = (ring_dirs(&short), ring_dirs(&long));
        let mut differ = 0;
        for i in 0..60 {
            for j in 0..40 {
                let p = lonlat_to_dir(-2.0 + 0.1 * f64::from(i), -2.0 + 0.1 * f64::from(j));
                let same = inside_rings(&short, p, reference) == inside_rings(&long, p, reference);
                differ += i32::from(!same);
            }
        }
        // The simple lines can differ by a part of a cell.
        assert!(differ < 12, "{differ}");
    }

    #[test]
    fn manual_time_of_an_irregular_band() {
        for (to, irregularity) in [(8.0, 0.5), (60.0, 0.5), (60.0, 1.0)] {
            let points = stroke(0.0, to);
            let outline = |irregularity: f64| Outline {
                points: points.clone(),
                radius: RADIUS,
                before: band(&stroke(-5.0, 3.0), RADIUS),
                subtract: false,
                anchor: lonlat_to_dir(0.0, 0.0),
                edge: Irregularity {
                    amount: irregularity,
                    seed: 1,
                },
            };
            for irregularity in [0.0, irregularity] {
                let start = std::time::Instant::now();
                let (_, area) = outline(irregularity).make();
                let count: usize = area.iter().map(Vec::len).sum();
                println!("{to} {irregularity}: {:?}, {count}", start.elapsed());
            }
        }
    }
}
