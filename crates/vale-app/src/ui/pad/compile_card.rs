//! The cards on the globe canvas while the shaders compile, and after they
//! failed.

use eframe::egui::{self, Order, Pos2, Rect, Vec2, pos2, vec2};

use super::geometry::{self, Rects};
use super::{BODY_PAD, PAD, canvas_card_rect, flyout, panel_row, theme, widgets};
use crate::globe::{CompileCard, Globe};
use crate::ui::{AppState, panels};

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
        CompileCard::Globe => panels::COMPILING_GLOBE,
        CompileCard::GlobeFailed => panels::GLOBE_FAILED,
        CompileCard::Brush => panels::COMPILING_BRUSH,
        CompileCard::BrushFailed => panels::BRUSH_FAILED,
        CompileCard::RockFull => panels::ROCK_FULL,
    }
}

/// True if the card shows a spinner. A failure shows none.
pub(crate) fn spins(card: CompileCard) -> bool {
    matches!(card, CompileCard::Globe | CompileCard::Brush)
}

fn text_size(ctx: &egui::Context, text: &str) -> Vec2 {
    ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(text.to_string(), theme::body(), theme::mute());
        galley.size().ceil()
    })
}

/// The space from the left of the spinner to the text.
fn lead(card: CompileCard) -> f32 {
    if spins(card) { SPINNER + 8.0 } else { 0.0 }
}

fn size(ctx: &egui::Context, card: CompileCard) -> Vec2 {
    let width = lead(card) + text_size(ctx, text(card)).x + 2.0 * BODY_PAD;
    vec2(width, panel_row() + 2.0 * PAD)
}

/// Draws the card at `rect`: the spinner and the text. It grows from
/// `origin`.
fn show(
    ctx: &egui::Context,
    state: &AppState,
    card: CompileCard,
    rect: Rect,
    origin: Pos2,
    color: egui::Color32,
) {
    let id = match card {
        CompileCard::Globe | CompileCard::GlobeFailed => "compile-globe",
        CompileCard::Brush | CompileCard::BrushFailed | CompileCard::RockFull => "compile-brush",
    };
    widgets::card_from(
        ctx,
        state.globe.backdrop(),
        id,
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        origin,
        |ui| {
            let mut place = rect.shrink2(vec2(BODY_PAD, 0.0));
            if spins(card) {
                let middle = pos2(place.left() + SPINNER / 2.0, place.center().y);
                let spin = Rect::from_center_size(middle, Vec2::splat(SPINNER));
                ui.put(spin, egui::Spinner::new().size(SPINNER).color(color));
                place.min.x += lead(card);
            }
            let text = egui::RichText::new(text(card))
                .font(theme::body())
                .color(color);
            let label = egui::Label::new(text).selectable(false);
            ui.put(place, label.wrap_mode(egui::TextWrapMode::Extend));
        },
    );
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

/// The card of the shaders of the globe. It is in the middle of the globe,
/// or in the middle of `free` if a panel covers that place.
pub(crate) fn globe(ctx: &egui::Context, state: &mut AppState, free: Rect) {
    let card = match card(ctx, &mut state.globe) {
        Some(card @ (CompileCard::Globe | CompileCard::GlobeFailed)) => card,
        _ => return,
    };
    let size = size(ctx, card);
    let mut rect = Rect::from_center_size(state.globe.rect.center(), size);
    if !free.contains_rect(rect) {
        rect = Rect::from_center_size(free.center(), size);
    }
    show(ctx, state, card, rect, rect.center(), theme::text_color());
}

/// The card of a brush that the user tried to paint with, in the place of
/// the card of a held stroke. True if it shows.
pub(super) fn brush(ctx: &egui::Context, state: &mut AppState, room: flyout::Room) -> bool {
    let card = match card(ctx, &mut state.globe) {
        Some(card @ (CompileCard::Brush | CompileCard::BrushFailed | CompileCard::RockFull)) => {
            card
        }
        _ => return false,
    };
    let rect = canvas_card_rect(state, room, size(ctx, card));
    let hold = ctx
        .input(|i| i.pointer.latest_pos())
        .unwrap_or(rect.center_top());
    let origin = hold.clamp(rect.min, rect.max);
    show(ctx, state, card, rect, origin, theme::mute());
    true
}
