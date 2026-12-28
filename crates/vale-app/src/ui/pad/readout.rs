//! The readout at the lower left of the canvas of the World workspace, its
//! View popover, and the banner of a save that failed.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Order, Rect, Sense, pos2, vec2};
use vale_sphere::{ProjectionKind, ProjectionSpec};

use super::geometry::{self, PAD, ROW, Rects, TOUCH};
use super::icons::{self, Icon};
use super::list;
use super::number::Number;
use super::widgets::{self, BODY_PAD, Controls, panel_row};
use super::{
    BACK_TO_VIEW, DIVIDER, GRATICULE, OVERLAY_OPACITY, OVERLAY_SETTINGS, PLAIN_ROCK, PROJECTION,
    RECENTER, RESET, ROCK_OVERLAY, VIEW, VIEWS, ViewList, theme,
};
use crate::globe::WorldView;
use crate::globe::preview::RockLook;
use crate::ui::{AppState, FileNote, SaveMark, Workspace};

/// The time that the place stays after the last touch on the canvas.
pub const PLACE_TIME: Duration = Duration::from_secs(1);
/// The height of the card of the place.
pub const PLACE_HEIGHT: f32 = 34.0;
/// The space between the card of the place and the card below it.
const PLACE_GAP: f32 = 6.0;
/// The least space above and below the text of a capsule.
const CAPSULE_PAD: f32 = 6.0;
/// The height of the bar of the scale bar, and the space below it.
const BAR: f32 = 4.0;
const BAR_GAP: f32 = 2.0;
/// The space at the sides of a text in a card of the readout.
pub(super) const READOUT_PAD: f32 = 12.0;
/// The space between the divider of the readout and the scale bar.
const SCALE_GAP: f32 = 6.0;
/// The width of the View popover. A narrow screen makes it narrower.
pub const VIEW_MENU_WIDTH: f32 = 340.0;
/// The height of the segmented control of the View popover.
const TABS: f32 = TOUCH + 2.0 * PAD;
/// The size of the icon of a segment.
const TAB_ICON: f32 = 18.0;
/// The text of the banner of a save that failed.
pub const SAVE_FAILED: &str = "Could not save. Changes are kept and saved again.";
/// The side of the warning sign of the banner.
const WARNING: f32 = 14.0;
/// The fill of the banner of a save that failed, and its warning sign.
const ALERT: Color32 = Color32::from_rgb(238, 116, 100);

/// True if the place shows above the readout. It shows while a touch is
/// down on the canvas or the pen hovers over it, while the Measure tool has
/// a result, and for `PLACE_TIME` after `last_down`, the last time of a
/// touch or a hover.
pub fn shows_place(down: bool, measure: bool, last_down: Option<Instant>, now: Instant) -> bool {
    let recent = |at: Instant| now.saturating_duration_since(at) < PLACE_TIME;
    down || measure || last_down.is_some_and(recent)
}

/// The width of a text in the monospace font.
pub(super) fn mono_width(ctx: &egui::Context, text: &str) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), theme::mono(), theme::text_color()))
        .size()
        .x
        .ceil()
}

/// Paints a text in the monospace font at the left of `place`, at its
/// middle.
/// The height of a capsule with `content` points of text: `PLACE_HEIGHT`,
/// or more for a large text size.
fn capsule_height(content: f32) -> f32 {
    PLACE_HEIGHT.max(content + 2.0 * CAPSULE_PAD)
}

/// The height of a capsule with a line of text in the monospace font.
pub(super) fn line_height(ctx: &egui::Context) -> f32 {
    capsule_height(ctx.fonts_mut(|f| f.row_height(&theme::mono())))
}

/// The height of the scale bar and its labels.
fn scale_content(ctx: &egui::Context) -> f32 {
    BAR + BAR_GAP + ctx.fonts_mut(|f| f.row_height(&theme::small()))
}

pub(super) fn paint_line(ui: &egui::Ui, place: Rect, text: &str) {
    let painter = ui.painter_at(place.expand(2.0));
    let at = pos2(place.left(), place.center().y);
    painter.text(
        at,
        Align2::LEFT_CENTER,
        text,
        theme::mono(),
        theme::text_color(),
    );
}

/// The readout at the lower left of the canvas: a card with the View button
/// and the scale bar at the bottom of the band, and the card of the place
/// above it while it shows.
pub(super) fn readout(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let pad = &mut state.pad;
    pad.readout_scale = None;
    pad.place_rect = None;
    pad.scale_rect = None;
    // A compact screen has the View button in the top row, and the scale
    // is an overlay below the top row.
    if rects.top_overlay() {
        scale_overlay(ctx, state, rects);
        return;
    }
    pad.view_rect = None;
    pad.view_button = None;
    let Some(band) = rects.readout else {
        state.pad.view_menu = false;
        return;
    };
    let flat = state.globe.world_view == WorldView::Flat;
    let world = &state.doc.project.world;
    let scale = km_per_point(&state.globe, world.radius_km)
        .and_then(|km| crate::scale_bar::readout_scale(km, world.units));
    state.pad.readout_scale = scale.map(|s| s.label());
    let width = match scale {
        Some(s) => PAD + TOUCH + DIVIDER + SCALE_GAP + scale_width(ctx, s) + READOUT_PAD,
        None => ROW,
    };
    let rect = Rect::from_min_size(
        pos2(band.left(), band.bottom() - ROW),
        vec2(width.min(band.width()), ROW),
    );
    let button = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(TOUCH, TOUCH));
    state.pad.view_rect = Some(rect);
    state.pad.view_button = Some(button);
    let backdrop = state.globe.backdrop();
    widgets::card(
        ctx,
        backdrop,
        "pad-view",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        |ui| {
            view_button(ui, state, controls, button, flat);
            if let Some(scale) = scale {
                let x = button.right() + DIVIDER / 2.0;
                let line = Rect::from_center_size(pos2(x, rect.center().y), vec2(1.0, 24.0));
                ui.painter().rect_filled(line, 0.0, theme::divider());
                let left = button.right() + DIVIDER + SCALE_GAP;
                paint_scale(ui, pos2(left, rect.center().y), rect, scale);
            }
        },
    );
    place_card(ctx, state, band, rect);
}

/// The scale bar of a compact screen: a glass capsule at the left margin,
/// below the World menu, as wide as the scale bar and its labels. The
/// place, while it shows, is a capsule of the same style below it.
fn scale_overlay(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let world = &state.doc.project.world;
    let scale = km_per_point(&state.globe, world.radius_km)
        .and_then(|km| crate::scale_bar::readout_scale(km, world.units));
    state.pad.readout_scale = scale.map(|s| s.label());
    let left = rects.left_margin();
    let room = rects.screen.right() - rects.bands.right - geometry::MARGIN - left;
    let backdrop = state.globe.backdrop();
    let mut top = rects.column_top;
    state.pad.scale_rect = None;
    state.pad.place_rect = None;
    if let Some(scale) = scale {
        let width = (scale_width(ctx, scale) + 2.0 * READOUT_PAD).min(room);
        let height = capsule_height(scale_content(ctx));
        let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
        top = rect.bottom() + PLACE_GAP;
        // An open sheet covers the capsules of the canvas.
        if rects.sheet.is_some_and(|s| s.intersects(rect)) {
            return;
        }
        state.pad.scale_rect = Some(rect);
        widgets::card(
            ctx,
            backdrop,
            "pad-scale",
            rect,
            Order::Middle,
            theme::CARD_RADIUS.into(),
            |ui| {
                let at = pos2(rect.left() + READOUT_PAD, rect.center().y);
                paint_scale(ui, at, rect, scale);
            },
        );
    }
    let now = Instant::now();
    let down = state.pad.canvas_down || state.pad.pen_hover;
    if down && !state.headless {
        state.pad.last_down = Some(now);
    }
    let last = state.pad.last_down.filter(|_| !state.headless);
    let measure = state.measure_readout().is_some();
    // The card of the cross section takes the place of the capsule.
    let covered = state.section_card.is_some() && !measure;
    if covered || !shows_place(down, measure, last, now) {
        return;
    }
    if let Some(at) = last.filter(|_| !down && !measure) {
        ctx.request_repaint_after(PLACE_TIME.saturating_sub(now.saturating_duration_since(at)));
    }
    let text = super::readout_line(state);
    let at = pos2(left, top);
    state.pad.place_rect = text_capsule(ctx, backdrop, "pad-place", at, room, &text, rects.sheet);
}

/// A glass capsule with a line of text in the monospace font, with its top
/// left corner at `at`, at most `room` wide. Returns its place. A `sheet`
/// that overlaps the capsule covers it, and then it does not show.
pub(super) fn text_capsule(
    ctx: &egui::Context,
    backdrop: Option<eframe::egui_wgpu::wgpu::TextureFormat>,
    id: &str,
    at: egui::Pos2,
    room: f32,
    text: &str,
    sheet: Option<Rect>,
) -> Option<Rect> {
    let width = (mono_width(ctx, text) + 2.0 * READOUT_PAD).min(room);
    let rect = Rect::from_min_size(at, vec2(width, line_height(ctx)));
    if sheet.is_some_and(|s| s.intersects(rect)) {
        return None;
    }
    widgets::card(
        ctx,
        backdrop,
        id,
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        |ui| paint_line(ui, rect.shrink2(vec2(READOUT_PAD, 0.0)), text),
    );
    Some(rect)
}

/// The card of the place, at the right of the card of the readout, while
/// `shows_place` is true. A test has no clock, so there the place does not
/// stay after the touch.
fn place_card(ctx: &egui::Context, state: &mut AppState, band: Rect, card: Rect) {
    let now = Instant::now();
    let down = state.pad.canvas_down || state.pad.pen_hover;
    if down && !state.headless {
        state.pad.last_down = Some(now);
    }
    let last = state.pad.last_down.filter(|_| !state.headless);
    let measure = state.measure_readout().is_some();
    if !shows_place(down, measure, last, now) {
        return;
    }
    if let Some(at) = last.filter(|_| !down && !measure) {
        ctx.request_repaint_after(PLACE_TIME.saturating_sub(now.saturating_duration_since(at)));
    }
    let text = super::readout_line(state);
    let width = (mono_width(ctx, &text) + 2.0 * READOUT_PAD).min(band.width());
    // The place is at the right of the readout, on its middle line.
    let left = card.right() + PLACE_GAP;
    let width = width.min(band.right() - left);
    let height = line_height(ctx);
    let top = card.center().y - height / 2.0;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    state.pad.place_rect = Some(rect);
    widgets::card(
        ctx,
        state.globe.backdrop(),
        "pad-place",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        |ui| paint_line(ui, rect.shrink2(vec2(READOUT_PAD, 0.0)), &text),
    );
}

/// The button that opens the View popover. It shows the icon of the
/// present view, and it has the accent color while the popover is open.
pub(super) fn view_button(
    ui: &egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rect: Rect,
    flat: bool,
) {
    let open = state.pad.view_menu;
    let resp = widgets::hit(ui, controls, rect, VIEW, Sense::click(), true, Some(open));
    let painter = ui.painter();
    let inner = rect.shrink(widgets::HIGHLIGHT_INSET);
    let radius = widgets::control_radius(inner);
    if open {
        let fill = theme::pick();
        painter.rect_filled(inner, radius, fill);
    }
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(inner, radius, theme::raise());
    }
    let color = if open {
        theme::text_color()
    } else {
        theme::mute()
    };
    let icon = if flat { Icon::Map } else { Icon::World };
    icons::paint(painter, rect, icon, widgets::ICON, color);
    if resp.clicked() {
        state.pad.view_menu = !open;
        state.pad.view_list = None;
    }
}

/// The width of the scale bar with the label at its end.
fn scale_width(ctx: &egui::Context, scale: crate::scale_bar::ReadoutScale) -> f32 {
    let label = ctx
        .fonts_mut(|f| f.layout_no_wrap(scale.label(), theme::small(), theme::text_color()))
        .size()
        .x;
    scale.length as f32 + (label / 2.0).ceil()
}

/// The scale bar with four divisions, and "0" and its round distance below
/// it. `at` is the left end, at the middle of the bar and the labels.
fn paint_scale(ui: &egui::Ui, at: egui::Pos2, card: Rect, scale: crate::scale_bar::ReadoutScale) {
    let painter = ui.painter_at(card);
    let top = at.y - scale_content(ui.ctx()) / 2.0;
    let bar = Rect::from_min_size(pos2(at.x, top), vec2(scale.length as f32, BAR));
    let part = bar.width() / 4.0;
    for i in 0..4 {
        let fill = if i % 2 == 0 {
            theme::text_color()
        } else {
            theme::track()
        };
        let x = bar.left() + i as f32 * part;
        let rect = Rect::from_min_max(pos2(x, bar.top()), pos2(x + part, bar.bottom()));
        painter.rect_filled(rect, 0.0, fill);
    }
    let labels = bar.bottom() + BAR_GAP;
    let font = theme::small();
    let zero = pos2(bar.left(), labels);
    painter.text(zero, Align2::LEFT_TOP, "0", font.clone(), theme::mute());
    let end = pos2(bar.right(), labels);
    painter.text(end, Align2::CENTER_TOP, scale.label(), font, theme::mute());
}

/// The kilometers in one point at the center of the view. On the flat map,
/// the distance between two places 40 points apart.
fn km_per_point(globe: &crate::globe::Globe, world_km: f64) -> Option<f64> {
    let on_globe = world_km / globe.radius();
    if globe.world_view == WorldView::Flat {
        let center = globe.rect.center();
        let side = vec2(20.0, 0.0);
        if let (Some(a), Some(b)) = (
            globe.unproject(center - side),
            globe.unproject(center + side),
        ) {
            let km = crate::globe::math::angle(a, b) * world_km / 40.0;
            if km.is_finite() && km > 0.0 {
                return Some(km);
            }
        }
    }
    (on_globe.is_finite() && on_globe > 0.0).then_some(on_globe)
}

/// The place of a touch that started in this frame.
fn pressed_at(ctx: &egui::Context) -> Option<egui::Pos2> {
    ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    })
}

/// The View popover above the card of the readout, at its left edge, and
/// the card that one of its rows opens. That card is at the right of the
/// popover. Where it has no room there, it takes the place of the popover,
/// and its first row goes back. A touch outside closes the card, and with no
/// card the popover.
pub(super) fn view_menu(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    state.pad.view_menu_rect = None;
    state.pad.view_list_rect = None;
    let flat = state.globe.world_view == WorldView::Flat;
    let (Some(card), Some(button)) = (state.pad.view_rect, state.pad.view_button) else {
        state.pad.view_menu = false;
        state.pad.view_list = None;
        return;
    };
    if !state.pad.view_menu {
        state.pad.view_list = None;
        return;
    }
    close_view_list(state);
    let rows = view_option_rows(state, flat);
    let height = 2.0 * widgets::menu_inset().y + TABS + rows * panel_row();
    let screen = rects.screen.shrink(geometry::PANEL_GAP);
    // On a compact screen, the popover is below the top row, at the right
    // end of the actions card, as wide as the margins allow.
    let menu = if rects.top_overlay() {
        let left = rects.screen.left() + rects.bands.left + geometry::MARGIN;
        let width = VIEW_MENU_WIDTH.min(rects.actions.right() - left);
        let top = rects.actions.bottom() + geometry::GAP;
        Rect::from_min_size(
            pos2(rects.actions.right() - width, top),
            vec2(width, height),
        )
    } else {
        let width = VIEW_MENU_WIDTH.min(screen.right() - card.left());
        let top = (card.top() - geometry::PANEL_GAP - height).max(rects.column_top);
        Rect::from_min_size(pos2(card.left(), top), vec2(width, height))
    };
    let room = Rect::from_x_y_ranges(screen.x_range(), rects.column_top..=rects.panel_bottom);
    let menu = geometry::off_fold(menu, button, rects.fold, room);
    let list = |open: Option<ViewList>| {
        open.map(|open| {
            let width = match open {
                ViewList::Projections => geometry::MENU_WIDTH,
                ViewList::Overlay => menu.width(),
            };
            let side = menu.right() + geometry::PANEL_GAP;
            let beside = side + width <= screen.right();
            let left = if beside { side } else { menu.left() };
            let back = if beside { 0.0 } else { panel_row() };
            let height = 2.0 * widgets::menu_inset().y + back + view_list_height(open);
            let size = vec2(width, height);
            let top = if rects.top_overlay() {
                menu.top()
            } else {
                (menu.bottom() - size.y).max(rects.column_top)
            };
            geometry::off_fold(
                Rect::from_min_size(pos2(left, top), size),
                menu,
                rects.fold,
                room,
            )
        })
    };
    let open = list(state.pad.view_list);
    if let Some(pos) = pressed_at(ctx) {
        let in_list = open.is_some_and(|l| l.contains(pos));
        let covered = open.is_some_and(|l| l.left() == menu.left());
        let in_menu = !covered && menu.contains(pos);
        press_view(state, pos, in_list, in_menu || button.contains(pos));
        if !state.pad.view_menu {
            return;
        }
    }
    let open = state.pad.view_list;
    let list = list(open);
    let covered = list.is_some_and(|l| l.left() == menu.left());
    state.pad.view_list_row = None;
    if !covered {
        state.pad.view_menu_rect = Some(menu);
        let backdrop = state.globe.backdrop();
        let origin = button.center().clamp(menu.min, menu.max);
        widgets::menu_card(ctx, backdrop, "pad-view-menu", menu, origin, |ui| {
            view_rows(ui, state, controls, flat);
        });
    }
    if let Some((open, list)) = open.zip(list) {
        state.pad.view_list_rect = Some(list);
        // The card grows from its row, or from the menu that it covers.
        let row = controls.iter().find(|c| c.name == view_list_row(open));
        let opener = row.map_or(menu, |c| c.rect);
        let origin = opener.center().clamp(list.min, list.max);
        match open {
            ViewList::Projections => projections(ctx, state, controls, list, origin, covered),
            ViewList::Overlay => {
                let backdrop = state.globe.backdrop();
                widgets::menu_card(ctx, backdrop, "pad-overlay", list, origin, |ui| {
                    if covered {
                        back_row(ui, state, controls, OVERLAY_SETTINGS);
                    }
                    overlay_rows(ui, state, controls);
                });
            }
        }
    }
}

/// A press at `pos` while the View popover is open. A press outside the card
/// of a row closes only that card. The row of the card closes it by its
/// click. With no card, a press outside the popover closes the popover.
/// `in_view`: the press is on the popover or on the View button.
pub(crate) fn press_view(state: &mut AppState, pos: egui::Pos2, in_list: bool, in_view: bool) {
    let pad = &mut state.pad;
    if pad.view_list.is_none() {
        pad.view_menu &= in_view;
    } else if !in_list && !pad.view_list_row.is_some_and(|row| row.contains(pos)) {
        pad.view_list = None;
    }
}

/// The first row of a card that covers the View popover, with the name of
/// the card. A tap goes back to the popover.
fn back_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, title: &str) {
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let resp = widgets::text_row_as(ui, controls, BACK_TO_VIEW, title, 26.0, false, true);
    let at = resp.rect.left_center() + vec2(8.0, 0.0);
    let icon = Rect::from_center_size(at, vec2(18.0, 18.0));
    icons::paint(ui.painter(), icon, Icon::Back, 18.0, theme::mute());
    rule(ui);
    if resp.clicked() {
        state.pad.view_list = None;
    }
}

/// A row of the View popover that opens a card, and closes it if it is open.
fn view_list_open_row(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    list: ViewList,
    value: &str,
) {
    let resp = widgets::open_row(ui, controls, view_list_row(list), value);
    if resp.clicked() {
        state.pad.view_list = (state.pad.view_list != Some(list)).then_some(list);
    }
    if state.pad.view_list == Some(list) {
        state.pad.view_list_row = Some(resp.rect);
    }
}

/// Closes the card of a row that the View popover does not have now.
pub(crate) fn close_view_list(state: &mut AppState) {
    let shows = match state.pad.view_list {
        Some(ViewList::Projections) => state.globe.world_view == WorldView::Flat,
        Some(ViewList::Overlay) => state.globe.rock_overlay(),
        None => return,
    };
    if !shows {
        state.pad.view_list = None;
    }
}

/// The name of the row that opens a card.
pub(crate) fn view_list_row(list: ViewList) -> &'static str {
    match list {
        ViewList::Projections => PROJECTION,
        ViewList::Overlay => OVERLAY_SETTINGS,
    }
}

/// The height of the rows of a card.
pub(crate) fn view_list_height(list: ViewList) -> f32 {
    match list {
        ViewList::Projections => ProjectionKind::ALL.len() as f32 * panel_row(),
        ViewList::Overlay => widgets::slider_height() + panel_row(),
    }
}

/// The settings of the rock overlay: its opacity, and the switch of the
/// color of plain rock.
pub(crate) fn overlay_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let before = state.settings.rock_look;
    let look = &mut state.settings.rock_look;
    let least = f64::from(RockLook::LEAST);
    let opacity = Number::new(OVERLAY_OPACITY, f64::from(look.opacity), least..=1.0)
        .label("Opacity")
        .percent()
        .default(f64::from(RockLook::OPACITY))
        .slider(ui, controls);
    if let Some(opacity) = opacity {
        look.opacity = opacity as f32;
    }
    rule(ui);
    widgets::switch_row(ui, controls, PLAIN_ROCK, PLAIN_ROCK, &mut look.plain);
    // The next frame draws and saves the new look.
    if *look != before {
        ui.ctx().request_repaint();
    }
}

/// The rows of the View popover.
fn view_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, flat: bool) {
    if let Some(view) = view_tabs(ui, controls, state.globe.world_view) {
        state.globe.world_view = view;
    }
    view_options(ui, state, controls, flat);
}

/// The row with the colors of the rock overlay, from soft to hard rock.
fn rock_legend(ui: &mut egui::Ui, plain: bool) {
    let size = vec2(ui.available_width(), panel_row());
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let names = crate::ui::section::legend(ui, egui::Pos2::ZERO, 0.0, plain, false);
    let bar = (rect.width() - names).max(0.0);
    let at = pos2(rect.left(), rect.center().y);
    crate::ui::section::legend(ui, at, bar, plain, true);
}

/// The number of the rows of `view_options`.
pub(crate) fn view_option_rows(state: &AppState, flat: bool) -> f32 {
    let overlay = state.globe.rock_overlay();
    let rock = f32::from(u8::from(state.globe.has_rock()) + 2 * u8::from(overlay));
    rock + if flat { 4.0 } else { 1.0 }
}

/// The rows of the View popover below the views: the Graticule switch, the
/// Rock overlay switch if the active layer has rock layers, the legend and the
/// settings of the overlay while it shows, and in the flat view, Projection,
/// Recenter, and Reset view.
pub(crate) fn view_options(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    flat: bool,
) {
    let graticule = &mut state.globe.preview.graticule;
    widgets::switch_row(ui, controls, GRATICULE, GRATICULE, graticule);
    // The rows of a frame are the rows of `view_option_rows`.
    let overlay = state.globe.rock_overlay();
    if state.globe.has_rock() {
        rule(ui);
        let on = &mut state.globe.preview.rock;
        widgets::switch_row(ui, controls, ROCK_OVERLAY, ROCK_OVERLAY, on);
    }
    if overlay {
        rock_legend(ui, state.settings.rock_look.plain);
        rule(ui);
        view_list_open_row(ui, state, controls, ViewList::Overlay, "");
    }
    if !flat {
        return;
    }
    rule(ui);
    let name = state.globe.flat.spec().kind.name();
    view_list_open_row(ui, state, controls, ViewList::Projections, name);
    rule(ui);
    let flat = &mut state.globe.flat;
    let can = flat.can_center_here();
    if widgets::text_row(ui, controls, RECENTER, 0.0, false, can).clicked() {
        flat.center_here();
    }
    rule(ui);
    let can = flat.can_reset();
    if widgets::text_row(ui, controls, RESET, 0.0, false, can).clicked() {
        flat.reset();
    }
}

/// A line between two rows of a menu, at the top of the next row.
fn rule(ui: &egui::Ui) {
    let y = ui.cursor().top();
    let x = ui.max_rect().x_range();
    let stroke = egui::Stroke::new(1.0, theme::divider());
    ui.painter().hline(x, y, stroke);
}

/// The segmented control of the globe and the flat view, with an icon and a
/// name in each segment. Returns the view that the user chose.
fn view_tabs(ui: &mut egui::Ui, controls: &mut Controls, view: WorldView) -> Option<WorldView> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TABS), Sense::hover());
    // The track is `theme::ROW_INSET` from the sides and the top of the card.
    let inset = widgets::menu_inset();
    let track = row.expand2(vec2(inset.x - theme::ROW_INSET, inset.y - theme::ROW_INSET));
    let (radius, thumb) = widgets::menu_track_radius(track, 2.0 * widgets::HIGHLIGHT_INSET);
    ui.painter().rect_filled(track, radius, theme::track());
    let inner = track.shrink(widgets::HIGHLIGHT_INSET);
    let width = inner.width() / 2.0;
    let views = [
        (VIEWS[0], Icon::World, WorldView::Globe),
        (VIEWS[1], Icon::Map, WorldView::Flat),
    ];
    let mut chosen = None;
    for (i, (name, icon, segment)) in views.into_iter().enumerate() {
        let min = pos2(inner.left() + i as f32 * width, inner.top());
        let rect = Rect::from_min_size(min, vec2(width, TOUCH));
        let on = view == segment;
        let resp = widgets::hit(ui, controls, rect, name, Sense::click(), true, Some(on));
        let painter = ui.painter();
        if on || resp.is_pointer_button_down_on() {
            let back = rect.shrink(widgets::HIGHLIGHT_INSET);
            painter.rect_filled(back, thumb, theme::raise());
        }
        let color = if on {
            theme::text_color()
        } else {
            theme::mute()
        };
        let galley = painter.layout_no_wrap(name.to_owned(), theme::body(), color);
        let left = rect.center().x - (TAB_ICON + 6.0 + galley.size().x) / 2.0;
        let y = rect.center().y;
        let at = Rect::from_center_size(pos2(left + TAB_ICON / 2.0, y), vec2(TAB_ICON, TAB_ICON));
        icons::paint(painter, at, icon, TAB_ICON, color);
        let text = pos2(left + TAB_ICON + 6.0, y - galley.size().y / 2.0);
        painter.galley(text, galley, color);
        if resp.clicked() && !on {
            chosen = Some(segment);
        }
    }
    chosen
}

/// The list of the projections of the flat view in `rect`. A tap on a row
/// picks the projection and closes the list. `back`: the list has the row
/// that goes back.
pub(crate) fn projections(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rect: Rect,
    origin: egui::Pos2,
    back: bool,
) {
    let backdrop = state.globe.backdrop();
    widgets::menu_card(ctx, backdrop, "pad-projections", rect, origin, |ui| {
        if back {
            back_row(ui, state, controls, PROJECTION);
        }
        let spec = state.globe.flat.spec();
        let kinds = ProjectionKind::ALL;
        let rows: Vec<list::Row<usize>> = (kinds.iter().enumerate())
            .map(|(i, kind)| list::Row::new(i, kind.name()))
            .collect();
        let mut taps = list::ListState::default();
        let events = list::show(
            ui,
            controls,
            &mut taps,
            list::Spec::default(),
            &rows,
            |ui, c, cell, i| {
                if kinds[i] == spec.kind {
                    let tick = Rect::from_center_size(
                        pos2(cell.rect.right() - 14.0, cell.rect.center().y),
                        vec2(18.0, 18.0),
                    );
                    icons::paint(&cell.painter, tick, Icon::Tick, 18.0, theme::accent());
                }
                let look = list::Look {
                    text: kinds[i].name(),
                    ..list::Look::default()
                };
                list::draw(ui, c, cell, &look)
            },
        );
        for event in events {
            if let list::Event::Tap(i) = event {
                let kind = kinds[i];
                state.globe.flat.set_spec(ProjectionSpec { kind, ..spec });
                state.pad.view_list = None;
            }
        }
    });
}

/// The banner at the top center of the screen below the top row: a save
/// that failed, or else in the globe workspace, a raster layer that does not
/// fit in the memory, or else the state of a file that the system gives. It stays while its state stays, and a touch goes
/// through it.
pub(super) fn banner(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    // On a partially folded device, the banner is in one part of the
    // canvas.
    let screen = geometry::canvas_part(rects.screen, rects.fold).shrink(geometry::PANEL_GAP);
    banner_in(ctx, state, screen, rects.column_top);
}

/// The banner at the top center of `room`, with its top at `top`.
pub(crate) fn banner_in(ctx: &egui::Context, state: &mut AppState, room: Rect, top: f32) {
    state.pad.banner = None;
    let time = |(note, at): &(FileNote, Instant)| Some((note.time()?, at.elapsed()));
    if let Some((time, age)) = state.file_note.as_ref().and_then(time) {
        match time.checked_sub(age) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ => state.file_note = None,
        }
    }
    let mut warning = true;
    let text = if state.save_mark(Instant::now()) == Some(SaveMark::Failed) {
        SAVE_FAILED.to_owned()
    } else if let Some((_, note)) = state
        .memory_note
        .as_ref()
        .filter(|_| state.workspace == Workspace::Globe)
    {
        note.clone()
    } else if let Some((note, _)) = &state.file_note {
        warning = *note == FileNote::ImportFailed;
        note.text()
    } else {
        return;
    };
    let screen = room;
    let lead = if warning { WARNING + 10.0 } else { 0.0 };
    let side = BODY_PAD;
    let room = (screen.width() - 2.0 * side - lead).max(TOUCH);
    let galley = ctx.fonts_mut(|f| f.layout(text, theme::body(), theme::text_color(), room));
    let text = galley.size();
    let size = vec2(
        text.x.ceil() + lead + 2.0 * side,
        (text.y.ceil() + 24.0).max(TOUCH),
    );
    let left = (screen.center().x - size.x / 2.0).max(screen.left());
    let rect = Rect::from_min_size(pos2(left, top), size);
    state.pad.banner = Some(rect);
    let radius = egui::CornerRadius::from(theme::CARD_RADIUS);
    egui::Area::new(egui::Id::new("pad-banner"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let painter = ui.painter();
            let identity = egui::emath::TSTransform::IDENTITY;
            widgets::paint_card(painter, Order::Foreground, rect, radius, identity);
            let y = rect.center().y;
            let sign = Rect::from_center_size(
                pos2(rect.left() + side + WARNING / 2.0, y),
                vec2(WARNING, WARNING),
            );
            if warning {
                paint_warning(painter, sign, ALERT);
            }
            let at = pos2(rect.left() + side + lead, y - text.y / 2.0);
            painter.galley(at, galley, theme::text_color());
        });
}

/// A warning sign: a triangle with an exclamation mark.
pub(super) fn paint_warning(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let (center, top) = (rect.center(), rect.top() + 1.0);
    let half = rect.width() / 2.0 - 0.5;
    let corners = vec![
        pos2(center.x, top),
        pos2(center.x + half, rect.bottom() - 1.0),
        pos2(center.x - half, rect.bottom() - 1.0),
    ];
    painter.add(egui::Shape::closed_line(corners, stroke));
    let line = [pos2(center.x, top + 4.5), pos2(center.x, top + 8.0)];
    painter.line_segment(line, stroke);
    painter.circle_filled(pos2(center.x, top + 10.2), 0.8, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_shows_while_a_touch_is_down_and_for_a_second_after_it() {
        let now = Instant::now();
        assert!(!shows_place(false, false, None, now));
        assert!(shows_place(true, false, None, now));
        assert!(shows_place(false, true, None, now));
        let just = now - Duration::from_millis(200);
        assert!(shows_place(false, false, Some(just), now));
        let long = now - PLACE_TIME;
        assert!(!shows_place(false, false, Some(long), now));
        // The Measure tool keeps the place.
        assert!(shows_place(false, true, Some(long), now));
    }
}
