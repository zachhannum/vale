//! The island chain brush of the globe. A worker thread lays and erodes the
//! chain of a stroke after the pen goes up, so the brush does not wait for
//! it. While the pen draws, a second worker computes the parts of the chain
//! that the pen left behind. The first worker also erodes an island of the
//! Island mode when it is applied.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{
    ChainWork, ChannelShape, Erosion, FACES, Heightmap, Island, IslandArea, IslandLine, Rain,
    TexelRect, WindowHeights, erode_island, island_fine_window, island_window, refine_island,
};

use super::area::Lent;
use super::island::Relief;

/// The settings of the erosion of an island chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainErosion {
    /// The rate of the rivers, from 0 to 1.
    pub amount: f64,
    pub rain: Rain,
    pub channel: ChannelShape,
    /// The seed and the branching setting.
    pub branching: (u32, f64),
}

/// The texels of an island chain: the face, the rectangle, and its levels.
pub type ChainTexels = Vec<(usize, TexelRect, Vec<u16>)>;

/// A hash of texels, for tests that compare them with a known run.
#[cfg(test)]
pub(crate) fn texel_hash(texels: &ChainTexels) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |v: u64| {
        hash ^= v;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    for (face, rect, data) in texels {
        for v in [*face, rect.x0, rect.y0, rect.x1, rect.y1] {
            add(v as u64);
        }
        for &level in data {
            add(u64::from(level));
        }
    }
    hash
}

/// The work of a request.
#[derive(Clone)]
pub enum IslandWork {
    /// The line of an island chain, and the work that is done for it. The
    /// ground of the work takes the place of the map of the request.
    Chain(Arc<ChainWork>, IslandLine),
    /// The area of an island to lay and erode.
    Island(Box<IslandArea>),
    /// A laid island to erode: the ground from before its first stroke,
    /// and the island. The map of the request holds the laid island.
    Laid(Arc<(Heightmap, Arc<Relief>)>),
}

/// A request to the worker: its number, the ground, the work, and the
/// erosion.
type Job = (u64, Heightmap, IslandWork, ChainErosion);

/// The rectangle of each face that holds the rectangles of both.
pub(super) fn joined(
    a: [Option<TexelRect>; FACES],
    b: [Option<TexelRect>; FACES],
) -> [Option<TexelRect>; FACES] {
    let mut out = a;
    for (rect, more) in out.iter_mut().zip(b) {
        if let Some(more) = more {
            *rect = Some(match *rect {
                Some(r) => TexelRect {
                    x0: r.x0.min(more.x0),
                    y0: r.y0.min(more.y0),
                    x1: r.x1.max(more.x1),
                    y1: r.y1.max(more.y1),
                },
                None => more,
            });
        }
    }
    out
}

/// The texels of `map` in the rectangles.
pub(super) fn texels_of(map: &Heightmap, rects: [Option<TexelRect>; FACES]) -> ChainTexels {
    (rects.into_iter().enumerate())
        .filter_map(|(face, rect)| {
            let rect = rect?;
            let mut data = Vec::new();
            map.read_rect(face, rect, &mut data);
            Some((face, rect, data))
        })
        .collect()
}

/// The work of a chain on `map`, which holds the ground from before the
/// stroke.
fn chain_work(map: Heightmap, erosion: ChainErosion) -> ChainWork {
    ChainWork::new(map, erosion.amount, move |cells| {
        set_erosion(cells, erosion);
    })
}

/// Lays the chain of `line` and erodes it. `laid` gets the texels of the
/// chain before its erosion, so the chain can show while it erodes.
/// `progress` gets the share of the chain that is laid, in thousandths.
/// Returns the texels that the erosion changed.
fn island_chain(
    work: &ChainWork,
    line: &IslandLine,
    laid: impl FnOnce(ChainTexels),
    progress: &AtomicU32,
) -> ChainTexels {
    let share = |share: f64| progress.store((1000.0 * share) as u32, Ordering::Relaxed);
    let (map, eroded) = work.finish(line, share, |map, rects| laid(texels_of(map, rects)));
    texels_of(&map, eroded)
}

/// Lays the island of `area` on `map`, which holds the ground from before
/// the first stroke of the area, and erodes it. Returns the texels that the
/// erosion changed.
pub fn island_erosion(mut map: Heightmap, area: IslandArea, erosion: ChainErosion) -> ChainTexels {
    let island = Island::new(area, &map);
    let start = map.snapshot();
    map.island(&island, None);
    erode_laid_island(map, &start, &island, erosion)
}

/// Erodes the island on `map`, which holds the island laid on `start`.
/// Returns the texels that the erosion changed.
pub fn erode_laid_island(
    mut map: Heightmap,
    start: &Heightmap,
    island: &Island,
    erosion: ChainErosion,
) -> ChainTexels {
    let window = island_window(island, map.face_size());
    let limits = island.area().limits;
    let mut cells = Erosion::window_alone(&WindowHeights::new(&map, window));
    cells.set_limits(limits);
    set_erosion(&mut cells, erosion);
    let before = WindowHeights::new(start, window);
    let step = erode_island(&mut cells, &before, island, erosion.amount);
    let laid = map.snapshot();
    map.erode(&step);
    let mut eroded = step.rects();
    // The fine pass adds the valleys that are smaller than the cells.
    if let Some(window) = island_fine_window(island, map.face_size()) {
        let mut cells = Erosion::window_alone(&WindowHeights::new(&map, window));
        cells.set_limits(limits);
        set_erosion(&mut cells, erosion);
        let before = WindowHeights::new(start, window);
        let laid = WindowHeights::new(&laid, window);
        let step = refine_island(&mut cells, &before, &laid, island, erosion.amount);
        map.erode(&step);
        eroded = joined(eroded, step.rects());
    }
    texels_of(&map, eroded)
}

/// Sets the settings of the erosion of `cells`.
fn set_erosion(cells: &mut Erosion, erosion: ChainErosion) {
    cells.set_rain(erosion.rain);
    cells.set_channel(erosion.channel);
    let (seed, branching) = erosion.branching;
    cells.set_branching(seed, branching);
}

/// Does the work of a request. `laid` gets the texels of a laid chain.
fn compute(
    map: Heightmap,
    work: IslandWork,
    erosion: ChainErosion,
    laid: impl FnOnce(ChainTexels),
    progress: &AtomicU32,
) -> ChainTexels {
    match work {
        IslandWork::Chain(work, line) => island_chain(&work, &line, laid, progress),
        IslandWork::Island(area) => {
            progress.store(1000, Ordering::Relaxed);
            island_erosion(map, *area, erosion)
        }
        IslandWork::Laid(laid) => {
            progress.store(1000, Ordering::Relaxed);
            match &*laid.1 {
                Relief::Island(island) => erode_laid_island(map, &laid.0, island, erosion),
                _ => Vec::new(),
            }
        }
    }
}

/// A result of the worker: the number of its request, whether it is the
/// last result of the request, and its texels.
type Result = (u64, bool, ChainTexels);

/// The work for the stroke that the pen draws.
struct Early {
    work: Arc<ChainWork>,
    erosion: ChainErosion,
    /// Ends the early work.
    stop: Arc<AtomicBool>,
}

impl Drop for Early {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A line for the early worker: the work and its stop.
type EarlyJob = (Arc<ChainWork>, IslandLine, Arc<AtomicBool>);

/// Lets the calling thread run at a lower priority than the other threads,
/// so its work does not slow the frames. The threads that it starts get the
/// same priority.
fn background() {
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

pub struct Islander {
    /// A request computes its result on the thread that asks, so the result
    /// is ready at the next poll.
    sync: bool,
    /// The jobs of the worker. The worker starts at the first request.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Sender<Result>,
    results: mpsc::Receiver<Result>,
    /// The number of the last request. The worker skips a job of an older
    /// request.
    newest: Arc<AtomicU64>,
    /// The share of the line of the job of the worker that is laid, in
    /// thousandths.
    progress: Arc<AtomicU32>,
    /// The number of the last request.
    request: u64,
    /// The last request did not arrive yet.
    waiting: bool,
    /// With `hold_last`, `poll` keeps the last texels of a request here, so
    /// a test sees the stroke before its end.
    hold_last: bool,
    last: Option<ChainTexels>,
    early: Option<Early>,
    /// The lines of the early worker. It starts at the first line.
    early_jobs: Option<mpsc::Sender<EarlyJob>>,
}

impl Islander {
    pub fn new(sync: bool) -> Islander {
        let (done, results) = mpsc::channel();
        Islander {
            sync,
            jobs: None,
            done,
            results,
            newest: Arc::new(AtomicU64::new(0)),
            progress: Arc::new(AtomicU32::new(0)),
            request: 0,
            waiting: false,
            hold_last: false,
            last: None,
            early: None,
            early_jobs: None,
        }
    }

    /// With `hold`, `poll` does not give the last texels of a request until
    /// a call with `false`.
    pub fn hold_last(&mut self, hold: bool) {
        self.hold_last = hold;
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// Starts the early work of a stroke on `map`, which holds the ground
    /// from before the stroke. With `sync`, there is no early work.
    pub fn begin(&mut self, map: impl FnOnce() -> Heightmap, erosion: ChainErosion) {
        self.early = (!self.sync).then(|| Early {
            work: Arc::new(chain_work(map(), erosion)),
            erosion,
            stop: Arc::default(),
        });
    }

    /// Computes the parts of the chain of `line` that new points do not
    /// change, on a worker. `line` is the line of the stroke of `begin` so
    /// far.
    pub fn early(&mut self, line: &IslandLine) {
        let Some(early) = &self.early else { return };
        let jobs = self.early_jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<EarlyJob>();
            let work = move || {
                background();
                while let Ok(mut job) = queue.recv() {
                    while let Ok(next) = queue.try_recv() {
                        job = next;
                    }
                    let (work, line, stop) = job;
                    tracing::info_span!("island_chain.early")
                        .in_scope(|| work.early(&line, || stop.load(Ordering::Relaxed)));
                }
            };
            std::thread::Builder::new()
                .name("vale-islands-early".to_string())
                .spawn(work)
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send((early.work.clone(), line.clone(), early.stop.clone()));
    }

    /// Drops the early work of a stroke that did not end.
    pub fn drop_early(&mut self) {
        self.early = None;
    }

    /// Asks for the island chain of `line` on `map`. The early work of the
    /// stroke makes it faster and does not change it. The result of a request
    /// before this one does not arrive.
    pub fn request(&mut self, map: Heightmap, line: IslandLine, erosion: ChainErosion) {
        let work = (self.early.take())
            .filter(|early| early.erosion == erosion && early.work.ground().same_tiles(&map))
            .map(|early| early.work.clone())
            .unwrap_or_else(|| Arc::new(chain_work(map.snapshot(), erosion)));
        self.ask(map, IslandWork::Chain(work, line), erosion);
    }

    /// Asks for the erosion of the island of `area` on `map`, which holds
    /// the ground from before the island. Only its last texels arrive. The
    /// result of a request before this one does not arrive.
    pub fn request_island(&mut self, map: Heightmap, area: IslandArea, erosion: ChainErosion) {
        self.ask(map, IslandWork::Island(Box::new(area)), erosion);
    }

    /// Asks for the erosion of the island of the last build of a painted
    /// area, as `request_island` does with the area of that build.
    pub fn request_laid_island(&mut self, lent: Lent<Relief>, erosion: ChainErosion) {
        let laid = IslandWork::Laid(Arc::new((lent.ground, lent.relief)));
        self.ask(lent.work, laid, erosion);
    }

    fn ask(&mut self, map: Heightmap, work: IslandWork, erosion: ChainErosion) {
        self.request += 1;
        self.newest.store(self.request, Ordering::Relaxed);
        self.waiting = true;
        self.last = None;
        if self.sync {
            let (id, done) = (self.request, self.done.clone());
            let laid = |texels| {
                let _ = done.send((id, false, texels));
            };
            let texels = compute(map, work, erosion, laid, &self.progress);
            let _ = self.done.send((self.request, true, texels));
            return;
        }
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            let progress = self.progress.clone();
            let work = move || {
                while let Ok(mut job) = queue.recv() {
                    while let Ok(next) = queue.try_recv() {
                        job = next;
                    }
                    let (id, map, work, erosion) = job;
                    if newest.load(Ordering::Relaxed) != id {
                        continue;
                    }
                    let laid = |texels| {
                        let _ = done.send((id, false, texels));
                    };
                    let texels = tracing::info_span!("island_chain.compute")
                        .in_scope(|| compute(map, work, erosion, laid, &progress));
                    let _ = done.send((id, true, texels));
                }
            };
            std::thread::Builder::new()
                .name("vale-islands".to_string())
                .spawn(work)
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send((self.request, map, work, erosion));
    }

    /// The next texels of the last request that arrived after the last
    /// poll, and whether they are its last texels. The texels of the laid
    /// chain come first, and the texels that its erosion changed come last.
    pub fn poll(&mut self) -> Option<(bool, ChainTexels)> {
        if !self.hold_last
            && let Some(texels) = self.last.take()
        {
            self.waiting = false;
            return Some((true, texels));
        }
        while let Ok((id, last, texels)) = self.results.try_recv() {
            if id == self.request && self.waiting {
                if last && self.hold_last {
                    self.last = Some(texels);
                    return None;
                }
                if last {
                    self.waiting = false;
                }
                return Some((last, texels));
            }
        }
        None
    }

    /// The share of the line of the last request that is laid, from 0 to 1.
    pub fn laid_share(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// True until the last texels of the last request arrive.
    pub fn pending(&self) -> bool {
        self.waiting
    }

    /// Stops the last request. Its result does not arrive.
    pub fn cancel(&mut self) {
        self.request += 1;
        self.newest.store(self.request, Ordering::Relaxed);
        self.waiting = false;
        self.last = None;
        self.early = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{
        Elevation, ISLANDS_HEIGHT_M, ISLANDS_LAND, ISLANDS_RADIUS_KM, Islands, Limits,
    };

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    const N: usize = 128;

    fn line() -> IslandLine {
        let spec = Islands {
            radius: ISLANDS_RADIUS_KM / 6371.0 * 4.0,
            height_m: ISLANDS_HEIGHT_M,
            land: ISLANDS_LAND,
            world_km: 6371.0,
            seed: 7,
            limits: Limits::default(),
        };
        let mut line = IslandLine::new(spec, N);
        for k in 0..=40 {
            line.push(lonlat_to_dir(-20.0 + f64::from(k), 0.0), 1.0);
        }
        line
    }

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(-4000.0))
    }

    fn erosion() -> ChainErosion {
        ChainErosion {
            amount: 0.5,
            rain: Rain::default(),
            channel: ChannelShape::new(1.0, 5.0, 6371.0),
            branching: (7, 0.5),
        }
    }

    /// The laid texels and the eroded texels of the last request.
    fn wait(islander: &mut Islander) -> (ChainTexels, ChainTexels) {
        let mut laid = None;
        for _ in 0..4000 {
            match islander.poll() {
                Some((false, texels)) => laid = Some(texels),
                Some((true, texels)) => return (laid.expect("the laid chain comes first"), texels),
                None => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the island chain did not arrive");
    }

    #[test]
    fn the_worker_gives_the_chain_of_a_sync_request() {
        let mut sync = Islander::new(true);
        sync.request(ground(), line(), erosion());
        assert!(sync.pending());
        let a = wait(&mut sync);
        assert!(!a.0.is_empty() && !a.1.is_empty());
        assert!(!sync.pending());
        let mut worker = Islander::new(false);
        worker.request(ground(), line(), erosion());
        let b = wait(&mut worker);
        assert!(a == b);
    }

    /// The first `count` points of `line`.
    fn part_of_line(count: i32) -> IslandLine {
        let mut part = IslandLine::new(line().spec(), N);
        for k in 0..count {
            part.push(lonlat_to_dir(-20.0 + f64::from(k), 0.0), 1.0);
        }
        part
    }

    #[test]
    fn early_work_gives_the_chain_of_a_request_without_it() {
        let mut late = Islander::new(false);
        late.request(ground(), line(), erosion());
        let want = wait(&mut late);
        for pause in [0, 1, 200] {
            let mut islander = Islander::new(false);
            let map = ground();
            islander.begin(|| map.snapshot(), erosion());
            for count in [20, 30, 41] {
                islander.early(&part_of_line(count));
                std::thread::sleep(Duration::from_millis(pause));
            }
            islander.request(map, line(), erosion());
            assert!(wait(&mut islander) == want, "{pause}");
        }
    }

    #[test]
    fn early_work_on_other_ground_or_settings_is_dropped() {
        let mut late = Islander::new(true);
        late.request(ground(), line(), erosion());
        let want = wait(&mut late);
        let other = ChainErosion {
            amount: 0.9,
            ..erosion()
        };
        let high = Heightmap::new(N, Elevation::default().level(-1000.0));
        for (map, erosion_of) in [(ground(), other), (high, erosion())] {
            let mut islander = Islander::new(false);
            islander.begin(|| map, erosion_of);
            islander.early(&line());
            std::thread::sleep(Duration::from_millis(200));
            islander.request(ground(), line(), erosion());
            assert!(wait(&mut islander) == want);
        }
    }

    /// The texels of a chain at a radius of few texels are those of a
    /// known run, bit for bit.
    #[test]
    fn the_texels_of_a_chain_are_unchanged() {
        let progress = AtomicU32::new(0);
        let mut laid = Vec::new();
        let work = chain_work(ground(), erosion());
        let eroded = island_chain(&work, &line(), |t| laid = t, &progress);
        assert_eq!(
            [texel_hash(&laid), texel_hash(&eroded)],
            [0x70f3_e2f9_c75d_9197, 0x3a75_b7eb_9864_347f]
        );
    }

    #[test]
    fn the_result_of_a_canceled_request_does_not_arrive() {
        for sync in [true, false] {
            let mut islander = Islander::new(sync);
            islander.request(ground(), line(), erosion());
            islander.cancel();
            assert!(!islander.pending());
            std::thread::sleep(Duration::from_millis(50));
            assert!(islander.poll().is_none());
        }
    }
}
