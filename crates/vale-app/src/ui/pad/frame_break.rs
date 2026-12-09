//! The frame break rows of the Frame tab, and the pages of the layer and the
//! chosen features of the frame break.

use eframe::egui;
use vale_store::{FrameBreak, FrameBreakArea, FrameId, FrameRecord, LayerId};

use super::atlas::{length_text, unit_name};
use super::theme;
use super::widgets::{self, Controls, Keys, keypad_below};
use super::{Head, PageParts, Panel};
use crate::ui::AppState;
use crate::ui::atlas::{self, FrameBreakPage};

pub const FRAME_BREAK: &str = "Frame break";
pub const FRAME_BREAK_DISTANCE: &str = "Frame break distance";
pub const FRAME_BREAK_AREA: &str = "Frame break area";
/// The choices of the area. "Layer" covers all and chosen features.
pub const AREAS: [&str; 2] = ["Land", "Layer"];
pub const FRAME_BREAK_LAYER: &str = "Frame break layer";
pub const FEATURES: &str = "Features";
/// The choices of the features: all features or chosen features.
pub const FEATURE_CHOICES: [&str; 2] = ["All", "Chosen"];
pub const CHOSEN_FEATURES: &str = "Chosen features";
pub const WHOLE_FEATURES: &str = "Whole features";
pub const GRATICULE_IN_FRAME_BREAK: &str = "Graticule in frame break";
pub const NO_HEIGHT_LAYER: &str = "The map shows no height layer.";
pub const NO_POLYGON_LAYERS: &str = "No polygon layers.";
pub const NO_FEATURES: &str = "This layer has no features.";
/// The value of the Layer row and the Chosen features row with nothing.
pub const NONE: &str = "None";

/// The value of the Chosen features row, for example "3 features".
pub fn count_text(count: usize) -> String {
    match count {
        0 => NONE.to_owned(),
        1 => "1 feature".to_owned(),
        n => format!("{n} features"),
    }
}

/// The frame break switch of a frame, and the settings of an on frame break.
pub(super) fn rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    f: &FrameRecord,
) {
    let (id, b) = (f.id, &f.frame_break);
    let mut on = b.on;
    if widgets::switch_row(ui, controls, FRAME_BREAK, FRAME_BREAK, &mut on) {
        atlas::set_frame_break(state, id, on);
    }
    if !b.on {
        return;
    }
    let units = atlas::open_page(state).units;
    let factor = units_mm(units);
    let parse = move |text: &str| {
        super::raster::parse_value(text)
            .map(|v| v * factor)
            .filter(|mm| mm.is_finite() && *mm > 0.0)
    };
    let shown = length_text(b.distance_mm, units);
    let typed = widgets::key_field(
        ui,
        controls,
        FRAME_BREAK_DISTANCE,
        FRAME_BREAK_DISTANCE,
        unit_name(units),
        &shown,
        Keys::Number,
        |t| parse(t).is_some(),
    );
    if let Some(mm) = typed.as_deref().and_then(parse) {
        atlas::set_frame_break_distance(state, id, mm);
    }
    keypad_below(ui, controls, FRAME_BREAK_DISTANCE);

    let land = b.area == FrameBreakArea::Land;
    let active = Some(usize::from(!land));
    if let Some(i) = widgets::choice_row(ui, controls, FRAME_BREAK_AREA, &AREAS, active) {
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

    let mut whole = b.whole_features;
    if widgets::switch_row(ui, controls, WHOLE_FEATURES, WHOLE_FEATURES, &mut whole) {
        atlas::set_frame_break_whole_features(state, id, whole);
    }
    let mut graticule = b.graticule;
    let name = GRATICULE_IN_FRAME_BREAK;
    if widgets::switch_row(ui, controls, name, name, &mut graticule) {
        atlas::set_frame_break_graticule(state, id, graticule);
    }
}

/// Millimeters in one unit of a page.
fn units_mm(units: vale_store::PageUnits) -> f64 {
    match units {
        vale_store::PageUnits::Mm => 1.0,
        vale_store::PageUnits::In => 25.4,
    }
}

/// The Layer row, the Features choice, and the Chosen features row.
fn layer_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    b: &FrameBreak,
) {
    let layer = b.layer.and_then(|l| state.doc.project.layer(l));
    let name = layer.map_or(NONE, |l| l.name.as_str()).to_owned();
    let count = layer.map_or(0, |l| {
        (l.features.iter())
            .filter(|f| b.features.contains(&f.uuid()))
            .count()
    });
    if widgets::open_row(ui, controls, FRAME_BREAK_LAYER, &name).clicked() {
        state.atlas.frame_break = Some((id, FrameBreakPage::Layer));
    }
    let chosen = b.area == FrameBreakArea::Features;
    let active = Some(usize::from(chosen));
    if let Some(i) = widgets::choice_row(ui, controls, FEATURES, &FEATURE_CHOICES, active) {
        let area = [FrameBreakArea::Layer, FrameBreakArea::Features][i];
        atlas::set_frame_break_area(state, id, area);
    }
    if chosen {
        let value = count_text(count);
        if widgets::open_row(ui, controls, CHOSEN_FEATURES, &value).clicked() {
            state.atlas.frame_break = Some((id, FrameBreakPage::Features));
        }
    }
}

/// The page of the layer or of the chosen features of the frame break of a
/// frame, in the pane of the Frame panel.
pub(super) fn head(state: &mut AppState, id: FrameId, page: FrameBreakPage) -> Option<Head> {
    state.doc.project.atlas.frame(id)?;
    let (key, title) = match page {
        FrameBreakPage::Layer => ("pad-atlas-frame-break-layer", FRAME_BREAK_LAYER),
        FrameBreakPage::Features => ("pad-atlas-frame-break-features", CHOSEN_FEATURES),
    };
    let back_to = |state: &mut AppState| state.atlas.frame_break = None;
    let top = |_: &mut egui::Ui, _: &mut AppState, _: &mut Controls| {};
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        ui.spacing_mut().item_spacing.y = 0.0;
        match page {
            FrameBreakPage::Layer => layer_page(ui, state, controls, id),
            FrameBreakPage::Features => features_page(ui, state, controls, id),
        }
    };
    let parts = PageParts::new(key, title, Some(super::atlas::PROPERTIES));
    Some(parts.head(Panel::Properties, back_to, top, body))
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).color(theme::MUTE));
    ui.add_space(4.0);
}

/// The polygon layers of the project. A tap sets the layer and goes back.
fn layer_page(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(current) = state
        .doc
        .project
        .atlas
        .frame(id)
        .map(|f| f.frame_break.layer)
    else {
        return;
    };
    let layers = atlas::polygon_layers(state);
    if layers.is_empty() {
        hint(ui, NO_POLYGON_LAYERS);
        return;
    }
    for layer in layers {
        let name = layer_name(state, layer);
        let on = current == Some(layer);
        let row = ui.push_id(("frame-break-layer", layer.0), |ui| {
            widgets::option_row(ui, controls, &name, &name, &[], on)
        });
        if row.inner.clicked() {
            atlas::set_frame_break_layer(state, id, layer);
            state.atlas.frame_break = None;
        }
    }
}

fn layer_name(state: &AppState, layer: LayerId) -> String {
    (state.doc.project.layer(layer)).map_or_else(String::new, |l| l.name.clone())
}

/// Each feature of the layer of the frame break, in the order of the layer,
/// with a mark on each chosen feature. A tap adds or removes the feature.
fn features_page(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(b) = state
        .doc
        .project
        .atlas
        .frame(id)
        .map(|f| f.frame_break.clone())
    else {
        return;
    };
    let features = b.layer.map(|l| state.feature_names(l)).unwrap_or_default();
    if features.is_empty() {
        hint(ui, NO_FEATURES);
        return;
    }
    for (uuid, name) in features {
        let on = b.features.contains(&uuid);
        let row = ui.push_id(("frame-break-feature", uuid), |ui| {
            widgets::option_row(ui, controls, &name, &name, &[], on)
        });
        if row.inner.clicked() {
            atlas::toggle_frame_break_feature(state, id, uuid);
        }
    }
}
