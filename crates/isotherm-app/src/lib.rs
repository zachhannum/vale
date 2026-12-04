//! The Isotherm app: the start screen, the open world, and the globe.

pub mod app;
pub mod arrows;
pub mod background;
pub mod build;
pub mod checks;
pub mod classes;
pub mod cli;
pub mod derived;
pub mod document;
pub mod explore;
pub mod globe;
#[cfg(not(target_os = "ios"))]
pub mod headless;
pub mod memory;
pub mod resume;
pub mod rivers;
pub mod run;
pub mod settings;
pub mod thumbnail;
pub mod warm;
pub mod worlds;

use eframe::egui;
use vale_shell::files::Files;

/// Opens the window and runs until it closes.
pub fn run(args: cli::Args) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("Isotherm"),
        ..Default::default()
    };
    eframe::run_native(
        "Isotherm",
        options,
        Box::new(move |cc| {
            let state = worlds::state_dir();
            let folders = worlds::default_dir()
                .zip(state.clone())
                .map(|(local, state)| worlds::Folders::new(local, state));
            #[cfg(target_os = "ios")]
            let files: Box<dyn Files> = Box::new(vale_shell::cloud::CloudFiles);
            #[cfg(not(target_os = "ios"))]
            let files: Box<dyn Files> = Box::new(vale_shell::files::PlainFiles);
            let mut app = app::IsothermApp::from_args_in(&args, state.as_deref(), folders, files)?;
            app.set_threaded();
            app.measure_gpu();
            app.headless = false;
            if let Some(render_state) = &cc.wgpu_render_state {
                app.globe.attach(render_state);
            }
            app::setup(&cc.egui_ctx);
            #[cfg(target_os = "ios")]
            {
                use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
                let handle = cc.window_handle().map(|handle| handle.as_raw());
                if let Ok(RawWindowHandle::UiKit(handle)) = handle {
                    let ctx = cc.egui_ctx.clone();
                    let wake = Box::new(move || ctx.request_repaint());
                    app.reserved = vale_shell::reserved::uikit::Reader::new(handle.ui_view, wake);
                    let (picked, ctx) = (app.picked.clone(), cc.egui_ctx.clone());
                    let exports = vale_shell::picker::ExportQueue::default();
                    app.picker = handle.ui_view_controller.and_then(|controller| {
                        let wake = move || ctx.request_repaint();
                        vale_shell::picker::Picker::new(controller, picked, exports, wake)
                    });
                }
                // The system gives the iCloud folder on a worker thread, and
                // the next frame takes it.
                let (cloud, ctx) = (app.cloud_dir.clone(), cc.egui_ctx.clone());
                vale_shell::cloud::watch_container(move |dir| {
                    if let Ok(mut slot) = cloud.lock() {
                        *slot = Some(dir);
                    }
                    ctx.request_repaint();
                });
                // The system stops the frames in the background, and the run
                // goes on when they come back. The save runs at two
                // notifications, so a frame that holds the run at the first
                // one does not stop the save. The save also writes the working
                // copy to iCloud Drive, and the view for the next start.
                let (run, resume) = (app.run.clone(), app.resume.clone());
                // The main thread takes the state of the run, and another
                // thread writes it, so iOS does not stop the app for a slow
                // write. The working copy goes to iCloud Drive at a later
                // frame.
                let save = Box::new(move || {
                    if let Ok(mut run) = run.try_borrow_mut() {
                        match run.save_detached() {
                            Ok(Some(write)) => background::finish_in_background(write),
                            Ok(None) => {}
                            Err(e) => eprintln!("isotherm-app: {e}"),
                        }
                    }
                    if let (Some(dir), Ok(resume)) = (&state, resume.try_borrow())
                        && let Some((path, view)) = &*resume
                    {
                        let _ = worlds::remember(dir, path, *view);
                    }
                });
                let save: std::rc::Rc<dyn Fn()> = std::rc::Rc::from(save as Box<dyn Fn()>);
                let (run, background) = (app.run.clone(), app.background.clone());
                let (app_run, app_background) = (run.clone(), background.clone());
                background::start(run, background, save.clone());
                // A run in a background task goes on, and the task saves it
                // at its end. Else the app saves once when it leaves. iOS
                // does not allow GPU work in the background, so a run on the
                // GPU pauses first, and continues when the app is active
                // again.
                let last = std::cell::Cell::new(None::<std::time::Instant>);
                let leave = Box::new(move || {
                    let mut paused = false;
                    if let Ok(mut state) = app_background.try_borrow_mut() {
                        if state.task {
                            return;
                        }
                        if let Ok(mut run) = app_run.try_borrow_mut()
                            && let Some(sim) = run.sim.as_mut()
                            && sim.on_gpu()
                            && sim.phase() == run::Phase::Running
                        {
                            sim.pause();
                            paused = true;
                            state.paused_on_leave = true;
                            state.event("GPU run paused on leaving");
                        }
                    }
                    // The save of a paused run waits for its last step.
                    if !paused && last.get().is_some_and(|t| t.elapsed().as_secs_f64() < 5.0) {
                        return;
                    }
                    last.set(Some(std::time::Instant::now()));
                    save();
                });
                app.lifecycle = vale_shell::lifecycle::Observer::new(leave);
            }
            Ok(Box::new(app))
        }),
    )
}

/// The entry point that `ios/main.m` calls.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn isotherm_app_main() {
    if let Err(err) = run(cli::Args::none()) {
        eprintln!("isotherm-app: {err}");
    }
}
