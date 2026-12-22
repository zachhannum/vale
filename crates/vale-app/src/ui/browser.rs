//! The start screen: the list of the projects, and the dialogs that rename
//! and delete a project. The iPad layout draws its own screen from the same
//! state.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use eframe::egui::{self, Id, Modal, Sense, Vec2, vec2};

use super::world_form::{self, WorldForm};
use super::{Action, AppState, Layout, pad};
use crate::files::{Availability, Files, Version};
use crate::projects::{self, Blocked, Entry, Locations};

/// The edge of the picture of a project, in points.
const PICTURE: f32 = 200.0;
/// The space between two cards, in points.
const GAP: f32 = 24.0;
/// The top of the world form in the plain layout, below its tool bar.
pub const PLAIN_TOP: f32 = 48.0;
/// The space between the window and the list, in points.
const MARGIN: i8 = 32;

/// The title of the dialog with the error of a file.
pub const PROBLEM_TITLE: &str = "Cannot read file";
/// The button that opens a file that the list cannot read. The open can
/// repair a file that the app did not close.
pub const TRY_OPEN: &str = "Open anyway";

/// The title of the dialog of a file that this app cannot open.
pub const BLOCKED_TITLE: &str = "Cannot open world";

/// The title of the dialog with the error of a file.
pub fn problem_title(blocked: bool) -> &'static str {
    if blocked {
        BLOCKED_TITLE
    } else {
        PROBLEM_TITLE
    }
}

/// The text of the dialog with the error of a file.
pub fn dialog_text(path: &Path, error: &str, blocked: bool) -> String {
    match blocked {
        true => error.to_string(),
        false => problem_text(path, error),
    }
}

/// The name of the file and the whole error.
pub fn problem_text(path: &Path, error: &str) -> String {
    let file = path.file_name().unwrap_or(path.as_os_str());
    format!("{}: {error}", file.to_string_lossy())
}

/// A dialog that waits for an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Rename {
        path: PathBuf,
        /// The text of the field.
        name: String,
        /// The field had the focus one time.
        focused: bool,
    },
    Delete {
        path: PathBuf,
        name: String,
    },
    /// The whole error of a file that the app cannot read.
    Problem {
        path: PathBuf,
        error: String,
        /// The format of the file is not the format of this app, so an open
        /// cannot read it either.
        blocked: bool,
    },
    /// The versions of a file that two devices changed.
    Versions {
        path: PathBuf,
        name: String,
        /// The time of the version of this device.
        modified: Option<SystemTime>,
        others: Vec<Version>,
    },
    /// Another device changed the file of the open project, which has
    /// changes of its own.
    SourceChanged {
        name: String,
    },
}

/// The title of the dialog with the versions of a file.
pub const VERSIONS_TITLE: &str = "Conflicting versions";
pub const VERSIONS_TEXT: &str = "This world was changed on two devices. Choose the version to keep. The other versions will be deleted.";

/// The dialog that asks which version of the open project stays.
pub const CHANGED_TITLE: &str = "World changed on another device";
pub const CHANGED_TEXT: &str =
    "Another device saved a newer version of this world. Your changes here are not in it.";
pub const USE_OTHER: &str = "Use other version";
pub const KEEP_BOTH: &str = "Keep both";

/// The screen that waits for the download of a project.
pub const WAIT_HINT: &str = "A newer version is in iCloud Drive.";
pub const OPEN_THIS_COPY: &str = "Open this copy";

/// The name of the button that keeps a version.
pub fn keep_name(device: &str, modified: Option<SystemTime>) -> String {
    match modified {
        Some(time) => format!("Keep {device}, {}", projects::time_text(time)),
        None => format!("Keep {device}"),
    }
}

/// The name of this device in the list of the versions.
pub fn this_device(pad: bool) -> &'static str {
    match (pad, projects::phone()) {
        (true, true) => "this iPhone",
        (true, false) => "this iPad",
        (false, _) => "this computer",
    }
}

/// The buttons of the dialog with the versions: the name, and the version
/// that the button keeps.
pub fn version_buttons(
    modified: Option<SystemTime>,
    others: &[Version],
    pad: bool,
) -> Vec<(String, Option<usize>)> {
    let mut buttons = vec![(keep_name(this_device(pad), modified), None)];
    let other = |(index, version): (usize, &Version)| {
        (keep_name(&version.device, version.modified), Some(index))
    };
    buttons.extend(others.iter().enumerate().map(other));
    buttons
}

/// The line below the name of a project, and `true` if the line is a
/// warning. `pad`: the device is an iPad.
pub fn info_line(entry: &Entry, pad: bool, locations: bool) -> (String, bool) {
    let (text, warning) = match (&entry.error, entry.availability) {
        (Some(_), _) => {
            let line = entry.blocked.map_or("Cannot read file", Blocked::line);
            return (line.to_string(), true);
        }
        (None, Availability::InCloud) => ("Not downloaded".to_string(), false),
        (None, Availability::Downloading) => ("Downloading…".to_string(), false),
        (None, Availability::Here | Availability::Stale) if !entry.conflicts.is_empty() => {
            (format!("{} versions", entry.conflicts.len() + 1), true)
        }
        (None, Availability::Here | Availability::Stale) => {
            let date = entry.modified.map(projects::date_text);
            (date.unwrap_or_default(), false)
        }
    };
    let text = match (locations, text.is_empty()) {
        (false, _) => text,
        (true, true) => entry.location.label(pad).to_string(),
        (true, false) => format!("{} · {text}", entry.location.label(pad)),
    };
    (text, warning)
}

/// Acts on a tap on a project that the app can read.
pub fn open_entry(state: &mut AppState, entry: &Entry) {
    if !entry.availability.on_device() {
        state.actions.push(Action::Download(entry.path.clone()));
    } else if !entry.conflicts.is_empty() {
        state.browser.dialog = Some(Dialog::Versions {
            path: entry.path.clone(),
            name: entry.name.clone(),
            modified: entry.modified,
            others: entry.conflicts.clone(),
        });
    } else {
        state.actions.push(Action::OpenWorld(entry.path.clone()));
    }
}

/// The open menu of the actions of one project, in the iPad layout.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionsMenu {
    pub path: PathBuf,
    /// The button that opened the menu, or the card of a long press.
    pub button: egui::Rect,
}

#[derive(Default)]
pub struct BrowserState {
    pub menu: Option<ActionsMenu>,
    /// The project of the card whose long press opened the menu, until the
    /// finger lifts. The end of that press does not open the project.
    pub held: Option<PathBuf>,
    /// The projects of the folder at the last read.
    pub entries: Vec<Entry>,
    /// The pictures of the entries that the screen showed.
    textures: HashMap<PathBuf, egui::TextureHandle>,
    pub dialog: Option<Dialog>,
    /// The time of the last read of the folders while a download runs.
    pub polled: Option<Instant>,
}

impl BrowserState {
    /// Reads the projects folders again.
    pub fn reload(&mut self, locations: &Locations, files: &dyn Files) {
        self.entries = locations.list(files);
        self.textures.clear();
        self.menu = None;
    }

    /// The count of the pictures that the screen showed.
    pub fn picture_count(&self) -> usize {
        self.textures.len()
    }

    /// Opens the dialog that asks for a new name of a project.
    pub fn ask_rename(&mut self, path: PathBuf, name: String) {
        self.dialog = Some(Dialog::Rename {
            path,
            name,
            focused: false,
        });
    }

    /// Opens the dialog that asks before a project is removed.
    pub fn ask_delete(&mut self, path: PathBuf, name: String) {
        self.dialog = Some(Dialog::Delete { path, name });
    }

    /// Opens the dialog with the error of an entry.
    pub fn show_entry_problem(&mut self, entry: &Entry, error: &str) {
        self.dialog = Some(match entry.blocked {
            Some(blocked) => Dialog::Problem {
                path: entry.path.clone(),
                error: blocked.text().to_string(),
                blocked: true,
            },
            None => Dialog::Problem {
                path: entry.path.clone(),
                error: error.to_string(),
                blocked: false,
            },
        });
    }

    /// The picture of an entry as a texture.
    pub fn texture(&mut self, ctx: &egui::Context, entry: &Entry) -> Option<egui::TextureHandle> {
        let picture = entry.thumbnail.as_ref()?;
        let load = || {
            let size = [picture.width as usize, picture.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
            let name = format!("project {}", entry.path.display());
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        Some(
            self.textures
                .entry(entry.path.clone())
                .or_insert_with(load)
                .clone(),
        )
    }
}

/// Draws the start screen.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    if state.layout == Layout::Pad {
        pad::browser::draw(ui, state);
        return;
    }
    // The test harness puts a margin around the UI. See `ui::draw`.
    let screen = ui.ctx().content_rect();
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        let frame = egui::Frame::central_panel(ui.style()).inner_margin(MARGIN);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Worlds");
                ui.add_space(16.0);
                if ui.button(world_form::NEW_WORLD).clicked() {
                    state.world_form = Some(WorldForm::new_world());
                }
                if state.file_buttons && ui.button("Open file…").clicked() {
                    state.actions.push(Action::OpenProjectDialog);
                }
            });
            if !state.status.is_empty() {
                ui.label(&state.status);
            }
            ui.add_space(16.0);
            if state.browser.entries.is_empty() {
                ui.weak("No worlds yet. Click \"New world…\" to create one.");
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    let entries = state.browser.entries.clone();
                    let columns = ((ui.available_width() + GAP) / (PICTURE + GAP)).floor();
                    for row in entries.chunks((columns as usize).max(1)) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            for entry in row {
                                card(ui, state, entry);
                            }
                        });
                        ui.add_space(GAP);
                    }
                });
        });
    });
    dialogs(ui, state);
    world_form::window(ui.ctx(), state, ui.ctx().content_rect().top() + PLAIN_TOP);
    super::settings_page::window(ui.ctx(), state, ui.ctx().content_rect().top() + PLAIN_TOP);
}

/// One project: the picture, the name, the date, and the buttons.
fn card(ui: &mut egui::Ui, state: &mut AppState, entry: &Entry) {
    let texture = state.browser.texture(ui.ctx(), entry);
    let readable = entry.error.is_none();
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(vec2(PICTURE, 0.0), layout, |ui| {
        ui.set_width(PICTURE);
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let sense = if readable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, picture) = ui.allocate_exact_size(Vec2::splat(PICTURE), sense);
        let label = format!("Open {}", entry.name);
        picture
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, readable, &label));
        let visuals = ui.style().interact(&picture);
        ui.painter().rect_filled(rect, 8.0, visuals.weak_bg_fill);
        match &texture {
            Some(texture) => {
                egui::Image::new(texture).paint_at(ui, rect);
            }
            // A file of an older version has no picture until it is open
            // one time.
            None => {
                let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
                ui.painter()
                    .circle_stroke(rect.center(), 0.45 * PICTURE, stroke);
            }
        }
        if picture.hovered() || picture.has_focus() {
            let stroke = ui.visuals().selection.stroke;
            let kind = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(rect, 8.0, stroke, kind);
        }
        if picture.clicked() {
            open_entry(state, entry);
        }

        ui.strong(&entry.name);
        let locations = state.projects.available().len() > 1;
        let (line, warning) = info_line(entry, false, locations);
        match &entry.error {
            Some(error) => {
                if ui.link(line).clicked() {
                    state.browser.show_entry_problem(entry, error);
                }
            }
            None if warning => {
                ui.colored_label(ui.visuals().warn_fg_color, line);
            }
            None => {
                ui.weak(line);
            }
        }
        let readable = readable && entry.availability == Availability::Here;
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 6.0;
            let (path, name) = (entry.path.clone(), entry.name.clone());
            if ui
                .add_enabled(readable, egui::Button::new("Rename"))
                .clicked()
            {
                state.browser.ask_rename(path.clone(), name.clone());
            }
            if ui
                .add_enabled(readable, egui::Button::new("Duplicate"))
                .clicked()
            {
                state.actions.push(Action::CopyProject(path.clone()));
            }
            if ui.button("Delete").clicked() {
                state.browser.ask_delete(path, name);
            }
        });
    });
}

/// Draws the open dialog. The editor calls this too, for the File menu.
pub fn dialogs(ui: &mut egui::Ui, state: &mut AppState) {
    let Some(dialog) = &mut state.browser.dialog else {
        return;
    };
    // The iPad layout draws this dialog over its workspaces.
    let pad = state.layout == crate::ui::Layout::Pad;
    if pad && matches!(dialog, Dialog::SourceChanged { .. }) {
        return;
    }
    let ctx = ui.ctx().clone();
    let mut close = false;
    let mut action = None;
    match dialog {
        Dialog::Problem {
            path,
            error,
            blocked,
        } => {
            let modal = Modal::new(Id::new("project_problem")).show(&ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(problem_title(*blocked));
                ui.label(dialog_text(path, error, *blocked));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    if !*blocked && ui.button(TRY_OPEN).clicked() {
                        action = Some(Action::OpenWorld(path.clone()));
                    }
                });
            });
            close |= modal.should_close();
        }
        Dialog::Versions {
            path,
            name,
            modified,
            others,
        } => {
            let modal = Modal::new(Id::new("project_versions")).show(&ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(format!("{VERSIONS_TITLE}: {name}"));
                ui.label(VERSIONS_TEXT);
                ui.add_space(8.0);
                for (text, keep) in version_buttons(*modified, others, false) {
                    if ui.button(text).clicked() {
                        action = Some(Action::KeepVersion(path.clone(), keep));
                    }
                }
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
            close |= modal.should_close();
        }
        Dialog::SourceChanged { name } => {
            // The dialog has no close, because the changes wait for an answer.
            Modal::new(Id::new("source_changed")).show(&ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(format!("{CHANGED_TITLE}: {name}"));
                ui.label(CHANGED_TEXT);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(USE_OTHER).clicked() {
                        action = Some(Action::UseOtherVersion);
                    }
                    if ui.button(KEEP_BOTH).clicked() {
                        action = Some(Action::KeepBoth);
                    }
                });
            });
        }
        Dialog::Delete { path, name } => {
            let modal = Modal::new(Id::new("delete_project")).show(&ctx, |ui| {
                ui.set_width(320.0);
                ui.heading(format!("Delete {name}?"));
                ui.label("The world and its undo history will be deleted. This cannot be undone.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    if ui.button("Delete world").clicked() {
                        action = Some(Action::DeleteProject(path.clone()));
                    }
                });
            });
            close |= modal.should_close();
        }
        Dialog::Rename {
            path,
            name,
            focused,
        } => {
            let modal = Modal::new(Id::new("rename_project")).show(&ctx, |ui| {
                ui.set_width(320.0);
                ui.heading("Rename world");
                let field = egui::TextEdit::singleline(name).desired_width(f32::INFINITY);
                let field = ui.add(field);
                if !*focused {
                    *focused = true;
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    let valid = !name.trim().is_empty();
                    let save = ui.add_enabled(valid, egui::Button::new("Save name"));
                    if valid && (save.clicked() || enter) {
                        action = Some(Action::RenameProject(path.clone(), name.clone()));
                    }
                });
            });
            close |= modal.should_close();
        }
    }
    if let Some(action) = action {
        state.actions.push(action);
        close = true;
    }
    if close {
        state.browser.dialog = None;
    }
}
