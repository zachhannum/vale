//! The Frame break row of the Frame tab, the Frame break page, and the
//! page of its layer.

use eframe::egui;
use vale_store::{FrameBreak, FrameBreakArea, FrameId, FrameRecord, LayerId};

use super::number::Number;
use super::theme;
use super::widgets::{self, Controls};
use super::{Head, PageParts, Panel};
use crate::ui::atlas::{self, FrameBreakPage};
use crate::ui::{AppState, frame_break_pick};

/// The row of the Frame tab, the title of its page, and the switch.
pub const FRAME_BREAK: &str = "Frame break";
pub const DISTANCE: &str = "Distance";
pub const GAP: &str = "Gap";
pub const AREA: &str = "Area";
/// The choices of the area. "Layer" covers all and chosen features.
pub const AREAS: [&str; 2] = ["Land", "Layer"];
/// The control names of the choices of the area.
pub const AREA_NAMES: [&str; 2] = ["Area: Land", "Area: Layer"];
/// The row of the layer and the title of its page.
pub const LAYER: &str = "Layer";
pub const FEATURES: &str = "Features";
/// The choices of the features: all features or chosen features.
pub const FEATURE_CHOICES: [&str; 2] = ["All", "Chosen"];
pub const SELECT_FEATURES: &str = "Select features…";
pub const WHOLE_FEATURES: &str = "Whole features";
pub const WHOLE_PARTS: &str = "Whole parts";
pub const GRATICULE: &str = "Graticule";
pub const NO_HEIGHT_LAYER: &str = "The map shows no height layer.";
pub const NO_POLYGON_LAYERS: &str = "No polygon layers.";
/// The value of the Layer row and the Select features row with nothing.
pub const NONE: &str = "None";
/// The value of the Frame break row of a frame with no frame break.
pub const OFF: &str = "Off";

/// The value of the Select features row, for example "3 features".
pub fn count_text(count: usize) -> String {
    match count {
        0 => NONE.to_owned(),
        1 => "1 feature".to_owned(),
        n => format!("{n} features"),
    }
}

/// The chosen features of a frame break that are in its layer.
fn chosen_count(state: &AppState, b: &FrameBreak) -> usize {
    let layer = b.layer.and_then(|l| state.doc.project.layer(l));
    layer.map_or(0, |l| {
        (l.features.iter())
            .filter(|f| b.features.contains(&f.uuid()))
            .count()
    })
}

/// The value of the Frame break row: "Off", "Land", the name of the layer,
/// or the count of the chosen features.
pub fn summary(state: &AppState, b: &FrameBreak) -> String {
    match (b.on, b.area) {
        (false, _) => OFF.to_owned(),
        (true, FrameBreakArea::Land) => AREAS[0].to_owned(),
        (true, FrameBreakArea::Layer) => layer_name(state, b.layer),
        (true, FrameBreakArea::Features) => count_text(chosen_count(state, b)),
    }
}

/// The Frame break row of the Frame tab, which opens the Frame break page.
pub(crate) fn row(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    f: &FrameRecord,
) {
    let value = summary(state, &f.frame_break);
    if widgets::open_row(ui, controls, FRAME_BREAK, &value).clicked() {
        state.atlas.frame_break = Some((f.id, FrameBreakPage::Main));
    }
}

/// The Frame break page of a frame, or the page of its layer, in the pane
/// of the Frame panel.
pub(super) fn head(state: &mut AppState, id: FrameId, page: FrameBreakPage) -> Option<Head> {
    state.doc.project.atlas.frame(id)?;
    let (key, title, back) = match page {
        FrameBreakPage::Main => (
            "pad-atlas-frame-break",
            FRAME_BREAK,
            super::atlas::PROPERTIES,
        ),
        FrameBreakPage::Layer => ("pad-atlas-frame-break-layer", LAYER, FRAME_BREAK),
    };
    let back_to = move |state: &mut AppState| {
        state.atlas.frame_break = match page {
            FrameBreakPage::Main => None,
            _ => Some((id, FrameBreakPage::Main)),
        };
    };
    let top = |_: &mut egui::Ui, _: &mut AppState, _: &mut Controls| {};
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        ui.spacing_mut().item_spacing.y = 0.0;
        match page {
            FrameBreakPage::Main => main_page(ui, state, controls, id),
            FrameBreakPage::Layer => layer_page(ui, state, controls, id),
        }
    };
    let parts = PageParts::new(key, title, Some(back));
    Some(parts.head(Panel::Properties, back_to, top, body))
}

/// The switch of the frame break, and the settings of an on frame break.
fn main_page(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(b) = (state.doc.project.atlas.frame(id)).map(|f| f.frame_break.clone()) else {
        return;
    };
    widgets::section(ui, None, |ui| {
        let mut on = b.on;
        if widgets::switch_row(ui, controls, FRAME_BREAK, FRAME_BREAK, &mut on) {
            atlas::set_frame_break(state, id, on);
        }
    });
    if !b.on {
        return;
    }
    widgets::section(ui, None, |ui| {
        if let Some(v) = Number::new(DISTANCE, b.distance_mm, FrameBreak::DISTANCES)
            .step(0.5)
            .unit("mm")
            .stepper(ui, controls)
        {
            atlas::set_frame_break_distance(state, id, v);
        }
        if let Some(v) = Number::new(GAP, b.gap_mm, FrameBreak::GAPS)
            .step(FrameBreak::GAP_STEP)
            .unit("mm")
            .stepper(ui, controls)
        {
            atlas::set_frame_break_gap(state, id, v);
        }
    });
    widgets::section(ui, None, |ui| area_rows(ui, state, controls, id, &b));
    widgets::section(ui, None, |ui| {
        let mut whole = b.whole_features;
        if widgets::switch_row(ui, controls, WHOLE_FEATURES, WHOLE_FEATURES, &mut whole) {
            atlas::set_frame_break_whole_features(state, id, whole);
        }
        let mut parts = b.whole_parts;
        if widgets::switch_row(ui, controls, WHOLE_PARTS, WHOLE_PARTS, &mut parts) {
            atlas::set_frame_break_whole_parts(state, id, parts);
        }
        let mut graticule = b.graticule;
        if widgets::switch_row(ui, controls, GRATICULE, GRATICULE, &mut graticule) {
            atlas::set_frame_break_graticule(state, id, graticule);
        }
    });
}

/// The Area choice, and the rows of its layer.
fn area_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    b: &FrameBreak,
) {
    let land = b.area == FrameBreakArea::Land;
    let active = Some(usize::from(!land));
    if let Some(i) = widgets::choice_row_named(ui, controls, AREA, &AREAS, &AREA_NAMES, active) {
        let area = match (i, b.area) {
            (0, _) => FrameBreakArea::Land,
            // A frame break of the land that turns to a layer shows all features.
            (_, FrameBreakArea::Land) => FrameBreakArea::Layer,
            (_, area) => area,
        };
        atlas::set_frame_break_area(state, id, area);
    }
    if land && !atlas::has_height_layer(state) {
        widgets::form_note(ui, NO_HEIGHT_LAYER, 20.0);
    }
    if !land {
        layer_rows(ui, state, controls, id, b);
    }
}

/// The Layer row, the Features choice, and the Select features row.
fn layer_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    b: &FrameBreak,
) {
    let name = layer_name(state, b.layer);
    if widgets::open_row(ui, controls, LAYER, &name).clicked() {
        state.atlas.frame_break = Some((id, FrameBreakPage::Layer));
    }
    let chosen = b.area == FrameBreakArea::Features;
    let active = Some(usize::from(chosen));
    if let Some(i) = widgets::choice_row(ui, controls, FEATURES, &FEATURE_CHOICES, active) {
        let area = [FrameBreakArea::Layer, FrameBreakArea::Features][i];
        atlas::set_frame_break_area(state, id, area);
    }
    if chosen {
        let value = count_text(chosen_count(state, b));
        let enabled = frame_break_pick::pick_layer(state, id).is_some();
        let row = widgets::open_row_enabled(ui, controls, SELECT_FEATURES, &value, enabled);
        if row.clicked() {
            frame_break_pick::start(state, id);
        }
    }
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).color(theme::mute()));
    ui.add_space(4.0);
}

/// The polygon layers of the project. A tap sets the layer and goes back to
/// the Frame break page.
fn layer_page(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(current) = (state.doc.project.atlas.frame(id)).map(|f| f.frame_break.layer) else {
        return;
    };
    let layers = atlas::polygon_layers(state);
    if layers.is_empty() {
        hint(ui, NO_POLYGON_LAYERS);
        return;
    }
    for layer in layers {
        let name = layer_name(state, Some(layer));
        let on = current == Some(layer);
        let row = ui.push_id(("frame-break-layer", layer.0), |ui| {
            widgets::option_row(ui, controls, &name, &name, &[], on)
        });
        if row.inner.clicked() {
            atlas::set_frame_break_layer(state, id, layer);
            state.atlas.frame_break = Some((id, FrameBreakPage::Main));
        }
    }
}

/// The name of a layer, or "None".
fn layer_name(state: &AppState, layer: Option<LayerId>) -> String {
    let layer = layer.and_then(|l| state.doc.project.layer(l));
    layer.map_or_else(|| NONE.to_owned(), |l| l.name.clone())
}
