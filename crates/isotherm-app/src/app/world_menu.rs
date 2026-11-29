//! The world menu card at the top left of a world: the Worlds button, and
//! the world name with the world menu. World file info shows the file.

use std::path::Path;

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, BODY_PAD, Controls, PANEL_ROW};

use super::start::{label_at, one_line, scrim, secondary};
use super::{
    DUPLICATE, Dialog, IsothermApp, MARGIN, MENU_WIDTH, RENAME, WORLDS, Workspace, worlds,
};

/// The name of the button that opens the world menu.
pub const WORLD_MENU: &str = "World menu";
pub const EXPORT: &str = "Export…";
pub const FILE_INFO: &str = "World file info";
pub const FILE: &str = "File";
pub const FOLDER: &str = "Folder";
pub const SIZE: &str = "Size";
pub const MODIFIED: &str = "Modified";
pub const DONE: &str = "Done";

/// The widest text of the world name on its button.
const NAME_WIDTH: f32 = 180.0;
const INFO_WIDTH: f32 = 420.0;
/// The width of the labels of World file info.
const INFO_LABEL: f32 = 96.0;

/// The size of a file as macOS shows it, in units of 1,000 bytes, for
/// example "1.2 MB".
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

/// The state of the world menu.
#[derive(Default)]
pub struct WorldMenu {
    /// The button of the open menu.
    pub open: Option<Rect>,
    /// World file info is open.
    pub info: bool,
}

/// The rows of World file info.
pub struct FileInfo {
    pub file: String,
    pub folder: String,
    /// The folder of the file, for the desktop.
    pub path: String,
    pub size: String,
    pub modified: String,
}

/// A button that fills `rect` with a text and a chevron.
fn name_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    text: &str,
    font: egui::FontId,
    open: bool,
    enabled: bool,
) -> egui::Response {
    let resp = widgets::hit(
        ui,
        controls,
        rect,
        WORLD_MENU,
        Sense::click(),
        enabled,
        Some(open),
    );
    if open || resp.is_pointer_button_down_on() {
        let back = rect.shrink(widgets::HIGHLIGHT_INSET);
        ui.painter()
            .rect_filled(back, theme::capsule(back), theme::raise());
    }
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 21.0, rect.center().y), vec2(18.0, 18.0));
    let width = chevron.left() - 4.0 - rect.left() - 14.0;
    let color = widgets::fade(theme::TEXT, enabled);
    let galley = one_line(ui, text, font, color, width);
    let at = pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    let mute = widgets::fade(theme::MUTE, enabled);
    icons::paint(ui.painter(), chevron, Icon::Down, 18.0, mute);
    resp
}

impl IsothermApp {
    /// The width of the button with the world name.
    fn name_width(&self, ui: &egui::Ui, font: egui::FontId) -> f32 {
        let text = widgets::text_width(ui, &self.doc.world.name, font);
        14.0 + text.min(NAME_WIDTH) + 4.0 + 30.0
    }

    /// The width of the world menu card. `compact`: the iPhone card, with
    /// the Worlds button and a "…" button.
    pub(super) fn world_card_width(&self, ui: &egui::Ui, compact: bool) -> f32 {
        match compact {
            true => 2.0 * PAD + 2.0 * TOUCH,
            false => 2.0 * PAD + TOUCH + 9.0 + self.name_width(ui, theme::body()),
        }
    }

    /// The world menu card of the pad layout at `rect`.
    pub(super) fn world_menu_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        rect: Rect,
        compact: bool,
    ) {
        self.cards.push(("world-menu-card", rect));
        let backdrop = self.globe.backdrop();
        let order = egui::Order::Middle;
        let radius = CornerRadius::same(255);
        widgets::card(
            ctx,
            backdrop,
            "world-menu-card",
            rect,
            order,
            radius,
            |ui| {
                let folder = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(TOUCH, TOUCH));
                self.worlds_button(ui, controls, folder);
                let enabled = self.doc.file.is_some();
                let open = self.world_menu.open.is_some();
                let button = if compact {
                    let more = folder.translate(vec2(TOUCH, 0.0));
                    let resp = widgets::icon_button_at(
                        ui,
                        controls,
                        more,
                        WORLD_MENU,
                        Icon::More,
                        open,
                        enabled,
                    );
                    (resp.clicked(), more)
                } else {
                    let x = folder.right() + 4.5;
                    let line = Rect::from_min_max(
                        pos2(x - 0.5, rect.top() + 14.0),
                        pos2(x + 0.5, rect.bottom() - 14.0),
                    );
                    ui.painter().rect_filled(line, 0.0, theme::divider());
                    let name = Rect::from_min_max(
                        pos2(x + 4.5, folder.top()),
                        pos2(rect.right() - PAD, folder.bottom()),
                    );
                    let text = self.doc.world.name.clone();
                    let resp = name_button(ui, controls, name, &text, theme::body(), open, enabled);
                    (resp.clicked(), name)
                };
                if button.0 {
                    self.world_menu.open = Some(button.1);
                }
            },
        );
    }

    /// The Worlds button and the world name at the left of the top bar of
    /// the desktop. Returns the right edge of the name.
    pub(super) fn desktop_world_buttons(
        &mut self,
        ui: &egui::Ui,
        controls: &mut Controls,
        left: f32,
        y: f32,
    ) -> f32 {
        let folder = Rect::from_min_size(pos2(left, y - TOUCH / 2.0), vec2(TOUCH, TOUCH));
        self.worlds_button(ui, controls, folder);
        let font = theme::body();
        let name = Rect::from_min_size(
            pos2(folder.right() + 4.0, folder.top()),
            vec2(self.name_width(ui, font.clone()), TOUCH),
        );
        self.cards.push(("world-menu-card", folder.union(name)));
        let open = self.world_menu.open.is_some();
        let enabled = self.doc.file.is_some();
        let text = self.doc.world.name.clone();
        if name_button(ui, controls, name, &text, font, open, enabled).clicked() {
            self.world_menu.open = Some(name);
        }
        name.right()
    }

    /// The Worlds button: a folder that opens the start screen.
    fn worlds_button(&mut self, ui: &egui::Ui, controls: &mut Controls, rect: Rect) {
        if widgets::icon_button_at(ui, controls, rect, WORLDS, Icon::Folder, false, true).clicked()
        {
            self.workspace = Workspace::Worlds;
            self.world_menu.open = None;
        }
    }

    /// The world menu below its button.
    pub(super) fn world_menu_list(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        safe: Rect,
    ) {
        let Some(button) = self.world_menu.open else {
            return;
        };
        let Some(path) = self.doc.path.clone().filter(|_| self.doc.file.is_some()) else {
            self.world_menu.open = None;
            return;
        };
        let items = [EXPORT, RENAME, DUPLICATE, FILE_INFO];
        let size = vec2(
            MENU_WIDTH,
            2.0 * widgets::menu_inset().y + items.len() as f32 * PANEL_ROW,
        );
        let left = button
            .left()
            .max(safe.left() + MARGIN)
            .min(safe.right() - MARGIN - size.x);
        let rect = Rect::from_min_size(pos2(left, button.bottom() + 8.0), size);
        let mut open = !scrim(ctx, "world-menu-scrim", 0);
        // The menu covers each other control.
        controls.clear();
        self.cards.push(("world-menu", rect));
        let origin = button.center().clamp(rect.min, rect.max);
        let mut chosen = None;
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, "world-menu", rect, origin, |ui| {
            for item in items {
                // Export is not ready yet.
                let enabled = item != EXPORT;
                if widgets::text_row(ui, controls, item, 0.0, false, enabled).clicked() {
                    chosen = Some(item);
                }
            }
        });
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("world-menu"));
        ctx.move_to_top(layer);
        match chosen {
            Some(RENAME) => {
                let name = self.doc.world.name.clone();
                self.start.ask(Dialog::Rename { path, name });
            }
            Some(DUPLICATE) => {
                if let Some(copy) = self.duplicate_world(&path) {
                    self.open_world(&copy);
                }
            }
            Some(FILE_INFO) => self.world_menu.info = true,
            _ => {}
        }
        if chosen.is_some() {
            open = false;
        }
        if !open {
            self.world_menu.open = None;
        }
    }

    /// The rows of World file info for the open world file.
    pub fn file_info(&self, phone: bool) -> Option<FileInfo> {
        let path = self.doc.path.as_deref()?;
        let meta = std::fs::metadata(path).ok();
        let dir = path.parent().unwrap_or(Path::new(""));
        let location = self.folders.as_ref().and_then(|f| f.location_of(path));
        let folder = match location {
            Some(location) => location.label(phone).to_owned(),
            None => crate::document::file_name(dir),
        };
        Some(FileInfo {
            file: crate::document::file_name(path),
            folder,
            path: dir.display().to_string(),
            size: meta
                .as_ref()
                .map_or_else(String::new, |m| size_text(m.len())),
            modified: meta
                .and_then(|m| m.modified().ok())
                .map_or_else(String::new, worlds::date_text),
        })
    }

    /// World file info: the name of the file, its folder, its size, and the
    /// date of its last change, with "Done".
    pub(super) fn file_info_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        screen: Rect,
        safe: Rect,
    ) {
        let phone = safe.width() < 600.0;
        let desktop = self.layout == super::Layout::Desktop;
        let Some(info) = self.file_info(phone).filter(|_| self.world_menu.info) else {
            self.world_menu.info = false;
            return;
        };
        controls.clear();
        let width = INFO_WIDTH.min(safe.width() - 2.0 * MARGIN);
        let path_line = if desktop { 20.0 } else { 0.0 };
        let title = 24.0;
        let height = 20.0 + title + 8.0 + 4.0 * PANEL_ROW + path_line + 12.0 + TOUCH + 14.0;
        let rect = Rect::from_center_size(safe.center(), vec2(width, height));
        self.cards.push(("file-info", rect));
        let radius = CornerRadius::same(theme::CARD_RADIUS as u8);
        let mut done = false;
        widgets::form_card(ctx, "file-info", screen, rect, radius, false, |ui| {
            let left = rect.left() + BODY_PAD;
            let right = rect.right() - BODY_PAD;
            let top = rect.top() + 20.0;
            ui.painter().text(
                pos2(left, top + title / 2.0),
                Align2::LEFT_CENTER,
                FILE_INFO,
                theme::heading(ctx),
                theme::TEXT,
            );
            let mut y = top + title + 8.0;
            let rows = [
                (FILE, &info.file),
                (FOLDER, &info.folder),
                (SIZE, &info.size),
                (MODIFIED, &info.modified),
            ];
            for (label, value) in rows {
                let row = Rect::from_min_max(pos2(left, y), pos2(right, y + PANEL_ROW));
                let painter = ui.painter();
                let at = pos2(row.left(), row.center().y);
                painter.text(at, Align2::LEFT_CENTER, label, theme::body(), theme::MUTE);
                let room = row.width() - INFO_LABEL;
                let galley = one_line(ui, value, theme::body(), theme::TEXT, room);
                let size = galley.size();
                let at = pos2(row.right() - size.x, row.center().y - size.y / 2.0);
                ui.painter().galley(at, galley, theme::TEXT);
                label_at(ui, Rect::from_min_size(at, size), value);
                y = row.bottom();
                if label == FOLDER && desktop {
                    let galley = one_line(ui, &info.path, theme::hint(), secondary(), room);
                    let size = galley.size();
                    let at = pos2(row.right() - size.x, y - 8.0);
                    ui.painter().galley(at, galley, secondary());
                    label_at(ui, Rect::from_min_size(at, size), &info.path);
                    y += path_line;
                }
                if label != MODIFIED {
                    let line = Rect::from_min_max(pos2(left, y - 0.5), pos2(right, y + 0.5));
                    ui.painter().rect_filled(line, 0.0, theme::divider());
                }
            }
            let at = pos2(
                rect.right() - BODY_PAD + 8.0,
                rect.bottom() - 14.0 - TOUCH / 2.0,
            );
            done = widgets::accent_button(ui, controls, at, DONE).clicked();
        });
        let keys =
            ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
        if done || keys {
            self.world_menu.info = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_the_units_of_macos() {
        assert_eq!(size_text(512), "512 bytes");
        assert_eq!(size_text(34_600), "35 KB");
        assert_eq!(size_text(1_234_567), "1.2 MB");
        assert_eq!(size_text(2_500_000_000), "2.5 GB");
    }
}
