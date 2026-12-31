//! The folds brush of the globe. A worker thread folds, raises, and erodes
//! the ground of a stroke, so the brush does not wait for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{CoarseHeights, FoldsSpec, FoldsStroke, Heightmap, RockMap, Stamp, TexelRect};

use super::math::V3;

/// The texels of one step: the face, the rectangle, and its levels.
pub type FoldedTexels = Vec<(usize, TexelRect, Vec<u16>)>;

/// A result of the worker.
pub enum Folded {
    /// The texels that one step changed.
    Texels(FoldedTexels),
    /// The stroke has no more steps. This is its rock, or `None` with the
    /// rock layers off.
    Last(Option<RockMap>),
}

/// A message to the worker.
enum Job {
    /// The number of the stroke, its settings, and the ground from before it.
    Begin(u64, Box<FoldsSpec>, Box<(Heightmap, CoarseHeights)>),
    /// The next points of the pen.
    Push(Vec<V3>),
    /// The pen is up.
    End,
}

/// A stroke at work.
struct Work {
    id: u64,
    stroke: FoldsStroke,
    ended: bool,
}

impl Work {
    /// Does one job. `None`: no stroke is at work after it.
    fn job(work: Option<Work>, job: Job) -> Option<Work> {
        match (job, work) {
            (Job::Begin(id, spec, ground), _) => {
                let _span = tracing::info_span!("folds.begin").entered();
                let (ground, coarse) = *ground;
                let stroke = FoldsStroke::new(*spec, ground, coarse);
                let ended = false;
                Some(Work { id, stroke, ended })
            }
            (Job::Push(points), Some(mut work)) => {
                points.into_iter().for_each(|point| work.stroke.push(point));
                Some(work)
            }
            (Job::End, Some(mut work)) => {
                work.stroke.end();
                work.ended = true;
                Some(work)
            }
            (_, None) => None,
        }
    }

    /// Runs one step. `None`: the stroke waits for more points.
    fn step(&mut self) -> Option<Folded> {
        let _span = tracing::info_span!("folds.step").entered();
        match self.stroke.step_live() {
            Some(texels) => Some(Folded::Texels(texels)),
            None => self.ended.then(|| Folded::Last(self.stroke.rock())),
        }
    }
}

/// Runs the steps of each stroke until the sender is gone. The worker drops
/// a stroke that is not the `newest`.
fn run(jobs: mpsc::Receiver<Job>, done: mpsc::Sender<(u64, Folded)>, newest: Arc<AtomicU64>) {
    let mut work: Option<Work> = None;
    loop {
        // The worker sleeps only if it has no step to run.
        let mut next = match work {
            None => match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            },
            Some(_) => jobs.try_recv().ok(),
        };
        while let Some(job) = next {
            work = Work::job(work, job);
            next = jobs.try_recv().ok();
        }
        work = work.filter(|work| work.id == newest.load(Ordering::Relaxed));
        let Some(now) = &mut work else { continue };
        match now.step() {
            Some(folded) => {
                let last = matches!(folded, Folded::Last(_));
                if done.send((now.id, folded)).is_err() {
                    return;
                }
                if last {
                    work = None;
                }
            }
            None => match jobs.recv() {
                Ok(job) => work = Work::job(work, job),
                Err(_) => return,
            },
        }
    }
}

pub struct Folder {
    /// A stroke runs its steps on the thread that adds its points, so the
    /// results are ready at the next poll. A change applies from the next
    /// stroke.
    sync: bool,
    /// The stroke that began in the sync mode.
    work: Option<Work>,
    /// The path to the worker. `None`: the worker did not start yet.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Sender<(u64, Folded)>,
    results: mpsc::Receiver<(u64, Folded)>,
    /// The number of the last stroke.
    newest: Arc<AtomicU64>,
    /// The last result of the stroke did not arrive yet.
    waiting: bool,
}

impl Folder {
    pub fn new(sync: bool) -> Folder {
        let (done, results) = mpsc::channel();
        Folder {
            sync,
            work: None,
            jobs: None,
            done,
            results,
            newest: Arc::new(AtomicU64::new(0)),
            waiting: false,
        }
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    fn stroke(&self) -> u64 {
        self.newest.load(Ordering::Relaxed)
    }

    fn send(&mut self, job: Job) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, receiver) = mpsc::channel();
            let (done, newest) = (self.done.clone(), Arc::clone(&self.newest));
            std::thread::Builder::new()
                .name("vale-folds".to_string())
                .spawn(move || run(receiver, done, newest))
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send(job);
    }

    /// Runs the steps of a stroke of the sync mode that its points allow.
    fn run_sync(&mut self) {
        while let Some(work) = &mut self.work
            && let Some(folded) = work.step()
        {
            let last = matches!(folded, Folded::Last(_));
            let _ = self.done.send((work.id, folded));
            if last {
                self.work = None;
            }
        }
    }

    /// Stops the stroke. Its results do not arrive.
    pub fn cancel(&mut self) {
        self.newest.fetch_add(1, Ordering::Relaxed);
        self.waiting = false;
        self.work = None;
    }

    /// Starts a stroke on `ground`, which holds the ground from before the
    /// stroke. `coarse` is the coarse copy of that ground. The results of the
    /// stroke before it do not arrive.
    pub fn begin(&mut self, spec: FoldsSpec, ground: Heightmap, coarse: CoarseHeights) {
        self.cancel();
        self.waiting = true;
        let job = Job::Begin(self.stroke(), Box::new(spec), Box::new((ground, coarse)));
        if self.sync {
            self.work = Work::job(None, job);
        } else {
            self.send(job);
        }
    }

    fn give(&mut self, job: Job) {
        if !self.waiting {
            return;
        }
        match self.work.take() {
            Some(work) => {
                self.work = Work::job(Some(work), job);
                self.run_sync();
            }
            None => self.send(job),
        }
    }

    /// Adds the centers of the stamps to the line of the stroke.
    pub fn push(&mut self, stamps: &[Stamp]) {
        if !stamps.is_empty() {
            self.give(Job::Push(stamps.iter().map(|stamp| stamp.center).collect()));
        }
    }

    /// The pen is up. The stroke runs its last steps.
    pub fn end(&mut self) {
        self.give(Job::End);
    }

    /// The oldest result of the stroke that arrived after the last poll.
    pub fn poll(&mut self) -> Option<Folded> {
        while let Ok((stroke, folded)) = self.results.try_recv() {
            if self.waiting && stroke == self.stroke() {
                self.waiting = !matches!(folded, Folded::Last(_));
                return Some(folded);
            }
        }
        None
    }

    /// True until the last result of the stroke arrives.
    pub fn pending(&self) -> bool {
        self.waiting
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{ChannelShape, Elevation, Limits, Mode, Rain};

    use super::*;
    use crate::globe::brush::{BrushSettings, Sample, Stroke};
    use crate::globe::math::lonlat_to_dir;

    const N: usize = 512;
    const RADIUS: f64 = 0.06;

    fn spec() -> FoldsSpec {
        FoldsSpec {
            radius: RADIUS,
            intensity: 0.6,
            length: 0.7,
            skew: 0.0,
            asymmetry: 0.6,
            height_m: 900.0,
            fold_m: 600.0,
            erosion: 0.3,
            taper: vale_terrain::Taper::ROUND,
            rock: vale_terrain::RockSet::default(),
            seed: 3,
            limits: Limits::default(),
            rain: Rain::default(),
            channel: ChannelShape::default(),
        }
    }

    /// The stamps of the parts of a stroke to the east.
    fn parts(map: &Heightmap) -> Vec<Vec<Stamp>> {
        let brush = BrushSettings {
            mode: Mode::Folds,
            ..Default::default()
        };
        let mut stroke = Stroke::default();
        (0..12)
            .map(|k| {
                let sample = Sample {
                    dir: Some(lonlat_to_dir(1.5 * f64::from(k), 5.0)),
                    radius: RADIUS,
                    flow: 1.0,
                };
                let mut out = Vec::new();
                stroke.add_sample(&brush, map.face_size(), sample, |_| 0, &mut out);
                out
            })
            .collect()
    }

    /// Flat land with rock layers.
    fn land() -> Heightmap {
        let mut map = Heightmap::new(N, Elevation::default().level(300.0));
        map.set_rock_detail(Some(1));
        map
    }

    fn wait(folder: &mut Folder) -> Folded {
        for _ in 0..12_000 {
            if let Some(folded) = folder.poll() {
                return folded;
            }
            assert!(folder.pending());
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the worker gave no result");
    }

    /// The ground and the rock after the stroke.
    fn paint(folder: &mut Folder) -> Heightmap {
        let start = land();
        let coarse = CoarseHeights::new(&start);
        let mut map = start.snapshot();
        folder.begin(spec(), start, coarse);
        for stamps in parts(&map) {
            folder.push(&stamps);
        }
        folder.end();
        loop {
            match wait(folder) {
                Folded::Texels(texels) => {
                    for (face, rect, data) in texels {
                        map.store_rect(face, rect, &data);
                    }
                }
                Folded::Last(rock) => {
                    map.set_rock(rock);
                    return map;
                }
            }
        }
    }

    #[test]
    fn the_worker_gives_the_result_of_the_sync_mode() {
        let mut sync = Folder::new(true);
        let mut worker = Folder::new(false);
        let (a, b) = (paint(&mut sync), paint(&mut worker));
        assert!(!sync.pending() && !worker.pending());
        assert!(!a.rock().unwrap().is_empty());
        assert_eq!(a.rock(), b.rock());
        let base = a.base();
        let mut changed = 0;
        for face in 0..6 {
            for y in 0..N as i64 {
                for x in 0..N as i64 {
                    assert_eq!(a.get(face, x, y), b.get(face, x, y));
                    changed += usize::from(a.get(face, x, y) != base);
                }
            }
        }
        assert!(changed > 0);
    }

    #[test]
    fn a_canceled_stroke_gives_nothing_and_a_new_stroke_works() {
        for sync in [true, false] {
            let mut folder = Folder::new(sync);
            let start = land();
            folder.begin(spec(), start.snapshot(), CoarseHeights::new(&start));
            for stamps in parts(&start) {
                folder.push(&stamps);
            }
            folder.end();
            folder.cancel();
            assert!(!folder.pending());
            assert!(folder.poll().is_none());
            // A late point of the old stroke does nothing.
            folder.push(&parts(&start)[0]);
            folder.end();
            assert!(folder.poll().is_none());
            assert!(!paint(&mut folder).rock().unwrap().is_empty());
        }
    }

    #[test]
    fn a_tap_ends_with_no_texels() {
        for sync in [true, false] {
            let mut folder = Folder::new(sync);
            let start = land();
            folder.begin(spec(), start.snapshot(), CoarseHeights::new(&start));
            folder.push(&parts(&start)[0]);
            folder.end();
            assert!(matches!(wait(&mut folder), Folded::Last(Some(rock)) if rock.is_empty()));
        }
    }
}
