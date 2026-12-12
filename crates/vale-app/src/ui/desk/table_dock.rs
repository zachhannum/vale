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

/// Draws the attribute table in `rect`.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    docks::surface(ui, state, rect);
}
