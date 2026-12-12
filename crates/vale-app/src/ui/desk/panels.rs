//! The panels in the docks: Layers or Pages at the left, and at the right
//! the panel of the active tool over the tabs Style, Layer, and Attributes.
//!
//! The bodies reuse the panels of the iPad layout.

use eframe::egui::{self, Rect, vec2};
use vale_shell::dock::DockHost;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::Controls;

use crate::ui::pad::{self, LayerPart, Panel};
use crate::ui::{AppState, Workspace};

/// A panel of a dock.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PanelId {
    Layers,
    Pages,
    /// The settings of the active tool.
    Tool,
    /// The style of the active layer.
    Style,
    /// The rows of the active layer other than its style.
    Layer,
    /// The attributes of the selected features.
    Attributes,
    /// The attribute table.
    Table,
    /// The settings of the selected map frame.
    Frame,
}

/// The tabs of the lower panel of the right dock.
pub const LOWER_TABS: [PanelId; 3] = [PanelId::Style, PanelId::Layer, PanelId::Attributes];

/// The empty state of the Style and Layer tabs.
pub const NO_LAYER: &str = "No layer selected.";

impl PanelId {
    /// The name of the tab of the panel.
    pub fn name(self, state: &AppState) -> &'static str {
        match self {
            PanelId::Layers => "Layers",
            PanelId::Pages => "Pages",
            PanelId::Tool => pad::panel_name(state, Panel::Brush),
            PanelId::Style => "Style",
            PanelId::Layer => "Layer",
            PanelId::Attributes => "Attributes",
            PanelId::Table => "Table",
            PanelId::Frame => "Frame",
        }
    }
}

/// The state of the panels.
pub struct PanelsState {
    /// The open tab of the lower panel of the right dock.
    pub tab: PanelId,
    /// The user opened the lower panel while a brush is the tool.
    pub unfold: bool,
    /// The lower panel was folded in the last frame.
    pub folded: bool,
    /// The place of the lower panel in the last frame.
    pub lower: Option<Rect>,
    had_selection: bool,
    controls: Controls,
    pass: u64,
}

impl Default for PanelsState {
    fn default() -> PanelsState {
        PanelsState {
            tab: PanelId::Style,
            unfold: false,
            folded: false,
            lower: None,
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

/// The height of the header of a panel.
const HEAD: f32 = 32.0;
/// The space at each side of the body of a panel.
const INSET: f32 = 8.0;

/// True if the lower panel of the right dock folds: while a brush is the
/// tool and no feature is selected, unless the user opened it.
pub fn lower_folded(state: &AppState) -> bool {
    state.globe.brushing() && state.feature_selection.is_empty() && !state.desk.panels.unfold
}

/// Draws the panels of the left dock in `rect`.
pub fn left(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let panel = match state.workspace {
        Workspace::Globe => PanelId::Layers,
        Workspace::Atlas => PanelId::Pages,
    };
    let (head, rest) = split_top(rect.shrink(INSET), HEAD);
    title(ui, head, panel.name(state));
    in_rect(ui, rest, |ui| body(ui, state, panel));
}

/// Draws the panels of the right dock in `rect`.
pub fn right(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let has = !state.feature_selection.is_empty();
    let panels = &mut state.desk.panels;
    if has && !panels.had_selection {
        panels.tab = PanelId::Attributes;
    }
    panels.had_selection = has;
    if !state.globe.brushing() {
        state.desk.panels.unfold = false;
    }
    let folded = lower_folded(state);
    let rect = rect.shrink(INSET);
    let lower_height = match folded {
        true => HEAD,
        false => (rect.height() * 0.55).round(),
    };
    let upper = Rect::from_min_max(rect.min, rect.max - vec2(0.0, lower_height + INSET));
    let lower = Rect::from_min_max(rect.max - vec2(rect.width(), lower_height), rect.max);
    state.desk.panels.folded = folded;
    state.desk.panels.lower = Some(lower);

    let top = match state.workspace {
        Workspace::Globe => PanelId::Tool,
        Workspace::Atlas => PanelId::Frame,
    };
    let (head, rest) = split_top(upper, HEAD);
    title(ui, head, top.name(state));
    in_rect(ui, rest, |ui| body(ui, state, top));

    let (head, rest) = split_top(lower, HEAD);
    ui.painter().hline(
        lower.x_range(),
        lower.top() - INSET / 2.0,
        egui::Stroke::new(1.0, theme::divider()),
    );
    let picked = tabs(ui, state, head);
    if let Some(tab) = picked {
        state.desk.panels.tab = tab;
        if folded {
            state.desk.panels.unfold = true;
        }
    }
    if !folded {
        let tab = state.desk.panels.tab;
        in_rect(ui, rest, |ui| body(ui, state, tab));
    }
}

/// Draws the body of `panel` in the space of `ui`.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, panel: PanelId) {
    match panel {
        PanelId::Layers => layer_list(ui, state),
        PanelId::Pages => super::atlas::pages_panel(ui, state),
        PanelId::Frame => super::atlas::frame_panel(ui, state),
        PanelId::Tool => pad_panel(ui, state, Panel::Brush),
        PanelId::Style => layer_tab(ui, state, LayerPart::Style),
        PanelId::Layer => layer_tab(ui, state, LayerPart::Layer),
        PanelId::Attributes => pad_panel(ui, state, Panel::Attributes),
        PanelId::Table => super::table_dock::body(ui, state),
    }
}

/// The list of the layers. Its open arrow shows the layer in the Style tab.
fn layer_list(ui: &mut egui::Ui, state: &mut AppState) {
    let kept = (state.pad.layer.take(), state.pad.page.take());
    pad_panel(ui, state, Panel::Layers);
    match state.pad.layer {
        Some(layer) => {
            state.select(Some(layer));
            state.desk.panels.tab = PanelId::Style;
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
            pad::layer_part(ui, state, &mut controls, layer, part);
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
        .show(ui, |ui| state.body(ui, &mut controls, &mut head));
    state.desk.panels.controls = controls;
}

/// The list of the controls of this frame. The list starts empty in each
/// frame.
fn take_controls(ui: &egui::Ui, state: &mut AppState) -> Controls {
    let pass = ui.ctx().cumulative_pass_nr();
    let panels = &mut state.desk.panels;
    if panels.pass != pass {
        panels.pass = pass;
        panels.controls.clear();
    }
    std::mem::take(&mut panels.controls)
}

/// The tabs of the lower panel. Returns the tab that the user clicked.
fn tabs(ui: &mut egui::Ui, state: &AppState, rect: Rect) -> Option<PanelId> {
    let open = state.desk.panels.tab;
    let mut picked = None;
    in_rect(ui, rect, |ui| {
        ui.horizontal_centered(|ui| {
            for tab in LOWER_TABS {
                let on = tab == open && !state.desk.panels.folded;
                if ui.selectable_label(on, tab.name(state)).clicked() {
                    picked = Some(tab);
                }
            }
        });
    });
    picked
}

/// The title of a panel in `rect`.
fn title(ui: &mut egui::Ui, rect: Rect, text: &str) {
    let (at, align) = (rect.left_center(), egui::Align2::LEFT_CENTER);
    (ui.painter()).text(at, align, text, theme::title(), theme::text_color());
}

/// Splits the top `height` off `rect`.
fn split_top(rect: Rect, height: f32) -> (Rect, Rect) {
    let y = (rect.top() + height).min(rect.bottom());
    let top = Rect::from_min_max(rect.min, egui::pos2(rect.right(), y));
    let rest = Rect::from_min_max(egui::pos2(rect.left(), y), rect.max);
    (top, rest)
}

/// Runs `add` in a child of `ui` that fills `rect`.
fn in_rect<R>(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child)
}
