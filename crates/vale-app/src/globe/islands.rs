//! The island chain brush of the globe. The GPU lays the chain of a stroke
//! after the pen goes up, and a worker thread erodes it, so the brush does
//! not wait for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use vale_terrain::{
    ChannelShape, ErodeStep, Erosion, FACES, Heightmap, IslandLine, IslandPlan, Rain, TexelRect,
    WindowHeights, erode_island_chain, island_chain_windows,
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

/// A request to the worker: its number, the ground from before the stroke,
/// the texels of the laid chain, the line, the erosion, and the time of the
/// laying.
type Job = (
    u64,
    Heightmap,
    ChainTexels,
    IslandLine,
    ChainErosion,
    Duration,
);

/// The rectangle of each face that holds the rectangles of both.
fn joined(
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
fn texels_of(map: &Heightmap, rects: [Option<TexelRect>; FACES]) -> ChainTexels {
    (rects.into_iter().enumerate())
        .filter_map(|(face, rect)| {
            let rect = rect?;
            let mut data = Vec::new();
            map.read_rect(face, rect, &mut data);
            Some((face, rect, data))
        })
        .collect()
}

/// The plans of the chain of `line`, after `finish`, and the rectangle of
/// each face that holds their rectangles.
pub fn chain_plans(line: &IslandLine) -> (Vec<IslandPlan>, [Option<TexelRect>; FACES]) {
    let mut plans = Vec::new();
    let mut rects = [None; FACES];
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        rects = joined(rects, plan.rects);
        let end = plan.end;
        plans.push(plan);
        if end <= from {
            break;
        }
        from = end;
    }
    (plans, rects)
}

/// Erodes the laid chain of `line`. `start` holds the ground from before the
/// stroke, and `laid` has the texels of the laid chain. `lay` is the time of
/// the laying, for the log. Returns the texels that the erosion changed.
pub fn erode_chain(
    start: Heightmap,
    laid: ChainTexels,
    line: &IslandLine,
    erosion: ChainErosion,
    lay: Duration,
) -> ChainTexels {
    let n = start.face_size();
    let mut map = start.snapshot();
    for (face, rect, data) in &laid {
        map.store_rect(*face, *rect, data);
    }
    // The erosion reads the laid chain.
    let ground = map.snapshot();

    let windows = island_chain_windows(line, n);
    let eroding = Instant::now();
    let limits = line.spec().limits;
    let erode = |k: usize| -> ErodeStep {
        let mut cells = Erosion::window_alone(&WindowHeights::new(&ground, windows[k]));
        cells.set_limits(limits);
        cells.set_rain(erosion.rain);
        cells.set_channel(erosion.channel);
        let (seed, branching) = erosion.branching;
        cells.set_branching(seed, branching);
        let before = WindowHeights::new(&start, windows[k]);
        erode_island_chain(&mut cells, &before, line, k, erosion.amount)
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
    let erode_time = eroding.elapsed();
    steps.sort_by_key(|(k, _)| *k);
    let mut eroded: [Option<TexelRect>; FACES] = [None; FACES];
    for (_, step) in &steps {
        map.erode(step);
        eroded = joined(eroded, step.rects());
    }
    let side = windows.iter().map(|w| w.cells).max().unwrap_or(0);
    crate::log_file::write(&format!(
        "island chain: face {n}, lay on the GPU {:.0} ms, erosion {:.0} ms, {} windows, largest {side} cells, total {:.0} ms",
        lay.as_secs_f64() * 1e3,
        erode_time.as_secs_f64() * 1e3,
        windows.len(),
        (lay + eroding.elapsed()).as_secs_f64() * 1e3,
    ));
    texels_of(&map, eroded)
}

/// A result of the worker: the number of its request and its texels.
type Result = (u64, ChainTexels);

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
    /// The number of the last request.
    request: u64,
    /// The last request did not arrive yet.
    waiting: bool,
    /// With `hold_last`, `poll` keeps the texels of a request here, so a
    /// test sees the stroke before its end.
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
            request: 0,
            waiting: false,
            hold_last: false,
            last: None,
        }
    }

    /// With `hold`, `poll` does not give the texels of a request until a
    /// call with `false`.
    pub fn hold_last(&mut self, hold: bool) {
        self.hold_last = hold;
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// Asks for the erosion of the laid chain of `line`. `start` holds the
    /// ground from before the stroke, and `laid` has the texels of the laid
    /// chain. `lay` is the time of the laying. The result of a request
    /// before this one does not arrive.
    pub fn request(
        &mut self,
        start: Heightmap,
        laid: ChainTexels,
        line: IslandLine,
        erosion: ChainErosion,
        lay: Duration,
    ) {
        self.request += 1;
        self.newest.store(self.request, Ordering::Relaxed);
        self.waiting = true;
        self.last = None;
        if self.sync {
            let texels = erode_chain(start, laid, &line, erosion, lay);
            let _ = self.done.send((self.request, texels));
            return;
        }
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            let work = move || {
                while let Ok(mut job) = queue.recv() {
                    while let Ok(next) = queue.try_recv() {
                        job = next;
                    }
                    let (id, start, laid, line, erosion, lay) = job;
                    if newest.load(Ordering::Relaxed) != id {
                        continue;
                    }
                    let texels = tracing::info_span!("island_chain.erode")
                        .in_scope(|| erode_chain(start, laid, &line, erosion, lay));
                    let _ = done.send((id, texels));
                }
            };
            std::thread::Builder::new()
                .name("vale-islands".to_string())
                .spawn(work)
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send((self.request, start, laid, line, erosion, lay));
    }

    /// The texels that the erosion of the last request changed, if they
    /// arrived after the last poll.
    pub fn poll(&mut self) -> Option<ChainTexels> {
        if !self.hold_last
            && let Some(texels) = self.last.take()
        {
            self.waiting = false;
            return Some(texels);
        }
        while let Ok((id, texels)) = self.results.try_recv() {
            if id == self.request && self.waiting {
                if self.hold_last {
                    self.last = Some(texels);
                    return None;
                }
                self.waiting = false;
                return Some(texels);
            }
        }
        None
    }

    /// True until the texels of the last request arrive.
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
    use vale_terrain::{
        Elevation, ISLANDS_HEIGHT_M, ISLANDS_LAND, ISLANDS_RADIUS_KM, Islands, Limits,
    };

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    const N: usize = 128;

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(-4000.0))
    }

    /// A finished line on `ground`.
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
        line.finish(&ground());
        line
    }

    /// The texels of the chain of `line`, laid on the CPU.
    fn laid(line: &IslandLine) -> ChainTexels {
        let (plans, rects) = chain_plans(line);
        let mut map = ground();
        map.begin_stroke();
        for plan in &plans {
            map.island_chain(plan);
        }
        texels_of(&map, rects)
    }

    fn erosion() -> ChainErosion {
        ChainErosion {
            amount: 0.5,
            rain: Rain::default(),
            channel: ChannelShape::new(1.0, 5.0, 6371.0),
            branching: (7, 0.5),
        }
    }

    /// The texels of the last request.
    fn wait(islander: &mut Islander) -> ChainTexels {
        for _ in 0..4000 {
            if let Some(texels) = islander.poll() {
                return texels;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the island chain did not arrive");
    }

    fn request(islander: &mut Islander) {
        let line = line();
        let laid = laid(&line);
        assert!(!laid.is_empty());
        islander.request(ground(), laid, line, erosion(), Duration::ZERO);
    }

    #[test]
    fn the_worker_gives_the_erosion_of_a_sync_request() {
        let mut sync = Islander::new(true);
        request(&mut sync);
        assert!(sync.pending());
        let a = wait(&mut sync);
        assert!(!a.is_empty());
        assert!(!sync.pending());
        let mut worker = Islander::new(false);
        request(&mut worker);
        let b = wait(&mut worker);
        assert!(a == b);
    }

    #[test]
    fn the_result_of_a_canceled_request_does_not_arrive() {
        for sync in [true, false] {
            let mut islander = Islander::new(sync);
            request(&mut islander);
            islander.cancel();
            assert!(!islander.pending());
            std::thread::sleep(Duration::from_millis(50));
            assert!(islander.poll().is_none());
        }
    }
}
