//! The rock layers of a height layer: the row of the panel, the page that
//! changes the setting, and the section of the desktop panel.

use eframe::egui;
use vale_store::RasterId;

use super::Page;
use super::height_range::{TOO_LARGE, warning};
use super::widgets::{self, Controls};
use crate::settings::Feature;
use crate::ui::AppState;

/// The row of the panel that opens the page, the title of the page, and the
/// label of the control in the form of a new layer.
pub const ROCK_LAYERS: &str = "Rock layers";
/// The names of the choices.
pub const DETAILS: [&str; 4] = ["Off", "Coarse", "Medium", "Fine"];
/// The side of a rock cell of each choice, in texels.
pub const CELLS: [Option<usize>; 4] = [None, Some(4), Some(2), Some(1)];
pub const APPLY: &str = "Apply rock layers";
/// The warnings before the rock layers go away.
pub const REMOVES: &str = "Off removes all rock layers.";
pub const REMOVES_FOR_GOOD: &str = "Off removes all rock layers, and you cannot undo it.";

/// The edit of the rock layers of a height layer on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct RockEdit {
    id: RasterId,
    cell: Option<usize>,
    /// The setting of the layer when the edit started. After an undo or a
    /// change, the edit starts again from the layer.
    from: Option<usize>,
    /// The count of the saves of the project file and the result of
    /// `AppState::rock_change_too_large` after it.
    too_large: Option<(u64, bool)>,
    /// Why the last change failed.
    error: Option<String>,
}

/// The index of a choice in `CELLS`.
pub fn choice(cell: Option<usize>) -> Option<usize> {
    CELLS.iter().position(|c| *c == cell)
}

/// True if the panel of a raster layer has the setting: a height layer that
/// has rock layers, or any height layer with the experiment on.
fn shown(state: &AppState, id: RasterId) -> bool {
    let raster = state.doc.project.raster(id);
    raster.is_some_and(crate::ui::is_height)
        && (state.settings.feature(Feature::RockLayers) || state.rock_detail(id).is_some())
}

/// Takes the edit of the layer from the state, or a new one.
fn take_edit(state: &mut AppState, id: RasterId) -> RockEdit {
    let now = state.rock_detail(id);
    let edit = state.pad.rock.take();
    let edit = edit.filter(|edit| edit.id == id && edit.from == now);
    edit.unwrap_or(RockEdit {
        id,
        cell: now,
        from: now,
        too_large: None,
        error: None,
    })
}

/// The error of the last change, or the warning before this one.
fn note(state: &AppState, edit: &mut RockEdit) -> Option<String> {
    if edit.error.is_some() || edit.cell == edit.from {
        return edit.error.clone();
    }
    let saves = state.session.as_ref().map_or(0, |s| s.saves());
    let large = match edit.too_large {
        Some((at, large)) if at == saves => large,
        _ => state.rock_change_too_large(edit.id),
    };
    edit.too_large = Some((saves, large));
    let text = match (edit.cell, large) {
        (None, false) => REMOVES,
        (None, true) => REMOVES_FOR_GOOD,
        (Some(_), true) => TOO_LARGE,
        (Some(_), false) => return None,
    };
    Some(text.to_string())
}

/// Sets the choice of the edit.
fn choose(edit: &mut RockEdit, index: usize) {
    edit.cell = CELLS[index];
    edit.error = None;
}

/// Gives the layer the setting of the edit. A new edit then starts from it.
fn apply(state: &mut AppState, edit: &mut RockEdit) {
    edit.error = state.set_rock_detail(edit.id, edit.cell).err();
}

/// The row of the panel that opens the page.
pub fn open_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    if !shown(state, id) {
        return;
    }
    let name = choice(state.rock_detail(id)).map_or("", |index| DETAILS[index]);
    if widgets::open_row(ui, controls, ROCK_LAYERS, name).clicked() {
        state.pad.rock = None;
        state.pad.page = Some(Page::Rock);
    }
}

/// The page: the choices, the warning, and the button that applies the
/// change.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    if !shown(state, id) {
        state.pad.page = None;
        return;
    }
    let mut edit = take_edit(state, id);
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::section(ui, None, |ui| {
        ui.add_space(8.0);
        if let Some(index) = widgets::segmented(ui, controls, &DETAILS, choice(edit.cell), true) {
            choose(&mut edit, index);
        }
        ui.add_space(8.0);
    });
    ui.add_space(12.0);
    if let Some(text) = note(state, &mut edit) {
        warning(ui, &text);
    }
    let enabled = edit.cell != edit.from;
    if widgets::accent_row(ui, controls, APPLY, enabled).clicked() && enabled {
        apply(state, &mut edit);
    }
    state.pad.rock = Some(edit);
}

/// The section of the rock layers in the desktop panel of a height layer.
pub fn desktop(ui: &mut egui::Ui, state: &mut AppState, id: RasterId) {
    if !shown(state, id) {
        return;
    }
    let mut edit = take_edit(state, id);
    egui::CollapsingHeader::new(ROCK_LAYERS)
        .id_salt(("desktop-rock", id.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (index, name) in DETAILS.iter().enumerate() {
                    let on = choice(edit.cell) == Some(index);
                    if ui.selectable_label(on, *name).clicked() {
                        choose(&mut edit, index);
                    }
                }
            });
            if let Some(text) = note(state, &mut edit) {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
            let enabled = edit.cell != edit.from;
            if ui.add_enabled(enabled, egui::Button::new(APPLY)).clicked() {
                apply(state, &mut edit);
            }
        });
    state.pad.rock = Some(edit);
}
