//! The left dock and the right dock: frosted surfaces that hold the panels.

use eframe::egui::{self, Rect};

use super::geometry::{Rects, SURFACE_RADIUS};
use super::{panels, part};
use crate::ui::AppState;
use vale_shell::pad::theme;

/// The state of the side docks.
pub struct DocksState {
    pub left_open: bool,
    pub right_open: bool,
}

impl Default for DocksState {
    fn default() -> DocksState {
        DocksState {
            left_open: true,
            right_open: true,
        }
    }
}

/// Draws the open side docks.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    if let Some(rect) = rects.left_dock {
        part(ctx, "desk_left_dock", rect, |ui| {
            surface(ui, state, rect);
            panels::left(ui, state, rect);
        });
    }
    if let Some(rect) = rects.right_dock {
        part(ctx, "desk_right_dock", rect, |ui| {
            surface(ui, state, rect);
            panels::right(ui, state, rect);
        });
    }
}

/// Paints the surface of a dock, and keeps the pointer off the canvas below.
pub fn surface(ui: &mut egui::Ui, _state: &AppState, rect: Rect) {
    ui.painter()
        .rect_filled(rect, SURFACE_RADIUS, theme::card());
    ui.allocate_rect(rect, egui::Sense::click_and_drag());
}
