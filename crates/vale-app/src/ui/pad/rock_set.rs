//! The Rock setting of the brushes that lay a set of rock layers: the row of
//! the Brush panel, the page with the sets, and the page that edits a set of
//! the user. `BrushSettings::rock_choice` tells which modes have the setting.

use eframe::egui::{self, Rect, vec2};
use vale_store::Uuid;
use vale_terrain::{ROCK_LAYER_M, ROCK_SET_LAYERS};

use super::icons::Icon;
use super::list::{self, ListState, Trail};
use super::number::Number;
use super::raster::DUPLICATE;
use super::widgets::{self, Controls};
use super::{Page, theme};
use crate::globe::rock_tiles::solid_color;
use crate::rock_sets::{self, RockChoice, RockSetRef};
use crate::ui::{AppState, panels};

pub const NEW_SET: &str = "New rock set";
pub const DELETE_SET: &str = "Delete rock set";
pub const ADD_LAYER: &str = "Add rock layer";
pub const DELETE_LAYER: &str = "Delete rock layer";
/// The header buttons that delete the selected rows.
pub const DELETE_SETS: &str = "Delete rock sets";
pub const DELETE_LAYERS: &str = "Delete rock layers";
/// The control names of the fields of a set.
pub const SET_NAME: &str = "Rock set name";
pub const THICKNESS: &str = "Layer thickness";
pub const HARDNESS: &str = "Layer hardness";

/// The side of the color of a layer in its row.
const SWATCH: f32 = 18.0;

/// The state of the two pages.
#[derive(Default)]
pub struct RockSetState {
    sets: ListState<RockChoice>,
    layers: ListState<usize>,
    /// The layer that the sliders edit.
    layer: usize,
    /// The text of the name field while the user edits it.
    name: Option<(Uuid, String)>,
}

/// The control name of a layer. The first layer has the index 0.
pub fn layer_name(index: usize) -> String {
    format!("Rock layer {}", index + 1)
}

/// The row that opens the page with the sets.
pub(super) fn open_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let project = &state.doc.project;
    let Some(choice) = state.globe.brush.rock_choice(project) else {
        return;
    };
    let name = choice.name(project).to_owned();
    if widgets::open_row(ui, controls, panels::ROCK, &name).clicked() {
        state.pad.brush_page = Some(Page::RockSets);
    }
}

/// Forgets the selected rows of the lists that do not show.
pub(super) fn leave(state: &mut RockSetState, page: Option<Page>) {
    if page != Some(Page::RockSets) {
        state.sets = ListState::default();
    }
    if !matches!(page, Some(Page::RockSet(_))) {
        state.layers = ListState::default();
    }
}

/// The buttons of the header while rows of a page are selected.
pub(super) fn buttons(state: &AppState, page: Page) -> Option<Vec<(&'static str, Icon)>> {
    let (page_state, project) = (&state.pad.rock_set, &state.doc.project);
    match page {
        Page::RockSets => {
            let (picked, count) = (page_state.sets.picked.len(), project.rock_sets().len());
            list::group_buttons(picked, count, &[], Some(DELETE_SETS))
        }
        Page::RockSet(id) => {
            let set = project.rock_sets().iter().find(|set| set.id == id)?;
            let (picked, count) = (page_state.layers.picked.len(), set.layers.len());
            // A set keeps one layer.
            let delete = (picked < count).then_some(DELETE_LAYERS);
            list::group_buttons(picked, count, &[], delete)
        }
        _ => None,
    }
}

/// Does the action of a header button.
pub(super) fn group(state: &mut AppState, page: Page, name: &'static str) {
    let (page_state, project) = (&mut state.pad.rock_set, &mut state.doc.project);
    match page {
        Page::RockSets => {
            let keys: Vec<RockChoice> = (project.rock_sets().iter())
                .map(|set| RockChoice::Set(RockSetRef::User(set.id)))
                .collect();
            let action = list::group_action(&mut page_state.sets, &keys, name, Some(DELETE_SETS));
            if let Some(list::Group::Delete(sets)) = action {
                for set in sets {
                    if let RockChoice::Set(RockSetRef::User(id)) = set {
                        project.remove_rock_set(id);
                    }
                }
            }
        }
        Page::RockSet(id) => {
            let Some(set) = project.rock_set_mut(id) else {
                return;
            };
            let keys: Vec<usize> = (0..set.layers.len()).collect();
            let list = &mut page_state.layers;
            let action = list::group_action(list, &keys, name, Some(DELETE_LAYERS));
            if let Some(list::Group::Delete(mut places)) = action {
                places.sort_unstable();
                for &k in places.iter().rev() {
                    rock_sets::remove_layer(&mut set.layers, k);
                }
                page_state.layer = 0;
            }
        }
        _ => {}
    }
}

fn open_set(state: &mut AppState, id: Uuid) {
    state.pad.rock_set = RockSetState::default();
    state.pad.brush_page = Some(Page::RockSet(id));
}

/// The page with the sets.
pub(super) fn sets_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let project = &state.doc.project;
    let brush = &state.globe.brush;
    let Some(chosen) = brush.rock_choice(project) else {
        return;
    };
    if widgets::text_row(ui, controls, NEW_SET, 0.0, false, true).clicked() {
        let id = rock_sets::copy(&mut state.doc.project, chosen.set());
        let choice = RockChoice::Set(RockSetRef::User(id));
        state.globe.brush.set_rock_choice(choice);
        open_set(state, id);
        return;
    }
    let brush = &state.globe.brush;
    let project = &state.doc.project;
    let rows: Vec<list::Row<RockChoice>> = (brush.rock_choices(project).into_iter())
        .map(|choice| {
            let own = matches!(choice, RockChoice::Set(RockSetRef::User(_)));
            let look = list::Look {
                open: own,
                ..list::Look::default()
            };
            list::Row {
                on: choice == chosen,
                rename: own,
                delete: own,
                actions: match choice {
                    RockChoice::Set(_) => &[DUPLICATE],
                    _ => &[],
                },
                select: own,
                lift: own,
                trailing: look.trailing(),
                ..list::Row::new(choice, choice.name(project))
            }
        })
        .collect();
    let others = rows.len() - project.rock_sets().len();
    let list = &mut state.pad.rock_set.sets;
    let renamed = list.rename.as_ref().map(|r| r.0);
    let valid = |name: &str| match renamed {
        Some(RockChoice::Set(RockSetRef::User(id))) => rock_sets::name_is_free(project, id, name),
        _ => false,
    };
    let spec = list::Spec {
        select: true,
        reorder: true,
        valid: &valid,
        field: SET_NAME,
        ..list::Spec::default()
    };
    let events = list::show(ui, controls, list, spec, &rows, |ui, controls, cell, i| {
        let look = list::Look {
            text: &rows[i].name,
            check: Some(rows[i].on),
            open: rows[i].delete,
            ..list::Look::default()
        };
        list::draw(ui, controls, cell, &look)
    });
    for event in events {
        match event {
            list::Event::Tap(choice) => state.globe.brush.set_rock_choice(choice),
            list::Event::Open(RockChoice::Set(set @ RockSetRef::User(id))) => {
                state.globe.brush.set_rock_choice(RockChoice::Set(set));
                open_set(state, id);
            }
            list::Event::Delete(RockChoice::Set(RockSetRef::User(id))) => {
                state.doc.project.remove_rock_set(id);
            }
            list::Event::Rename(RockChoice::Set(RockSetRef::User(id)), name) => {
                if let Some(set) = state.doc.project.rock_set_mut(id) {
                    set.name = name.trim().to_owned();
                }
            }
            list::Event::Action(RockChoice::Set(set), DUPLICATE) => {
                rock_sets::copy(&mut state.doc.project, set);
            }
            // The sets of the user stay below the other choices.
            list::Event::Move {
                key: RockChoice::Set(RockSetRef::User(id)),
                to,
                ..
            } => {
                (state.doc.project).move_rock_set(id, to.saturating_sub(others));
            }
            _ => {}
        }
    }
}

/// The page that edits a set of the user.
pub(super) fn set_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: Uuid) {
    ui.spacing_mut().item_spacing.y = 0.0;
    name_row(ui, state, controls, id);
    let page = &mut state.pad.rock_set;
    let Some(set) = state.doc.project.rock_set_mut(id) else {
        return;
    };
    let layers = &mut set.layers;
    let last = layers.len() - 1;
    page.layer = page.layer.min(last);
    let layer = &mut layers[page.layer];
    let thickness = Number::new(THICKNESS, layer.thickness_m, ROCK_LAYER_M)
        .label("Thickness")
        .log()
        .step(10.0)
        .unit("m")
        .enabled(page.layer < last);
    if let Some(new) = thickness.slider(ui, controls) {
        layer.thickness_m = new;
    }
    let hardness = Number::new(HARDNESS, layer.hardness, 0.0..=1.0)
        .label("Hardness")
        .percent();
    if let Some(new) = hardness.slider(ui, controls) {
        layer.hardness = new;
    }

    // The last layer goes down to the bottom of the rock.
    let notes: Vec<String> = (layers.iter().enumerate())
        .map(|(k, layer)| {
            let hardness = format!("{:.0}%", 100.0 * layer.hardness);
            match k == last {
                true => hardness,
                false => format!("{:.0} m, {hardness}", layer.thickness_m),
            }
        })
        .collect();
    let colors: Vec<[u8; 3]> = (layers.iter())
        .map(|layer| solid_color(layer.hardness))
        .collect();
    let rows: Vec<list::Row<usize>> = (0..=last)
        .map(|k| list::Row {
            on: k == page.layer,
            delete: last > 0,
            actions: &[DUPLICATE],
            actions_off: last + 1 >= ROCK_SET_LAYERS,
            ..list::Row::new(k, layer_name(k))
        })
        .collect();
    let spec = list::Spec {
        select: true,
        reorder: true,
        ..list::Spec::default()
    };
    ui.add_space(12.0);
    let events = list::show(
        ui,
        controls,
        &mut page.layers,
        spec,
        &rows,
        |ui, controls, cell, k| -> Option<Trail> {
            let left = cell.rect.left() + cell.shift.max(0.0);
            let place = egui::pos2(left + 4.0 + SWATCH / 2.0, cell.rect.center().y);
            let swatch = Rect::from_center_size(place, vec2(SWATCH, SWATCH));
            let [r, g, b] = colors[k];
            let color = egui::Color32::from_rgb(r, g, b);
            cell.painter.rect_filled(swatch, 4.0, color);
            let mut rect = cell.rect;
            rect.min.x += SWATCH + 14.0;
            let text = list::Cell {
                rect,
                painter: cell.painter.clone(),
                ..*cell
            };
            let look = list::Look {
                text: &format!("Layer {}", k + 1),
                note: Some(&notes[k]),
                ..list::Look::default()
            };
            list::draw(ui, controls, &text, &look)
        },
    );
    for event in events {
        match event {
            list::Event::Tap(k) => page.layer = k,
            list::Event::Delete(k) => {
                rock_sets::remove_layer(layers, k);
                if k < page.layer {
                    page.layer -= 1;
                }
            }
            list::Event::Action(k, DUPLICATE) => {
                rock_sets::duplicate_layer(layers, k);
                page.layer = k + 1;
            }
            list::Event::Move { from, to, .. } => {
                rock_sets::move_layer(layers, from, to);
                page.layer = to;
            }
            _ => {}
        }
    }
    ui.add_space(12.0);
    let room = layers.len() < ROCK_SET_LAYERS;
    if widgets::button_row(ui, controls, ADD_LAYER, room).clicked() {
        page.layer = rock_sets::add_layer(layers, page.layer);
    }
    if widgets::button_row(ui, controls, DELETE_LAYER, layers.len() > 1).clicked() {
        rock_sets::remove_layer(layers, page.layer);
    }
    ui.add_space(12.0);
    if widgets::button_row_in(ui, controls, DELETE_SET, true, theme::warn()).clicked() {
        state.doc.project.remove_rock_set(id);
        state.pad.brush_page = Some(Page::RockSets);
    }
}

/// The name of the set. A name that is empty or not free has the warning
/// color, and the set keeps its name.
fn name_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: Uuid) {
    let edit = state.pad.rock_set.name.take().filter(|edit| edit.0 == id);
    let project = &mut state.doc.project;
    let mut text = match edit {
        Some((_, text)) => text,
        None => rock_sets::name(project, RockSetRef::User(id)).to_owned(),
    };
    let free = rock_sets::name_is_free(project, id, &text);
    let field = widgets::text_field(ui, controls, SET_NAME, "Name", None, &mut text, free);
    if field.changed()
        && rock_sets::name_is_free(project, id, &text)
        && let Some(set) = project.rock_set_mut(id)
    {
        set.name = text.trim().to_owned();
    }
    if field.has_focus() {
        state.pad.rock_set.name = Some((id, text));
    }
}
