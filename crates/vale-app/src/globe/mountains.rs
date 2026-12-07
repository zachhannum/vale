//! The Mountains brush of the globe. The pen paints the area of a mountain range, as the
//! Polygon brush paints a polygon, and a worker thread builds the mountains
//! of the newest area while the pen paints.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{FACES, Heightmap, MountainArea, Mountains, TexelRect};

use super::islands::{ChainTexels, joined, texels_of};

/// The number of strokes whose mountains the worker keeps for an undo.
/// An undo past them builds the area again from its first stroke.
pub const KEPT_STROKES: usize = 16;

/// A stroke of the area that an undo can take back.
struct Kept {
    /// The last area of the stroke, or `None` for an area with no paint.
    area: Option<MountainArea>,
    /// The mountains of the stroke grew from nothing, after a change of the
    /// settings.
    fresh: bool,
    /// The mountains after the stroke, for the last `KEPT_STROKES` strokes.
    mountains: Option<Arc<Mountains>>,
}

/// True if the areas have the same settings.
fn same_settings(a: &MountainArea, b: &MountainArea) -> bool {
    let values = |m: &MountainArea| [m.height_m, m.plateau, m.valleys, m.variance, m.world_km];
    values(a) == values(b) && (a.seed, a.limits) == (b.seed, b.limits)
}

/// The state of the worker for one area.
struct Build {
    /// The ground from before the first stroke of the area.
    ground: Heightmap,
    /// The ground with the mountains.
    work: Heightmap,
    /// The mountains of the last stroke. Each build of a stroke grows from
    /// them, so the builds while the pen paints do not change the result.
    base: Option<Arc<Mountains>>,
    /// The mountains of the last build, which `work` holds.
    old: Option<Arc<Mountains>>,
    /// The texels that the builds changed.
    laid: [Option<TexelRect>; FACES],
    /// The strokes of the area, and the strokes that an undo took back.
    strokes: Vec<Kept>,
    redo: Vec<Kept>,
    /// The number of strokes that keep their mountains.
    cap: usize,
}

impl Build {
    fn new(ground: Heightmap, cap: usize) -> Build {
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

    /// Builds the mountains of `area` and lays the parts that changed. An
    /// area of `None` puts back the ground. For an undo or a redo, `area`
    /// has the settings of the brush, and the area goes back to the stroke
    /// before, or on to the next stroke. Returns the texels that changed.
    fn run(&mut self, area: Option<MountainArea>, step: Step) -> ChainTexels {
        match step {
            Step::Undo | Step::Redo => {
                let (from, to) = match step {
                    Step::Undo => (&mut self.strokes, &mut self.redo),
                    _ => (&mut self.redo, &mut self.strokes),
                };
                if let Some(kept) = from.pop() {
                    to.push(kept);
                }
                let target = self.target(area.as_ref());
                self.base = target.clone();
                return self.lay(target, false);
            }
            Step::Part | Step::Last | Step::Fresh => {}
        }
        let Some(area) = area else {
            if step == Step::Last {
                self.push(None, None);
                self.base = None;
            }
            return self.lay(None, false);
        };
        let fresh = step == Step::Fresh;
        let base = self.base.as_deref().filter(|_| !fresh);
        let kept = (step != Step::Part).then(|| area.clone());
        let mountains = Arc::new(Mountains::grow(area, &self.ground, base));
        match (step, kept) {
            (Step::Last, Some(area)) => self.push(Some(area), Some(mountains.clone())),
            (Step::Fresh, Some(area)) => {
                let kept = Kept {
                    area: Some(area),
                    fresh: true,
                    mountains: Some(mountains.clone()),
                };
                match self.strokes.last_mut() {
                    Some(last) => *last = kept,
                    None => self.strokes.push(kept),
                }
            }
            _ => {}
        }
        let texels = self.lay(Some(mountains.clone()), fresh);
        if step != Step::Part {
            self.base = Some(mountains);
        }
        texels
    }

    /// Adds the last state of a stroke. The redo strokes go, and the
    /// strokes past `cap` drop their mountains.
    fn push(&mut self, area: Option<MountainArea>, mountains: Option<Arc<Mountains>>) {
        self.redo.clear();
        self.strokes.push(Kept {
            area,
            fresh: false,
            mountains,
        });
        let old = self.strokes.len().saturating_sub(self.cap);
        for kept in &mut self.strokes[..old] {
            kept.mountains = None;
        }
    }

    /// The mountains after the last stroke, with the settings of
    /// `settings`. A stroke with other settings builds again from nothing.
    fn target(&mut self, settings: Option<&MountainArea>) -> Option<Arc<Mountains>> {
        let last = self.strokes.last_mut()?;
        if let (Some(area), Some(settings)) = (&last.area, settings)
            && !same_settings(area, settings)
        {
            let area = MountainArea {
                rings: area.rings.clone(),
                anchor: area.anchor,
                ..settings.clone()
            };
            let mountains = Arc::new(Mountains::grow(area.clone(), &self.ground, None));
            *last = Kept {
                area: Some(area),
                fresh: true,
                mountains: Some(mountains.clone()),
            };
            return Some(mountains);
        }
        self.state(self.strokes.len() - 1)
    }

    /// The mountains after stroke `k`. A stroke that does not keep them
    /// builds them again from the strokes before it, as they were built.
    fn state(&self, k: usize) -> Option<Arc<Mountains>> {
        let kept = &self.strokes[k];
        if let Some(mountains) = &kept.mountains {
            return Some(mountains.clone());
        }
        let area = kept.area.clone()?;
        let base = if kept.fresh || k == 0 {
            None
        } else {
            self.state(k - 1)
        };
        Some(Arc::new(Mountains::grow(
            area,
            &self.ground,
            base.as_deref(),
        )))
    }

    /// Lays `mountains`, or the ground with `None`, over the mountains that
    /// `work` holds. `fresh` lays each part.
    /// Returns the texels that changed.
    fn lay(&mut self, mountains: Option<Arc<Mountains>>, fresh: bool) -> ChainTexels {
        let Some(mountains) = mountains else {
            let laid = std::mem::replace(&mut self.laid, [None; FACES]);
            self.old = None;
            let ground = texels_of(&self.ground, laid);
            for (face, rect, data) in &ground {
                self.work.store_rect(*face, *rect, data);
            }
            return ground;
        };
        let old = self.old.as_deref().filter(|_| !fresh);
        let changes = mountains.changes(old);
        let mut rects = self
            .work
            .mountain_changes_over(&mountains, &changes, &self.ground);
        // A fresh build lays each part of the old mountains too.
        if fresh && let Some(old) = &self.old {
            let more =
                self.work
                    .mountain_changes_over(&mountains, &old.changes(None), &self.ground);
            rects = joined(rects, more);
        }
        self.old = Some(mountains);
        self.laid = joined(self.laid, rects);
        texels_of(&self.work, rects)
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

/// A request to the worker. Each has the number of its area.
enum Job {
    /// A new area on this ground.
    Begin(u64, Box<Heightmap>, usize),
    /// The newest area, with the number of the request, and its kind.
    Build(u64, u64, Option<MountainArea>, Step),
}

/// A result of the worker: the number of its area, the number of its
/// request, and the texels that changed.
type Result = (u64, u64, ChainTexels);

pub struct Mountaineer {
    /// A request computes its result on the thread that asks, so the result
    /// is ready at the next poll.
    sync: bool,
    /// The build of a sync request.
    build: Option<Build>,
    /// The jobs of the worker. The worker starts at the first request.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Sender<Result>,
    results: mpsc::Receiver<Result>,
    /// The number of the area. The worker skips a job of an older area.
    newest: Arc<AtomicU64>,
    area: u64,
    /// The number of the last request, and of the last result that arrived.
    request: u64,
    arrived: u64,
    /// The area has a ground.
    begun: bool,
    /// The number of strokes that keep their mountains.
    cap: usize,
}

impl Mountaineer {
    pub fn new(sync: bool) -> Mountaineer {
        Mountaineer::with_cap(sync, KEPT_STROKES)
    }

    /// A worker that keeps the mountains of the last `cap` strokes.
    pub fn with_cap(sync: bool, cap: usize) -> Mountaineer {
        let (done, results) = mpsc::channel();
        Mountaineer {
            sync,
            build: None,
            jobs: None,
            done,
            results,
            newest: Arc::new(AtomicU64::new(0)),
            area: 0,
            request: 0,
            arrived: 0,
            begun: false,
            cap,
        }
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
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

    /// Asks for the mountains of the newest area, or with
    /// `None`, for the ground back. An undo or a redo gets an area with no
    /// rings and the settings of the brush. The worker skips a `Step::Part` request
    /// when a newer one waits, and the next result holds its changes too.
    pub fn request(&mut self, area: Option<MountainArea>, step: Step) {
        if !self.begun {
            return;
        }
        self.request += 1;
        if self.sync {
            if let Some(build) = &mut self.build {
                let texels = build.run(area, step);
                let _ = self.done.send((self.area, self.request, texels));
            }
            return;
        }
        self.send(Job::Build(self.area, self.request, area, step));
    }

    fn send(&mut self, job: Job) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            let work = move || {
                let mut build: Option<(u64, Build)> = None;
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
                            // A newer request in the batch holds the
                            // changes of this one.
                            Job::Build(_, _, _, Step::Part) if k + 1 < count => {}
                            Job::Build(area, id, wanted, step) => {
                                let Some((of, b)) = &mut build else {
                                    continue;
                                };
                                if *of != area || newest.load(Ordering::Relaxed) != area {
                                    continue;
                                }
                                let texels = tracing::info_span!("range.build")
                                    .in_scope(|| b.run(wanted, step));
                                let _ = done.send((area, id, texels));
                            }
                        }
                    }
                }
            };
            std::thread::Builder::new()
                .name("vale-range".to_string())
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
        while let Ok((area, id, texels)) = self.results.try_recv() {
            if area == self.area && self.begun {
                self.arrived = id;
                return Some(texels);
            }
        }
        None
    }

    /// True if the result of the last request arrived.
    pub fn idle(&self) -> bool {
        self.arrived == self.request
    }

    /// Ends the area. Its results do not arrive.
    pub fn cancel(&mut self) {
        self.area += 1;
        self.newest.store(self.area, Ordering::Relaxed);
        (self.request, self.arrived) = (0, 0);
        self.begun = false;
        self.build = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{Elevation, Limits, MOUNTAINS_HEIGHT_M};

    use super::*;
    use crate::globe::area::{band, combine, ring_dirs};
    use crate::globe::math::{V3, lonlat_to_dir};
    use crate::globe::snap::PathVertex;

    const N: usize = 128;
    const KM: f64 = 6371.0;

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(200.0))
    }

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

    fn area(rings: &[Vec<PathVertex>]) -> MountainArea {
        MountainArea {
            rings: ring_dirs(rings),
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: MOUNTAINS_HEIGHT_M,
            world_km: KM,
            seed: 7,
            limits: Limits::default(),
            plateau: 0.0,
            valleys: 0.3,
            variance: 0.5,
        }
    }

    fn wait(mountaineer: &mut Mountaineer) -> Vec<ChainTexels> {
        let mut out = Vec::new();
        for _ in 0..4000 {
            while let Some(texels) = mountaineer.poll() {
                out.push(texels);
            }
            if mountaineer.idle() {
                return out;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the mountains did not arrive");
    }

    /// The heightmap after the texels.
    fn after(results: &[ChainTexels]) -> Heightmap {
        let mut map = ground();
        for (face, rect, data) in results.iter().flatten() {
            map.store_rect(*face, *rect, data);
        }
        map
    }

    fn same(a: &Heightmap, b: &Heightmap) -> bool {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: N,
            y1: N,
        };
        (0..FACES).all(|face| {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            a.read_rect(face, all, &mut x);
            b.read_rect(face, all, &mut y);
            x == y
        })
    }

    #[test]
    fn the_builds_of_a_stroke_give_the_texels_of_one_build_of_its_last_area() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let early = band(&stroke(0.0, 3.0), RADIUS);
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        let mut direct = ground();
        let mountains = Mountains::new(area(&rings), &ground());
        let changes = mountains.changes(None);
        direct.mountain_changes_over(&mountains, &changes, &ground());
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            mountaineer.request(Some(area(&early)), Step::Part);
            mountaineer.request(Some(area(&rings)), Step::Last);
            assert!(sync || !mountaineer.idle());
            let results = wait(&mut mountaineer);
            assert!(!results.is_empty());
            assert!(same(&after(&results), &direct), "sync {sync}");
        }
        // A later stroke grows from the last area of the stroke before it.
        let more = combine(
            &rings,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let grown = Mountains::grow(area(&more), &ground(), Some(&mountains));
        let changes = grown.changes(Some(&mountains));
        direct.mountain_changes_over(&grown, &changes, &ground());
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut results = Vec::new();
        for (rings, step) in [
            (&rings, Step::Last),
            (&early, Step::Part),
            (&more, Step::Last),
        ] {
            mountaineer.request(Some(area(rings)), step);
            results.extend(wait(&mut mountaineer));
        }
        assert!(same(&after(&results), &direct));
    }

    #[test]
    fn a_fresh_build_gives_the_texels_of_one_build_with_the_new_settings() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let more = combine(
            &first,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let higher = |rings: &[Vec<PathVertex>]| MountainArea {
            height_m: 5000.0,
            plateau: 0.5,
            ..area(rings)
        };
        let mut direct = ground();
        let mountains = Mountains::new(higher(&more), &ground());
        direct.mountain_changes_over(&mountains, &mountains.changes(None), &ground());
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            let mut results = Vec::new();
            for rings in [&first, &more] {
                mountaineer.request(Some(area(rings)), Step::Last);
                results.extend(wait(&mut mountaineer));
            }
            mountaineer.request(Some(higher(&more)), Step::Fresh);
            results.extend(wait(&mut mountaineer));
            assert!(same(&after(&results), &direct), "sync {sync}");
        }
    }

    /// Stores the texels of each result of the worker in `map`.
    fn store(mountaineer: &mut Mountaineer, map: &mut Heightmap) {
        for (face, rect, data) in wait(mountaineer).iter().flatten() {
            map.store_rect(*face, *rect, data);
        }
    }

    #[test]
    fn undo_and_redo_give_the_texels_of_the_strokes_before() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let mut rings = band(&stroke(0.0, 4.0), RADIUS);
        let mut areas = vec![rings.clone()];
        for (from, to) in [(3.0, 7.0), (6.0, 10.0)] {
            rings = combine(
                &rings,
                (&band(&stroke(from, to), RADIUS), RADIUS),
                false,
                anchor,
            );
            areas.push(rings.clone());
        }
        let settings = area(&[]);
        // A cap of 1 builds the strokes before the last one again.
        for (sync, cap) in [(true, KEPT_STROKES), (true, 1), (false, 1)] {
            let mut mountaineer = Mountaineer::with_cap(sync, cap);
            mountaineer.begin(ground());
            let mut map = ground();
            let mut states = vec![ground()];
            for rings in &areas {
                mountaineer.request(Some(area(rings)), Step::Part);
                mountaineer.request(Some(area(rings)), Step::Last);
                store(&mut mountaineer, &mut map);
                states.push(map.snapshot());
            }
            for k in (0..3).rev() {
                mountaineer.request(Some(settings.clone()), Step::Undo);
                store(&mut mountaineer, &mut map);
                assert!(same(&map, &states[k]), "undo to {k}, cap {cap}");
            }
            for (k, state) in states.iter().enumerate().skip(1) {
                mountaineer.request(Some(settings.clone()), Step::Redo);
                store(&mut mountaineer, &mut map);
                assert!(same(&map, state), "redo to {k}, cap {cap}");
            }
            // A new stroke after an undo drops the redo.
            mountaineer.request(Some(settings.clone()), Step::Undo);
            store(&mut mountaineer, &mut map);
            mountaineer.request(Some(area(&areas[2])), Step::Last);
            store(&mut mountaineer, &mut map);
            assert!(same(&map, &states[3]));
            mountaineer.request(Some(settings.clone()), Step::Redo);
            store(&mut mountaineer, &mut map);
            assert!(same(&map, &states[3]));
        }
    }

    #[test]
    fn an_undo_after_a_change_of_the_settings_builds_the_stroke_before_with_them() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let first = band(&stroke(0.0, 4.0), RADIUS);
        let more = combine(
            &first,
            (&band(&stroke(3.0, 7.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let higher = |rings: &[Vec<PathVertex>]| MountainArea {
            height_m: 5000.0,
            ..area(rings)
        };
        let mut direct = ground();
        let mountains = Mountains::new(higher(&first), &ground());
        direct.mountain_changes_over(&mountains, &mountains.changes(None), &ground());
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut map = ground();
        for rings in [&first, &more] {
            mountaineer.request(Some(area(rings)), Step::Last);
            store(&mut mountaineer, &mut map);
        }
        mountaineer.request(Some(higher(&more)), Step::Fresh);
        store(&mut mountaineer, &mut map);
        mountaineer.request(Some(higher(&[])), Step::Undo);
        store(&mut mountaineer, &mut map);
        assert!(same(&map, &direct));
    }

    #[test]
    fn a_sync_worker_and_a_thread_give_equal_steps() {
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let anchor = lonlat_to_dir(0.0, 0.0);
        let more = combine(
            &first,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let mut maps = Vec::new();
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            let mut results = Vec::new();
            for rings in [&first, &more] {
                mountaineer.request(Some(area(rings)), Step::Last);
                results.extend(wait(&mut mountaineer));
            }
            // An empty area puts back the ground.
            let laid = after(&results);
            mountaineer.request(None, Step::Last);
            results.extend(wait(&mut mountaineer));
            assert!(same(&after(&results), &ground()));
            maps.push(laid);
        }
        assert!(same(&maps[0], &maps[1]));
        assert!(!same(&maps[0], &ground()));
    }

    #[test]
    fn the_result_of_a_canceled_area_does_not_arrive() {
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            mountaineer.request(Some(area(&rings)), Step::Last);
            mountaineer.cancel();
            assert!(mountaineer.idle() && !mountaineer.begun());
            std::thread::sleep(Duration::from_millis(50));
            assert!(mountaineer.poll().is_none());
            // A request with no area does nothing.
            mountaineer.request(Some(area(&rings)), Step::Last);
            assert!(mountaineer.idle());
        }
    }
}
