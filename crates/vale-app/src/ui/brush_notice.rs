//! The notice of a brush cell while an image layer is selected: the brushes
//! paint only a height layer, and the image layer can become one.

use eframe::egui;

use super::pad::popover;
use super::pad::theme;
use super::pad::widgets::{self, Controls};
use super::{Action, AppState};

pub const TEXT: &str = "Terrain brushes paint only a height layer.";
/// The button that converts the selected image layer to a height layer.
pub const CONVERT: &str = "Convert to height layer";
const WIDTH: f32 = 300.0;
const KEY: &str = "brush-notice";

/// Opens the notice under the brush cell `cell`, if an image layer is
/// selected. Returns `true` if it opened.
pub fn open(state: &mut AppState, cell: egui::Rect) -> bool {
    if state.selected_image().is_none() {
        return false;
    }
    state.brush_notice = Some(cell);
    true
}

/// Draws the open notice. A press outside it closes it.
pub fn show(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls) {
    let Some(anchor) = state.brush_notice else {
        return;
    };
    let Some(image) = state.selected_image() else {
        state.brush_notice = None;
        return;
    };
    let busy = state.globe.importing() || state.image_import.is_some();
    let mut convert = false;
    let shown = popover::show(ctx, KEY, anchor, WIDTH, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(10.0);
        let text = egui::RichText::new(TEXT)
            .font(theme::body())
            .color(theme::text_color());
        ui.add(egui::Label::new(text).wrap().selectable(false));
        ui.add_space(10.0);
        convert = widgets::accent_row(ui, controls, CONVERT, !busy).clicked();
        ui.add_space(6.0);
    });
    if convert {
        state.actions.push(Action::ConvertImageLayer(image));
    }
    if convert || shown.closed {
        state.brush_notice = None;
    }
}
