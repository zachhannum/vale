//! The Isotherm app: the start screen, the open world, and the globe.

pub mod app;
pub mod arrows;
pub mod bench;
pub mod build;
pub mod checks;
pub mod classes;
pub mod cli;
pub mod derived;
pub mod diagnostic;
pub mod document;
pub mod experiments;
pub mod explore;
pub mod finish;
pub mod globe;
#[cfg(not(target_os = "ios"))]
pub mod headless;
pub mod leave;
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
            app.diag.enabled = true;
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
                // The system stops the frames in the background. The main
                // thread takes the state of the run once for each leave, at
                // the first of two notifications that finds the run free, and
                // another thread writes it. The working copy goes to iCloud
                // Drive at a frame after the return, or at the next start if
                // the system ends the app. The view for the next start is
                // saved too.
                let (run, resume) = (app.run.clone(), app.resume.clone());
                let leave = app.leave.clone();
                let (back_run, back_leave) = (run.clone(), leave.clone());
                let save = Box::new(move || {
                    if let Ok(mut run) = run.try_borrow_mut() {
                        match leave.leave(&mut run) {
                            Ok(Some(write)) => {
                                vale_shell::lifecycle::finish_in_background(Box::new(move || {
                                    if let Err(e) = write.run() {
                                        eprintln!("isotherm-app: {e}");
                                    }
                                }))
                            }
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
                // A frame continues the paused run if the run is not free here.
                let back = Box::new(move || {
                    back_leave.back();
                    if let Ok(mut run) = back_run.try_borrow_mut() {
                        back_leave.resume(&mut run);
                    }
                });
                app.lifecycle = vale_shell::lifecycle::Observer::with_return(save, back);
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
