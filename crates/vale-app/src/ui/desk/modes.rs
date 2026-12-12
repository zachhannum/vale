//! The mode list at the right of the rail: the recent modes, a search field,
//! and the groups Sculpt, Land, and Sea floor.

use eframe::egui;

use super::geometry::Rects;
use crate::ui::AppState;

/// The state of the mode list.
#[derive(Default)]
pub struct ModesState {}

/// Draws the mode list, if it is open.
pub fn draw(_ctx: &egui::Context, _state: &mut AppState, _rects: &Rects) {}
