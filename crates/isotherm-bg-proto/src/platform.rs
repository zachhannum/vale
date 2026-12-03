//! The calls to the system: the state of the device, the background tasks
//! of iOS, the local notifications, and the activity of macOS.

use std::path::PathBuf;

use crate::workload::Job;

/// The state of the app and of the device.
pub struct Status {
    /// "active", "inactive", "background", or "locked".
    pub app: &'static str,
    /// "unplugged", "charging", "full", or "unknown".
    pub battery: &'static str,
    /// From 0 to 1, or -1 if unknown.
    pub battery_level: f32,
    /// "nominal", "fair", "serious", "critical", or "unknown".
    pub thermal: &'static str,
    pub low_power: bool,
}

/// What the system offers for a continued processing task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Continued {
    /// The OS has no continued processing task.
    Missing,
    /// The OS has the task. `gpu` tells whether it offers the GPU to it.
    Available { gpu: bool },
}

#[cfg(target_os = "ios")]
pub use ios::*;

#[cfg(not(target_os = "ios"))]
pub use other::*;

#[cfg(not(target_os = "ios"))]
mod other {
    use super::*;

    pub fn documents() -> PathBuf {
        let dir = PathBuf::from("target/bg-proto");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    pub fn status() -> Status {
        #[cfg(target_vendor = "apple")]
        let (thermal, low_power) = super::apple::thermal_and_low_power();
        #[cfg(not(target_vendor = "apple"))]
        let (thermal, low_power) = ("unknown", false);
        Status {
            app: "active",
            battery: "unknown",
            battery_level: -1.0,
            thermal,
            low_power,
        }
    }

    pub fn start() {}

    pub fn continued() -> Continued {
        Continued::Missing
    }

    pub fn submit_continued(_job: Job, _gpu: bool) -> Result<u64, String> {
        Err("Only iOS and iPadOS have this task.".to_owned())
    }

    pub fn schedule_processing(_job: Job) -> Result<(), String> {
        Err("Only iOS and iPadOS have this task.".to_owned())
    }

    pub fn request_notifications() {}

    pub fn notify(title: &str, body: &str) {
        println!("{title}: {body}");
    }
}

/// The calls that iOS and macOS share.
#[cfg(target_vendor = "apple")]
mod apple {
    use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

    pub fn thermal_and_low_power() -> (&'static str, bool) {
        let info = NSProcessInfo::processInfo();
        let thermal = match info.thermalState() {
            NSProcessInfoThermalState::Nominal => "nominal",
            NSProcessInfoThermalState::Fair => "fair",
            NSProcessInfoThermalState::Serious => "serious",
            NSProcessInfoThermalState::Critical => "critical",
            _ => "unknown",
        };
        (thermal, info.isLowPowerModeEnabled())
    }
}

/// On macOS, an activity tells the system not to slow the app down while
/// its window is hidden (App Nap).
#[cfg(target_os = "macos")]
pub mod activity {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};

    /// An activity that lasts while the value lives.
    pub struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    impl Activity {
        pub fn begin() -> Activity {
            let info = NSProcessInfo::processInfo();
            Activity(info.beginActivityWithOptions_reason(
                NSActivityOptions::UserInitiated,
                ns_string!("A run of the climate model"),
            ))
        }
    }

    impl Drop for Activity {
        fn drop(&mut self) {
            // SAFETY: The token came from `beginActivityWithOptions:reason:`.
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
        }
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use std::ptr::NonNull;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

    use block2::{Block, RcBlock};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSString, ns_string};

    use super::*;
    use crate::log::{self, Row};
    use crate::runner;
    use crate::workload::{Engine, Outcome};

    /// The prefix of the identifiers of the continued processing tasks.
    /// `BGTaskSchedulerPermittedIdentifiers` lists it with a wildcard.
    const CONTINUED: &str = "dev.vale.isotherm-bg-proto.run.";
    /// The identifier of the processing task.
    const PROCESSING: &str = "dev.vale.isotherm-bg-proto.overnight";
    /// The value of `BGContinuedProcessingTaskRequestResources` for the GPU.
    const RESOURCE_GPU: usize = 1;
    /// The value of `BGContinuedProcessingTaskRequestSubmissionStrategy` that
    /// fails a request that cannot start at once.
    const STRATEGY_FAIL: isize = 0;

    static APP: AtomicU8 = AtomicU8::new(0);
    static BATTERY: AtomicU8 = AtomicU8::new(0);
    static BATTERY_LEVEL: AtomicU32 = AtomicU32::new(0);

    const APP_STATES: [&str; 4] = ["active", "inactive", "background", "locked"];
    const BATTERY_STATES: [&str; 4] = ["unknown", "unplugged", "charging", "full"];

    /// An object that the code sends to another thread. The methods of a
    /// background task and of its progress can run on any thread.
    struct Sendable(Retained<AnyObject>);
    // SAFETY: See the type.
    unsafe impl Send for Sendable {}

    pub fn documents() -> PathBuf {
        let home = objc2_foundation::NSHomeDirectory().to_string();
        PathBuf::from(home).join("Documents")
    }

    pub fn status() -> Status {
        let (thermal, low_power) = super::apple::thermal_and_low_power();
        Status {
            app: APP_STATES[APP.load(Ordering::Relaxed) as usize % 4],
            battery: BATTERY_STATES[BATTERY.load(Ordering::Relaxed) as usize % 4],
            battery_level: f32::from_bits(BATTERY_LEVEL.load(Ordering::Relaxed)),
            thermal,
            low_power,
        }
    }

    fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
        AnyClass::get(name).ok_or_else(|| format!("The OS has no class {name:?}."))
    }

    fn scheduler() -> Result<Retained<AnyObject>, String> {
        let cls = class(c"BGTaskScheduler")?;
        // SAFETY: The class has the method, which returns the scheduler.
        Ok(unsafe { msg_send![cls, sharedScheduler] })
    }

    fn read_battery() {
        let Ok(cls) = class(c"UIDevice") else {
            return;
        };
        // SAFETY: UIDevice has these methods. The observer calls this on
        // the main thread.
        unsafe {
            let device: Retained<AnyObject> = msg_send![cls, currentDevice];
            let _: () = msg_send![&device, setBatteryMonitoringEnabled: true];
            let state: isize = msg_send![&device, batteryState];
            let level: f32 = msg_send![&device, batteryLevel];
            BATTERY.store(state.clamp(0, 3) as u8, Ordering::Relaxed);
            BATTERY_LEVEL.store(level.to_bits(), Ordering::Relaxed);
        }
    }

    define_class!(
        // SAFETY: NSObject allows subclasses, and the type has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "IsothermBgProtoObserver"]
        struct Observer;

        unsafe impl NSObjectProtocol for Observer {}

        impl Observer {
            #[unsafe(method(changed:))]
            fn changed(&self, notification: &NSNotification) {
                let name = notification.name().to_string();
                let (state, event) = match name.as_str() {
                    "UIApplicationWillResignActiveNotification" => (Some(1), "will resign active"),
                    "UIApplicationDidEnterBackgroundNotification" => (Some(2), "did enter background"),
                    "UIApplicationWillEnterForegroundNotification" => (Some(1), "will enter foreground"),
                    "UIApplicationDidBecomeActiveNotification" => (Some(0), "did become active"),
                    "UIApplicationProtectedDataWillBecomeUnavailable" => (Some(3), "locked"),
                    "UIApplicationProtectedDataDidBecomeAvailable" => (None, "unlocked"),
                    "UIApplicationDidReceiveMemoryWarningNotification" => (None, "memory warning"),
                    _ => (None, "battery"),
                };
                if let Some(state) = state {
                    APP.store(state, Ordering::Relaxed);
                }
                read_battery();
                runner::app_changed(event);
            }
        }
    );

    /// Watches the state of the app and of the battery, and registers the
    /// processing task. Call it on the main thread, before the end of the
    /// launch of the app.
    pub fn start() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        read_battery();
        let this = Observer::alloc(mtm).set_ivars(());
        // SAFETY: NSObject has the initializer `init`.
        let observer: Retained<Observer> = unsafe { msg_send![super(this), init] };
        let center = NSNotificationCenter::defaultCenter();
        for name in [
            ns_string!("UIApplicationWillResignActiveNotification"),
            ns_string!("UIApplicationDidEnterBackgroundNotification"),
            ns_string!("UIApplicationWillEnterForegroundNotification"),
            ns_string!("UIApplicationDidBecomeActiveNotification"),
            ns_string!("UIApplicationProtectedDataWillBecomeUnavailable"),
            ns_string!("UIApplicationProtectedDataDidBecomeAvailable"),
            ns_string!("UIApplicationDidReceiveMemoryWarningNotification"),
            ns_string!("UIDeviceBatteryStateDidChangeNotification"),
        ] {
            // SAFETY: The observer has the method of the selector, and the
            // method takes one notification.
            unsafe {
                center.addObserver_selector_name_object(
                    &observer,
                    sel!(changed:),
                    Some(name),
                    None,
                );
            }
        }
        // The notification center does not retain its observer, and the
        // observer lasts as long as the app.
        std::mem::forget(observer);
        if let Err(err) = register_processing() {
            runner::app_changed(&format!("processing task not registered: {err}"));
        }
    }

    pub fn continued() -> Continued {
        if AnyClass::get(c"BGContinuedProcessingTaskRequest").is_none() {
            return Continued::Missing;
        }
        let Ok(cls) = class(c"BGTaskScheduler") else {
            return Continued::Missing;
        };
        // SAFETY: Each object answers `respondsToSelector:`. On iOS 26 the
        // scheduler has the class property `supportedResources`.
        let gpu = unsafe {
            let known: bool = msg_send![cls, respondsToSelector: sel!(supportedResources)];
            known && {
                let resources: usize = msg_send![cls, supportedResources];
                resources & RESOURCE_GPU != 0
            }
        };
        Continued::Available { gpu }
    }

    fn event(run: u64, kind: &str, job: Job, event: &str) {
        log::write(Row {
            run,
            kind,
            engine: job.engine.name(),
            grid: job.grid,
            step: 0,
            step_ms: 0.0,
            event,
        });
    }

    /// The handler of a background task: it runs `job` on a thread of its
    /// own, and ends the task at the end of the run.
    fn handle(task: NonNull<AnyObject>, run: u64, kind: &'static str, job: Job) {
        // SAFETY: The system gives a valid task.
        let Some(task) = (unsafe { Retained::retain(task.as_ptr()) }) else {
            return;
        };
        event(run, kind, job, "task started");
        let stop = Arc::new(AtomicBool::new(false));
        let expire = {
            let stop = stop.clone();
            RcBlock::new(move || {
                stop.store(true, Ordering::Release);
                event(run, kind, job, "expired");
            })
        };
        // SAFETY: A task has these methods. The task copies the block.
        let progress: Option<Retained<AnyObject>> = unsafe {
            let _: () = msg_send![&task, setExpirationHandler: &*expire];
            let known: bool = msg_send![&task, respondsToSelector: sel!(progress)];
            if known {
                let progress: Retained<AnyObject> = msg_send![&task, progress];
                let _: () = msg_send![&progress, setTotalUnitCount: job.steps as i64];
                Some(progress)
            } else {
                None
            }
        };
        let task = Sendable(task);
        let progress = progress.map(Sendable);
        let spawned = std::thread::Builder::new()
            .name("isotherm-bg-task".to_owned())
            .spawn(move || {
                let task = task;
                let progress = progress;
                let outcome = runner::execute(run, kind, job, &stop, |done| {
                    if let Some(progress) = &progress {
                        // SAFETY: NSProgress has the method.
                        let _: () =
                            unsafe { msg_send![&progress.0, setCompletedUnitCount: done as i64] };
                    }
                });
                let success = outcome == Outcome::Done;
                // SAFETY: A task has the method.
                let _: () = unsafe { msg_send![&task.0, setTaskCompletedWithSuccess: success] };
                event(
                    run,
                    kind,
                    job,
                    &format!("task completed, success {success}"),
                );
            });
        if spawned.is_err() {
            event(run, kind, job, "no thread");
        }
    }

    /// Registers and submits a continued processing task that runs `job`.
    /// `gpu` asks for the GPU. Returns the number of the run.
    pub fn submit_continued(job: Job, gpu: bool) -> Result<u64, String> {
        let request_class = class(c"BGContinuedProcessingTaskRequest")?;
        let run = runner::next_run();
        // Each identifier can have one handler, so each run has its own.
        let identifier = NSString::from_str(&format!("{CONTINUED}{run}"));
        let scheduler = scheduler()?;
        let handler = RcBlock::new(move |task: NonNull<AnyObject>| {
            handle(task, run, "continued", job);
        });
        // SAFETY: The scheduler has the method. A nil queue makes the
        // system call the handler on a queue of its own.
        let registered: bool = unsafe {
            msg_send![
                &scheduler,
                registerForTaskWithIdentifier: &*identifier,
                usingQueue: None::<&AnyObject>,
                launchHandler: &*handler
            ]
        };
        if !registered {
            return Err("The system did not register the task.".to_owned());
        }
        let title = NSString::from_str("Isotherm run");
        let subtitle = NSString::from_str(&format!(
            "{} steps on the {} at {}",
            job.steps,
            match job.engine {
                Engine::Gpu => "GPU",
                Engine::Cpu => "CPU",
            },
            job.grid
        ));
        // SAFETY: The request class has these methods on iOS 26.
        let result: Result<(), Retained<NSError>> = unsafe {
            let request: Allocated<AnyObject> = msg_send![request_class, alloc];
            let request: Retained<AnyObject> = msg_send![
                request,
                initWithIdentifier: &*identifier,
                title: &*title,
                subtitle: &*subtitle
            ];
            let _: () = msg_send![&request, setStrategy: STRATEGY_FAIL];
            if gpu {
                let _: () = msg_send![&request, setRequiredResources: RESOURCE_GPU];
            }
            msg_send![&scheduler, submitTaskRequest: &*request, error: _]
        };
        match result {
            Ok(()) => {
                event(
                    run,
                    "continued",
                    job,
                    &format!("submitted, gpu requested {gpu}"),
                );
                Ok(run)
            }
            Err(err) => {
                let text = err.localizedDescription().to_string();
                event(run, "continued", job, &format!("submit failed: {text}"));
                Err(text)
            }
        }
    }

    /// The file that keeps the job of the processing task, since the system
    /// can start the task after it ends the app.
    fn processing_job_path() -> PathBuf {
        documents().join("overnight-job.txt")
    }

    fn processing_job() -> Option<Job> {
        let text = std::fs::read_to_string(processing_job_path()).ok()?;
        let mut words = text.split_whitespace();
        let engine = match words.next()? {
            "gpu" => Engine::Gpu,
            _ => Engine::Cpu,
        };
        Some(Job {
            engine,
            grid: words.next()?.parse().ok()?,
            steps: words.next()?.parse().ok()?,
        })
    }

    fn register_processing() -> Result<(), String> {
        let scheduler = scheduler()?;
        let identifier = NSString::from_str(PROCESSING);
        let handler = RcBlock::new(|task: NonNull<AnyObject>| {
            let run = runner::next_run();
            match processing_job() {
                Some(job) => handle(task, run, "processing", job),
                None => {
                    // SAFETY: A task has the method.
                    let _: () =
                        unsafe { msg_send![task.as_ptr(), setTaskCompletedWithSuccess: false] };
                }
            }
        });
        // SAFETY: As in `submit_continued`.
        let registered: bool = unsafe {
            msg_send![
                &scheduler,
                registerForTaskWithIdentifier: &*identifier,
                usingQueue: None::<&AnyObject>,
                launchHandler: &*handler
            ]
        };
        if registered {
            Ok(())
        } else {
            Err("The system did not register the task.".to_owned())
        }
    }

    /// Asks the system for a processing task that runs `job` when the
    /// device is on power.
    pub fn schedule_processing(job: Job) -> Result<(), String> {
        std::fs::write(
            processing_job_path(),
            format!("{} {} {}", job.engine.name(), job.grid, job.steps),
        )
        .map_err(|e| e.to_string())?;
        let cls = class(c"BGProcessingTaskRequest")?;
        let identifier = NSString::from_str(PROCESSING);
        let scheduler = scheduler()?;
        // SAFETY: The request class and the scheduler have these methods.
        let result: Result<(), Retained<NSError>> = unsafe {
            let request: Allocated<AnyObject> = msg_send![cls, alloc];
            let request: Retained<AnyObject> = msg_send![request, initWithIdentifier: &*identifier];
            let _: () = msg_send![&request, setRequiresExternalPower: true];
            let _: () = msg_send![&request, setRequiresNetworkConnectivity: false];
            msg_send![&scheduler, submitTaskRequest: &*request, error: _]
        };
        let text = match &result {
            Ok(()) => "scheduled".to_owned(),
            Err(err) => format!("schedule failed: {}", err.localizedDescription()),
        };
        event(0, "processing", job, &text);
        result.map_err(|_| text)
    }

    fn center() -> Result<Retained<AnyObject>, String> {
        let cls = class(c"UNUserNotificationCenter")?;
        // SAFETY: The class has the method.
        Ok(unsafe { msg_send![cls, currentNotificationCenter] })
    }

    /// Asks the user to allow alerts and sounds.
    pub fn request_notifications() {
        let Ok(center) = center() else {
            return;
        };
        let done = RcBlock::new(|granted: Bool, _error: *mut NSError| {
            runner::app_changed(&format!("notifications allowed: {}", granted.as_bool()));
        });
        // The options are alert (4) and sound (2).
        let options: usize = 4 | 2;
        // SAFETY: The center has the method, and the block has its type.
        let _: () = unsafe {
            msg_send![
                &center,
                requestAuthorizationWithOptions: options,
                completionHandler: &*done
            ]
        };
    }

    /// Posts a local notification at once.
    pub fn notify(title: &str, body: &str) {
        let (Ok(center), Ok(content_class), Ok(request_class)) = (
            center(),
            class(c"UNMutableNotificationContent"),
            class(c"UNNotificationRequest"),
        ) else {
            return;
        };
        let identifier = NSString::from_str(&format!("run-{}", runner::next_run()));
        // SAFETY: The classes have these methods. A nil trigger posts the
        // notification at once.
        unsafe {
            let content: Retained<AnyObject> = msg_send![content_class, new];
            let _: () = msg_send![&content, setTitle: &*NSString::from_str(title)];
            let _: () = msg_send![&content, setBody: &*NSString::from_str(body)];
            let request: Retained<AnyObject> = msg_send![
                request_class,
                requestWithIdentifier: &*identifier,
                content: &*content,
                trigger: None::<&AnyObject>
            ];
            let _: () = msg_send![
                &center,
                addNotificationRequest: &*request,
                withCompletionHandler: None::<&Block<dyn Fn(*mut NSError)>>
            ];
        }
    }
}
