//! The start screen: an inset sidebar and a grid of the worlds.

use eframe::egui;

use crate::ui::AppState;

/// The state of the start screen.
#[derive(Default)]
pub struct StartState {}

/// Draws the start screen over the whole window.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    super::apply(state);
    crate::ui::browser::draw(ui, state);
}
