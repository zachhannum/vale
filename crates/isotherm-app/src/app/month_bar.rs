//! The month bar at the bottom middle of the window: which of the 13 maps
//! of the result shows, each month or the mean of the year.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::IsothermApp;
use crate::explore;

/// The id of the card of the month bar.
pub const MONTH_BAR: &str = "month-bar";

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
    /// `bottom`. A tap on a cell shows its map. It works during a run.
    /// Returns the rect of the bar.
    pub(super) fn month_bar(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        middle: f32,
        bottom: f32,
    ) -> Rect {
        let size = vec2(month_bar_width(), MONTH_BAR_HEIGHT);
        let rect = Rect::from_min_size(pos2(middle - size.x / 2.0, bottom - size.y), size);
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
}
