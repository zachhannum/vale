//! The life cycle of the app on iOS. The system can stop the app in the
//! background with no message, so the app saves when it leaves the
//! foreground.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_foundation::{NSNotification, NSNotificationCenter, ns_string};

struct Ivars {
    /// Saves each change that waits.
    save: Box<dyn Fn()>,
    /// Runs when the app is active again.
    back: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject allows subclasses, and the type has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ValeLifecycleTarget"]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(leaveForeground:))]
        fn leave_foreground(&self, _notification: &NSNotification) {
            (self.ivars().save)();
        }

        #[unsafe(method(becomeActive:))]
        fn become_active(&self, _notification: &NSNotification) {
            (self.ivars().back)();
        }
    }
);

/// The observer of the notifications of the app. The notification center
/// does not retain its observer, so the app keeps this value.
pub struct Observer {
    target: Retained<Target>,
}

impl Observer {
    /// Call it on the main thread. `save` runs when the app stops being
    /// active, and again when it goes to the background.
    pub fn new(save: Box<dyn Fn()>) -> Option<Observer> {
        Observer::with_return(save, Box::new(|| {}))
    }

    /// Call it on the main thread. `save` runs when the app stops being
    /// active, and again when it goes to the background. `back` runs when
    /// the app is active again.
    pub fn with_return(save: Box<dyn Fn()>, back: Box<dyn Fn()>) -> Option<Observer> {
        let mtm = MainThreadMarker::new()?;
        let this = Target::alloc(mtm).set_ivars(Ivars { save, back });
        // SAFETY: NSObject has the initializer `init`.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        let center = NSNotificationCenter::defaultCenter();
        let observer: &AnyObject = &target;
        // The name of each notification is the text of its constant.
        for name in [
            ns_string!("UIApplicationWillResignActiveNotification"),
            ns_string!("UIApplicationDidEnterBackgroundNotification"),
        ] {
            // SAFETY: The target has the method of the selector, and the
            // method takes one notification.
            unsafe {
                center.addObserver_selector_name_object(
                    observer,
                    sel!(leaveForeground:),
                    Some(name),
                    None,
                );
            }
        }
        // SAFETY: As above.
        unsafe {
            center.addObserver_selector_name_object(
                observer,
                sel!(becomeActive:),
                Some(ns_string!("UIApplicationDidBecomeActiveNotification")),
                None,
            );
        }
        Some(Observer { target })
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        let observer: &AnyObject = &self.target;
        // SAFETY: The observer is the object that `new` added.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
    }
}

/// Runs `work` on a thread of its own, inside a background task of the
/// system, so that iOS gives the app time to end it after the app leaves
/// the foreground. Call it on the main thread.
pub fn finish_in_background(work: Box<dyn FnOnce() + Send>) {
    let app: &AnyClass = class!(UIApplication);
    // The identifier of the task. 0 is `UIBackgroundTaskInvalid`, and the
    // task ends once, at the end of the work or at the expiry.
    let task = Arc::new(AtomicUsize::new(0));
    let end = {
        let task = task.clone();
        move || {
            let id = task.swap(0, Ordering::SeqCst);
            if id != 0 {
                // SAFETY: UIApplication has the method, and any thread can
                // call it. The identifier came from `begin`.
                unsafe {
                    let shared: Retained<AnyObject> = msg_send![app, sharedApplication];
                    let _: () = msg_send![&shared, endBackgroundTask: id];
                }
            }
        }
    };
    let expired = RcBlock::new(end.clone());
    // SAFETY: UIApplication has the method, and the handler takes no
    // arguments. The system copies the block.
    let id: usize = unsafe {
        let shared: Retained<AnyObject> = msg_send![app, sharedApplication];
        msg_send![&shared, beginBackgroundTaskWithExpirationHandler: &*expired]
    };
    task.store(id, Ordering::SeqCst);
    let failed = end.clone();
    let spawned = std::thread::Builder::new()
        .name("save".to_owned())
        .spawn(move || {
            work();
            end();
        });
    if let Err(e) = spawned {
        tracing::error!("the save thread did not start: {e}");
        failed();
    }
}
