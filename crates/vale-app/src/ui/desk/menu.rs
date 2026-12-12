//! The world menu of the title bar, and the menu button of Windows and Linux.

use eframe::egui;

use super::geometry::Rects;
use crate::ui::AppState;

/// The state of the menus.
#[derive(Default)]
pub struct MenuState {}

/// Draws the open menu, if any.
pub fn draw(_ctx: &egui::Context, _state: &mut AppState, _rects: &Rects) {}
