//! The canvas of the Atlas workspace: the pages and the map frames.

use eframe::egui::{self, Rect};

use crate::ui::AppState;

/// The state of the Atlas workspace.
#[derive(Default)]
pub struct AtlasState {}

/// Draws the pages in `rect`.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    ui.painter()
        .rect_filled(rect, 0.0, state.desk.theme.canvas());
}
