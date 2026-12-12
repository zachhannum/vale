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

/// The tabs of the vector layers over the table.
pub fn body(ui: &mut egui::Ui, state: &mut AppState) {
    let open = state.table.as_ref().map(|t| t.layer);
    let layers: Vec<_> = (state.doc.project.layers().iter())
        .filter(|l| l.geometry().is_some())
        .map(|l| (l.id, l.name.clone()))
        .collect();
    let mut picked = None;
    ui.horizontal(|ui| {
        for (id, name) in &layers {
            if ui.selectable_label(open == Some(*id), name).clicked() {
                picked = Some(*id);
            }
        }
    });
    if let Some(id) = picked.filter(|id| open != Some(*id)) {
        state.commit_cell();
        state.open_table(id);
    }
    crate::ui::table::desktop_table(ui, state);
}
