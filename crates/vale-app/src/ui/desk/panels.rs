//! The bodies of the panels in the docks. The left dock holds Layers or
//! Pages, and the right dock holds the panel of the active tool over the
//! tabs Style, Layer, and Attributes.
//!
//! The bodies reuse the panels of the iPad layout.

use eframe::egui::{self, Rect};
use vale_shell::dock::DockHost;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::Controls;

use super::docks::{PanelId, Side};
use crate::ui::AppState;
use crate::ui::pad::{self, LayerPart, Panel, widgets};

/// The corner radius of the card of the attributes.
const CARD_RADIUS: f32 = 8.0;

/// The tabs of the lower panel of the right dock.
pub const LOWER_TABS: [PanelId; 3] = [PanelId::Style, PanelId::Layer, PanelId::Attributes];

/// The empty state of the Style and Layer tabs.
pub const NO_LAYER: &str = "No layer selected.";

/// The state of the panels.
pub struct PanelsState {
    /// The lower panel was folded in the last frame.
    pub folded: bool,
    had_selection: bool,
    controls: Controls,
    pass: u64,
}

impl Default for PanelsState {
    fn default() -> PanelsState {
        PanelsState {
            folded: false,
            had_selection: false,
            controls: Controls::new(),
            pass: u64::MAX,
        }
    }
}

impl PanelsState {
    /// The controls of the panels in the last frame.
    pub fn controls(&self) -> &Controls {
        &self.controls
    }
}

/// True if the lower panel of the right dock folds: while a brush is the
/// tool and no feature is selected.
pub fn lower_folded(state: &AppState) -> bool {
    state.globe.brushing() && state.feature_selection.is_empty()
}

/// Starts a frame of the panels: clears the controls, and opens the
/// Attributes tab when the user selects a feature.
fn begin(ui: &egui::Ui, state: &mut AppState) {
    let pass = ui.ctx().cumulative_pass_nr();
    if state.desk.panels.pass == pass {
        return;
    }
    let has = !state.feature_selection.is_empty();
    let folded = lower_folded(state);
    let panels = &mut state.desk.panels;
    panels.pass = pass;
    panels.controls.clear();
    panels.folded = folded;
    let opened = has && !panels.had_selection;
    panels.had_selection = has;
    if opened {
        state.desk.docks.model.activate(PanelId::Attributes);
    }
    let show = super::docks::show(state);
    let model = &state.desk.docks.model;
    let stacks = [Side::Left, Side::Right, Side::Bottom]
        .iter()
        .flat_map(|side| model.side(*side))
        .chain(model.floats.iter().map(|f| &f.stack));
    let shown = !folded
        && stacks
            .into_iter()
            .any(|s| s.active(&show) == Some(PanelId::Attributes));
    state.sync_selection_form(shown);
}

/// Draws the body of `panel` in `rect`, below its tab. The tabs of the
/// lower panel draw nothing while it folds.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, panel: PanelId, rect: Rect) {
    begin(ui, state);
    if folds(state, panel) {
        return;
    }
    let on = grouped(panel);
    ui.ctx().data_mut(|d| d.insert_temp(grouped_id(), on));
    let clip = rect.shrink2(egui::vec2(8.0, 4.0));
    let inner = clip.shrink2(egui::vec2(if on { GROUP_PAD } else { 0.0 }, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(clip.intersect(ui.clip_rect()));
    draw(&mut child, state, panel);
}

/// Draws the body of `panel` in the space of `ui`.
fn draw(ui: &mut egui::Ui, state: &mut AppState, panel: PanelId) {
    match panel {
        PanelId::Layers => layer_list(ui, state),
        PanelId::Pages => super::atlas::pages_panel(ui, state),
        PanelId::Frame => super::atlas::frame_panel(ui, state),
        PanelId::Tool => pad_panel(ui, state, Panel::Brush),
        PanelId::Attributes => attributes(ui, state),
        PanelId::Style => layer_tab(ui, state, LayerPart::Style),
        PanelId::Layer => layer_tab(ui, state, LayerPart::Layer),
        PanelId::Table => super::table_dock::body(ui, state),
    }
}

/// The Attributes tab: the fields of the selection as plain rows on a card.
fn attributes(ui: &mut egui::Ui, state: &mut AppState) {
    let card = ui.painter().add(egui::Shape::Noop);
    widgets::set_plain_fields(ui.ctx(), true, 12.0);
    pad_panel(ui, state, Panel::Attributes);
    widgets::set_plain_fields(ui.ctx(), false, 0.0);
    let Some(rect) = widgets::plain_rows(ui.ctx()) else {
        return;
    };
    let shape = egui::Shape::rect_filled(rect, CARD_RADIUS, theme::raise());
    ui.painter().set(card, shape);
}

/// True if the panel folds to its tab strip: the Tool panel while the tool
/// has no settings, and the tabs of the lower panel while it folds.
pub fn folds(state: &AppState, panel: PanelId) -> bool {
    match panel {
        PanelId::Tool => !pad::tool_settings(state),
        p => LOWER_TABS.contains(&p) && lower_folded(state),
    }
}

/// The list of the layers. Its open arrow shows the layer in the Style tab.
fn layer_list(ui: &mut egui::Ui, state: &mut AppState) {
    let kept = (state.pad.layer.take(), state.pad.page.take());
    pad_panel(ui, state, Panel::Layers);
    match state.pad.layer {
        Some(layer) => {
            state.select(Some(layer));
            state.desk.docks.model.activate(PanelId::Style);
            state.pad.page = None;
        }
        None => (state.pad.layer, state.pad.page) = kept,
    }
}

/// The Style tab or the Layer tab of the selected layer. A page that a row
/// opens, such as a rule, takes the place of the tab until its back button.
fn layer_tab(ui: &mut egui::Ui, state: &mut AppState, part: LayerPart) {
    let layer = state.selected_layer;
    if state.pad.layer != layer {
        state.pad.layer = layer;
        state.pad.page = None;
    }
    let Some(layer) = layer else {
        ui.label(egui::RichText::new(NO_LAYER).color(theme::mute()));
        return;
    };
    if state.pad.page.is_some() {
        pad_panel(ui, state, Panel::Layers);
        return;
    }
    let mut controls = take_controls(ui, state);
    egui::ScrollArea::vertical()
        .id_salt(("desk_layer_tab", part == LayerPart::Style))
        .auto_shrink(false)
        .show(ui, |ui| {
            cards(ui, |ui| {
                pad::layer_part(ui, state, &mut controls, layer, part)
            });
        });
    state.desk.panels.controls = controls;
}

/// A panel of the iPad layout: the back row of a page, the rows that do
/// not scroll, and the body.
fn pad_panel(ui: &mut egui::Ui, state: &mut AppState, panel: Panel) {
    let mut controls = take_controls(ui, state);
    let mut head = state.head(panel);
    if let Some(back) = head.back.clone() {
        let text = egui::RichText::new(format!("‹ {back}")).color(theme::accent());
        if ui.add(egui::Button::new(text).frame(false)).clicked() {
            state.back(&mut head);
        }
    }
    state.top(ui, &mut controls, &mut head);
    egui::ScrollArea::vertical()
        .id_salt(("desk_panel", head.key))
        .auto_shrink(false)
        .show(ui, |ui| {
            cards(ui, |ui| state.body(ui, &mut controls, &mut head))
        });
    state.desk.panels.controls = controls;
}

/// The list of the controls of this frame.
fn take_controls(ui: &egui::Ui, state: &mut AppState) -> Controls {
    begin(ui, state);
    std::mem::take(&mut state.desk.panels.controls)
}

/// The space between the edge of the card of a group and its rows.
const GROUP_PAD: f32 = 12.0;

/// True if the rows of the panel sit on the cards of their groups.
fn grouped(panel: PanelId) -> bool {
    !matches!(
        panel,
        PanelId::Layers | PanelId::Pages | PanelId::Attributes | PanelId::Table
    )
}

fn grouped_id() -> egui::Id {
    egui::Id::new("desk_grouped")
}

/// Draws `draw`, and paints a card behind each group of its rows, with a
/// line between the rows.
pub(super) fn cards(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui)) {
    if !ui.ctx().data(|d| d.get_temp(grouped_id())).unwrap_or(false) {
        draw(ui);
        return;
    }
    let slot = ui.painter().add(egui::Shape::Noop);
    widgets::begin_groups(ui);
    draw(ui);
    let mut shapes = Vec::new();
    for group in widgets::end_groups(ui.ctx()) {
        let all = group.iter().fold(Rect::NOTHING, |a, r| a.union(*r));
        let card = all.expand2(egui::vec2(GROUP_PAD, 0.0));
        shapes.push(egui::Shape::rect_filled(card, CARD_RADIUS, theme::field()));
        for row in &group[1..] {
            let y = row.top();
            let line = [egui::pos2(card.left(), y), egui::pos2(card.right(), y)];
            let stroke = egui::Stroke::new(1.0, theme::divider());
            shapes.push(egui::Shape::line_segment(line, stroke));
        }
    }
    ui.painter().set(slot, egui::Shape::Vec(shapes));
}
