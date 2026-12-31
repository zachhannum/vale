//! The time that iOS gives the app after it goes to the background. The
//! app draws no frames there, so a timer runs its work.

use std::cell::{Cell, RefCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSTimer, ns_string};
use objc2_ui_kit::{UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid};

/// The seconds between two steps of the work.
const INTERVAL: f64 = 0.02;
/// No step starts with fewer seconds left, because iOS stops an app that is
/// busy at the end of its time.
const RESERVE: f64 = 8.0;

struct Ivars {
    /// Runs one step. `false`: no work is left for the background.
    step: Box<dyn Fn() -> bool>,
    task: Cell<Option<UIBackgroundTaskIdentifier>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    // SAFETY: NSObject allows subclasses, and the type has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ValeBackgroundTarget"]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(enterBackground:))]
        fn enter_background(&self, _notification: &NSNotification) {
            self.start();
        }

        #[unsafe(method(enterForeground:))]
        fn enter_foreground(&self, _notification: &NSNotification) {
            self.end();
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            let left = UIApplication::sharedApplication(self.mtm()).backgroundTimeRemaining();
            if left < RESERVE || !(self.ivars().step)() {
                self.end();
            }
        }
    }
);

impl Target {
    fn start(&self) {
        self.end();
        let this = self.retain();
        // The system calls the handler on the main thread.
        let expired = RcBlock::new(move || this.end());
        let task = UIApplication::sharedApplication(self.mtm())
            .beginBackgroundTaskWithName_expirationHandler(
                Some(ns_string!("Export")),
                Some(&expired),
            );
        // SAFETY: the constant is there on each version of iOS.
        if task == unsafe { UIBackgroundTaskInvalid } {
            return;
        }
        self.ivars().task.set(Some(task));
        // SAFETY: the target has the method `tick:`, which takes the timer.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                INTERVAL,
                self,
                sel!(tick:),
                None,
                true,
            )
        };
        self.ivars().timer.replace(Some(timer));
    }

    fn end(&self) {
        if let Some(timer) = self.ivars().timer.take() {
            timer.invalidate();
        }
        if let Some(task) = self.ivars().task.take() {
            UIApplication::sharedApplication(self.mtm()).endBackgroundTask(task);
        }
    }
}

/// Runs work for a short time in the background. The notification center
/// does not retain its observer, so the app keeps this value.
pub struct Worker {
    target: Retained<Target>,
}

impl Worker {
    /// Call it on the main thread. `step` runs again and again in the
    /// background, until it returns `false` or the time ends.
    pub fn new(step: Box<dyn Fn() -> bool>) -> Option<Worker> {
        let mtm = MainThreadMarker::new()?;
        let this = Target::alloc(mtm).set_ivars(Ivars {
            step,
            task: Cell::new(None),
            timer: RefCell::new(None),
        });
        // SAFETY: NSObject has the initializer `init`.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        let center = NSNotificationCenter::defaultCenter();
        let observer: &AnyObject = &target;
        // The name of each notification is the text of its constant.
        for (name, method) in [
            (
                ns_string!("UIApplicationDidEnterBackgroundNotification"),
                sel!(enterBackground:),
            ),
            (
                ns_string!("UIApplicationWillEnterForegroundNotification"),
                sel!(enterForeground:),
            ),
        ] {
            // SAFETY: `drop` removes the observer before it goes away, and
            // each method takes one notification.
            unsafe {
                center.addObserver_selector_name_object(observer, method, Some(name), None);
            }
        }
        Some(Worker { target })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.target.end();
        let observer: &AnyObject = &self.target;
        // SAFETY: The observer is the object that `new` added.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
    }
}
