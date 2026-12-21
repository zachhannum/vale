//! The island chain brush of the globe. A worker thread lays and erodes the
//! chain of a stroke after the pen goes up, so the brush does not wait for
//! it. The same worker erodes an island of the Island mode when it is
//! applied.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;

use vale_terrain::{
    ChannelShape, ErodeStep, Erosion, FACES, Heightmap, Island, IslandArea, IslandLine, Limits,
    Rain, TexelRect, WindowHeights, erode_island, erode_island_chain, island_chain_windows,
    island_window,
};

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

/// The work of a request. The limits are `Some` for an inverted stroke, as
/// in `inverted`.
#[derive(Clone)]
pub enum IslandWork {
    /// The line of an island chain.
    Chain(IslandLine, Option<Limits>),
    /// The area of an island to lay and erode.
    Island(Box<IslandArea>, Option<Limits>),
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

/// The texels of an inverted stroke from the texels of the plain stroke,
/// with `limits`: a texel goes down from its level in `start` by the levels
/// that it goes up in `texels`, and up by the levels that it goes down.
/// Then the limits apply. With `None`, the texels do not change.
pub(super) fn inverted(
    mut texels: ChainTexels,
    start: &Heightmap,
    limits: Option<Limits>,
) -> ChainTexels {
    let Some(limits) = limits else {
        return texels;
    };
    let mut ground = Vec::new();
    for (face, rect, data) in &mut texels {
        ground.clear();
        start.read_rect(*face, *rect, &mut ground);
        for (level, &old) in data.iter_mut().zip(&ground) {
            *level = inverted_level(*level, old, limits);
        }
    }
    texels
}

/// The level of an inverted texel, as in `inverted`, from its level `level`
/// after the plain stroke and its level `old` before it.
pub(super) fn inverted_level(level: u16, old: u16, limits: Limits) -> u16 {
    if level == old {
        return old;
    }
    let old = f64::from(old);
    let new = (2.0 * old - f64::from(level)).clamp(0.0, 65535.0);
    limits.apply(old, new) as u16
}

/// `ground` with the texels stored on it.
#[cfg(test)]
pub(super) fn with_texels(ground: &Heightmap, texels: &[ChainTexels]) -> Heightmap {
    let mut map = ground.snapshot();
    for (face, rect, data) in texels.iter().flatten() {
        map.store_rect(*face, *rect, data);
    }
    map
}

/// Asserts that each texel goes down from `ground` in `inverted` by the
/// levels that it goes up in `plain`, and the reverse, and that the plain
/// stroke changes many texels.
#[cfg(test)]
pub(super) fn assert_negative_change(ground: &Heightmap, plain: &Heightmap, inverted: &Heightmap) {
    let n = ground.face_size();
    let mut changed = 0;
    for face in 0..FACES {
        for y in 0..n as i64 {
            for x in 0..n as i64 {
                let old = i32::from(ground.get(face, x, y));
                let up = i32::from(plain.get(face, x, y)) - old;
                let down = i32::from(inverted.get(face, x, y)) - old;
                assert_eq!(down, -up, "texel {face} {x} {y}");
                changed += usize::from(up != 0);
            }
        }
    }
    assert!(changed > 20, "{changed}");
}

/// Finishes `line` on `map`, which holds the ground from before the
/// stroke, lays the chain, and erodes it. `laid` gets the texels of the
/// chain before its erosion, so the chain can show while it erodes.
/// `progress` gets the share of the line that is laid, in thousandths.
/// Returns the texels that the erosion changed. With `invert`, the line has
/// no limits, and the texels are `inverted` with these limits.
pub fn island_chain(
    mut map: Heightmap,
    mut line: IslandLine,
    invert: Option<Limits>,
    erosion: ChainErosion,
    laid: impl FnOnce(ChainTexels),
    progress: &AtomicU32,
) -> ChainTexels {
    progress.store(0, Ordering::Relaxed);
    let n = map.face_size();
    line.finish(&map);
    let start = map.snapshot();
    map.begin_stroke();
    let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        map.island_chain(&plan);
        rects = joined(rects, plan.rects);
        if plan.end <= from {
            break;
        }
        from = plan.end;
        let share = from as f64 / line.len().max(1) as f64;
        progress.store((1000.0 * share) as u32, Ordering::Relaxed);
    }
    progress.store(1000, Ordering::Relaxed);
    laid(inverted(texels_of(&map, rects), &start, invert));
    // The erosion reads the laid chain.
    let ground = map.snapshot();

    let windows = island_chain_windows(&line, n);
    let limits = line.spec().limits;
    let erode = |k: usize| -> ErodeStep {
        let mut cells = Erosion::window_alone(&WindowHeights::new(&ground, windows[k]));
        cells.set_limits(limits);
        cells.set_rain(erosion.rain);
        cells.set_channel(erosion.channel);
        let (seed, branching) = erosion.branching;
        cells.set_branching(seed, branching);
        let before = WindowHeights::new(&start, windows[k]);
        erode_island_chain(&mut cells, &before, &line, k, erosion.amount)
    };
    // The windows do not share ground, so the threads erode them at once.
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let next = AtomicUsize::new(0);
    let mut steps: Vec<(usize, ErodeStep)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(windows.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= windows.len() {
                            return done;
                        }
                        done.push((k, erode(k)));
                    }
                })
            })
            .collect();
        let steps = workers.into_iter().map(|w| w.join().unwrap_or_default());
        steps.flatten().collect()
    });
    steps.sort_by_key(|(k, _)| *k);
    let mut eroded: [Option<TexelRect>; FACES] = [None; FACES];
    for (_, step) in &steps {
        map.erode(step);
        eroded = joined(eroded, step.rects());
    }
    inverted(texels_of(&map, eroded), &start, invert)
}

/// Lays the island of `area` on `map`, which holds the ground from before
/// the first stroke of the area, and erodes it. Returns the texels that the
/// erosion changed. With `invert`, the area has no limits, and the texels
/// are `inverted` with these limits.
pub fn island_erosion(
    mut map: Heightmap,
    area: IslandArea,
    invert: Option<Limits>,
    erosion: ChainErosion,
) -> ChainTexels {
    let island = Island::new(area, &map);
    let start = map.snapshot();
    map.island(&island, None);
    let window = island_window(&island, map.face_size());
    let mut cells = Erosion::window_alone(&WindowHeights::new(&map, window));
    cells.set_limits(island.area().limits);
    cells.set_rain(erosion.rain);
    cells.set_channel(erosion.channel);
    let (seed, branching) = erosion.branching;
    cells.set_branching(seed, branching);
    let before = WindowHeights::new(&start, window);
    let step = erode_island(&mut cells, &before, &island, erosion.amount);
    map.erode(&step);
    inverted(texels_of(&map, step.rects()), &start, invert)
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
        IslandWork::Chain(line, invert) => island_chain(map, line, invert, erosion, laid, progress),
        IslandWork::Island(area, invert) => {
            progress.store(1000, Ordering::Relaxed);
            island_erosion(map, *area, invert, erosion)
        }
    }
}

/// A result of the worker: the number of its request, whether it is the
/// last result of the request, and its texels.
type Result = (u64, bool, ChainTexels);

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

    /// Asks for the island chain of `line` on `map`, inverted as in
    /// `island_chain`. The result of a request before this one does not
    /// arrive.
    pub fn request(
        &mut self,
        map: Heightmap,
        line: IslandLine,
        invert: Option<Limits>,
        erosion: ChainErosion,
    ) {
        self.ask(map, IslandWork::Chain(line, invert), erosion);
    }

    /// Asks for the erosion of the island of `area` on `map`, which holds
    /// the ground from before the island, inverted as in `island_erosion`.
    /// Only its last texels arrive. The result of a request before this one
    /// does not arrive.
    pub fn request_island(
        &mut self,
        map: Heightmap,
        area: IslandArea,
        invert: Option<Limits>,
        erosion: ChainErosion,
    ) {
        self.ask(map, IslandWork::Island(Box::new(area), invert), erosion);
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
        sync.request(ground(), line(), None, erosion());
        assert!(sync.pending());
        let a = wait(&mut sync);
        assert!(!a.0.is_empty() && !a.1.is_empty());
        assert!(!sync.pending());
        let mut worker = Islander::new(false);
        worker.request(ground(), line(), None, erosion());
        let b = wait(&mut worker);
        assert!(a == b);
    }

    #[test]
    fn an_inverted_island_chain_stroke_on_flat_ground_gives_the_negative_change() {
        // The ground has room for the chain above and below it.
        let ground = Heightmap::new(N, Elevation::default().level(0.0));
        let chain = |invert| {
            let mut laid = Vec::new();
            let progress = AtomicU32::new(0);
            let eroded = island_chain(
                ground.snapshot(),
                line(),
                invert,
                erosion(),
                |texels| laid = texels,
                &progress,
            );
            (laid, eroded)
        };
        let (plain, inverted) = (chain(None), chain(Some(Limits::default())));
        let laid = |(laid, _): &(ChainTexels, ChainTexels)| {
            with_texels(&ground, std::slice::from_ref(laid))
        };
        assert_negative_change(&ground, &laid(&plain), &laid(&inverted));
        let all =
            |(laid, eroded): (ChainTexels, ChainTexels)| with_texels(&ground, &[laid, eroded]);
        assert_negative_change(&ground, &all(plain), &all(inverted));
    }

    #[test]
    fn an_inverted_island_chain_keeps_the_floor() {
        let ground = Heightmap::new(N, Elevation::default().level(0.0));
        let floor = Elevation::default().level(-500.0);
        let limits = Limits {
            floor,
            ceiling: 65535,
        };
        let progress = AtomicU32::new(0);
        let eroded = island_chain(
            ground.snapshot(),
            line(),
            Some(limits),
            erosion(),
            |_| {},
            &progress,
        );
        let levels: Vec<u16> = eroded.into_iter().flat_map(|(_, _, data)| data).collect();
        assert!(levels.contains(&floor));
        assert!(levels.iter().all(|&level| level >= floor));
    }

    #[test]
    fn the_result_of_a_canceled_request_does_not_arrive() {
        for sync in [true, false] {
            let mut islander = Islander::new(sync);
            islander.request(ground(), line(), None, erosion());
            islander.cancel();
            assert!(!islander.pending());
            std::thread::sleep(Duration::from_millis(50));
            assert!(islander.poll().is_none());
        }
    }
}
