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

/// The room of the close button at the right end of the head row.
const CLOSE_ROOM: f32 = 30.0;

/// Draws the attribute table in `rect`, with a close button at the right
/// end of its head row.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    docks::surface(ui, state, rect);
    let inner = rect.shrink(8.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner);
    let head = Rect::from_min_size(inner.min, egui::vec2(inner.width(), crate::ui::table::HEAD));
    let close = Rect::from_center_size(
        egui::pos2(head.right() - CLOSE_ROOM / 2.0, head.center().y),
        egui::vec2(24.0, 24.0),
    );
    if docks::close_button(ui, close, docks::PanelId::Table.name()).clicked() {
        docks::close(state, docks::PanelId::Table);
        return;
    }
    head_body(&mut child, state, CLOSE_ROOM);
    if let Some(table) = &mut state.table {
        table.rect = Some(rect);
    }
}

/// The tabs of the vector layers at the left of the head row of the table.
pub fn body(ui: &mut egui::Ui, state: &mut AppState) {
    head_body(ui, state, 0.0);
}

/// The table, with `room` free at the right end of its head row.
fn head_body(ui: &mut egui::Ui, state: &mut AppState, room: f32) {
    use vale_shell::pad::theme;
    let open = state.table.as_ref().map(|t| t.layer);
    let layers: Vec<_> = (state.doc.project.layers().iter())
        .filter(|l| l.geometry().is_some())
        .map(|l| (l.id, l.name.clone()))
        .collect();
    let size = egui::vec2(ui.available_width(), crate::ui::table::HEAD);
    let (head, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut picked = None;
    let names: Vec<&str> = layers.iter().map(|(_, n)| n.as_str()).collect();
    let strip = head.with_min_x(head.left() - super::geometry::GROUP_INSET);
    let (rects, _) = super::docks::tab_rects(ui, strip, &names);
    for ((id, name), tab) in layers.iter().zip(rects) {
        let on = open == Some(*id);
        let resp = ui.interact(tab, ui.id().with(("table_tab", id)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name));
        if !on && resp.hovered() {
            ui.painter()
                .rect_filled(tab, theme::capsule(tab), theme::track());
        }
        super::docks::paint_tab(ui.painter(), tab, name, on);
        if resp.clicked() {
            picked = Some(*id);
        }
    }
    if let Some(id) = picked.filter(|id| open != Some(*id)) {
        state.commit_cell();
        state.open_table(id);
    }
    let head = head.with_max_x(head.right() - room);
    crate::ui::table::desktop_table(ui, state, Some(head));
}
