//! The menus in the menu bar of macOS.

use eframe::egui;

use crate::ui::AppState;

/// Puts the menus of the app in the menu bar of the system, on macOS.
pub fn install(_ctx: &egui::Context, _state: &mut AppState) {}

/// Runs the commands that the menu bar picked since the last frame.
pub fn poll(_ctx: &egui::Context, _state: &mut AppState) {}
