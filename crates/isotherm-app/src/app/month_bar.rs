//! The month bar at the bottom middle of the window: which of the 13 maps
//! of the result shows, each month or the mean of the year.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::{IsothermApp, MONTH};
use crate::explore;

/// The id of the card of the month bar.
pub const MONTH_BAR: &str = "month-bar";

/// The id of the card of the month bar of a compact screen.
pub const COMPACT_MONTH_BAR: &str = "compact-month-bar";
/// The width of the name of the month on the month bar of a compact screen.
const MONTH_LABEL: f32 = 44.0;

/// The width of the cell of the year.
const YEAR_CELL: f32 = 64.0;
/// The width of the divider before the cell of the year.
const DIVIDER: f32 = 13.0;
/// The height of the bar.
pub const MONTH_BAR_HEIGHT: f32 = TOUCH + 2.0 * PAD;

/// The width of the month bar.
pub fn month_bar_width() -> f32 {
    2.0 * PAD + 12.0 * TOUCH + DIVIDER + YEAR_CELL
}

impl IsothermApp {
    /// The month bar with its middle at `middle` and its bottom at
    /// `bottom`, inside `room`. Where `room` is too narrow, the bar moves
    /// to fit, and then it is the month bar of a compact screen. A tap on
    /// a cell shows its map. It works during a run. Returns the rect of
    /// the bar.
    pub(super) fn month_bar(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        middle: f32,
        bottom: f32,
        room: egui::Rangef,
    ) -> Rect {
        let size = vec2(month_bar_width().min(room.span()), MONTH_BAR_HEIGHT);
        let left = (middle - size.x / 2.0).min(room.max - size.x).max(room.min);
        let rect = Rect::from_min_size(pos2(left, bottom - size.y), size);
        if size.x < month_bar_width() {
            self.compact_month_bar(ctx, controls, rect);
            return rect;
        }
        self.cards.push((MONTH_BAR, rect));
        let active = explore::period_index(self.explore.period);
        let mut chosen = None;
        widgets::card(
            ctx,
            self.globe.backdrop(),
            MONTH_BAR,
            rect,
            egui::Order::Middle,
            CornerRadius::same(255),
            |ui| {
                let mut x = rect.left() + PAD;
                for index in 0..13 {
                    if index == 12 {
                        let line = Rect::from_center_size(
                            pos2(x + DIVIDER / 2.0, rect.center().y),
                            vec2(1.0, 24.0),
                        );
                        ui.painter().rect_filled(line, 0.0, theme::divider());
                        x += DIVIDER;
                    }
                    let width = if index == 12 { YEAR_CELL } else { TOUCH };
                    let cell = Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(width, TOUCH));
                    x += width;
                    let name = explore::period_name(explore::period_at(index));
                    let on = index == active;
                    let resp =
                        widgets::hit(ui, controls, cell, name, Sense::click(), true, Some(on));
                    if on {
                        let thumb = cell.shrink(widgets::HIGHLIGHT_INSET);
                        ui.painter()
                            .rect_filled(thumb, theme::capsule(thumb), theme::raise());
                    }
                    widgets::fill(ui, cell, &resp, false);
                    let color = if on { theme::TEXT } else { theme::MUTE };
                    let font = theme::font(13.0);
                    ui.painter()
                        .text(cell.center(), Align2::CENTER_CENTER, name, font, color);
                    if resp.clicked() {
                        chosen = Some(index);
                    }
                }
            },
        );
        if let Some(index) = chosen {
            self.explore.period = explore::period_at(index);
        }
        rect
    }

    /// The month bar of a compact screen in `rect`: the name of the month,
    /// a track of the 12 months, and Annual. A tap or a drag on the track
    /// picks a month.
    pub(super) fn compact_month_bar(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        rect: Rect,
    ) {
        self.cards.push((COMPACT_MONTH_BAR, rect));
        let period = self.explore.period;
        let active = explore::period_index(period);
        let mut chosen = None;
        widgets::card(
            ctx,
            self.globe.backdrop(),
            COMPACT_MONTH_BAR,
            rect,
            egui::Order::Middle,
            CornerRadius::same(255),
            |ui| {
                let inner = rect.shrink(PAD);
                let label = Rect::from_min_size(inner.min, vec2(MONTH_LABEL, TOUCH));
                let year = Rect::from_min_size(
                    pos2(inner.right() - YEAR_CELL, inner.top()),
                    vec2(YEAR_CELL, TOUCH),
                );
                let line_x = year.left() - DIVIDER / 2.0;
                let line = Rect::from_center_size(pos2(line_x, rect.center().y), vec2(1.0, 24.0));
                ui.painter().rect_filled(line, 0.0, theme::divider());
                let track = Rect::from_min_max(
                    pos2(label.right() + 8.0, inner.top()),
                    pos2(year.left() - DIVIDER - 8.0, inner.bottom()),
                );
                if active < 12 {
                    ui.painter().text(
                        label.center(),
                        Align2::CENTER_CENTER,
                        explore::period_name(period),
                        theme::body(),
                        theme::TEXT,
                    );
                }
                let x = |i: usize| track.left() + (i as f32 + 0.5) / 12.0 * track.width();
                let y = track.center().y;
                let rail =
                    Rect::from_min_max(pos2(track.left(), y - 1.0), pos2(track.right(), y + 1.0));
                ui.painter().rect_filled(rail, 1.0, theme::track());
                for i in 0..12 {
                    let tick = Rect::from_center_size(pos2(x(i), y), vec2(2.0, 8.0));
                    ui.painter().rect_filled(tick, 1.0, theme::divider());
                }
                if active < 12 {
                    ui.painter()
                        .circle_filled(pos2(x(active), y), 10.0, theme::TEXT);
                }
                let resp = widgets::hit(
                    ui,
                    controls,
                    track,
                    MONTH,
                    Sense::click_and_drag(),
                    true,
                    None,
                );
                if let Some(pos) = resp.interact_pointer_pos()
                    && (resp.clicked() || resp.dragged())
                {
                    let at = (pos.x - track.left()) / track.width() * 12.0;
                    chosen = Some(at.floor().clamp(0.0, 11.0) as usize);
                }

                let on = active == 12;
                let name = explore::ANNUAL;
                let resp = widgets::hit(ui, controls, year, name, Sense::click(), true, Some(on));
                if on {
                    let thumb = year.shrink(widgets::HIGHLIGHT_INSET);
                    ui.painter()
                        .rect_filled(thumb, theme::capsule(thumb), theme::raise());
                }
                widgets::fill(ui, year, &resp, false);
                let color = if on { theme::TEXT } else { theme::MUTE };
                ui.painter().text(
                    year.center(),
                    Align2::CENTER_CENTER,
                    name,
                    theme::font(13.0),
                    color,
                );
                if resp.clicked() {
                    chosen = Some(12);
                }
            },
        );
        if let Some(index) = chosen {
            self.explore.period = explore::period_at(index);
        }
    }
}
