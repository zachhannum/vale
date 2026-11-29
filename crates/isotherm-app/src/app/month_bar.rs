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
/// The id of the knob of the month bar of a compact screen.
pub const MONTH_KNOB: &str = "month-knob";
/// The width of the name of the period on the month bar of a compact
/// screen.
const MONTH_LABEL: f32 = 60.0;
/// The space at the right of the track of the compact month bar.
const TRACK_END: f32 = 12.0;
/// The gap before the slot of the year, in steps of the track.
const YEAR_GAP: f32 = 0.9;
/// The distance from the track down to the name of the slot of the year.
const YEAR_LABEL: f32 = 17.0;
/// The radius of the knob.
const KNOB: f32 = 10.0;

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

    /// The month bar of a compact screen in `rect`: the name of the period,
    /// and a track with a slot for each month and, after a gap, a slot for
    /// the mean of the year. A tap or a drag on the track moves the knob to
    /// the nearest slot.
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
        let mut knob_at = None;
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
                let track = Rect::from_min_max(
                    pos2(label.right() + 4.0, inner.top()),
                    pos2(inner.right() - TRACK_END, inner.bottom()),
                );
                let slots = Slots::new(track);
                let name = explore::period_name(period);
                ui.painter().text(
                    label.center(),
                    Align2::CENTER_CENTER,
                    name,
                    theme::body(),
                    theme::TEXT,
                );
                let painter = ui.painter();
                let y = slots.y;
                let line = Rect::from_min_max(
                    pos2(slots.x(0) - slots.step / 2.0, y - 1.0),
                    pos2(slots.x(11) + slots.step / 2.0, y + 1.0),
                );
                painter.rect_filled(line, 1.0, theme::track());
                for i in 0..12 {
                    let tick = Rect::from_center_size(pos2(slots.x(i), y), vec2(2.0, 8.0));
                    painter.rect_filled(tick, 1.0, theme::divider());
                }
                // The slot of the year is a ring with its name below it.
                let year = pos2(slots.x(12), y);
                painter.circle_stroke(year, 5.0, egui::Stroke::new(1.5, theme::MUTE));
                let color = if active == 12 {
                    theme::TEXT
                } else {
                    theme::MUTE
                };
                painter.text(
                    pos2(year.x, y + YEAR_LABEL),
                    Align2::CENTER_CENTER,
                    explore::ANNUAL,
                    theme::font(10.0),
                    color,
                );
                let knob = pos2(slots.x(active), y);
                painter.circle_filled(knob, KNOB, theme::TEXT);
                knob_at = Some(Rect::from_center_size(knob, vec2(2.0 * KNOB, 2.0 * KNOB)));
                let resp = widgets::hit(
                    ui,
                    controls,
                    track,
                    MONTH,
                    Sense::click_and_drag(),
                    true,
                    None,
                );
                resp.widget_info(|| {
                    let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, MONTH);
                    info.current_text_value = Some(name.to_owned());
                    info
                });
                if let Some(pos) = resp.interact_pointer_pos()
                    && (resp.clicked() || resp.dragged())
                {
                    chosen = Some(slots.nearest(pos.x));
                }
            },
        );
        if let Some(knob) = knob_at {
            self.cards.push((MONTH_KNOB, knob));
        }
        if let Some(index) = chosen {
            self.explore.period = explore::period_at(index);
        }
    }
}

/// The 13 slots of the track of the compact month bar: the 12 months, a
/// gap, and the year.
struct Slots {
    left: f32,
    step: f32,
    y: f32,
}

impl Slots {
    fn new(track: Rect) -> Slots {
        let step = track.width() / (13.0 + YEAR_GAP);
        // The track is above the middle, so the name of the year fits below
        // its slot.
        Slots {
            left: track.left(),
            step,
            y: track.center().y - 5.0,
        }
    }

    /// The middle of slot `i`. Slot 12 is the year.
    fn x(&self, i: usize) -> f32 {
        let gap = if i == 12 { YEAR_GAP } else { 0.0 };
        self.left + (i as f32 + 0.5 + gap) * self.step
    }

    /// The slot nearest to `x`.
    fn nearest(&self, x: f32) -> usize {
        let far = |i: &usize| (self.x(*i) - x).abs();
        (0..13)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap_or(0)
    }
}
