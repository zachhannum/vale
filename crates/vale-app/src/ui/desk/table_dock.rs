//! The bottom dock with the attribute table: a tab for each vector layer, a
//! filter field, and the switch between All and Selected.

use eframe::egui::{self, Rect};

use super::docks;
use crate::ui::AppState;

/// The state of the bottom dock.
pub struct TableState {
    pub open: bool,
    /// The height of the dock.
    pub height: f32,
}

impl Default for TableState {
    fn default() -> TableState {
        TableState {
            open: false,
            height: 260.0,
        }
    }
}

/// Opens the dock with the table of a vector layer.
pub fn open(state: &mut AppState, layer: vale_store::LayerId) {
    state.open_table(layer);
    sync(state);
}

/// Opens the dock while the app has a table, and closes it while the app
/// has none. Runs before the layout of a frame.
pub fn sync(state: &mut AppState) {
    state.sync_table();
    state.desk.table.open = state.table.is_some();
}

/// Draws the attribute table in `rect`.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    docks::surface(ui, state, rect);
    let inner = rect.shrink(8.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner);
    body(&mut child, state);
    if let Some(table) = &mut state.table {
        table.rect = Some(rect);
    }
}

/// The tabs of the vector layers at the left of the head row of the table.
pub fn body(ui: &mut egui::Ui, state: &mut AppState) {
    use vale_shell::pad::theme;
    let open = state.table.as_ref().map(|t| t.layer);
    let layers: Vec<_> = (state.doc.project.layers().iter())
        .filter(|l| l.geometry().is_some())
        .map(|l| (l.id, l.name.clone()))
        .collect();
    let size = egui::vec2(ui.available_width(), crate::ui::table::HEAD);
    let (head, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut picked = None;
    let mut left = head.left();
    for (id, name) in &layers {
        let on = open == Some(*id);
        let font = theme::body();
        let galley = ui
            .painter()
            .layout_no_wrap(name.clone(), font, theme::text_color());
        let tab = Rect::from_min_size(
            egui::pos2(left, head.center().y - 14.0),
            egui::vec2(galley.size().x + 24.0, 28.0),
        );
        left = tab.right() + 2.0;
        let resp = ui.interact(tab, ui.id().with(("table_tab", id)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name));
        if on {
            ui.painter().rect_filled(tab, 8.0, theme::raise());
        } else if resp.hovered() {
            ui.painter().rect_filled(tab, 8.0, theme::track());
        }
        let color = if on {
            theme::text_color()
        } else {
            theme::mute()
        };
        let text = egui::RichText::new(name).color(color);
        let text = if on { text.strong() } else { text };
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(tab.shrink2(egui::vec2(12.0, 0.0))));
        child.add(
            egui::Label::new(text)
                .selectable(false)
                .sense(egui::Sense::hover()),
        );
        if resp.clicked() {
            picked = Some(*id);
        }
    }
    if let Some(id) = picked.filter(|id| open != Some(*id)) {
        state.commit_cell();
        state.open_table(id);
    }
    crate::ui::table::desktop_table(ui, state, Some(head));
}
