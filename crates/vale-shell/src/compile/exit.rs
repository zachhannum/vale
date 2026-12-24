//! The end of the process while workers compile. A driver can crash if the
//! process ends during one of its compiles, so the exit waits for them.

use std::cell::Cell;
use std::sync::{Condvar, Mutex, Once};

thread_local! {
    /// This thread runs `Gate::run`.
    static WORKS: Cell<bool> = const { Cell::new(false) };
}

#[derive(Default)]
struct State {
    /// The count of the workers.
    active: usize,
    ends: bool,
}

/// The workers of the process. After `end`, each of them stops at its next
/// `Gate::step`.
pub(super) struct Gate {
    state: Mutex<State>,
    news: Condvar,
}

impl Gate {
    const fn new() -> Gate {
        Gate {
            state: Mutex::new(State {
                active: 0,
                ends: false,
            }),
            news: Condvar::new(),
        }
    }

    /// Runs `work`, which calls `step` before and after each compile. After
    /// `end`, it does not return.
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> T {
        /// Ends the work, also in a panic.
        struct Work<'a>(&'a Gate);
        impl Drop for Work<'_> {
            fn drop(&mut self) {
                self.0.leave();
            }
        }
        {
            let mut state = self.state.lock().expect("no panic holds the lock");
            if state.ends {
                drop(state);
                rest();
            }
            state.active += 1;
        }
        WORKS.set(true);
        let _work = Work(self);
        work()
    }

    fn leave(&self) {
        WORKS.set(false);
        self.state.lock().expect("no panic holds the lock").active -= 1;
        self.news.notify_all();
    }

    /// After `end`, a worker stops here until the process ends.
    pub fn step(&self) {
        if WORKS.get() && self.state.lock().expect("no panic holds the lock").ends {
            self.leave();
            rest();
        }
    }

    /// Waits until each worker stops. A worker ends the compile that runs,
    /// and does not start one more.
    pub fn end(&self) {
        let mut state = self.state.lock().expect("no panic holds the lock");
        state.ends = true;
        // A worker that ends the process does not wait for itself.
        let own = usize::from(WORKS.get());
        while state.active > own {
            state = self.news.wait(state).expect("no panic holds the lock");
        }
    }
}

fn rest() -> ! {
    loop {
        std::thread::park();
    }
}

pub(super) static GATE: Gate = Gate::new();

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
}

extern "C" fn on_exit() {
    GATE.end();
}

/// Makes the exit of the process wait for the workers. The device must be
/// open: the functions of `atexit` run last to first, so this one runs before
/// those of the driver. iOS and Android end the process with no call of
/// `atexit`, or give it little time, so the exit does not wait there.
pub(super) fn wait_at_exit() {
    static ONCE: Once = Once::new();
    if cfg!(not(any(target_os = "ios", target_os = "android"))) {
        // SAFETY: `on_exit` is a function with no arguments that never unwinds.
        ONCE.call_once(|| unsafe {
            atexit(on_exit);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_end_waits_for_the_compile_that_runs_and_no_other_starts() {
        let gate = Arc::new(Gate::new());
        let compiles = Arc::new(AtomicUsize::new(0));
        let (started, starts) = channel();
        let (go, gone) = channel::<()>();
        let (own, count) = (gate.clone(), compiles.clone());
        std::thread::spawn(move || {
            own.run(|| {
                for _ in 0..3 {
                    own.step();
                    started.send(()).unwrap();
                    gone.recv().unwrap();
                    count.fetch_add(1, Ordering::SeqCst);
                    own.step();
                }
            });
        });
        starts.recv().unwrap();
        let (done, ended) = channel();
        let own = gate.clone();
        std::thread::spawn(move || {
            own.end();
            done.send(()).unwrap();
        });
        assert!(ended.recv_timeout(Duration::from_millis(50)).is_err());
        go.send(()).unwrap();
        ended.recv().unwrap();
        assert_eq!(compiles.load(Ordering::SeqCst), 1);
        assert!(starts.try_recv().is_err());
    }

    #[test]
    fn the_end_does_not_wait_with_no_worker_or_after_a_panic() {
        let gate = Arc::new(Gate::new());
        gate.run(|| {});
        let own = gate.clone();
        let failed = std::thread::spawn(move || own.run(|| panic!("no compile")));
        assert!(failed.join().is_err());
        gate.end();
    }
}
