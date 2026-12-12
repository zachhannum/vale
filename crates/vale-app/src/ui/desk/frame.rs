//! The window frame and the clear title bar: the window buttons, the button
//! of the left dock, the world menu, the switch between World and Atlas, and
//! the button of the right dock.

use eframe::egui::{self, Rect, ViewportBuilder};

use super::Platform;
use crate::ui::{AppState, Layout};

/// The state of the window frame.
#[derive(Default)]
pub struct FrameState {}

/// Sets up the window of the layout before it opens.
pub fn setup_viewport(
    builder: ViewportBuilder,
    _layout: Layout,
    _platform: Platform,
) -> ViewportBuilder {
    builder
}

/// Sets up the frame after the window opens.
pub fn install(_ctx: &egui::Context, _state: &mut AppState) {}

/// Draws the title bar in `rect`.
pub fn draw(_ui: &mut egui::Ui, _state: &mut AppState, _rect: Rect) {}
