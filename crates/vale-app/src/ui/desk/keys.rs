//! The keys of the tools and the shortcuts of the commands.

use eframe::egui;

use crate::ui::AppState;

/// The state of the keys.
#[derive(Default)]
pub struct KeysState {}

/// Reads the keys of this frame and runs their commands.
pub fn handle(_ctx: &egui::Context, _state: &mut AppState) {}
