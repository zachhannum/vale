//! A prototype that runs model steps of Isotherm in the background tasks of
//! iOS and iPadOS, logs the time of each step and the state of the device,
//! and posts a local notification at the end of a run.

pub mod log;
pub mod platform;
pub mod runner;
pub mod ui;
pub mod workload;

/// Opens the window and runs until it closes.
pub fn run() -> eframe::Result {
    platform::start();
    eframe::run_native(
        "Isotherm background prototype",
        eframe::NativeOptions::default(),
        Box::new(|cc| Ok(Box::new(ui::ProtoApp::new(&cc.egui_ctx)))),
    )
}

/// The entry point that `ios/main.m` calls.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn isotherm_bg_proto_main() {
    if let Err(err) = run() {
        eprintln!("isotherm-bg-proto: {err}");
    }
}
