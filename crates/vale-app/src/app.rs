//! The eframe wrapper and file dialogs.

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(any(target_os = "ios", target_os = "android"))]
use std::time::SystemTime;

use eframe::egui;

#[cfg(any(target_os = "ios", target_os = "android"))]
use crate::files::FileKind;
use crate::files::{ExportQueue, PickQueue};
#[cfg(any(target_os = "ios", target_os = "android"))]
use crate::files::{export_dir, new_folder};
use crate::gpu_info::GpuInfo;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use crate::projects::Location;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use crate::session::EXTENSION;
use crate::session::Session;
use crate::settings::Settings;
use crate::ui::{self, Action, AppState, desk};

/// What a file from the file picker of the system is for.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(dead_code))]
enum PickFor {
    #[default]
    Heightmap,
    /// The colors of the file go into the library of the ramps. The panel
    /// of the raster layer shows the note.
    Ramp(Option<vale_store::RasterId>),
    /// The image of the form of a new raster layer.
    RasterImage,
    /// A new symbol of the project.
    Symbol,
    /// The file of a new image layer.
    ImageLayer,
    /// A GeoJSON file of new vector layers.
    GeoJson,
}

#[cfg(any(target_os = "ios", target_os = "android"))]
impl PickFor {
    fn kind(self) -> FileKind {
        match self {
            PickFor::Heightmap | PickFor::RasterImage => FileKind::Heightmap,
            PickFor::Ramp(_) => FileKind::RampImage,
            PickFor::Symbol => FileKind::Symbol,
            PickFor::ImageLayer => FileKind::LayerImage,
            PickFor::GeoJson => FileKind::GeoJson,
        }
    }
}

/// The file picker of the system.
#[cfg(target_os = "ios")]
type Picker = crate::files::uikit::Picker;
#[cfg(target_os = "android")]
type Picker = crate::android::Picker;

/// Opens the file picker of the system for `to`. While another picker
/// shows, it does nothing.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn pick(picker: &Option<Picker>, pick_for: &mut PickFor, to: PickFor) {
    if picker.as_ref().is_some_and(|p| p.pick(to.kind())) {
        *pick_for = to;
    }
}

struct ValeApp {
    /// The observer of the life cycle of the app has the state too.
    state: Rc<RefCell<AppState>>,
    smoke_frames: Option<u64>,
    closing: bool,
    /// The files that the file picker of the system gave.
    picked: PickQueue,
    /// What the picked file is for.
    pick_for: PickFor,
    /// The ends of the hand-offs of export files to the Files app or to the
    /// save dialog of Android.
    exports: ExportQueue,
    /// The export files that the Files app or the save dialog of Android
    /// shows.
    sharing: Option<Vec<std::path::PathBuf>>,
    #[cfg(any(target_os = "ios", target_os = "android"))]
    picker: Option<Picker>,
    /// The families that the font picker of the system gave.
    #[cfg(target_os = "ios")]
    fonts: crate::font_picker::FontQueue,
    /// The labels that get the picked font.
    #[cfg(target_os = "ios")]
    font_for: Option<crate::ui::FontTarget>,
    #[cfg(target_os = "ios")]
    font_picker: Option<crate::font_picker::FontPicker>,
    #[cfg(target_os = "ios")]
    share_sheet: Option<crate::share_sheet::ShareSheet>,
    #[cfg(target_os = "ios")]
    _lifecycle: Option<crate::lifecycle::Observer>,
    #[cfg(target_os = "ios")]
    _background: Option<vale_shell::background::Worker>,
    #[cfg(target_os = "ios")]
    _keyboard: Option<crate::keyboard::uikit::Observer>,
    /// The reader of the camera region and the folding region.
    #[cfg(target_os = "ios")]
    reserved: Option<vale_shell::reserved::uikit::Reader>,
    #[cfg(target_os = "ios")]
    pointer: crate::pen::pointer::TouchPointer,
    /// Writes the actions and the caches of the app to the log file.
    probe: crate::log_file::Probe,
}

impl eframe::App for ValeApp {
    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::android::raw_input(ctx, raw_input);
    }

    #[cfg(target_os = "ios")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let Some(queue) = self.state.borrow().globe.pen.queue.clone() else {
            return;
        };
        let modifiers = ctx.input(|i| i.modifiers);
        let events = &mut raw_input.events;
        if self
            .pointer
            .rewrite(events, modifiers, |id| queue.is_pen(id))
        {
            crate::log_file::write("pointer: the pen took the pointer from another touch");
        }
        for event in events.iter() {
            if let egui::Event::Touch {
                id,
                phase: egui::TouchPhase::End | egui::TouchPhase::Cancel,
                ..
            } = event
            {
                queue.end(id.0);
            }
        }
    }

    /// On Android, eframe saves when the app goes to the background, and the
    /// system can stop the app there with no message.
    #[cfg(target_os = "android")]
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if let Ok(mut state) = self.state.try_borrow_mut()
            && let Err(err) = state.save_waiting()
        {
            crate::log_file::write(&format!("save: {err}"));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _span = tracing::info_span!("frame").entered();
        let state = &mut *self.state.borrow_mut();
        if state.settings.frame(ui.ctx().cumulative_frame_nr()) {
            ui.ctx().request_repaint();
        }
        state.poll_system();
        #[cfg(target_os = "ios")]
        if let Some(reader) = &self.reserved {
            let regions = reader.read();
            state.pad.camera = regions.camera;
            state.pad.fold = regions.fold;
        }
        #[cfg(target_os = "macos")]
        {
            state.reduce_motion = crate::ui::desk::platform_mac::reduce_motion();
        }
        #[cfg(target_os = "ios")]
        {
            state.reduce_motion = objc2_ui_kit::UIAccessibilityIsReduceMotionEnabled();
            state.text_size = crate::text_size::TextSize::system();
        }
        ui::draw(ui, state);
        self.probe.update(state);
        #[cfg(target_os = "android")]
        crate::android::copy_out(ui.ctx());

        let dropped = ui.ctx().input(|i| i.raw.dropped_files.clone());
        let paths = dropped.into_iter().map(|f| f.path().to_path_buf());
        // The start screen has no world that takes a file.
        let paths = paths.filter(|_| state.screen == ui::Screen::Editor);
        let (heightmaps, paths): (Vec<_>, Vec<_>) = paths.partition(|p| ui::is_heightmap_path(p));
        if !paths.is_empty() {
            state.run_action(Action::OpenFiles(paths));
        }
        // One image fills the globe, so the last one wins. The form of a
        // new raster layer takes it when the form reads a file.
        if let Some(path) = heightmaps.into_iter().next_back() {
            state.drop_heightmap(path);
        }

        for path in self.picked.take() {
            match std::mem::take(&mut self.pick_for) {
                PickFor::Heightmap => state.run_action(Action::ImportHeightmap(path)),
                PickFor::Ramp(id) => state.run_action(Action::ImportRamp(id, path)),
                PickFor::RasterImage => state.run_action(Action::RasterImage(path)),
                PickFor::Symbol => state.run_action(Action::AddSymbol(path)),
                PickFor::ImageLayer => state.run_action(Action::ImportImageLayer(path)),
                PickFor::GeoJson => state.run_action(Action::ImportGeoJson(path)),
            }
        }

        #[cfg(target_os = "ios")]
        for family in self.fonts.take() {
            if let Some(id) = self.font_for {
                state.run_action(Action::SetFont(id, family));
            }
        }

        for event in self.exports.take() {
            if let Some(paths) = self.sharing.take() {
                state.end_share(event, &paths);
                #[cfg(target_os = "android")]
                if event == crate::files::ExportEvent::Saved {
                    let note = crate::files::FileNote::Saved(state.status.clone());
                    state.system.set_file_note(Some(note));
                }
            }
        }
        #[cfg(target_os = "ios")]
        {
            if self.sharing.is_none() && !state.share.is_empty() {
                let paths = std::mem::take(&mut state.share);
                let shown = if state.to_share_sheet {
                    let sheet = self.share_sheet.as_ref();
                    sheet.map(|sheet| sheet.share(&paths, None))
                } else {
                    let picker = self.picker.as_ref();
                    picker.map(|picker| picker.export_file(&paths))
                };
                match shown {
                    // Another app can read a shared file after the sheet
                    // closes, so the app does not wait for the sheet.
                    Some(true) if state.to_share_sheet => {}
                    Some(true) => self.sharing = Some(paths),
                    // Another sheet shows. A later frame asks again.
                    Some(false) => {
                        state.share = paths;
                        let wait = std::time::Duration::from_millis(500);
                        ui.ctx().request_repaint_after(wait);
                    }
                    None => state.end_share(crate::files::ExportEvent::Cancelled, &paths),
                }
            }
        }
        // Android does not tell when the share sheet closes, so the app does
        // not wait for it.
        #[cfg(target_os = "android")]
        if !state.share.is_empty() {
            let paths = std::mem::take(&mut state.share);
            if state.to_share_sheet {
                crate::android::share_exports(&paths);
            } else {
                crate::android::save_exports(&paths);
                self.sharing = Some(paths);
            }
        }

        for action in std::mem::take(&mut state.actions) {
            match action {
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::ImportHeightmapDialog => {
                    pick(&self.picker, &mut self.pick_for, PickFor::Heightmap);
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::RasterImageDialog => {
                    pick(&self.picker, &mut self.pick_for, PickFor::RasterImage);
                }
                #[cfg(target_os = "ios")]
                Action::PickFont(id) => {
                    if let Some(picker) = &self.font_picker
                        && picker.pick()
                    {
                        self.font_for = Some(id);
                    }
                }
                #[cfg(target_os = "ios")]
                Action::ShareLog(from) => {
                    let files = crate::log_file::files_to_share();
                    crate::log_file::write("share log");
                    if let Some(sheet) = &self.share_sheet {
                        sheet.share(&files, Some(from));
                    }
                }
                #[cfg(target_os = "android")]
                Action::ShareLog(_) => {
                    crate::log_file::write("share log");
                    crate::android::share_files(&crate::log_file::files_to_share());
                }
                #[cfg(target_os = "android")]
                Action::ShowFiles => crate::android::show_files(),
                #[cfg(not(target_os = "ios"))]
                Action::PickFont(id) => {
                    state.font_dialog = Some(crate::ui::font_dialog::FontDialog::new(id));
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::AddSymbolDialog => {
                    pick(&self.picker, &mut self.pick_for, PickFor::Symbol);
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::ImageLayerDialog => {
                    pick(&self.picker, &mut self.pick_for, PickFor::ImageLayer);
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::GeoJsonDialog => {
                    pick(&self.picker, &mut self.pick_for, PickFor::GeoJson);
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::ImportRampDialog(id) => {
                    pick(&self.picker, &mut self.pick_for, PickFor::Ramp(id));
                }
                // The export goes to a temporary file. The system takes it
                // after the export is complete.
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::ExportRasterDialog(spec) => {
                    match new_folder(&export_dir(), SystemTime::now()) {
                        Ok(dir) => {
                            let path = dir.join(&spec.name);
                            state.run_action(Action::ExportRaster(spec, path));
                        }
                        Err(e) => state.status = format!("Could not export: {e}"),
                    }
                }
                #[cfg(any(target_os = "ios", target_os = "android"))]
                Action::ExportDialog(spec) => match new_folder(&export_dir(), SystemTime::now()) {
                    Ok(dir) => {
                        let path = match spec.is_folder() {
                            true => dir,
                            false => dir.join(spec.file_name()),
                        };
                        state.run_action(Action::ExportPages(spec, path));
                    }
                    Err(e) => state.status = format!("Could not export: {e}"),
                },
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::ExportRasterDialog(spec) => {
                    let (filter, exts) = spec.export.format.filter();
                    let picked = (rfd::FileDialog::new().set_file_name(&spec.name))
                        .add_filter(filter, exts)
                        .save_file();
                    if let Some(path) = picked {
                        state.run_action(Action::ExportRaster(spec, path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::OpenDialog => {
                    let picked = vale_shell::picker::pick_files("GeoJSON", &["geojson", "json"]);
                    if let Some(paths) = picked {
                        state.run_action(Action::OpenFiles(paths));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::ExportDialog(spec) => {
                    let picked = match spec.is_folder() {
                        true => rfd::FileDialog::new().pick_folder(),
                        false => {
                            let ext = spec.format.ext();
                            let filter = ext.to_ascii_uppercase();
                            (rfd::FileDialog::new().set_file_name(spec.file_name()))
                                .add_filter(filter, &[ext])
                                .save_file()
                        }
                    };
                    if let Some(path) = picked {
                        state.run_action(Action::ExportPages(spec, path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::ImportHeightmapDialog => {
                    let picked =
                        vale_shell::picker::pick_file("Heightmap", &["png", "tif", "tiff"]);
                    if let Some(path) = picked {
                        state.run_action(Action::ImportHeightmap(path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::RasterImageDialog => {
                    let picked = vale_shell::picker::pick_file("Image", &["png", "tif", "tiff"]);
                    if let Some(path) = picked {
                        state.run_action(Action::RasterImage(path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::AddSymbolDialog => {
                    let picked = vale_shell::picker::pick_file("SVG", &["svg"]);
                    if let Some(path) = picked {
                        state.run_action(Action::AddSymbol(path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::ImageLayerDialog => {
                    let picked =
                        vale_shell::picker::pick_file("Image", &["png", "tif", "tiff", "psd"]);
                    if let Some(path) = picked {
                        state.run_action(Action::ImportImageLayer(path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::GeoJsonDialog => {
                    let picked = vale_shell::picker::pick_file("GeoJSON", &["geojson", "json"]);
                    if let Some(path) = picked {
                        state.run_action(Action::ImportGeoJson(path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::ImportRampDialog(id) => {
                    let picked = vale_shell::picker::pick_file("Image", &["png", "jpg", "jpeg"]);
                    if let Some(path) = picked {
                        state.run_action(Action::ImportRamp(id, path));
                    }
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                Action::OpenProjectDialog => {
                    let mut dialog =
                        rfd::FileDialog::new().add_filter("Vale project", &[EXTENSION]);
                    if let Some(dir) = state.projects.dir(Location::Local) {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.pick_file() {
                        state.run_action(Action::OpenWorld(path));
                    }
                }
                other => state.run_action(other),
            }
        }

        let save = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
        if ui.ctx().input_mut(|i| i.consume_shortcut(&save)) {
            state.run_action(Action::Save);
        }

        // A control changes the state after it draws, in the frame of the
        // input. One more frame shows the change. A touch screen sends no
        // hover events, so no other event draws that frame.
        if ui.ctx().input(|i| !i.events.is_empty()) {
            ui.ctx().request_repaint();
        }

        // One drag of a control is one save, and thus one undo step.
        let hold = ui.ctx().input(|i| i.pointer.any_down());
        if let Some(wait) = state.save_tick(hold, std::time::Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }

        if state.restart && !self.closing {
            self.closing = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        if let Some(n) = self.smoke_frames {
            ui.ctx().request_repaint();
            if state.frames >= n && !self.closing {
                self.closing = true;
                println!("smoke: {} frames", state.frames);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn on_exit(&mut self) {
        let state = &mut *self.state.borrow_mut();
        state.save_resume();
        if !state.save_now() {
            eprintln!("vale-app: {}", state.status);
        }
    }
}

/// Makes the controls large enough for a finger.
pub fn apply_touch_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.interact_size = egui::vec2(48.0, 38.0);
        style.spacing.button_padding = egui::vec2(12.0, 8.0);
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.icon_width = 22.0;
        for (text_style, font) in &mut style.text_styles {
            font.size = match text_style {
                egui::TextStyle::Heading => 19.0,
                egui::TextStyle::Small => 12.0,
                egui::TextStyle::Monospace => 13.0,
                _ => 15.0,
            };
        }
    });
}

/// Opens the window and runs until it closes. With `restore`, the window
/// opens on the project and the view of the last run.
pub fn run_window(
    state: AppState,
    size: (f64, f64),
    smoke_frames: Option<u64>,
    session: Option<Session>,
    restore: bool,
) -> anyhow::Result<()> {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([size.0 as f32, size.1 as f32])
        .with_title("Vale");
    let mut state = state;
    let forced = std::mem::take(&mut state.settings.forced);
    state.settings = Settings::start(
        crate::projects::default_state_dir(),
        cfg!(target_os = "windows"),
        eframe::egui_wgpu::wgpu::Backends::from_env().is_some(),
    );
    state.settings.forced = forced;
    if state.settings.failed().is_some() {
        state.settings_page = Some(Default::default());
    }
    #[cfg_attr(not(target_os = "android"), expect(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport: desk::frame::setup_viewport(viewport, state.layout, state.desk.platform),
        wgpu_options: crate::trace::wgpu_options(state.settings.started()),
        ..Default::default()
    };
    #[cfg(target_os = "android")]
    crate::android::configure(&mut options);
    state.session = session;
    state.wait_steps = false;
    let app = ValeApp {
        state: Rc::new(RefCell::new(state)),
        smoke_frames,
        closing: false,
        picked: PickQueue::default(),
        pick_for: PickFor::default(),
        exports: ExportQueue::default(),
        sharing: None,
        #[cfg(any(target_os = "ios", target_os = "android"))]
        picker: None,
        #[cfg(target_os = "ios")]
        fonts: Default::default(),
        #[cfg(target_os = "ios")]
        font_for: None,
        #[cfg(target_os = "ios")]
        font_picker: None,
        #[cfg(target_os = "ios")]
        share_sheet: None,
        #[cfg(target_os = "ios")]
        _lifecycle: None,
        #[cfg(target_os = "ios")]
        _background: None,
        #[cfg(target_os = "ios")]
        _keyboard: None,
        #[cfg(target_os = "ios")]
        reserved: None,
        #[cfg(target_os = "ios")]
        pointer: Default::default(),
        probe: Default::default(),
    };
    let state = app.state.clone();
    eframe::run_native(
        "Vale",
        options,
        Box::new(|cc| {
            #[cfg_attr(not(any(target_os = "ios", target_os = "android")), expect(unused_mut))]
            let mut app = app;
            {
                let state = &mut *app.state.borrow_mut();
                if let Some(render_state) = &cc.wgpu_render_state {
                    state.gpu = GpuInfo::new(&render_state.adapter.get_info());
                    crate::gpu_info::log_gpu(&render_state.device, &state.gpu);
                    let dir = crate::projects::default_state_dir();
                    crate::pipeline_cache::install(render_state, dir);
                    // The globe starts its compiles here.
                    match restore {
                        true => {
                            let flat = state.restores_flat();
                            state.globe.attach_view(render_state, flat);
                        }
                        false => state.globe.attach(render_state),
                    }
                    crate::trace::attach_gpu(render_state);
                    // A trace of the whole run started before the project.
                    if crate::trace::running_seconds().is_some() {
                        crate::trace::name_layers(&state.doc.project);
                    }
                    state.map_renderer = crate::ui::map_texture::MapRenderer::new(render_state);
                }
                // The renderer gives the largest face size, so it comes first.
                if restore {
                    state.restore();
                }
                // The renderer can take away a heightmap that is too large.
                state.sync_globe();
                if state.session.is_some() {
                    state.note_lost_rasters();
                }
                if cfg!(any(target_os = "ios", target_os = "android")) {
                    apply_touch_style(&cc.egui_ctx);
                }
                if state.layout == crate::ui::Layout::Desktop {
                    desk::frame::install(cc, state);
                    desk::native_menu::install(&cc.egui_ctx, state);
                }
            }
            let ctx = cc.egui_ctx.clone();
            let system = app.state.borrow().system.clone();
            system.set_wake(Box::new(move || ctx.request_repaint()));
            let ctx = cc.egui_ctx.clone();
            let wake = Box::new(move || ctx.request_repaint());
            app.state.borrow().globe.set_wake(wake);
            #[cfg(target_os = "android")]
            {
                crate::android::set_context(cc.egui_ctx.clone());
                let (picked, exports) = (app.picked.clone(), app.exports.clone());
                let picker = crate::android::Picker::new(picked, exports, system);
                app.picker = Some(picker);
            }
            #[cfg(target_os = "ios")]
            {
                use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
                let handle = cc.window_handle().map(|handle| handle.as_raw());
                if let Ok(RawWindowHandle::UiKit(handle)) = handle {
                    let queue = crate::pen::PenQueue::default();
                    app.state.borrow_mut().globe.pen.queue = Some(queue.clone());
                    crate::pen::uikit::install(handle.ui_view, cc.egui_ctx.clone(), queue);
                    let ctx = cc.egui_ctx.clone();
                    let wake = Box::new(move || ctx.request_repaint());
                    app._keyboard = crate::keyboard::uikit::Observer::new(handle.ui_view, wake);
                    let ctx = cc.egui_ctx.clone();
                    let wake = Box::new(move || ctx.request_repaint());
                    app.reserved = vale_shell::reserved::uikit::Reader::new(handle.ui_view, wake);
                    let (picked, ctx) = (app.picked.clone(), cc.egui_ctx.clone());
                    let exports = app.exports.clone();
                    app.picker = handle.ui_view_controller.and_then(|controller| {
                        let wake = move || ctx.request_repaint();
                        crate::files::uikit::Picker::new(controller, picked, exports, wake)
                    });
                    if let Some(controller) = handle.ui_view_controller {
                        vale_shell::reserved::uikit::defer_right_edge(controller);
                    }
                    let (fonts, ctx) = (app.fonts.clone(), cc.egui_ctx.clone());
                    app.font_picker = handle.ui_view_controller.and_then(|controller| {
                        let wake = move || ctx.request_repaint();
                        crate::font_picker::FontPicker::new(controller, fonts, wake)
                    });
                    app.share_sheet = handle
                        .ui_view_controller
                        .and_then(crate::share_sheet::ShareSheet::new);
                }
                let shared = app.state.clone();
                // A frame can hold the state. The frame then saves.
                let save = Box::new(move || {
                    vale_terrain::GpuParticles::pause(true);
                    if let Ok(mut state) = shared.try_borrow_mut()
                        && let Err(e) = state.save_waiting()
                    {
                        state.status = format!("Could not save project: {e}");
                    }
                });
                app._lifecycle = crate::lifecycle::Observer::new(save);
                let (shared, ctx) = (app.state.clone(), cc.egui_ctx.clone());
                let step = Box::new(move || {
                    let more = (shared.try_borrow_mut())
                        .is_ok_and(|mut state| state.export_in_background());
                    if !more {
                        // The first frame of the foreground goes on.
                        ctx.request_repaint();
                    }
                    more
                });
                app._background = vale_shell::background::Worker::new(step);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let restart = state.borrow().restart;
    // The project file closes before the next run opens it.
    drop(state);
    if restart {
        start_again()?;
    }
    Ok(())
}

/// Starts the app again with the arguments of this run.
fn start_again() -> anyhow::Result<()> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(std::env::args_os().skip(1)).spawn()?;
    Ok(())
}
