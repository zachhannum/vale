//! Loops over the levels or the cells of the core on a pool of threads that
//! lives as long as the core. An item always has the same work, so the
//! result does not depend on the number of threads.

use std::cell::UnsafeCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

/// The spins of a thread that waits, before it sleeps.
const SPINS: u32 = 20_000;

/// A job: a closure of the thread number, without its lifetime. The
/// caller of [`Pool::run`] waits until each thread is done with it.
#[derive(Clone, Copy)]
struct Job(*const (dyn Fn(usize) + Sync));

struct Shared {
    /// The number of the job that the threads wait for.
    generation: AtomicUsize,
    job: UnsafeCell<Option<Job>>,
    /// The workers that have not finished the job.
    remaining: AtomicUsize,
    shutdown: AtomicBool,
    panicked: AtomicBool,
    busy: AtomicBool,
    lock: Mutex<()>,
    wake: Condvar,
    done: Condvar,
}

// The job cell is written by the caller before the generation moves, and
// read by the workers after, so the accesses do not overlap.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

/// Threads that wait for jobs. The thread that calls [`Pool::run`] is
/// thread 0.
pub struct Pool {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
    threads: usize,
}

impl Pool {
    pub fn new(threads: usize) -> Pool {
        let threads = threads.max(1);
        let shared = Arc::new(Shared {
            generation: AtomicUsize::new(0),
            job: UnsafeCell::new(None),
            remaining: AtomicUsize::new(0),
            shutdown: AtomicBool::new(false),
            panicked: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            lock: Mutex::new(()),
            wake: Condvar::new(),
            done: Condvar::new(),
        });
        let workers = (1..threads)
            .map(|t| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name(format!("core-{t}"))
                    .spawn(move || worker(&shared, t))
                    .expect("a thread of the core")
            })
            .collect();
        Pool {
            shared,
            workers,
            threads,
        }
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Calls `f(t)` on each thread `t`, and returns when all are done.
    pub fn run(&self, f: &(dyn Fn(usize) + Sync)) {
        if self.threads == 1 {
            f(0);
            return;
        }
        let sh = &*self.shared;
        assert!(
            !sh.busy.swap(true, Ordering::Acquire),
            "a pool runs one job at a time"
        );
        // SAFETY: this function returns only after each worker has stopped
        // using `f`.
        let job = Job(unsafe {
            std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f)
        });
        unsafe { *sh.job.get() = Some(job) };
        sh.remaining.store(self.threads - 1, Ordering::Relaxed);
        sh.generation.fetch_add(1, Ordering::SeqCst);
        drop(sh.lock.lock().unwrap());
        sh.wake.notify_all();
        let own = catch_unwind(AssertUnwindSafe(|| f(0)));
        let mut spins = 0;
        while sh.remaining.load(Ordering::Acquire) != 0 {
            if spins < SPINS {
                spins += 1;
                std::hint::spin_loop();
            } else {
                let mut guard = sh.lock.lock().unwrap();
                while sh.remaining.load(Ordering::Acquire) != 0 {
                    guard = sh.done.wait(guard).unwrap();
                }
            }
        }
        sh.busy.store(false, Ordering::Release);
        if let Err(e) = own {
            resume_unwind(e);
        }
        if sh.panicked.swap(false, Ordering::Relaxed) {
            panic!("a thread of the core panicked");
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        drop(self.shared.lock.lock().unwrap());
        self.shared.wake.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn worker(sh: &Shared, t: usize) {
    let mut seen = 0;
    loop {
        let mut spins = 0;
        while sh.generation.load(Ordering::Acquire) == seen {
            if spins < SPINS {
                spins += 1;
                std::hint::spin_loop();
            } else {
                let guard = sh.lock.lock().unwrap();
                if sh.generation.load(Ordering::SeqCst) == seen {
                    drop(sh.wake.wait(guard).unwrap());
                }
            }
        }
        seen = sh.generation.load(Ordering::Acquire);
        if sh.shutdown.load(Ordering::SeqCst) {
            return;
        }
        let job = unsafe { (*sh.job.get()).expect("a job") };
        // SAFETY: the caller of `run` keeps the closure alive until
        // `remaining` is 0.
        let f = unsafe { &*job.0 };
        if catch_unwind(AssertUnwindSafe(|| f(t))).is_err() {
            sh.panicked.store(true, Ordering::Relaxed);
        }
        if sh.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            drop(sh.lock.lock().unwrap());
            sh.done.notify_one();
        }
    }
}

/// A pointer that threads share, to parts that do not overlap.
#[derive(Clone, Copy)]
pub struct SyncSlice<T>(*mut T, usize);

unsafe impl<T: Send> Send for SyncSlice<T> {}
unsafe impl<T: Send> Sync for SyncSlice<T> {}

impl<T> SyncSlice<T> {
    pub fn new(items: &mut [T]) -> Self {
        SyncSlice(items.as_mut_ptr(), items.len())
    }

    pub fn ptr(&self) -> *mut T {
        self.0
    }

    /// The part `[from, from + len)`.
    ///
    /// # Safety
    /// No other thread uses an overlapping part at the same time.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn part(&self, from: usize, len: usize) -> &mut [T] {
        assert!(from + len <= self.1);
        unsafe { std::slice::from_raw_parts_mut(self.0.add(from), len) }
    }
}

/// The items `[0, count)` of thread `t` of `threads`, in one contiguous
/// range.
fn range(count: usize, threads: usize, t: usize) -> std::ops::Range<usize> {
    let per = count.div_ceil(threads);
    (t * per).min(count)..((t + 1) * per).min(count)
}

/// Calls `f(k, &mut extra[k], outs)` for each item `k`, where `outs` holds
/// the slice of item `k` of each array. An array `(a, stride)` is cut into
/// slices of `stride` values.
pub fn for_each<const K: usize, W: Send, F>(
    pool: &Pool,
    extra: &mut [W],
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, &mut W, [&mut [f64]; K]) + Sync,
{
    let count = extra.len();
    let extra = SyncSlice::new(extra);
    let arrays = outs.map(|(a, s)| {
        assert!(a.len() >= count * s, "an array is too short");
        (SyncSlice::new(a), s)
    });
    let threads = pool.threads();
    pool.run(&|t| {
        for k in range(count, threads, t) {
            // SAFETY: each item belongs to one thread.
            let w = unsafe { &mut extra.part(k, 1)[0] };
            let o =
                std::array::from_fn(|j| unsafe { arrays[j].0.part(k * arrays[j].1, arrays[j].1) });
            f(k, w, o);
        }
    });
}

/// Calls `f(k, &mut scratch[t], outs)` for each item `k`, with the buffer of
/// the thread `t` that has the item. There is one buffer for each thread.
pub fn for_levels_with<const K: usize, W: Send, F>(
    pool: &Pool,
    scratch: &mut [W],
    count: usize,
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, &mut W, [&mut [f64]; K]) + Sync,
{
    assert!(scratch.len() >= pool.threads());
    let scratch = SyncSlice::new(scratch);
    let arrays = outs.map(|(a, s)| {
        assert!(a.len() >= count * s, "an array is too short");
        (SyncSlice::new(a), s)
    });
    let threads = pool.threads();
    pool.run(&|t| {
        // SAFETY: each thread has its own buffer and its own items.
        let w = unsafe { &mut scratch.part(t, 1)[0] };
        for k in range(count, threads, t) {
            let o =
                std::array::from_fn(|j| unsafe { arrays[j].0.part(k * arrays[j].1, arrays[j].1) });
            f(k, w, o);
        }
    });
}

/// The same for items that have no work buffer.
pub fn for_levels<const K: usize, F>(
    pool: &Pool,
    count: usize,
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, [&mut [f64]; K]) + Sync,
{
    let arrays = outs.map(|(a, s)| {
        assert!(a.len() >= count * s, "an array is too short");
        (SyncSlice::new(a), s)
    });
    let threads = pool.threads();
    pool.run(&|t| {
        for k in range(count, threads, t) {
            // SAFETY: each item belongs to one thread.
            let o =
                std::array::from_fn(|j| unsafe { arrays[j].0.part(k * arrays[j].1, arrays[j].1) });
            f(k, o);
        }
    });
}

/// The part of one array in the cells of a chunk: `chunk[k]` is the part
/// of level `k`.
pub struct Chunk {
    base: *mut f64,
    cells: usize,
    from: usize,
    len: usize,
    levels: usize,
}

impl std::ops::Index<usize> for Chunk {
    type Output = [f64];

    fn index(&self, k: usize) -> &[f64] {
        assert!(k < self.levels);
        // SAFETY: the chunks of the threads do not overlap.
        unsafe { std::slice::from_raw_parts(self.base.add(k * self.cells + self.from), self.len) }
    }
}

impl std::ops::IndexMut<usize> for Chunk {
    fn index_mut(&mut self, k: usize) -> &mut [f64] {
        assert!(k < self.levels);
        // SAFETY: the chunks of the threads do not overlap.
        unsafe {
            std::slice::from_raw_parts_mut(self.base.add(k * self.cells + self.from), self.len)
        }
    }
}

/// Cuts the `cells` of each level of the arrays into chunks, one for each
/// thread, and calls `f(first, chunks)` for each chunk. `chunks[j][k]` is
/// the part of level `k` of array `j`. An array is `(values, levels)`.
pub fn for_chunks<const K: usize, F>(
    pool: &Pool,
    cells: usize,
    outs: [(&mut [f64], usize); K],
    f: F,
) where
    F: Fn(usize, &mut [Chunk; K]) + Sync,
{
    let arrays = outs.map(|(a, levels)| {
        assert_eq!(a.len(), levels * cells);
        (SyncSlice::new(a), levels)
    });
    let threads = pool.threads();
    pool.run(&|t| {
        let r = range(cells, threads, t);
        if r.is_empty() {
            return;
        }
        let mut chunks: [Chunk; K] = std::array::from_fn(|j| Chunk {
            base: arrays[j].0.ptr(),
            cells,
            from: r.start,
            len: r.len(),
            levels: arrays[j].1,
        });
        f(r.start, &mut chunks);
    });
}

/// Calls `f(t, &mut extra[t])` on the thread `t`, for each item.
pub fn for_threads<W: Send, F>(pool: &Pool, extra: &mut [W], f: F)
where
    F: Fn(usize, &mut W) + Sync,
{
    let count = extra.len();
    let extra = SyncSlice::new(extra);
    pool.run(&|t| {
        if t < count {
            // SAFETY: each thread has its own item.
            f(t, unsafe { &mut extra.part(t, 1)[0] });
        }
    });
}
