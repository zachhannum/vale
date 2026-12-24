//! The start of the app on Android, and the state that the Java activity
//! sends: the window insets, the height of the soft keyboard, and the back
//! gesture.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use eframe::egui;

pub use winit::platform::android::activity::AndroidApp;

use crate::{app, document, globe, keyboard, log_file, projects, trace, ui};

/// The insets of the system bars and the display cutout, in pixels: left,
/// top, right, bottom.
static INSETS: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];
/// The height of the soft keyboard from the bottom of the window, in pixels.
/// It is -1 until the keyboard shows for the first time.
static KEYBOARD: AtomicI32 = AtomicI32::new(-1);
/// True: the user made the back gesture, and the app did not handle it yet.
static BACK: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AndroidApp> = OnceLock::new();
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// Keeps the context of the window, so the activity can ask for a frame.
pub fn set_context(ctx: egui::Context) {
    let _ = CONTEXT.set(ctx);
}

/// The least width of the short side of a tablet, in dp.
const TABLET: i32 = 600;

/// True: the screen of the device is smaller than the screen of a tablet.
pub fn phone() -> bool {
    let width = |app: &AndroidApp| app.config().smallest_screen_width_dp();
    APP.get().and_then(width).is_some_and(|dp| dp < TABLET)
}

/// Asks for a frame.
fn redraw() {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Keeps the insets that the activity measured, in pixels.
pub fn set_insets(left: i32, top: i32, right: i32, bottom: i32) {
    for (inset, value) in INSETS.iter().zip([left, top, right, bottom]) {
        inset.store(value.max(0), Ordering::Relaxed);
    }
    redraw();
}

/// Keeps the height of the soft keyboard, in pixels. 0 is no keyboard.
pub fn set_keyboard(height: i32) {
    if height > 0 || KEYBOARD.load(Ordering::Relaxed) >= 0 {
        KEYBOARD.store(height.max(0), Ordering::Relaxed);
    }
    redraw();
}

/// Keeps the back gesture until the next frame.
pub fn press_back() {
    BACK.store(true, Ordering::Relaxed);
    redraw();
}

/// Converts insets in pixels to the safe area of egui, in points.
pub fn safe_area(pixels: [i32; 4], pixels_per_point: f32) -> egui::SafeAreaInsets {
    let [left, top, right, bottom] = pixels.map(|p| p as f32 / pixels_per_point);
    egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    })
}

/// Gives egui the safe area, and the back gesture as a press of the back key.
/// Gives the app the height of the soft keyboard.
pub fn raw_input(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let pixels = INSETS.each_ref().map(|i| i.load(Ordering::Relaxed));
    raw_input.safe_area_insets = Some(safe_area(pixels, ctx.pixels_per_point()));
    let keyboard = KEYBOARD.load(Ordering::Relaxed);
    if keyboard >= 0 {
        keyboard::set_cover(Some(keyboard as f32 / ctx.pixels_per_point()));
    }
    if BACK.swap(false, Ordering::Relaxed) {
        for pressed in [true, false] {
            raw_input.events.push(egui::Event::Key {
                key: egui::Key::BrowserBack,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
}

/// Gives eframe the activity, and a folder for its state so that it saves
/// when the app goes to the background.
pub fn configure(options: &mut eframe::NativeOptions) {
    options.android_app = APP.get().cloned();
    options.persist_window = false;
    options.persistence_path = projects::ANDROID_DIR
        .get()
        .map(|dir| dir.join("eframe.ron"));
}

/// Runs the app until the system stops it. `android_main` calls it.
pub fn run(android: AndroidApp) {
    if let Some(dir) = android.internal_data_path() {
        let _ = projects::ANDROID_DIR.set(dir);
    }
    let _ = APP.set(android);
    if let Some(dir) = projects::default_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = log_file::install(&dir.join(log_file::FILE_NAME));
    }
    trace::install();
    // The layers of a file take the styles of the sample.
    let result = ui::AppState::new(document::Document::sample()).and_then(|mut state| {
        state.file_buttons = false;
        state.projects = projects::default_locations();
        state.recover_projects();
        state.globe.set_face_size(globe::WINDOW_FACE_SIZE);
        state.show_projects();
        app::run_window(state, (1280.0, 800.0), None, None, true)
    });
    if let Err(err) = result {
        log_file::write(&format!("error: {err:#}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_safe_area_is_in_points() {
        let safe = safe_area([0, 48, 0, 96], 2.0);
        assert_eq!((safe.0.top, safe.0.bottom, safe.0.left), (24.0, 48.0, 0.0));
    }
}
