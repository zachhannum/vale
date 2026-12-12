//! The panels in the docks: Layers or Pages at the left, and at the right
//! the panel of the active tool over the tabs Style, Layer, and Attributes.

use eframe::egui::{self, Rect};

use crate::ui::AppState;

/// The state of the panels.
#[derive(Default)]
pub struct PanelsState {}

/// Draws the panels of the left dock in `rect`.
pub fn left(_ui: &mut egui::Ui, _state: &mut AppState, _rect: Rect) {}

/// Draws the panels of the right dock in `rect`.
pub fn right(_ui: &mut egui::Ui, _state: &mut AppState, _rect: Rect) {}

/// Draws the body of `panel` in `rect`, below its tab.
pub fn body(_ui: &mut egui::Ui, _state: &mut AppState, _panel: super::docks::PanelId, _rect: Rect) {
}
