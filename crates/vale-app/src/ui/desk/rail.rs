//! The rail at the left edge of the canvas: the tool cells, the control cells
//! of the active tool, the pinned sliders, undo, and redo.

use eframe::egui::{self, Rect, vec2};

use super::geometry::{RAIL, SURFACE_RADIUS};
use crate::ui::AppState;
use vale_shell::pad::theme;

/// The state of the rail.
#[derive(Default)]
pub struct RailState {}

/// The length of the rail while it has no cells.
const EMPTY_LENGTH: f32 = 2.0 * RAIL;

/// Draws the rail in `room`, from its top. The rail is as long as its cells.
pub fn draw(ui: &mut egui::Ui, _state: &mut AppState, room: Rect) -> Rect {
    let rect = Rect::from_min_size(room.min, vec2(RAIL, EMPTY_LENGTH.min(room.height())));
    ui.painter()
        .rect_filled(rect, SURFACE_RADIUS, theme::glass_tone());
    ui.allocate_rect(rect, egui::Sense::click());
    rect
}
