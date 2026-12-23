//! The start of the app on Android, the state that the Java activity sends
//! (the window insets and the back gesture), and the share sheet.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use eframe::egui;
use jni::objects::{JObject, JObjectArray, JString};
use jni::{Env, JavaVM, jni_sig, jni_str};

pub use winit::platform::android::activity::AndroidApp;

use crate::documents::Documents;
use crate::{app, document, globe, log_file, projects, trace, ui};

/// The insets of the system bars and the display cutout, in pixels: left,
/// top, right, bottom.
static INSETS: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];
/// True: the user made the back gesture, and the app did not handle it yet.
static BACK: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AndroidApp> = OnceLock::new();
static DOCUMENTS: OnceLock<Documents> = OnceLock::new();

/// Keeps the insets that the activity measured, in pixels.
pub fn set_insets(left: i32, top: i32, right: i32, bottom: i32) {
    for (inset, value) in INSETS.iter().zip([left, top, right, bottom]) {
        inset.store(value.max(0), Ordering::Relaxed);
    }
    if let Some(app) = APP.get() {
        app.create_waker().wake();
    }
}

/// Keeps the back gesture until the next frame.
pub fn press_back() {
    BACK.store(true, Ordering::Relaxed);
    if let Some(app) = APP.get() {
        app.create_waker().wake();
    }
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
pub fn raw_input(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let pixels = INSETS.each_ref().map(|i| i.load(Ordering::Relaxed));
    raw_input.safe_area_insets = Some(safe_area(pixels, ctx.pixels_per_point()));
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

/// Sets the private folder of the app, and returns the documents of its
/// projects folder. The files provider can call it before the app runs.
pub fn start_documents(private: PathBuf) -> std::io::Result<&'static Documents> {
    if let Some(documents) = DOCUMENTS.get() {
        return Ok(documents);
    }
    let dir = projects::ANDROID_DIR.get_or_init(|| private);
    let documents = Documents::new(dir.join("Projects"), dir.join("staging"))?;
    Ok(DOCUMENTS.get_or_init(|| documents))
}

/// The documents of the projects folder, after `start_documents`.
pub fn documents() -> Option<&'static Documents> {
    DOCUMENTS.get()
}

/// Opens the share sheet with files of the projects folder.
pub fn share(files: &[PathBuf]) {
    let names = files.iter().filter_map(|path| path.file_name()?.to_str());
    let names: Vec<&str> = names.collect();
    with_activity("share", |env, activity| {
        let array = JObjectArray::<JString>::new(env, names.len(), JString::null())?;
        for (at, name) in names.iter().enumerate() {
            let name = env.new_string(name)?;
            array.set_element(env, at, &name)?;
        }
        let method = jni_str!("shareFiles");
        let signature = jni_sig!("([Ljava/lang/String;)V");
        env.call_method(activity, method, signature, &[(&array).into()])?;
        Ok(())
    });
}

/// Opens the projects folder in the file browser of Android.
pub fn show_files() {
    with_activity("show files", |env, activity| {
        env.call_method(activity, jni_str!("showFiles"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

/// Calls the Java activity. An error goes to the log with the name `what`.
fn with_activity(what: &str, f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<()>) {
    let Some(app) = APP.get() else {
        return;
    };
    // SAFETY: the pointer is the Java VM of the process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| {
        let activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: the activity lives as long as `app`.
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity)? };
        f(env, &activity)
    });
    if let Err(e) = result {
        log_file::write(&format!("{what}: {e}"));
    }
}

/// Runs the app until the system stops it. `android_main` calls it.
pub fn run(android: AndroidApp) {
    // The files provider starts first, and it sets the private folder.
    if let Some(dir) = android.internal_data_path() {
        let _ = start_documents(dir);
    }
    let _ = APP.set(android);
    if let Some(dir) = projects::default_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = log_file::install(&dir.join(log_file::FILE_NAME));
    }
    trace::install();
    // The layers of a file take the styles of the sample.
    let result = ui::AppState::new(document::Document::sample()).and_then(|mut state| {
        state.set_android_host();
        if let Some(documents) = documents() {
            documents.set_events(state.system.clone());
        }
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
