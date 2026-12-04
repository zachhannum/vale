//! The calls to iOS: the continued processing task, the local
//! notifications, the Live Activity, and the state of the app and of the
//! device.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use block2::{Block, RcBlock};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSError, NSNotification, NSNotificationCenter, NSOperationQueue, NSProcessInfo,
    NSProcessInfoThermalState, NSString, ns_string,
};

use super::log::Status;
use super::{EXPECTED_STEPS, State, Support, progress_units};
use crate::run::{Phase, Ping, Run, Simulation};

/// The prefix of the identifiers of the tasks. `BGTaskSchedulerPermittedIdentifiers`
/// lists it with a wildcard.
const TASK_PREFIX: &str = "dev.vale.isotherm.run.";
/// The value of `BGContinuedProcessingTaskRequestResources` for the GPU.
const RESOURCE_GPU: usize = 1;
/// The value of `BGContinuedProcessingTaskRequestSubmissionStrategy` that
/// fails a request that cannot start at once.
const STRATEGY_FAIL: isize = 0;
/// The yearly means that the Live Activity shows.
const LIVE_YEARS: usize = 48;

unsafe extern "C" {
    /// Connects the button "Continue" of the Live Activity to
    /// [`isotherm_continue_from_activity`]. `LiveRun.swift` has it.
    fn isotherm_live_setup();
    /// Starts the Live Activity of a run, or takes the current one.
    /// `LiveRun.swift` has it.
    fn isotherm_live_start(world: *const c_char) -> bool;
    /// Updates the Live Activity. `year_part` is the part of the model year
    /// that is done, and `year_left` the seconds left in the year, or -1.
    /// `state` is 0 while the run goes on, 1 when it is stable, 2 when it
    /// failed, and 3 when it paused. A stable or failed run ends the
    /// activity, and a paused run keeps it, with the button "Continue".
    fn isotherm_live_update(
        year: i32,
        mean_c: f64,
        closeness: f64,
        year_part: f64,
        year_left: f64,
        means: *const f64,
        count: isize,
        state: i32,
    );
}

static APP: AtomicU8 = AtomicU8::new(0);
static BATTERY: AtomicU8 = AtomicU8::new(0);
static BATTERY_LEVEL: AtomicU32 = AtomicU32::new(0);
const APP_STATES: [&str; 4] = ["active", "inactive", "background", "locked"];
const BATTERY_STATES: [&str; 4] = ["unknown", "unplugged", "charging", "full"];

/// What the main thread keeps for the reports of the run and the end of
/// the task.
struct Main {
    run: Rc<RefCell<Run>>,
    state: Rc<RefCell<State>>,
    /// Saves the run, as when the app leaves the foreground.
    save: Rc<dyn Fn()>,
}

thread_local! {
    static MAIN: RefCell<Option<Main>> = const { RefCell::new(None) };
}

/// A task of the system and its progress. The methods of a task and of its
/// progress can run on any thread.
pub struct Task {
    task: Retained<AnyObject>,
    progress: Option<Retained<AnyObject>>,
    /// The total of the progress.
    total: i64,
}

// SAFETY: See the type.
unsafe impl Send for Task {}

impl Task {
    /// Shows the progress at `step` of the run, and the text. Returns the
    /// new total if it grew.
    pub fn progress(&mut self, step: u64, title: &str, subtitle: &str) -> Option<i64> {
        let mut grew = None;
        // SAFETY: NSProgress and the task have these methods.
        unsafe {
            if let Some(progress) = &self.progress {
                let (done, total) = progress_units(step, self.total);
                if total != self.total {
                    self.total = total;
                    grew = Some(total);
                    let _: () = msg_send![progress, setTotalUnitCount: total];
                }
                let _: () = msg_send![progress, setCompletedUnitCount: done];
            }
        }
        self.text(title, subtitle);
        grew
    }

    /// Shows the title and the subtitle of the task.
    fn text(&self, title: &str, subtitle: &str) {
        // SAFETY: A task on iOS 26 has the method.
        unsafe {
            let known: bool =
                msg_send![&self.task, respondsToSelector: sel!(updateTitle:subtitle:)];
            if known {
                let title = NSString::from_str(if title.is_empty() { "Isotherm" } else { title });
                let subtitle = NSString::from_str(subtitle);
                let _: () = msg_send![&self.task, updateTitle: &*title, subtitle: &*subtitle];
            }
        }
    }

    /// Shows `subtitle` as the last text of the task, and ends it.
    pub fn finish(self, title: &str, subtitle: &str, success: bool) {
        self.text(title, subtitle);
        self.complete(success);
    }

    /// Ends the task.
    pub fn complete(self, success: bool) {
        // SAFETY: A task has the method.
        let _: () = unsafe { msg_send![&self.task, setTaskCompletedWithSuccess: success] };
    }
}

/// Runs `f` on the main thread, from the queue of the main thread.
fn on_main(f: impl FnOnce() + Send + 'static) {
    let f = Mutex::new(Some(f));
    let block = RcBlock::new(move || {
        if let Some(f) = f.lock().ok().and_then(|mut f| f.take()) {
            f();
        }
    });
    // SAFETY: The queue copies the block, and the block is Send.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

/// The ping of a run: the main thread takes the reports, also while it
/// draws no frames.
fn ping() -> Ping {
    Arc::new(|| on_main(on_ping))
}

fn on_ping() {
    MAIN.with(|main| {
        let main = main.borrow();
        let Some(main) = main.as_ref() else {
            return;
        };
        let Ok(mut run) = main.run.try_borrow_mut() else {
            return;
        };
        let Some(sim) = run.sim.as_mut() else {
            return;
        };
        sim.frame();
        if let Ok(mut state) = main.state.try_borrow_mut() {
            state.after_frame(sim);
        }
    });
}

/// Runs `work` on a thread of its own, with the extra time that iOS gives
/// an app that leaves the foreground.
pub fn finish_in_background(work: Box<dyn FnOnce() + Send>) {
    let Ok(cls) = class(c"UIApplication") else {
        return;
    };
    // SAFETY: UIApplication has the method. A nil handler is allowed.
    let id: usize = unsafe {
        let app: Retained<AnyObject> = msg_send![cls, sharedApplication];
        msg_send![&app, beginBackgroundTaskWithExpirationHandler: None::<&Block<dyn Fn()>>]
    };
    let spawned = std::thread::Builder::new()
        .name("isotherm-save".to_owned())
        .spawn(move || {
            work();
            on_main(move || {
                // SAFETY: The identifier came from the call above.
                unsafe {
                    let app: Retained<AnyObject> = msg_send![cls, sharedApplication];
                    let _: () = msg_send![&app, endBackgroundTask: id];
                }
                event("save written");
            });
        });
    if spawned.is_err() {
        event("save thread did not start");
    }
}

/// Gives the run its ping, if it has none.
pub fn install_ping(sim: &Simulation) {
    if !sim.has_ping() {
        sim.set_ping(Some(ping()));
    }
}

pub fn documents() -> PathBuf {
    PathBuf::from(objc2_foundation::NSHomeDirectory().to_string()).join("Documents")
}

pub fn status() -> Status {
    let info = NSProcessInfo::processInfo();
    let thermal = match info.thermalState() {
        NSProcessInfoThermalState::Nominal => "nominal",
        NSProcessInfoThermalState::Fair => "fair",
        NSProcessInfoThermalState::Serious => "serious",
        NSProcessInfoThermalState::Critical => "critical",
        _ => "unknown",
    };
    Status {
        app: APP_STATES[APP.load(Ordering::Relaxed) as usize % 4],
        battery: BATTERY_STATES[BATTERY.load(Ordering::Relaxed) as usize % 4],
        battery_level: f32::from_bits(BATTERY_LEVEL.load(Ordering::Relaxed)),
        thermal,
        low_power: info.isLowPowerModeEnabled(),
        memory_mb: crate::memory::available().map(|b| b / 1_000_000),
    }
}

fn class(name: &CStr) -> Result<&'static AnyClass, String> {
    AnyClass::get(name).ok_or_else(|| format!("The OS has no class {name:?}."))
}

fn read_battery() {
    let Ok(cls) = class(c"UIDevice") else {
        return;
    };
    // SAFETY: UIDevice has these methods. The observer calls this on the
    // main thread.
    unsafe {
        let device: Retained<AnyObject> = msg_send![cls, currentDevice];
        let _: () = msg_send![&device, setBatteryMonitoringEnabled: true];
        let state: isize = msg_send![&device, batteryState];
        let level: f32 = msg_send![&device, batteryLevel];
        BATTERY.store(state.clamp(0, 3) as u8, Ordering::Relaxed);
        BATTERY_LEVEL.store(level.to_bits(), Ordering::Relaxed);
    }
}

fn event(text: &str) {
    MAIN.with(|main| {
        if let Some(main) = main.borrow().as_ref()
            && let Ok(state) = main.state.try_borrow()
        {
            state.event(text);
        }
    });
}

define_class!(
    // SAFETY: NSObject allows subclasses, and the type has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IsothermBackgroundObserver"]
    struct Observer;

    unsafe impl NSObjectProtocol for Observer {}

    impl Observer {
        #[unsafe(method(changed:))]
        fn changed(&self, notification: &NSNotification) {
            let name = notification.name().to_string();
            let (state, text) = match name.as_str() {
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
            event(text);
            if name == "UIApplicationDidBecomeActiveNotification" {
                became_active();
            }
        }
    }
);

/// Sets up the background run. Call it on the main thread. `save` saves
/// the run, as when the app leaves the foreground.
pub fn start(run: Rc<RefCell<Run>>, state: Rc<RefCell<State>>, save: Rc<dyn Fn()>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    read_battery();
    MAIN.with(|main| *main.borrow_mut() = Some(Main { run, state, save }));
    // SAFETY: The function takes no arguments.
    unsafe { isotherm_live_setup() };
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
            center.addObserver_selector_name_object(&observer, sel!(changed:), Some(name), None);
        }
    }
    // The notification center does not retain its observer, and the
    // observer lasts as long as the app.
    std::mem::forget(observer);
    event(&format!(
        "app started; {}; support {:?}",
        device(),
        support()
    ));
}

/// The model and the system of the device, for example
/// "iPhone17,1; iOS 26.2".
fn device() -> String {
    // SAFETY: `uname` fills the zeroed struct with text that ends with a
    // zero byte.
    let machine = unsafe {
        let mut name: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut name) == 0 {
            CStr::from_ptr(name.machine.as_ptr())
                .to_string_lossy()
                .into_owned()
        } else {
            "unknown".to_owned()
        }
    };
    let system = class(c"UIDevice").map_or_else(
        |_| "unknown".to_owned(),
        |cls| {
            // SAFETY: UIDevice has these methods.
            unsafe {
                let device: Retained<AnyObject> = msg_send![cls, currentDevice];
                let name: Retained<NSString> = msg_send![&device, systemName];
                let version: Retained<NSString> = msg_send![&device, systemVersion];
                format!("{name} {version}")
            }
        },
    );
    format!("{machine}; {system}")
}

/// What the system offers for a continued processing task.
pub fn support() -> Support {
    if AnyClass::get(c"BGContinuedProcessingTaskRequest").is_none() {
        return Support::Missing;
    }
    let Ok(cls) = class(c"BGTaskScheduler") else {
        return Support::Missing;
    };
    // SAFETY: Each class answers `respondsToSelector:`. On iOS 26 the
    // scheduler has the class property `supportedResources`.
    let gpu = unsafe {
        let known: bool = msg_send![cls, respondsToSelector: sel!(supportedResources)];
        known && {
            let resources: usize = msg_send![cls, supportedResources];
            resources & RESOURCE_GPU != 0
        }
    };
    Support::Available { gpu }
}

/// The launch handler of a task: it sets the expiration handler, and gives
/// the task to the main thread.
fn launched(task: NonNull<AnyObject>) {
    // SAFETY: The system gives a valid task.
    let Some(task) = (unsafe { Retained::retain(task.as_ptr()) }) else {
        return;
    };
    let expire = RcBlock::new(|| on_main(expired));
    // SAFETY: A task has these methods. The task copies the block.
    let progress: Option<Retained<AnyObject>> = unsafe {
        let _: () = msg_send![&task, setExpirationHandler: &*expire];
        let known: bool = msg_send![&task, respondsToSelector: sel!(progress)];
        if known {
            let progress: Retained<AnyObject> = msg_send![&task, progress];
            let _: () = msg_send![&progress, setTotalUnitCount: EXPECTED_STEPS];
            Some(progress)
        } else {
            None
        }
    };
    let task = Task {
        task,
        progress,
        total: EXPECTED_STEPS,
    };
    on_main(move || {
        MAIN.with(|main| {
            let main = main.borrow();
            let Some(main) = main.as_ref() else {
                task.complete(false);
                return;
            };
            let mut state = main.state.borrow_mut();
            if state.task {
                state.handle = Some(task);
                state.event("task started");
            } else {
                task.complete(false);
                state.event("task started after the run ended");
            }
        });
    });
}

/// The system ends the task: pause the run, save it, and tell the user.
fn expired() {
    MAIN.with(|main| {
        let main = main.borrow();
        let Some(main) = main.as_ref() else {
            return;
        };
        let year = {
            let Ok(mut run) = main.run.try_borrow_mut() else {
                return;
            };
            run.sim.as_mut().map_or(0, |sim| {
                sim.pause();
                sim.year()
            })
        };
        (main.save)();
        let mut state = main.state.borrow_mut();
        state.task = false;
        state.expired = true;
        // The run is paused and saved, not failed.
        let world = state.world.clone();
        if let Some(handle) = state.handle.take() {
            handle.finish(&world, &format!("Paused in year {year}"), true);
        }
        live_update(year, &[], 0.0, 0.0, None, Phase::Paused);
        let body = format!("iOS stopped the run in year {year}. Open Isotherm to continue.");
        notify("Run paused", &body);
        state.event("expired; run paused and saved");
    });
}

/// The app becomes active: a run that the system or the app paused in the
/// background continues. After an expired task, a new task starts.
fn became_active() {
    MAIN.with(|main| {
        let main = main.borrow();
        let Some(main) = main.as_ref() else {
            return;
        };
        let (Ok(mut run), Ok(mut state)) = (main.run.try_borrow_mut(), main.state.try_borrow_mut())
        else {
            return;
        };
        let (expired, paused_on_leave) = (state.expired, state.paused_on_leave);
        state.user_changed_run();
        let Some(sim) = run.sim.as_mut().filter(|sim| sim.phase() == Phase::Paused) else {
            return;
        };
        if expired {
            sim.resume();
            let result = continue_in_background(&mut state, sim);
            state.event(&match result {
                Ok(()) => "continued on open after expiry".to_owned(),
                Err(err) => format!("continued on open after expiry; submit failed: {err}"),
            });
        } else if paused_on_leave {
            sim.resume();
            state.event("GPU run continued on open");
        }
    });
}

/// Continues a paused run in a new task, when the user taps "Continue" in
/// the Live Activity. `ContinueRunIntent.swift` calls it, on any thread.
#[unsafe(no_mangle)]
pub extern "C" fn isotherm_continue_from_activity() {
    on_main(continue_from_activity);
}

fn continue_from_activity() {
    MAIN.with(|main| {
        let main = main.borrow();
        let Some(main) = main.as_ref() else {
            return;
        };
        let (Ok(mut run), Ok(mut state)) = (main.run.try_borrow_mut(), main.state.try_borrow_mut())
        else {
            return;
        };
        if state.task {
            state.event("continue from activity: a task runs");
            return;
        }
        let Some(sim) = run.sim.as_mut().filter(|sim| sim.phase() == Phase::Paused) else {
            state.event("continue from activity: no paused run");
            return;
        };
        // The run continues only in a task, as the app can be in the
        // background.
        match continue_in_background(&mut state, sim) {
            Ok(()) => {
                sim.resume();
                state.user_changed_run();
                state.event("continue from activity: submitted");
            }
            Err(err) => state.event(&format!("continue from activity: submit failed: {err}")),
        }
    });
}

/// Submits a task that keeps the run going in the background. The app
/// must be in the foreground, and the user must have tapped.
pub fn continue_in_background(state: &mut State, sim: &Simulation) -> Result<(), String> {
    if !state.asked {
        state.asked = true;
        request_notifications();
    }
    install_ping(sim);
    let gpu = sim.on_gpu() && state.support == (Support::Available { gpu: true });
    match submit(&state.world, gpu) {
        Ok(()) => {
            state.task = true;
            state.expired = false;
            (state.progress_at, state.live_at) = (None, None);
            state.pace = super::Pace::default();
            let world = CString::new(state.world.replace('\0', "")).unwrap_or_default();
            // SAFETY: The text ends with a zero byte and lives for the call.
            let live = unsafe { isotherm_live_start(world.as_ptr()) };
            state.event(&format!(
                "submitted; gpu offered {:?}, requested {gpu}; live activity {live}",
                state.support
            ));
            Ok(())
        }
        Err(err) => {
            state.event(&format!("submit failed: {err}"));
            Err(err)
        }
    }
}

fn submit(world: &str, gpu: bool) -> Result<(), String> {
    let request_class = class(c"BGContinuedProcessingTaskRequest")?;
    let scheduler_class = class(c"BGTaskScheduler")?;
    // Each identifier can have one handler, so each task has its own.
    let id = format!("{TASK_PREFIX}{}", (super::log::now() * 1000.0) as u64);
    let identifier = NSString::from_str(&id);
    let handler = RcBlock::new(launched);
    let title = NSString::from_str(if world.is_empty() { "Isotherm" } else { world });
    let subtitle = NSString::from_str("Starting");
    // SAFETY: The scheduler and the request class have these methods on
    // iOS 26. A nil queue makes the system call the handler on a queue of
    // its own.
    unsafe {
        let scheduler: Retained<AnyObject> = msg_send![scheduler_class, sharedScheduler];
        let registered: bool = msg_send![
            &scheduler,
            registerForTaskWithIdentifier: &*identifier,
            usingQueue: None::<&AnyObject>,
            launchHandler: &*handler
        ];
        if !registered {
            return Err("The system did not register the task.".to_owned());
        }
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
        let result: Result<(), Retained<NSError>> =
            msg_send![&scheduler, submitTaskRequest: &*request, error: _];
        result.map_err(|err| err.localizedDescription().to_string())
    }
}

/// Updates the Live Activity with the last yearly means.
pub fn live_update(
    year: u64,
    means: &[f64],
    closeness: f64,
    year_part: f64,
    year_left: Option<f64>,
    phase: Phase,
) {
    let state = match phase {
        Phase::Running => 0,
        Phase::Stable => 1,
        Phase::Failed => 2,
        Phase::Paused | Phase::None => 3,
    };
    let last = &means[means.len().saturating_sub(LIVE_YEARS)..];
    let mean = last.last().copied().unwrap_or(0.0);
    // SAFETY: The pointer and the count describe `last`, which lives for
    // the call.
    unsafe {
        isotherm_live_update(
            year.min(i32::MAX as u64) as i32,
            mean,
            closeness,
            year_part,
            year_left.unwrap_or(-1.0),
            last.as_ptr(),
            last.len() as isize,
            state,
        );
    }
}

fn center() -> Result<Retained<AnyObject>, String> {
    let cls = class(c"UNUserNotificationCenter")?;
    // SAFETY: The class has the method.
    Ok(unsafe { msg_send![cls, currentNotificationCenter] })
}

/// Asks the user to allow alerts and sounds.
fn request_notifications() {
    let Ok(center) = center() else {
        return;
    };
    let done = RcBlock::new(|granted: Bool, _error: *mut NSError| {
        let granted = granted.as_bool();
        on_main(move || event(&format!("notifications allowed: {granted}")));
    });
    // The options are alert (4) and sound (2).
    let options: usize = 4 | 2;
    // SAFETY: The center has the method, and the block has its type.
    let _: () = unsafe {
        msg_send![&center, requestAuthorizationWithOptions: options, completionHandler: &*done]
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
    let identifier = NSString::from_str(&format!("run-{}", super::log::now()));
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
