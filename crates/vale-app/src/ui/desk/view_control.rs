//! The view control at the lower right of the canvas: Globe or Flat, zoom
//! out, and zoom in. In the Atlas workspace: zoom out and zoom in.

use eframe::egui::{self, Rect, vec2};

use super::geometry::{SURFACE_RADIUS, VIEW_CONTROL};
use crate::ui::AppState;
use vale_shell::pad::theme;

/// The state of the view control.
#[derive(Default)]
pub struct ViewState {}

/// The width of the control while it has no cells.
const EMPTY_WIDTH: f32 = 2.0 * VIEW_CONTROL;

/// Draws the view control in `room`, from its right edge. The control is as
/// wide as its cells.
pub fn draw(ui: &mut egui::Ui, _state: &mut AppState, room: Rect) -> Rect {
    let size = vec2(EMPTY_WIDTH.min(room.width()), VIEW_CONTROL);
    let rect = Rect::from_min_size(room.right_top() - vec2(size.x, 0.0), size);
    ui.painter()
        .rect_filled(rect, SURFACE_RADIUS, theme::glass_tone());
    ui.allocate_rect(rect, egui::Sense::click());
    rect
}
