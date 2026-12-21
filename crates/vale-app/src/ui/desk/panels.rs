//! The bodies of the panels in the docks. The left dock holds Layers or
//! Pages, and the right dock holds the panel of the active tool over
//! Attributes. A row of the list of the layers opens the page of its layer
//! in the Layers panel.
//!
//! The bodies reuse the panels of the iPad layout. The buttons of the
//! header of an iPad panel are at the right end of the tab strip.

use eframe::egui::{self, Rect, Sense, pos2, vec2};
use vale_shell::dock::DockHost;
use vale_shell::pad::icons::Icon;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::Controls;

use super::docks::{PanelId, Side};
use super::geometry::{MARGIN, Rects};
use crate::ui::pad::raster::{self, CardRoom};
use crate::ui::pad::{self, Head, Panel, color_page, widgets};
use crate::ui::{AppState, Workspace};

/// The corner radius of the card of the attributes.
const CARD_RADIUS: f32 = 8.0;
/// The size of a button in the tab strip and in the back row.
const BUTTON: f32 = 28.0;
/// The height of the back row of a page.
const BACK_ROW: f32 = 36.0;
/// The space between a panel and a menu or a card beside it.
const GAP: f32 = 8.0;

/// The state of the panels.
pub struct PanelsState {
    /// The Attributes panel was folded in the last frame.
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

/// True if the Attributes panel folds: while a brush is the tool and no
/// feature is selected.
pub fn attributes_folded(state: &AppState) -> bool {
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
    let folded = attributes_folded(state);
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

/// Draws the body of `panel` in `rect`, below the tab strip `strip`. The
/// Attributes panel draws nothing while it folds.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, panel: PanelId, rect: Rect, strip: Rect) {
    begin(ui, state);
    if folds(state, panel) {
        return;
    }
    let on = grouped(state, panel);
    ui.ctx().data_mut(|d| d.insert_temp(grouped_id(), on));
    let clip = rect.shrink2(egui::vec2(8.0, 4.0));
    let inner = clip.shrink2(egui::vec2(if on { GROUP_PAD } else { 0.0 }, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(clip.intersect(ui.clip_rect()));
    child.spacing_mut().scroll = scroll_style();
    match panel {
        PanelId::Layers => {
            // The cards of a raster style are beside the panel.
            state
                .pad
                .panels
                .push((Panel::Layers, with_rail(state, rect)));
            pad_panel(&mut child, state, Panel::Layers, strip);
        }
        PanelId::Pages => super::atlas::pages_panel(&mut child, state),
        PanelId::Frame => {
            let rect = with_rail(state, rect);
            super::atlas::frame_panel(&mut child, state, rect, strip);
        }
        PanelId::Tool => pad_panel(&mut child, state, Panel::Brush, strip),
        PanelId::Attributes => attributes(&mut child, state, strip),
        PanelId::Table => super::table_dock::body(&mut child, state),
        PanelId::Toolbox => pad_panel(&mut child, state, Panel::Toolbox, strip),
        PanelId::Snap => pad_panel(&mut child, state, Panel::Snap, strip),
    }
}

/// The scroll bar of a panel: a thin handle over the rows, which shows
/// only while the pointer is over the panel.
fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        bar_width: 6.0,
        floating_width: 3.0,
        floating_allocated_width: 0.0,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        dormant_handle_opacity: 0.0,
        active_handle_opacity: 0.25,
        interact_handle_opacity: 0.45,
        ..egui::style::ScrollStyle::floating()
    }
}

/// The room of the panel in `rect` with the rail, if the rail is upright
/// next to it, so a menu or a card beside the panel does not cover the
/// rail.
fn with_rail(state: &AppState, rect: Rect) -> Rect {
    let Some(rail) = state.desk.rail.rect.filter(|r| r.height() > r.width()) else {
        return rect;
    };
    let near = (rail.left() - rect.right()).abs() < 2.0 * GAP
        || (rect.left() - rail.right()).abs() < 2.0 * GAP;
    if near { rect.union(rail) } else { rect }
}

/// The Attributes panel: the fields of the selection as plain rows on a
/// card.
fn attributes(ui: &mut egui::Ui, state: &mut AppState, strip: Rect) {
    let card = ui.painter().add(egui::Shape::Noop);
    widgets::set_plain_fields(ui.ctx(), true, 12.0);
    pad_panel(ui, state, Panel::Attributes, strip);
    widgets::set_plain_fields(ui.ctx(), false, 0.0);
    let Some(rect) = widgets::plain_rows(ui.ctx()) else {
        return;
    };
    let shape = egui::Shape::rect_filled(rect, CARD_RADIUS, theme::raise());
    ui.painter().set(card, shape);
}

/// True if the panel folds to its tab strip: the Tool panel while the tool
/// has no settings, and the Attributes panel while it folds.
pub fn folds(state: &AppState, panel: PanelId) -> bool {
    match panel {
        PanelId::Tool => !pad::tool_settings(state),
        PanelId::Attributes => attributes_folded(state),
        _ => false,
    }
}

/// A panel of the iPad layout: the buttons of its header in the tab strip,
/// the back row of a page, the rows that do not scroll, and the body.
fn pad_panel(ui: &mut egui::Ui, state: &mut AppState, panel: Panel, strip: Rect) {
    pad_panel_in(ui, state, panel, Some(strip));
}

/// A panel of the iPad layout, as [`pad_panel`]. With no `strip`, the
/// buttons of the header of a page with no back row have a row of their
/// own at the top, if the page has any.
pub(super) fn pad_panel_in(
    ui: &mut egui::Ui,
    state: &mut AppState,
    panel: Panel,
    strip: Option<Rect>,
) {
    let mut controls = take_controls(ui, state);
    let mut head = state.head(panel);
    match strip {
        Some(strip) => strip_buttons(ui, state, &mut controls, &mut head, strip),
        None if head.back.is_none() && has_buttons(state, &head) => {
            let size = vec2(ui.available_width(), BACK_ROW);
            let (row, _) = ui.allocate_exact_size(size, Sense::hover());
            strip_buttons(ui, state, &mut controls, &mut head, row);
        }
        None => {}
    }
    if head.back.is_some() {
        back_row(ui, state, &mut controls, &mut head);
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

/// True if the header of the page of `head` has a button.
fn has_buttons(state: &AppState, head: &Head) -> bool {
    head.action.is_some() || head.buttons.is_some() || pad::has_collections_button(state, head)
}

/// The buttons of the header of an iPad panel, from the right end of the
/// tab strip: the action, such as the add button, the collections button,
/// and the group buttons of a page with no back row.
fn strip_buttons(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &mut Head,
    strip: Rect,
) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    ui.set_clip_rect(strip);
    let ui = &mut ui;
    let mut left_of = strip.right() - 6.0;
    let mut slot = || {
        let at = Rect::from_center_size(
            pos2(left_of - BUTTON / 2.0, strip.center().y),
            vec2(BUTTON, BUTTON),
        );
        left_of = at.left();
        at
    };
    if let Some((name, icon, active)) = head.action {
        let resp = widgets::icon_button_at(ui, controls, slot(), name, icon, active, true);
        state.action(head, &resp);
    }
    state.header_buttons(ui, controls, head, &mut slot);
    if head.back.is_none() {
        group_buttons(ui, state, controls, head, &mut slot);
    }
}

/// The group buttons of the page of `head`, at the places that `slot` gives.
fn group_buttons(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &mut Head,
    slot: &mut dyn FnMut() -> Rect,
) {
    let Some(page) = head.buttons.take() else {
        return;
    };
    let mut tapped = None;
    for (name, icon) in page.buttons.iter().rev() {
        if widgets::icon_button_at(ui, controls, slot(), name, *icon, false, true).clicked() {
            tapped = Some(*name);
        }
    }
    if let Some(name) = tapped {
        (page.act)(state, name);
    }
}

/// The back row of a page: the back button, the title of the page, and its
/// group buttons at the right.
fn back_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, head: &mut Head) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), BACK_ROW), Sense::hover());
    let y = row.center().y;
    let button = Rect::from_center_size(pos2(row.left() + BUTTON / 2.0, y), vec2(BUTTON, BUTTON));
    let name = format!("Back to {}", head.back.as_deref().unwrap_or_default());
    let tap = widgets::icon_button_at(ui, controls, button, &name, Icon::Back, false, true);
    let mut right = row.right();
    let mut slot = || {
        let at = Rect::from_center_size(pos2(right - BUTTON / 2.0, y), vec2(BUTTON, BUTTON));
        right = at.left();
        at
    };
    group_buttons(ui, state, controls, head, &mut slot);
    let clip = Rect::from_min_max(
        pos2(button.right() + 4.0, row.top()),
        pos2(right, row.bottom()),
    );
    ui.painter()
        .with_clip_rect(clip.intersect(ui.clip_rect()))
        .text(
            pos2(clip.left(), y),
            egui::Align2::LEFT_CENTER,
            &head.title,
            theme::semibold(ui.ctx(), 13.0),
            theme::text_color(),
        );
    if tap.clicked() {
        state.back(head);
    }
}

/// Draws the menus and the cards of the panels over the canvas: the menu of
/// the new layers, and the cards of a raster style.
pub fn overlays(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let mut controls = Controls::new();
    let room = CardRoom {
        area: rects.free.shrink(MARGIN),
        fold: None,
        beside: true,
    };
    if state.workspace == Workspace::Atlas {
        pad::atlas::raster_cards(ctx, state, &mut controls, &room);
        color_page::frame(ctx, state);
    } else {
        raster::band_card(ctx, state, &mut controls, &room);
        color_page::frame(ctx, state);
        raster::reset_card(ctx, state, &mut controls, &room);
        raster::ramp_card(ctx, state, &mut controls, &room, None);
    }
    state.pad.add_rect = None;
    match state.pad.add_button {
        Some(button) if state.pad.add => add_menu(ctx, state, &mut controls, rects, button),
        _ => state.pad.add = false,
    }
}

/// The menu of the new layers beside the Layers panel, at the height of its
/// button.
fn add_menu(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    button: Rect,
) {
    let area = rects.canvas.shrink(MARGIN);
    let size = pad::add_menu_size(state, area.height());
    let panel = state.pad.panels.iter().find(|(p, _)| *p == Panel::Layers);
    let panel = panel.map_or(button, |(_, rect)| *rect);
    let x = match panel.center().x < area.center().x {
        true => panel.right() + GAP,
        false => panel.left() - GAP - size.x,
    };
    let y = button.top().min(area.bottom() - size.y).max(area.top());
    let size = vec2(size.x, size.y.min(area.height()));
    let rect = Rect::from_min_size(pos2(x, y), size);
    pad::add_menu_card(ctx, state, controls, rect, button);
}

/// The list of the controls of this frame.
fn take_controls(ui: &egui::Ui, state: &mut AppState) -> Controls {
    begin(ui, state);
    std::mem::take(&mut state.desk.panels.controls)
}

/// The space between the edge of the card of a group and its rows.
const GROUP_PAD: f32 = 12.0;

/// True if the rows of the panel sit on the cards of their groups. The
/// Layers panel groups the rows of the page of a layer and of a page of the
/// collections.
fn grouped(state: &AppState, panel: PanelId) -> bool {
    match panel {
        PanelId::Layers => state.pad.layer.is_some() || state.pad.manage.page.is_some(),
        PanelId::Toolbox => state.pad.toolbox.page.is_some(),
        PanelId::Pages | PanelId::Attributes | PanelId::Table => false,
        _ => true,
    }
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
