//! The drag of a panel tab to another dock, into the tabs of another panel,
//! to a split of a dock, or over the canvas.

use eframe::egui;

use super::geometry::Rects;
use crate::ui::AppState;

/// The state of the drag of a panel.
#[derive(Default)]
pub struct DockingState {}

/// Draws the targets of a drag of a panel, if one runs.
pub fn draw(_ctx: &egui::Context, _state: &mut AppState, _rects: &Rects) {}
