//! The cards on the globe canvas while the shaders compile, and after they
//! failed.

use eframe::egui::{self, Order, Rect, Vec2, pos2, vec2};

use super::geometry::{self, Rects};
use super::{BODY_PAD, PAD, canvas_card_rect, flyout, panel_row, theme, toolbox, widgets};
use crate::globe::{CompileCard, Globe};
use crate::ui::{AppState, panels};

/// The least width of the progress bar of the globe card.
const BAR: f32 = 200.0;
/// The space between the text and the progress bar.
const BAR_GAP: f32 = 12.0;
const BAR_HEIGHT: f32 = 6.0;
const SPINNER: f32 = 16.0;

/// The card that the canvas shows now. It asks for a frame at the time when
/// the card can change.
pub(crate) fn card(ctx: &egui::Context, globe: &mut Globe) -> Option<CompileCard> {
    let (card, change) = globe.compile_card();
    if let Some(change) = change {
        ctx.request_repaint_after(change);
    }
    card
}

pub(crate) fn text(card: CompileCard) -> &'static str {
    match card {
        CompileCard::Globe(_) => panels::COMPILING_GLOBE,
        CompileCard::GlobeFailed => panels::GLOBE_FAILED,
        CompileCard::Brush => panels::COMPILING_BRUSH,
        CompileCard::BrushFailed => panels::BRUSH_FAILED,
    }
}

fn text_size(ctx: &egui::Context, text: &str) -> Vec2 {
    ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(text.to_string(), theme::body(), theme::mute());
        galley.size().ceil()
    })
}

fn label(ui: &mut egui::Ui, place: Rect, text: &str, color: egui::Color32) {
    let text = egui::RichText::new(text).font(theme::body()).color(color);
    let label = egui::Label::new(text).selectable(false);
    ui.put(place, label.wrap_mode(egui::TextWrapMode::Extend));
}

/// The part of the canvas of the iPad layout that no panel covers.
pub(super) fn free_part(state: &AppState, rects: &Rects) -> Rect {
    let mut free = geometry::canvas_part(rects.screen, rects.fold);
    free.min.y = free.min.y.max(rects.column_top);
    let below = [rects.readout, rects.sheet, rects.bar];
    for top in below.into_iter().flatten().map(|r| r.top()) {
        free.max.y = free.max.y.min(top - geometry::GAP);
    }
    let panels = state.pad.panels.iter().map(|(_, rect)| *rect);
    let panels = panels.filter(|_| rects.sheet.is_none());
    let tools = (!rects.row).then_some(rects.tools);
    let middle = rects.screen.center().x;
    for side in panels.chain(tools) {
        if side.center().x < middle {
            free.min.x = free.min.x.max(side.right() + geometry::GAP);
        } else {
            free.max.x = free.max.x.min(side.left() - geometry::GAP);
        }
    }
    free
}

/// The card of the shaders of the globe: the text, and the progress bar
/// below it. It is in the middle of the globe, or in the middle of `free`
/// if a panel covers that place.
pub(crate) fn globe(ctx: &egui::Context, state: &mut AppState, free: Rect) {
    let Some(card) = card(ctx, &mut state.globe) else {
        return;
    };
    let share = match card {
        CompileCard::Globe(share) => Some(share),
        CompileCard::GlobeFailed => None,
        CompileCard::Brush | CompileCard::BrushFailed => return,
    };
    let text = text(card);
    let text_size = text_size(ctx, text);
    let mut size = text_size + Vec2::splat(2.0 * BODY_PAD);
    if share.is_some() {
        size = size.max(vec2(BAR + 2.0 * BODY_PAD, 0.0)) + vec2(0.0, BAR_GAP + BAR_HEIGHT);
    }
    let mut rect = Rect::from_center_size(state.globe.rect.center(), size);
    if !free.contains_rect(rect) {
        rect = Rect::from_center_size(free.center(), size);
    }
    widgets::card_from(
        ctx,
        state.globe.backdrop(),
        "compile-globe",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        rect.center(),
        |ui| {
            let inner = rect.shrink(BODY_PAD);
            let place = Rect::from_min_size(inner.min, vec2(inner.width(), text_size.y));
            label(ui, place, text, theme::text_color());
            if let Some(share) = share {
                let top = pos2(inner.left(), inner.bottom() - BAR_HEIGHT);
                let place = Rect::from_min_max(top, inner.max);
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                toolbox::progress_bar(&mut ui, share);
            }
        },
    );
}

/// The card of a brush that the user tried to paint with, in the place of
/// the card of a held stroke: a spinner and the text. True if it shows.
pub(super) fn brush(ctx: &egui::Context, state: &mut AppState, room: flyout::Room) -> bool {
    let card = match card(ctx, &mut state.globe) {
        Some(card @ (CompileCard::Brush | CompileCard::BrushFailed)) => card,
        _ => return false,
    };
    let spinner = card == CompileCard::Brush;
    let text = text(card);
    let lead = if spinner { SPINNER + 8.0 } else { 0.0 };
    let width = lead + text_size(ctx, text).x + 2.0 * BODY_PAD;
    let rect = canvas_card_rect(state, room, vec2(width, panel_row() + 2.0 * PAD));
    let hold = ctx
        .input(|i| i.pointer.latest_pos())
        .unwrap_or(rect.center_top());
    widgets::card_from(
        ctx,
        state.globe.backdrop(),
        "compile-brush",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        hold.clamp(rect.min, rect.max),
        |ui| {
            let mut place = rect.shrink2(vec2(BODY_PAD, 0.0));
            if spinner {
                let middle = pos2(place.left() + SPINNER / 2.0, place.center().y);
                let spin = Rect::from_center_size(middle, Vec2::splat(SPINNER));
                ui.put(
                    spin,
                    egui::Spinner::new().size(SPINNER).color(theme::mute()),
                );
                place.min.x += lead;
            }
            label(ui, place, text, theme::mute());
        },
    );
    true
}
