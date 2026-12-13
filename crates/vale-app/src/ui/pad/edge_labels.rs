//! The Edge labels page of the Frame tab: the labels of the graticule at the
//! edge of a frame, with one set for the meridians and one for the parallels.

use eframe::egui;
use vale_labeler::Face;
use vale_store::{CoordFormat, EdgeLabels, EdgeOrientation, FrameId, Graticule, Rgba};

use super::atlas::{LABEL_FORMAT, LABEL_FORMATS, named_tabs};
use super::labels::color_rows;
use super::number::Number;
use super::widgets::{self, Controls};
use super::{Head, PageParts, Panel};
use crate::fonts::DEFAULT_FAMILY;
use crate::ui::atlas::{self, ClassColor, EdgeSet};
use crate::ui::{Action, AppState, FontTarget};

pub const EDGE_LABELS: &str = "Edge labels";
pub const STYLES_TITLE: &str = "Style";
/// The segments of the page, as (name, label).
pub const SETS: [(&str, &str); 2] = [
    ("Meridians segment", "Meridians"),
    ("Parallels segment", "Parallels"),
];
pub const SHOW_LABELS: &str = "Show labels";
pub const TEXT: &str = "Text";
pub const FONT: &str = "Font";
pub const STYLE: &str = "Style";
pub const SIZE: &str = "Size";
pub const COLOR: &str = "Color";
pub const HALO: &str = "Halo";
pub const HALO_COLOR: &str = "Halo color";
pub const HALO_WIDTH: &str = "Halo width";
pub const PLACEMENT: &str = "Placement";
pub const POSITION: &str = "Position";
pub const PLACES: [&str; 2] = ["Inside", "Outside"];
pub const ORIENTATION: &str = "Orientation";
/// The choices of the orientation, in the order of `EdgeOrientation::ALL`.
pub const ORIENTATIONS: [&str; 2] = ["Along line", "Horizontal"];
pub const OFFSET: &str = "Offset";
pub const EDGES: &str = "Edges";
/// The switches of the sides, as (name, label).
pub const SIDES: [(&str, &str); 4] = [
    ("Top edge", "Top"),
    ("Bottom edge", "Bottom"),
    ("Left edge", "Left"),
    ("Right edge", "Right"),
];

/// The value of the Edge labels row of the Frame tab.
pub fn summary(g: &Graticule) -> &'static str {
    match (g.meridians.on, g.parallels.on) {
        (true, true) => "On",
        (true, false) => "Meridians",
        (false, true) => "Parallels",
        (false, false) => "Off",
    }
}

/// The Edge labels page of a frame, in the pane of the Frame panel.
pub(super) fn head(state: &mut AppState, id: FrameId) -> Option<Head> {
    state.doc.project.atlas.frame(id)?;
    let styles = state.atlas.edge_styles;
    let (key, title, back) = if styles {
        ("pad-atlas-edge-styles", STYLES_TITLE, EDGE_LABELS)
    } else {
        ("pad-atlas-edge-labels", EDGE_LABELS, super::GRATICULE)
    };
    let back_to = |state: &mut AppState| {
        if state.atlas.edge_styles {
            state.atlas.edge_styles = false;
        } else {
            state.atlas.edge = None;
        }
    };
    let top = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        if state.atlas.edge_styles {
            return;
        }
        // The format is for both sets.
        let format = state
            .doc
            .project
            .atlas
            .frame(id)
            .map(|f| f.graticule.format);
        let active = CoordFormat::ALL.iter().position(|f| Some(*f) == format);
        if let Some(i) = widgets::choice_row(ui, controls, LABEL_FORMAT, &LABEL_FORMATS, active) {
            atlas::set_graticule_format(state, id, CoordFormat::ALL[i]);
        }
        ui.add_space(4.0);
        let items = SETS.map(|(name, label)| (name, label, true));
        let active = state.atlas.edge_set as usize;
        if let Some(chosen) = named_tabs(ui, controls, &items, active) {
            state.atlas.edge_set = EdgeSet::ALL[chosen];
            widgets::close_keypad(ui.ctx());
        }
        ui.add_space(6.0);
    };
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        if state.atlas.edge_styles {
            styles_body(ui, state, controls, id);
        } else {
            body(ui, state, controls, id);
        }
    };
    let parts = PageParts::new(key, title, Some(back));
    Some(parts.head(Panel::Properties, back_to, top, body))
}

/// The rows of the open set.
fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(frame) = state.doc.project.atlas.frame(id) else {
        return;
    };
    let which = state.atlas.edge_set;
    let set = which.of(&frame.graticule).clone();
    let edit = |state: &mut AppState, change: &dyn Fn(&mut EdgeLabels)| {
        atlas::edit_edge_labels(state, id, which, change);
    };

    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::section(ui, None, |ui| {
        let mut on = set.on;
        if widgets::switch_row(ui, controls, SHOW_LABELS, SHOW_LABELS, &mut on) {
            edit(state, &|e| e.on = on);
        }
    });
    if !set.on {
        return;
    }
    widgets::section(ui, Some(TEXT), |ui| {
        text_rows(ui, state, controls, id, &set)
    });
    widgets::section(ui, Some(PLACEMENT), |ui| {
        placement_rows(ui, state, controls, id, &set);
    });
    widgets::section(ui, Some(EDGES), |ui| {
        edge_rows(ui, state, controls, id, &set)
    });
}

/// Changes the open set of the labels of frame `id`.
fn edit_set(state: &mut AppState, id: FrameId, change: &dyn Fn(&mut EdgeLabels)) {
    let which = state.atlas.edge_set;
    atlas::edit_edge_labels(state, id, which, change);
}

/// The font, the size, the color, and the halo of the labels.
fn text_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    set: &EdgeLabels,
) {
    let which = state.atlas.edge_set;
    let edit = |state: &mut AppState, change: &dyn Fn(&mut EdgeLabels)| {
        edit_set(state, id, change);
    };
    let family = set.font.as_deref().unwrap_or(DEFAULT_FAMILY);
    if widgets::open_row(ui, controls, FONT, family).clicked() {
        state
            .actions
            .push(Action::PickFont(FontTarget::Edge(id, which)));
    }
    let face = Face {
        weight: set.weight,
        italic: set.italic,
    };
    if widgets::open_row(ui, controls, STYLE, &face.name()).clicked() {
        state.atlas.edge_styles = true;
    }
    let size = Number::new(SIZE, set.size, EdgeLabels::SIZES)
        .step(0.5)
        .unit("pt")
        .stepper(ui, controls);
    if let Some(size) = size {
        edit(state, &|e| e.size = size);
    }
    let color = rgba(set.color);
    if let Some(c) = color_rows(ui, state, controls, (COLOR, ClassColor::EdgeText), color) {
        edit(state, &|e| e.color = [c.r, c.g, c.b, c.a]);
    }
    let mut halo = set.halo;
    if widgets::switch_row(ui, controls, HALO, HALO, &mut halo) {
        edit(state, &|e| e.halo = halo);
    }
    if set.halo {
        let which = (HALO_COLOR, ClassColor::EdgeHalo);
        if let Some(c) = color_rows(ui, state, controls, which, rgba(set.halo_color)) {
            edit(state, &|e| e.halo_color = [c.r, c.g, c.b, c.a]);
        }
        let width = Number::new(HALO_WIDTH, set.halo_width, EdgeLabels::HALO_WIDTHS)
            .step(0.1)
            .unit("pt")
            .stepper(ui, controls);
        if let Some(width) = width {
            edit(state, &|e| e.halo_width = width);
        }
    }
}

/// The position, the orientation, and the offset of the labels.
fn placement_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    set: &EdgeLabels,
) {
    let edit = |state: &mut AppState, change: &dyn Fn(&mut EdgeLabels)| {
        edit_set(state, id, change);
    };
    let active = Some(usize::from(set.outside));
    if let Some(i) = widgets::choice_row(ui, controls, POSITION, &PLACES, active) {
        edit(state, &|e| e.outside = i == 1);
    }
    let active = EdgeOrientation::ALL
        .iter()
        .position(|o| *o == set.orientation);
    if let Some(i) = widgets::choice_row(ui, controls, ORIENTATION, &ORIENTATIONS, active) {
        edit(state, &|e| e.orientation = EdgeOrientation::ALL[i]);
    }
    let offset = Number::new(OFFSET, set.offset, EdgeLabels::OFFSETS)
        .step(0.5)
        .unit("pt")
        .stepper(ui, controls);
    if let Some(offset) = offset {
        edit(state, &|e| e.offset = offset);
    }
}

/// The switches of the four sides.
fn edge_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: FrameId,
    set: &EdgeLabels,
) {
    let edit = |state: &mut AppState, change: &dyn Fn(&mut EdgeLabels)| {
        edit_set(state, id, change);
    };
    let edges = set.edges;
    let values = [edges.top, edges.bottom, edges.left, edges.right];
    for (i, ((name, label), value)) in SIDES.into_iter().zip(values).enumerate() {
        let mut on = value;
        if widgets::switch_row(ui, controls, name, label, &mut on) {
            edit(state, &|e| {
                let side = match i {
                    0 => &mut e.edges.top,
                    1 => &mut e.edges.bottom,
                    2 => &mut e.edges.left,
                    _ => &mut e.edges.right,
                };
                *side = on;
            });
        }
    }
}

/// The faces of the font of the open set. A tap sets the face and goes back.
fn styles_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: FrameId) {
    let Some(frame) = state.doc.project.atlas.frame(id) else {
        return;
    };
    let which = state.atlas.edge_set;
    let set = which.of(&frame.graticule).clone();
    let current = vale_labeler::Face {
        weight: set.weight,
        italic: set.italic,
    };
    let font = set.font.as_deref();
    if let Some(f) = super::text_style::face_rows(ui, state, controls, font, current) {
        atlas::edit_edge_labels(state, id, which, |e| {
            e.weight = f.weight;
            e.italic = f.italic;
        });
        state.atlas.edge_styles = false;
    }
}

fn rgba([r, g, b, a]: Rgba) -> vale_style::Color {
    vale_style::Color { r, g, b, a }
}
