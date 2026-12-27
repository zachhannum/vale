//! The folds brush of the globe. A worker thread folds, raises, and erodes
//! the ground of a stroke, so the brush does not wait for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{CoarseHeights, FoldRock, FoldsSpec, FoldsStroke, Heightmap, Stamp, TexelRect};

use super::math::V3;

/// The texels of one step: the face, the rectangle, and its levels.
pub type FoldedTexels = Vec<(usize, TexelRect, Vec<u16>)>;

/// A result of the worker.
pub enum Folded {
    /// The texels that one step changed.
    Texels(FoldedTexels),
    /// The stroke has no more steps. These are its folded rock stacks, or
    /// `None` if the stacks are off.
    Last(Option<FoldRock>),
}

/// A message to the worker.
enum Job {
    /// The number of the stroke, its settings, and the ground and the rock from
    /// before it.
    Begin(u64, FoldsSpec, Box<Before>),
    /// The next points of the pen.
    Push(Vec<V3>),
    /// The pen is up.
    End,
}

/// The ground, its coarse copy, and the rock from before a stroke.
type Before = (Heightmap, CoarseHeights, Option<FoldRock>);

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
                let (ground, coarse, rock) = *ground;
                let mut stroke = FoldsStroke::new(spec, ground, coarse);
                stroke.use_stacks(rock);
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
            None => self.ended.then(|| Folded::Last(self.stroke.stacks())),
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
    /// stroke. `coarse` is the coarse copy of that ground, and `rock` has its
    /// rock stacks. The results of the stroke before it do not arrive.
    pub fn begin(
        &mut self,
        spec: FoldsSpec,
        ground: Heightmap,
        coarse: CoarseHeights,
        rock: Option<FoldRock>,
    ) {
        self.cancel();
        self.waiting = true;
        let job = Job::Begin(self.stroke(), spec, Box::new((ground, coarse, rock)));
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
            height_m: 900.0,
            fold_m: 600.0,
            erosion: 0.3,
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
        let mut map = Heightmap::new(N, Elevation::default().level(300.0));
        map.set_rock_stack(Some(1));
        map.begin_stroke_as(Mode::Folds, 7);
        let (coarse, rock) = (CoarseHeights::new(&map), map.fold_rock(7));
        folder.begin(spec(), map.snapshot(), coarse, rock);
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
                    map.set_fold_rock(rock.unwrap());
                    map.end_stroke();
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
        let base = a.base();
        let (mut changed, mut pieces) = (0, 0);
        for face in 0..6 {
            for y in 0..N as i64 {
                for x in 0..N as i64 {
                    let dir = a.texel_dir(face, x as usize, y as usize);
                    assert_eq!(a.get(face, x, y), b.get(face, x, y));
                    let rock = a.rock_stack_pieces_at(dir);
                    assert_eq!(rock, b.rock_stack_pieces_at(dir));
                    pieces = pieces.max(rock.len());
                    changed += usize::from(a.get(face, x, y) != base);
                }
            }
        }
        assert!(changed > 0 && pieces > 1);
    }

    #[test]
    fn a_canceled_stroke_gives_nothing_and_a_new_stroke_works() {
        for sync in [true, false] {
            let mut folder = Folder::new(sync);
            let start = Heightmap::new(N, Elevation::default().level(300.0));
            folder.begin(spec(), start.snapshot(), CoarseHeights::new(&start), None);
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
            assert!(paint(&mut folder).rock_stack_stats().unwrap().painted > 0);
        }
    }

    #[test]
    fn a_tap_ends_with_no_texels() {
        for sync in [true, false] {
            let mut folder = Folder::new(sync);
            let start = Heightmap::new(N, 30_000);
            folder.begin(spec(), start.snapshot(), CoarseHeights::new(&start), None);
            folder.push(&parts(&start)[0]);
            folder.end();
            assert!(matches!(wait(&mut folder), Folded::Last(None)));
        }
    }
}
