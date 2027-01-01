//! The card of the map on the globe, at the top center of the canvas: the
//! name of the map and a close button. While the globe chooses the features
//! of a frame break, the card has their count and the Cancel and Done
//! buttons.

use eframe::egui::{self, Order, Rect, pos2, vec2};

use super::geometry::{self, PAD, Rects, TOUCH};
use super::icons::{self, Icon};
use super::theme;
use super::widgets::{self, Controls};
use crate::ui::frame_break_pick::{self, CANCEL, DONE};
use crate::ui::{AppState, Workspace};

/// The name of the close button of the card.
pub const CLOSE_MAP: &str = "Close map";

/// The space at the left of the icon and between the icon and the name.
const LEAD: f32 = 14.0;
const ICON: f32 = 20.0;

/// Shows the card while the globe shows a map. A tap on the close button
/// removes the extent and keeps the checks. The card goes below the
/// banner when the banner shows.
pub(super) fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let screen = geometry::canvas_part(rects.screen, rects.fold).shrink(geometry::PANEL_GAP);
    let top = card_top(state, rects);
    show_in(ctx, state, controls, screen, top);
}

/// Shows the card in the desktop layout, at the top center of `free`, the
/// part of the canvas that no dock covers.
pub fn desk(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, free: Rect) {
    let screen = free.shrink(geometry::PANEL_GAP);
    show_in(ctx, state, controls, screen, screen.top());
}

/// Shows the card at the top center of `screen`, at the height `top`.
fn show_in(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    top: f32,
) {
    state.pad.map_card = None;
    if state.workspace != Workspace::Globe {
        return;
    }
    let Some(map) = state.map_on_globe() else {
        return;
    };
    if let Some(count) = frame_break_pick::count_text(state) {
        return pick_card(ctx, state, controls, screen, top, &count);
    }
    let name = (state.doc.project.atlas.map(map)).map_or_else(String::new, |m| m.name.clone());
    let room = (screen.width() - 2.0 * LEAD - ICON - TOUCH - 2.0 * PAD).max(TOUCH);
    let galley =
        ctx.fonts_mut(|f| f.layout(name.clone(), theme::body(), theme::text_color(), room));
    let text = galley.size();
    let size = vec2(
        LEAD + ICON + LEAD + text.x.ceil() + TOUCH + PAD,
        (text.y.ceil() + 2.0 * PAD).max(TOUCH) + 2.0 * PAD,
    );
    let left = (screen.center().x - size.x / 2.0).max(screen.left());
    let rect = Rect::from_min_size(pos2(left, top), size);
    state.pad.map_card = Some(rect);
    let radius = widgets::card_radius(rect, egui::CornerRadius::from(theme::capsule(rect)));
    let backdrop = widgets::backdrop(ctx);
    let mut close = false;
    widgets::card(
        ctx,
        backdrop,
        "pad-map-card",
        rect,
        Order::Foreground,
        radius,
        |ui| {
            let y = rect.center().y;
            let icon =
                Rect::from_center_size(pos2(rect.left() + LEAD + ICON / 2.0, y), vec2(ICON, ICON));
            icons::paint(ui.painter(), icon, Icon::Map, ICON, theme::text_color());
            let at = pos2(icon.right() + LEAD, y);
            let place = Rect::from_min_size(at - vec2(0.0, text.y / 2.0), text);
            let label = egui::Label::new(
                egui::RichText::new(&name)
                    .font(theme::body())
                    .color(theme::text_color()),
            );
            ui.put(place.expand(1.0), label.selectable(false).wrap());
            let button = Rect::from_center_size(
                pos2(rect.right() - PAD - TOUCH / 2.0, y),
                vec2(TOUCH, TOUCH),
            );
            close =
                widgets::icon_button_at(ui, controls, button, CLOSE_MAP, Icon::Close, false, true)
                    .clicked();
        },
    );
    if close {
        state.close_map_on_globe();
    }
}

/// The top of the card: below the banner when the banner shows.
fn card_top(state: &AppState, rects: &Rects) -> f32 {
    state
        .pad
        .banner
        .map_or(rects.column_top, |b| b.bottom() + geometry::PANEL_GAP)
}

/// The card of the choice of the features of a frame break: the count of
/// the selected features, and the Cancel and Done buttons.
fn pick_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    top: f32,
    count: &str,
) {
    let width = |text: &str| {
        let galley = ctx
            .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), theme::body(), theme::text_color()));
        galley.size().x.ceil()
    };
    let button = |text: &str| (width(text) + 2.0 * LEAD).max(TOUCH);
    let (cancel_w, done_w) = (button(CANCEL), button(DONE));
    let room = (screen.width() - 2.0 * PAD - cancel_w - done_w - LEAD - PAD).max(TOUCH);
    let text = width(count).min(room);
    let size = vec2(
        LEAD + text + LEAD + cancel_w + done_w + 2.0 * PAD,
        TOUCH + 2.0 * PAD,
    );
    let left = (screen.center().x - size.x / 2.0).max(screen.left());
    let rect = Rect::from_min_size(pos2(left, top), size);
    state.pad.map_card = Some(rect);
    let radius = widgets::card_radius(rect, egui::CornerRadius::from(theme::capsule(rect)));
    let backdrop = widgets::backdrop(ctx);
    let (mut cancel, mut done) = (false, false);
    widgets::card(
        ctx,
        backdrop,
        "pad-map-card",
        rect,
        Order::Foreground,
        radius,
        |ui| {
            let y = rect.center().y;
            let place =
                Rect::from_min_size(pos2(rect.left() + LEAD, y - TOUCH / 2.0), vec2(text, TOUCH));
            let label = egui::Label::new(
                egui::RichText::new(count)
                    .font(theme::body())
                    .color(theme::text_color()),
            );
            ui.put(place, label.selectable(false).truncate());
            let right = pos2(rect.right() - PAD, y);
            done = widgets::accent_button(ui, controls, right, DONE).clicked();
            let cancel_rect = Rect::from_min_max(
                pos2(right.x - done_w - cancel_w, y - TOUCH / 2.0),
                pos2(right.x - done_w, y + TOUCH / 2.0),
            );
            let resp = widgets::hit(
                ui,
                controls,
                cancel_rect,
                CANCEL,
                egui::Sense::click(),
                true,
                None,
            );
            if resp.is_pointer_button_down_on() {
                let back = cancel_rect.shrink(widgets::HIGHLIGHT_INSET);
                ui.painter()
                    .rect_filled(back, theme::capsule(back), theme::raise());
            }
            ui.painter().text(
                cancel_rect.center(),
                egui::Align2::CENTER_CENTER,
                CANCEL,
                theme::body(),
                theme::text_color(),
            );
            cancel = resp.clicked();
        },
    );
    if done {
        frame_break_pick::done(state);
    } else if cancel {
        frame_break_pick::cancel(state);
    }
}
