//! The queue of the compiles in the background: the pipeline sets that the
//! view on the screen does not need, and then the stamp pipelines of the
//! brushes. A brush that the user takes goes to the front.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use vale_terrain::{Mode, StampKind};

use crate::compiles::CompileState;

/// The longest time between two checkpoints while kinds compile.
const CHECKPOINT_TIME: Duration = Duration::from_secs(5);

/// The work of the thread of a `Queue`.
pub(crate) trait Worker {
    /// Starts the compile of a pipeline set on another thread. `set_ended`
    /// tells its end.
    fn start_set(&mut self, set: usize);
    fn compile(&mut self, kind: StampKind) -> Result<(), String>;
    /// Gets the error of a kind that did not compile.
    fn failed(&mut self, kind: StampKind, error: String);
    /// A mode that the app asked for is ready, or it failed.
    fn wake(&mut self);
    fn checkpoint(&mut self);
}

#[derive(Debug, PartialEq)]
enum Step {
    Set(usize),
    Kind(StampKind),
    /// Nothing can start until a set ends or a request comes.
    Wait,
    End,
}

/// The first request of a mode.
struct Request {
    mode: Mode,
    since: Instant,
    /// The app knows the end of the compile.
    told: bool,
}

struct State {
    /// The sets that run. The next set and the kinds with no request wait
    /// for them.
    running: Vec<usize>,
    sets: VecDeque<usize>,
    ended: Vec<usize>,
    /// The kinds that the app asked for.
    first: VecDeque<StampKind>,
    rest: VecDeque<StampKind>,
    /// The kinds that ended. `false`: the kind failed.
    kinds: [Option<bool>; StampKind::ALL.len()],
    requests: Vec<Request>,
    stop: bool,
}

pub(crate) struct Queue {
    /// Kinds compile only at a request.
    only_requests: bool,
    state: Mutex<State>,
    news: Condvar,
}

impl State {
    fn next(&mut self, only_requests: bool) -> Step {
        if self.stop {
            return Step::End;
        }
        if let Some(kind) = self.first.pop_front() {
            return Step::Kind(kind);
        }
        let ended = &self.ended;
        self.running.retain(|set| !ended.contains(set));
        self.sets.retain(|set| !ended.contains(set));
        if self.running.is_empty() {
            if let Some(set) = self.sets.pop_front() {
                self.running.push(set);
                return Step::Set(set);
            }
            if self.rest.is_empty() {
                return Step::End;
            }
            if !only_requests && let Some(kind) = self.rest.pop_front() {
                return Step::Kind(kind);
            }
        }
        Step::Wait
    }

    /// The end of the compile of a mode, or `None` before it. `false`: a
    /// kind of the mode failed.
    fn mode_end(&self, mode: Mode) -> Option<bool> {
        let kinds = StampKind::of_mode(mode).iter();
        let mut ends = kinds.map(|kind| self.kinds[*kind as usize]);
        if ends.clone().any(|end| end == Some(false)) {
            return Some(false);
        }
        ends.all(|end| end.is_some()).then_some(true)
    }
}

impl Queue {
    /// `running` are the sets that run now, and `sets` the sets that the
    /// queue starts after them, one at a time. Then the kinds compile, or
    /// with `only_requests` only the kinds that the app asks for.
    pub fn new(running: &[usize], sets: &[usize], only_requests: bool) -> Queue {
        Queue {
            only_requests,
            state: Mutex::new(State {
                running: running.to_vec(),
                sets: sets.iter().copied().collect(),
                ended: Vec::new(),
                first: VecDeque::new(),
                rest: StampKind::ALL.into(),
                kinds: [None; StampKind::ALL.len()],
                requests: Vec::new(),
                stop: false,
            }),
            news: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no panic holds the lock")
    }

    /// Tells the queue that the compile of a set ended.
    pub fn set_ended(&self, set: usize) {
        self.lock().ended.push(set);
        self.news.notify_all();
    }

    /// Moves the kinds of `mode` that did not start to the front.
    pub fn request(&self, mode: Mode) {
        let mut state = self.lock();
        if state.requests.iter().all(|request| request.mode != mode) {
            let told = state.mode_end(mode).is_some();
            state.requests.push(Request {
                mode,
                since: Instant::now(),
                told,
            });
        }
        for kind in StampKind::of_mode(mode).iter().rev() {
            let waits = state.first.len() + state.rest.len();
            state.first.retain(|k| k != kind);
            state.rest.retain(|k| k != kind);
            if state.first.len() + state.rest.len() < waits {
                state.first.push_front(*kind);
            }
        }
        drop(state);
        self.news.notify_all();
    }

    pub fn state(&self, mode: Mode) -> CompileState {
        let state = self.lock();
        match state.mode_end(mode) {
            _ if state.stop => CompileState::Off,
            Some(true) => CompileState::Ready,
            Some(false) => CompileState::Failed,
            None => {
                let request = state.requests.iter().find(|request| request.mode == mode);
                CompileState::Compiling {
                    share: 0.0,
                    since: request.map_or_else(Instant::now, |request| request.since),
                }
            }
        }
    }

    /// Ends `run` after the kind that compiles now. It does not wait.
    pub fn stop(&self) {
        self.lock().stop = true;
        self.news.notify_all();
    }

    /// Keeps the end of a kind. True: a mode that the app asked for ended.
    fn kind_ended(&self, kind: StampKind, ok: bool) -> bool {
        let mut state = self.lock();
        state.kinds[kind as usize] = Some(ok);
        let mut wake = false;
        for i in 0..state.requests.len() {
            if !state.requests[i].told && state.mode_end(state.requests[i].mode).is_some() {
                state.requests[i].told = true;
                wake = true;
            }
        }
        wake
    }

    /// Runs the queue to its end on this thread.
    pub fn run(&self, worker: &mut impl Worker) {
        self.run_with(worker, CHECKPOINT_TIME);
    }

    fn run_with(&self, worker: &mut impl Worker, checkpoint_time: Duration) {
        let mut last = Instant::now();
        // A kind compiled after the last checkpoint.
        let mut dirty = false;
        loop {
            let step = {
                let mut state = self.lock();
                loop {
                    match state.next(self.only_requests) {
                        Step::Wait if !dirty => {
                            state = self.news.wait(state).expect("no panic holds the lock");
                        }
                        step => break step,
                    }
                }
            };
            match step {
                Step::Set(set) => worker.start_set(set),
                Step::Kind(kind) => {
                    let result = worker.compile(kind);
                    let ok = result.is_ok();
                    if let Err(error) = result {
                        worker.failed(kind, error);
                    }
                    if self.kind_ended(kind, ok) {
                        worker.wake();
                    }
                    dirty = true;
                }
                Step::Wait | Step::End => {}
            }
            let rests = matches!(step, Step::Wait | Step::End);
            if dirty && (rests || last.elapsed() > checkpoint_time) {
                worker.checkpoint();
                (last, dirty) = (Instant::now(), false);
            }
            if step == Step::End {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Did {
        Set(usize),
        Kind(StampKind),
        Failed(StampKind, String),
        Wake,
        Checkpoint,
    }

    /// Keeps the work, and calls `at` before each kind and after each start
    /// of a set.
    struct Log<F> {
        did: Vec<Did>,
        at: F,
        bad: Vec<StampKind>,
    }

    impl<F: FnMut(&Did)> Worker for Log<F> {
        fn start_set(&mut self, set: usize) {
            self.did.push(Did::Set(set));
            (self.at)(&Did::Set(set));
        }
        fn compile(&mut self, kind: StampKind) -> Result<(), String> {
            self.did.push(Did::Kind(kind));
            (self.at)(&Did::Kind(kind));
            match self.bad.contains(&kind) {
                true => Err("bad shader".to_string()),
                false => Ok(()),
            }
        }
        fn failed(&mut self, kind: StampKind, error: String) {
            self.did.push(Did::Failed(kind, error));
        }
        fn wake(&mut self) {
            self.did.push(Did::Wake);
        }
        fn checkpoint(&mut self) {
            self.did.push(Did::Checkpoint);
        }
    }

    fn run(queue: &Queue, bad: &[StampKind], at: impl FnMut(&Did)) -> Vec<Did> {
        let mut log = Log {
            did: Vec::new(),
            at,
            bad: bad.to_vec(),
        };
        queue.run_with(&mut log, Duration::from_secs(3600));
        log.did
    }

    fn kinds(did: &[Did]) -> Vec<StampKind> {
        let kind = |did: &Did| match did {
            Did::Kind(kind) => Some(*kind),
            _ => None,
        };
        did.iter().filter_map(kind).collect()
    }

    #[test]
    fn the_sets_come_one_at_a_time_before_the_kinds() {
        let queue = Queue::new(&[0, 1], &[3, 2, 4], false);
        // A frame started the set 2, and it ended.
        for set in [0, 1, 2] {
            queue.set_ended(set);
        }
        let did = run(&queue, &[], |did| {
            if let Did::Set(set) = did {
                queue.set_ended(*set);
            }
        });
        assert_eq!(did[..2], [Did::Set(3), Did::Set(4)]);
        assert_eq!(kinds(&did), StampKind::ALL);
        assert_eq!(did.last(), Some(&Did::Checkpoint));
        assert_eq!(did.len(), 2 + StampKind::ALL.len() + 1);
        assert_eq!(queue.state(Mode::Raise), CompileState::Ready);
    }

    #[test]
    fn a_request_moves_the_kinds_of_its_mode_to_the_front() {
        let queue = Queue::new(&[], &[], false);
        let did = run(&queue, &[], |did| {
            if *did == Did::Kind(StampKind::Lower) {
                queue.request(Mode::Scarp);
                // `Raise` is ready, so only the other kinds move.
                queue.request(Mode::Uplift);
                queue.request(Mode::Uplift);
            }
        });
        let first = [
            StampKind::Raise,
            StampKind::Lower,
            StampKind::Uplift,
            StampKind::Erode,
            StampKind::Weather,
            StampKind::Scarp,
            StampKind::Smooth,
        ];
        let kinds = kinds(&did);
        assert_eq!(kinds[..7], first);
        assert_eq!(kinds.len(), StampKind::ALL.len());
    }

    #[test]
    fn a_request_does_not_wait_for_the_sets_and_wakes_the_app() {
        let queue = Arc::new(Queue::new(&[0], &[1], false));
        let (sender, events) = mpsc::channel();
        struct Send(mpsc::Sender<Did>);
        impl Worker for Send {
            fn start_set(&mut self, set: usize) {
                self.0.send(Did::Set(set)).unwrap();
            }
            fn compile(&mut self, kind: StampKind) -> Result<(), String> {
                self.0.send(Did::Kind(kind)).unwrap();
                Ok(())
            }
            fn failed(&mut self, _: StampKind, _: String) {}
            fn wake(&mut self) {
                self.0.send(Did::Wake).unwrap();
            }
            fn checkpoint(&mut self) {
                self.0.send(Did::Checkpoint).unwrap();
            }
        }
        let thread = {
            let queue = queue.clone();
            std::thread::spawn(move || queue.run(&mut Send(sender)))
        };
        // The set 0 still runs.
        queue.request(Mode::Range);
        let mut did: Vec<_> = events.iter().take(4).collect();
        let first = [
            Did::Kind(StampKind::Range),
            Did::Kind(StampKind::Erode),
            Did::Wake,
            Did::Checkpoint,
        ];
        assert_eq!(did, first);
        assert_eq!(queue.state(Mode::Range), CompileState::Ready);
        queue.set_ended(0);
        assert_eq!(events.recv(), Ok(Did::Set(1)));
        queue.request(Mode::Warp);
        did = events.iter().take(3).collect();
        let warp = [Did::Kind(StampKind::Warp), Did::Wake, Did::Checkpoint];
        assert_eq!(did, warp);
        // A stop also ends a queue that waits.
        queue.stop();
        thread.join().unwrap();
        assert_eq!(events.recv(), Err(mpsc::RecvError));
        assert_eq!(queue.state(Mode::Range), CompileState::Off);
    }

    #[test]
    fn a_failed_kind_does_not_stop_the_queue() {
        let queue = Queue::new(&[], &[], false);
        queue.request(Mode::Margin);
        let did = run(&queue, &[StampKind::Erode], |_| {});
        let first = [
            Did::Kind(StampKind::Margin),
            Did::Kind(StampKind::Erode),
            Did::Failed(StampKind::Erode, "bad shader".to_string()),
            Did::Wake,
            Did::Kind(StampKind::Raise),
        ];
        assert_eq!(did[..5], first);
        assert_eq!(kinds(&did).len(), StampKind::ALL.len());
        assert_eq!(did.iter().filter(|did| **did == Did::Wake).count(), 1);
        assert_eq!(queue.state(Mode::Margin), CompileState::Failed);
        assert_eq!(queue.state(Mode::Erode), CompileState::Failed);
        assert_eq!(queue.state(Mode::Raise), CompileState::Ready);
    }

    #[test]
    fn a_stop_ends_the_queue_after_the_kind_that_compiles() {
        let queue = Queue::new(&[], &[], false);
        let did = run(&queue, &[], |did| {
            if *did == Did::Kind(StampKind::Lower) {
                queue.request(Mode::Paint);
                queue.stop();
            }
        });
        assert_eq!(kinds(&did), [StampKind::Raise, StampKind::Lower]);
    }

    #[test]
    fn a_queue_of_requests_compiles_no_other_kind() {
        let queue = Arc::new(Queue::new(&[0], &[], true));
        queue.set_ended(0);
        queue.request(Mode::Paint);
        let stop = queue.clone();
        let mut log = Log {
            did: Vec::new(),
            at: |_: &Did| {},
            bad: Vec::new(),
        };
        // The queue rests after the checkpoint, so the stop comes from there.
        struct Stop<'a, W>(&'a mut W, Arc<Queue>);
        impl<W: Worker> Worker for Stop<'_, W> {
            fn start_set(&mut self, set: usize) {
                self.0.start_set(set);
            }
            fn compile(&mut self, kind: StampKind) -> Result<(), String> {
                self.0.compile(kind)
            }
            fn failed(&mut self, kind: StampKind, error: String) {
                self.0.failed(kind, error);
            }
            fn wake(&mut self) {
                self.0.wake();
            }
            fn checkpoint(&mut self) {
                self.0.checkpoint();
                self.1.stop();
            }
        }
        queue.run(&mut Stop(&mut log, stop));
        let paint = [Did::Kind(StampKind::Paint), Did::Wake, Did::Checkpoint];
        assert_eq!(log.did, paint);
    }

    #[test]
    fn a_checkpoint_comes_after_each_long_compile() {
        let queue = Queue::new(&[], &[], false);
        let mut log = Log {
            did: Vec::new(),
            at: |_: &Did| std::thread::sleep(Duration::from_millis(1)),
            bad: Vec::new(),
        };
        queue.run_with(&mut log, Duration::ZERO);
        let count = log.did.iter().filter(|did| **did == Did::Checkpoint);
        assert_eq!(count.count(), StampKind::ALL.len());
    }

    #[test]
    fn the_wait_of_a_mode_starts_at_its_first_request() {
        let queue = Queue::new(&[0], &[], false);
        let since = |mode| match queue.state(mode) {
            CompileState::Compiling { since, .. } => since,
            state => panic!("{state:?}"),
        };
        queue.request(Mode::Noise);
        let first = since(Mode::Noise);
        std::thread::sleep(Duration::from_millis(2));
        queue.request(Mode::Noise);
        assert_eq!(since(Mode::Noise), first);
        assert!(since(Mode::Paint) > first);
        // The CPU applies this mode.
        assert_eq!(queue.state(Mode::Island), CompileState::Ready);
    }
}
