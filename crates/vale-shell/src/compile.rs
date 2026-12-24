//! Shader compiles on worker threads. A Metal pipeline compile can take
//! seconds on the first start of a new build, and iOS ends an app whose
//! main thread does not answer, so no frame waits for one.
//!
//! OpenGL has one context for all threads. A compile holds it, and wgpu
//! panics on a thread that waits for it too long. Thus the thread that needs
//! a pipeline of OpenGL compiles it.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use eframe::egui_wgpu::wgpu;

/// The count of the compiles that run.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// The messages of the workers that panicked, for example at a shader that
/// the device does not take.
static FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What the app does for the compiles.
pub struct Hooks {
    /// Writes one line to the log.
    pub log: fn(&str),
    /// Runs on the thread of a compile, after a group of pipelines ends.
    pub checkpoint: fn(),
}

static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// Sets the hooks. The first call wins.
pub fn install(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

fn log(text: &str) {
    if let Some(hooks) = HOOKS.get() {
        (hooks.log)(text);
    }
}

/// Tells the app that a group of pipelines ended.
pub fn checkpoint() {
    if let Some(hooks) = HOOKS.get() {
        (hooks.checkpoint)();
    }
}

/// The pipeline cache and its device. A pipeline of another device cannot
/// use it.
static CACHE: Mutex<Option<(wgpu::Device, wgpu::PipelineCache)>> = Mutex::new(None);

/// Makes `render_pipeline` use `cache` for the pipelines of `device`.
pub fn set_cache(device: &wgpu::Device, cache: wgpu::PipelineCache) {
    *CACHE.lock().expect("no panic holds the lock") = Some((device.clone(), cache));
}

fn cache_of(device: &wgpu::Device) -> Option<wgpu::PipelineCache> {
    let cache = CACHE.lock().expect("no panic holds the lock");
    let (owner, cache) = cache.as_ref()?;
    (owner == device).then(|| cache.clone())
}

/// Writes the time of a compile to the log when it drops, also in a panic.
struct Timer<'a> {
    label: &'a str,
    start: Instant,
}

impl Drop for Timer<'_> {
    fn drop(&mut self) {
        let (label, ms) = (self.label, self.start.elapsed().as_millis());
        if std::thread::panicking() {
            log(&format!("compile {label}: failed after {ms} ms"));
        } else {
            log(&format!("compile {label}: {ms} ms"));
        }
    }
}

/// Runs `f`, and writes `label` and the time of `f` to the log.
pub fn timed<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let _timer = Timer {
        label,
        start: Instant::now(),
    };
    f()
}

/// Adds the message of a failed compile to `failures`.
pub fn note_failure(text: String) {
    let mut failures = FAILURES.lock().expect("no panic holds the lock");
    failures.push(text);
}

/// The messages of the failed compiles, oldest first.
pub fn failures() -> Vec<String> {
    FAILURES.lock().expect("no panic holds the lock").clone()
}

/// The text of a panic.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        return (*text).to_string();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    "a panic with no text".to_string()
}

/// True: `Compiled::get` waits for the worker. Only offscreen renders set
/// it, so that each of their frames draws all passes.
static WAIT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The count of the render pipelines that this thread created.
    static CREATED: Cell<u64> = const { Cell::new(0) };
}

/// Makes each frame wait for the compiles that it needs. Only offscreen
/// renders call it.
pub fn wait_in_frames() {
    WAIT.store(true, Ordering::Relaxed);
}

/// True after `wait_in_frames`.
pub fn waits() -> bool {
    WAIT.load(Ordering::Relaxed)
}

/// True while a worker of a `Compiled` runs.
pub fn compiling() -> bool {
    RUNNING.load(Ordering::Relaxed) > 0
}

/// The count of the render pipelines that the calling thread created with
/// `render_pipeline`.
pub fn pipelines_on_this_thread() -> u64 {
    CREATED.with(Cell::get)
}

/// Creates a render pipeline with the pipeline cache of the device. It
/// writes the time to the log, and counts the pipeline for the calling
/// thread.
pub fn render_pipeline(
    device: &wgpu::Device,
    descriptor: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    CREATED.with(|count| count.set(count.get() + 1));
    let cache = cache_of(device);
    let mut descriptor = descriptor.clone();
    descriptor.cache = descriptor.cache.or(cache.as_ref());
    timed(descriptor.label.unwrap_or("pipeline"), || {
        device.create_render_pipeline(&descriptor)
    })
}

/// True if a compile for `device` can run on a worker thread.
pub fn on_worker(device: &wgpu::Device) -> bool {
    device.adapter_info().backend != wgpu::Backend::Gl
}

type Make<T> = Box<dyn FnOnce() -> T + Send>;

/// A value that a worker thread makes, such as a set of pipelines. The
/// worker starts at the first `get`, or at once with `start`. On OpenGL, the
/// thread that starts the worker makes the value.
pub struct Compiled<T>(Arc<Shared<T>>);

struct Shared<T> {
    /// `None`: the worker panicked.
    cell: OnceLock<Option<T>>,
    work: Mutex<Work<T>>,
    /// True: the value comes from a worker thread.
    worker: bool,
}

struct Work<T> {
    /// `None`: the worker started.
    make: Option<Make<T>>,
    /// `compiling` counts the worker.
    counted: bool,
    /// The calls of `on_end` that wait for the end of the worker.
    ends: Vec<Box<dyn FnOnce() + Send>>,
}

impl<T: Send + Sync + 'static> Compiled<T> {
    /// A value that the worker makes when a view first needs it.
    pub fn lazy(device: &wgpu::Device, make: impl FnOnce() -> T + Send + 'static) -> Compiled<T> {
        Compiled::with(on_worker(device), make)
    }

    fn with(worker: bool, make: impl FnOnce() -> T + Send + 'static) -> Compiled<T> {
        Compiled(Arc::new(Shared {
            cell: OnceLock::new(),
            work: Mutex::new(Work {
                make: Some(Box::new(make)),
                counted: false,
                ends: Vec::new(),
            }),
            worker,
        }))
    }

    /// A value that the worker starts to make now.
    pub fn start(device: &wgpu::Device, make: impl FnOnce() -> T + Send + 'static) -> Compiled<T> {
        let compiled = Compiled::lazy(device, make);
        compiled.begin();
        compiled
    }

    /// Starts the worker for a frame that needs the value. `compiling`
    /// counts the worker, also if `prepare` started it.
    pub fn begin(&self) {
        self.spawn(true);
    }

    /// Starts the worker before a frame needs the value. `compiling` does
    /// not count it until a frame needs it.
    pub fn prepare(&self) {
        self.spawn(false);
    }

    fn spawn(&self, counted: bool) {
        if self.done() {
            return;
        }
        let mut work = self.0.work.lock().expect("no panic holds the lock");
        // The worker can end before the lock.
        if self.done() {
            return;
        }
        if counted && !work.counted {
            work.counted = true;
            RUNNING.fetch_add(1, Ordering::Relaxed);
        }
        let Some(make) = work.make.take() else {
            return;
        };
        drop(work);
        let shared = self.0.clone();
        let run = move || {
            let value = match catch_unwind(AssertUnwindSafe(make)) {
                Ok(value) => Some(value),
                Err(payload) => {
                    note_failure(panic_text(payload.as_ref()));
                    None
                }
            };
            let _ = shared.cell.set(value);
            let (counted, ends) = {
                let mut work = shared.work.lock().expect("no panic holds the lock");
                (work.counted, std::mem::take(&mut work.ends))
            };
            if counted {
                RUNNING.fetch_sub(1, Ordering::Relaxed);
            }
            for end in ends {
                end();
            }
            checkpoint();
        };
        if !self.0.worker {
            run();
            return;
        }
        std::thread::Builder::new()
            .name("vale-compile".to_string())
            .spawn(run)
            .expect("the system can start a thread");
    }

    /// Runs `end` after the worker ends, with a value or with a panic. It
    /// runs on the thread of the worker, or here if the worker ended.
    pub fn on_end(&self, end: impl FnOnce() + Send + 'static) {
        let mut work = self.0.work.lock().expect("no panic holds the lock");
        if self.done() {
            drop(work);
            end();
        } else {
            work.ends.push(Box::new(end));
        }
    }

    /// The value, or `None` while the worker makes it. It starts the
    /// worker. It waits only after `wait_in_frames`.
    pub fn get(&self) -> Option<&T> {
        if waits() {
            return self.wait();
        }
        self.begin();
        self.0.cell.get()?.as_ref()
    }

    /// The value. It starts the worker and waits for it.
    pub fn wait(&self) -> Option<&T> {
        self.begin();
        self.0.cell.wait().as_ref()
    }

    /// True when the worker ended, with a value or with a panic.
    pub fn done(&self) -> bool {
        self.0.cell.get().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_makes_the_value() {
        let here = std::thread::current().id();
        let compiled = Compiled::with(true, || std::thread::current().id());
        assert!(!compiled.done());
        assert_ne!(compiled.wait(), Some(&here));
        assert!(compiled.done());
    }

    #[test]
    fn a_prepared_worker_counts_when_a_frame_needs_its_value() {
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let compiled = Compiled::with(true, move || gate.recv());
        let counted = |c: &Compiled<_>| c.0.work.lock().unwrap().counted;
        compiled.prepare();
        assert!(!counted(&compiled));
        assert!(compiled.get().is_none());
        assert!(counted(&compiled) && compiling());
        go.send(()).unwrap();
        assert_eq!(compiled.wait(), Some(&Ok(())));
    }

    #[test]
    fn on_end_runs_after_the_value_and_after_a_panic() {
        for fails in [false, true] {
            let (go, gate) = std::sync::mpsc::channel::<()>();
            let (sender, ended) = std::sync::mpsc::channel();
            let compiled = Compiled::with(true, move || {
                gate.recv().unwrap();
                assert!(!fails, "no compile");
            });
            compiled.begin();
            for _ in 0..2 {
                let sender = sender.clone();
                compiled.on_end(move || sender.send(()).unwrap());
            }
            assert!(ended.try_recv().is_err());
            go.send(()).unwrap();
            ended.recv().unwrap();
            ended.recv().unwrap();
            assert!(compiled.done());
            compiled.on_end(move || sender.send(()).unwrap());
            assert_eq!(ended.try_recv(), Ok(()));
        }
    }

    #[test]
    fn the_caller_makes_the_value_without_a_worker() {
        let here = std::thread::current().id();
        let compiled = Compiled::with(false, || std::thread::current().id());
        assert_eq!(compiled.get(), Some(&here));
    }

    #[test]
    fn a_panic_of_the_worker_gives_no_value() {
        let compiled: Compiled<u32> = Compiled::with(true, || panic!("no compile"));
        assert_eq!(compiled.wait(), None);
        assert!(compiled.done());
    }

    #[test]
    fn a_panic_of_the_worker_keeps_its_message() {
        let compiled: Compiled<u32> = Compiled::with(true, || panic!("no compile of {}", "globe"));
        assert_eq!(compiled.wait(), None);
        assert!(failures().iter().any(|f| f == "no compile of globe"));
    }

    #[test]
    fn the_log_has_the_label_and_the_time_of_each_compile_and_each_failure() {
        static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
        install(Hooks {
            log: |line| LINES.lock().unwrap().push(line.to_string()),
            checkpoint: || {},
        });
        assert_eq!(timed("good group", || 7), 7);
        let failed = catch_unwind(|| timed("bad group", || panic!("bad shader")));
        assert!(failed.is_err());
        let lines = LINES.lock().unwrap();
        let has = |start: &str| {
            lines
                .iter()
                .any(|line| line.starts_with(start) && line.ends_with(" ms"))
        };
        assert!(has("compile good group: "), "{lines:?}");
        assert!(has("compile bad group: failed after "), "{lines:?}");
    }
}
