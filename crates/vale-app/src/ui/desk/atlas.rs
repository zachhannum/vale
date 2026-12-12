//! The canvas of the Atlas workspace: the pages and the map frames.

use eframe::egui::{self, Rect};

use crate::ui::AppState;
use vale_shell::pad::theme;

/// The state of the Atlas workspace.
#[derive(Default)]
pub struct AtlasState {}

/// Draws the pages in `rect`.
pub fn draw(ui: &mut egui::Ui, _state: &mut AppState, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, theme::canvas());
}

/// Draws the body of the Pages panel.
pub fn pages_panel(_ui: &mut egui::Ui, _state: &mut AppState) {}

/// Draws the body of the Frame panel.
pub fn frame_panel(_ui: &mut egui::Ui, _state: &mut AppState) {}
