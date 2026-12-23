//! The start of the app on Android, the state that the Java activity sends
//! (the window insets, the height of the soft keyboard, and the back
//! gesture), and the services of Android: the document picker, the share
//! sheet, and the clipboard.

use std::fs::File;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::SystemTime;

use eframe::egui;
use jni::objects::{JObject, JObjectArray, JString};
use jni::strings::JNIStr;
use jni::{Env, JavaVM, jni_sig, jni_str};

pub use winit::platform::android::activity::AndroidApp;

use crate::documents::Documents;
use crate::files::{self, ExportEvent, ExportQueue, FileKind, FileNote, PickQueue, SystemEvents};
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

/// Gives egui the safe area, the back gesture as a press of the back key, and
/// the clipboard of Android in each paste.
/// Gives the app the height of the soft keyboard.
pub fn raw_input(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let pixels = INSETS.each_ref().map(|i| i.load(Ordering::Relaxed));
    raw_input.safe_area_insets = Some(safe_area(pixels, ctx.pixels_per_point()));
    let keyboard = KEYBOARD.load(Ordering::Relaxed);
    if keyboard >= 0 {
        keyboard::set_cover(Some(keyboard as f32 / ctx.pixels_per_point()));
    }
    for event in &mut raw_input.events {
        if let egui::Event::Paste(text) = event {
            *text = clipboard().unwrap_or_default().replace("\r\n", "\n");
        }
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

/// The queues that the results of the document picker and of the share sheet
/// go to.
struct Host {
    picked: PickQueue,
    exports: ExportQueue,
    system: SystemEvents,
}

static HOST: OnceLock<Host> = OnceLock::new();
static DOCUMENTS: OnceLock<Documents> = OnceLock::new();
/// True: the document picker shows, or a copy of its file runs.
static PICKING: AtomicBool = AtomicBool::new(false);

/// The document picker of Android.
pub struct Picker(());

impl Picker {
    pub fn new(picked: PickQueue, exports: ExportQueue, system: SystemEvents) -> Picker {
        let _ = HOST.set(Host {
            picked,
            exports,
            system,
        });
        Picker(())
    }

    /// Shows the files of the kind. Returns `false` while an earlier pick
    /// runs.
    pub fn pick(&self, kind: FileKind) -> bool {
        if PICKING.swap(true, Ordering::Relaxed) {
            return false;
        }
        let shown = with_activity("pick file", |env, activity| {
            let types = strings(env, kind.mime_types())?;
            let signature = jni_sig!("([Ljava/lang/String;)V");
            env.call_method(
                activity,
                jni_str!("pickFile"),
                signature,
                &[(&types).into()],
            )?;
            Ok(())
        });
        if shown.is_none() {
            PICKING.store(false, Ordering::Relaxed);
        }
        shown.is_some()
    }
}

/// Copies the picked file, and gives the copy to the app. The caller keeps
/// `file` open.
pub fn import_picked(file: BorrowedFd, name: Option<&str>, mime: Option<&str>) {
    // Android can give the result to a new process, which did not ask for it.
    if !PICKING.load(Ordering::Relaxed) {
        return;
    }
    let Some(host) = HOST.get() else {
        return;
    };
    let name = files::kind::import_name(name, mime);
    // A cloud service can send the file slowly.
    host.system
        .set_file_note(Some(FileNote::Copying(name.clone())));
    let copy = || -> io::Result<PathBuf> {
        let folder = files::new_folder(&files::import_dir(), SystemTime::now())?;
        let path = folder.join(&name);
        let mut from = File::from(file.try_clone_to_owned()?);
        io::copy(&mut from, &mut File::create(&path)?)?;
        Ok(path)
    };
    match copy() {
        Ok(path) => {
            PICKING.store(false, Ordering::Relaxed);
            log_file::write("pick file: copied");
            host.picked.push([path]);
            host.system.set_file_note(None);
        }
        Err(e) => end_pick(Some(&e.to_string())),
    }
}

/// Ends a pick with no file. `None`: the user cancelled it.
pub fn end_pick(error: Option<&str>) {
    PICKING.store(false, Ordering::Relaxed);
    if let Some(error) = error {
        log_file::write(&format!("pick file: {error}"));
        if let Some(host) = HOST.get() {
            host.system.set_file_note(Some(FileNote::ImportFailed));
        }
    }
}

/// The end of `save_exports`. `saved` is false if the user picked no place or
/// if the copy failed.
pub fn end_save(saved: bool) {
    let (text, event) = match saved {
        true => ("saved", ExportEvent::Saved),
        false => ("not saved", ExportEvent::Cancelled),
    };
    log_file::write(&format!("save export: {text}"));
    if let Some(host) = HOST.get() {
        host.exports.push(event);
    }
    redraw();
}

/// The system has little free memory.
pub fn low_memory() {
    if let Some(host) = HOST.get() {
        host.system.warn_memory();
    }
}

/// Asks for a place on the device and copies the export files there.
/// `end_save` gets the result.
pub fn save_exports(paths: &[PathBuf]) {
    hand_off("save export", jni_str!("saveExports"), paths);
}

/// Opens the share sheet with export files.
pub fn share_exports(paths: &[PathBuf]) {
    hand_off("share export", jni_str!("shareExports"), paths);
}

/// Opens the share sheet with files of the projects folder.
pub fn share_files(paths: &[PathBuf]) {
    let names = paths.iter().filter_map(|path| path.file_name()?.to_str());
    let names: Vec<&str> = names.collect();
    if names.is_empty() {
        return;
    }
    with_activity("share files", |env, activity| {
        let names = strings(env, &names)?;
        let signature = jni_sig!("([Ljava/lang/String;)V");
        let args = [(&names).into()];
        env.call_method(activity, jni_str!("shareFiles"), signature, &args)?;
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

/// Gives export files and their MIME type to a method of the activity.
fn hand_off(what: &'static str, method: &'static JNIStr, paths: &[PathBuf]) {
    let Some(first) = paths.first() else {
        return;
    };
    let mime = files::kind::export_mime_type(first);
    let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
    with_activity(what, |env, activity| {
        let names = strings(env, &names)?;
        let mime = env.new_string(mime)?;
        let signature = jni_sig!("([Ljava/lang/String;Ljava/lang/String;)V");
        let args = [(&names).into(), (&mime).into()];
        env.call_method(activity, method, signature, &args)?;
        Ok(())
    });
}

/// Puts a text on the clipboard of Android.
pub fn set_clipboard(text: &str) {
    with_activity("copy", |env, activity| {
        let text = env.new_string(text)?;
        let signature = jni_sig!("(Ljava/lang/String;)V");
        env.call_method(
            activity,
            jni_str!("setClipboardText"),
            signature,
            &[(&text).into()],
        )?;
        Ok(())
    });
}

/// The text on the clipboard of Android.
pub fn clipboard() -> Option<String> {
    with_activity("paste", |env, activity| {
        let signature = jni_sig!("()Ljava/lang/String;");
        let text = env
            .call_method(activity, jni_str!("clipboardText"), signature, &[])?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let text = env.cast_local::<JString>(text)?;
        Ok(Some(text.try_to_string(env)?))
    })
    .flatten()
}

/// True if the clipboard of Android has a text.
pub fn clipboard_has_text() -> bool {
    with_activity("look at the clipboard", |env, activity| {
        env.call_method(activity, jni_str!("hasClipboardText"), jni_sig!("()Z"), &[])?
            .z()
    })
    .unwrap_or(false)
}

/// Copies the text that egui puts on the clipboard of the window in this
/// frame to the clipboard of Android. The clipboard of the window is private
/// to eframe, and eframe gives a paste event only if it has a text. A space
/// makes sure of that, and `raw_input` puts the real text into the event.
pub fn copy_out(ctx: &egui::Context) {
    let copied = ctx.output(|o| {
        let mut texts = o.commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        texts.next_back()
    });
    if let Some(text) = copied {
        set_clipboard(&text);
    }
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !STARTED.swap(true, Ordering::Relaxed) {
        ctx.copy_text(" ".to_string());
    }
}

/// A Java array of strings.
fn strings<'l>(
    env: &mut Env<'l>,
    texts: &[&str],
) -> jni::errors::Result<JObjectArray<'l, JString<'l>>> {
    let array = JObjectArray::<JString>::new(env, texts.len(), JString::null())?;
    for (at, text) in texts.iter().enumerate() {
        // Each element frees its reference, so a long list fits.
        let text = env.new_string(text)?;
        array.set_element(env, at, &text)?;
        env.delete_local_ref(text);
    }
    Ok(array)
}

/// Calls the Java activity. An error goes to the log with the name `what`,
/// and the result is then `None`.
fn with_activity<T>(
    what: &str,
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = APP.get()?;
    // SAFETY: the pointer is the Java VM of the process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| {
        let activity = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: the activity lives as long as `app`.
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity)? };
        let result = f(env, &activity);
        // The next call into Java must not start with an exception.
        if env.exception_check() {
            env.exception_clear();
        }
        result
    });
    match result {
        Ok(value) => Some(value),
        Err(e) => {
            log_file::write(&format!("{what}: {e}"));
            None
        }
    }
}

/// Sets the private folder of the app, and returns the documents of its
/// projects folder. The files provider can call it before the app runs.
pub fn start_documents(private: PathBuf) -> io::Result<&'static Documents> {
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

/// Runs the app until the system stops it. `android_main` calls it.
pub fn run(android: AndroidApp) {
    // The files provider starts first, and it sets the private folder.
    if let Some(dir) = android.internal_data_path() {
        let _ = start_documents(dir);
    }
    let _ = APP.set(android);
    // No other app gets a file of the last run after the system stopped it.
    let _ = std::fs::remove_dir_all(files::import_dir());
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
