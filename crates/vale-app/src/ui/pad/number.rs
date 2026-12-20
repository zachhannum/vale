//! The number controls of the iPad layout: a slider and a stepper. A drag
//! on a slider moves the value by the distance of the drag, and a drag away
//! from the track moves it more slowly. A stepper has a minus button and a
//! plus button. A tap on the value of either control opens the keypad.

use eframe::egui::{self, Align2, Color32, Order, Pos2, Rect, Sense, pos2, vec2};

use super::geometry::{CELL, PAD, TOUCH};
use super::theme;
use super::widgets::{self, Controls, KEYPAD, KeyEdit, Keys, TICK_NAMES, fade, hit, panel_row};

/// The height of a value box and of a stepper.
const HEIGHT: f32 = 36.0;
/// The width of a vertical track.
const COLUMN: f32 = 24.0;
pub use vale_shell::pad::number::TRACK_INSET;
use vale_shell::pad::number::track_height;
use vale_shell::pad::number::{paint_track as paint, track_inset};
/// The space between a panel and the card of the keypad or the bubble.
const GAP: f32 = 12.0;
/// The smallest width of the bubble.
const BUBBLE_WIDTH: f32 = 112.0;
/// The smallest width of the label of a slider row, so that the tracks of
/// the rows line up.
pub const LABEL_COLUMN: f32 = 96.0;
/// The width of the value field at the right of a row.
const VALUE_WIDTH: f32 = 84.0;
/// The least length of the track of a slider row. A shorter row puts the
/// track below the label.
pub const MIN_TRACK: f32 = 96.0;
/// A desktop slider row narrower than this has the narrow label column and
/// value field.
const NARROW_ROW: f32 = 280.0;
/// The width of the value field of a narrow desktop slider row.
const NARROW_VALUE: f32 = 56.0;
/// The smallest width of the label of a narrow desktop slider row.
const NARROW_LABEL: f32 = 64.0;

/// The width and the height of the value box of a slider row at the density.
/// On the iPad, the width grows with the text size, so the field holds
/// the same text at each size.
fn value_box() -> (f32, f32) {
    match vale_shell::pad::metrics::density() {
        vale_shell::pad::metrics::Density::Pad => {
            ((VALUE_WIDTH * theme::text_scale()).round(), HEIGHT)
        }
        vale_shell::pad::metrics::Density::Desk => (72.0, 24.0),
    }
}
/// The thickness of the track of a bare horizontal slider.
const BARE_TRACK: f32 = 20.0;
/// The distance from the track at which each slower speed starts, and the
/// speed.
const SPEEDS: [(f32, f64, &str); 3] = [
    (60.0, 0.5, "Half speed"),
    (120.0, 0.25, "Quarter speed"),
    (180.0, 0.125, "Fine"),
];
/// The distance of the finger from a stop along the track, in points, in
/// which the value stays at the stop.
const DETENT: f32 = 5.0;

/// How the place on the track follows the value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Linear,
    /// Each part of the track multiplies the value by the same factor.
    Log,
    /// The value grows with the square of the place, so the small values
    /// get more of the track.
    Square,
    /// The value grows with the square of the distance from this value,
    /// on each side of it, so the values near it get more of the track.
    /// The value is at its place on a linear track.
    Around(f64),
}

/// The state of a drag on a slider.
#[derive(Clone, Copy, Default)]
struct Drag {
    /// The place on the track, from 0 to 1, before the step and the detent.
    place: f64,
    /// The stop near the place at the start of the drag. It does not hold
    /// the value until the place leaves it.
    free: Option<f64>,
    /// The name of the speed, if it is slower than full speed.
    note: Option<&'static str>,
}

/// A number with its range, its scale, its step, and its unit. `slider`
/// adds it as a slider in a row of a panel, `vertical` as a slider that you
/// move up and down, and `stepper` as a stepper in a row of a panel.
pub struct Number<'a> {
    name: &'a str,
    label: &'a str,
    value: f64,
    range: (f64, f64),
    scale: Scale,
    step: f64,
    factor: f64,
    unit: &'a str,
    text: Option<Box<dyn Fn(f64) -> String + 'a>>,
    default: Option<f64>,
    enabled: bool,
    preview: Option<Box<dyn Fn(f64) -> f32 + 'a>>,
    steps: Steps<'a>,
    ticks: &'a [(f64, &'a str)],
    field: bool,
    keypad: bool,
    mixed: bool,
    pin: Option<bool>,
}

/// The side of the pin after the label of a slider.
const PIN: f32 = 14.0;

impl<'a> Number<'a> {
    /// A slider for `value` in `range`. `name` names the control, and it is
    /// also the label until `label` sets one.
    pub fn new(name: &'a str, value: f64, range: std::ops::RangeInclusive<f64>) -> Self {
        Self {
            name,
            label: name,
            value,
            range: (*range.start(), *range.end()),
            scale: Scale::Linear,
            step: 0.0,
            factor: 1.0,
            unit: "",
            text: None,
            default: None,
            enabled: true,
            preview: None,
            steps: Steps::Step,
            ticks: &[],
            field: true,
            keypad: true,
            mixed: false,
            pin: None,
        }
    }

    /// A pin after the label of the slider of a row, and the label as the
    /// button of the pin. `on`: the pin is in.
    pub fn pin(mut self, on: bool) -> Self {
        self.pin = Some(on);
        self
    }

    /// The name of the button of the pin.
    pub fn pin_name(&self) -> String {
        format!("{} pin", self.name)
    }

    /// The name on screen.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn scale(mut self, scale: Scale) -> Self {
        self.scale = scale;
        self
    }

    pub fn log(self) -> Self {
        self.scale(Scale::Log)
    }

    /// The value is a whole number of steps.
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// The value on screen is the value times `factor`, with `unit` after
    /// it. The keypad takes the value on screen.
    pub fn shown(mut self, factor: f64, unit: &'a str) -> Self {
        self.factor = factor;
        self.unit = unit;
        self
    }

    pub fn unit(self, unit: &'a str) -> Self {
        let factor = self.factor;
        self.shown(factor, unit)
    }

    /// The value is different in the selected items. The value shows
    /// "Mixed", and a value that the user sets is a change also when it is
    /// equal to `value`.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// The buttons of a stepper go through 1, 2, 5, 10, 20, and so on.
    pub fn nice(mut self) -> Self {
        self.steps = Steps::Nice;
        self
    }

    /// The value is one of `choices`, in order. A typed value takes the
    /// nearest choice.
    pub fn choices(mut self, choices: &'a [f64]) -> Self {
        self.steps = Steps::Choices(choices);
        self
    }

    /// Named values below the track of a slider. The thumb stops at each
    /// one, as at the default.
    pub fn ticks(mut self, ticks: &'a [(f64, &'a str)]) -> Self {
        self.ticks = ticks;
        self
    }

    /// The slider has no value field, because another field of the form
    /// holds the value.
    pub fn no_field(mut self) -> Self {
        self.field = false;
        self
    }

    /// Another control shows the keypad, for example the color picker of
    /// a card.
    pub fn keypad_elsewhere(mut self) -> Self {
        self.keypad = false;
        self
    }

    /// A value from 0 to 1, shown in whole percents.
    pub fn percent(self) -> Self {
        self.shown(100.0, "%").step(0.01)
    }

    /// The text of the value, in place of the number and the unit.
    pub fn text(mut self, text: impl Fn(f64) -> String + 'a) -> Self {
        self.text = Some(Box::new(text));
        self
    }

    /// The value at which the thumb stops during a drag.
    pub fn default(mut self, default: f64) -> Self {
        self.default = Some(default);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// During a drag, a circle at the center of the screen with the radius
    /// in points that this gives for the value. The brush size shows the
    /// brush with it.
    pub fn preview(mut self, radius: impl Fn(f64) -> f32 + 'a) -> Self {
        self.preview = Some(Box::new(radius));
        self
    }

    /// The place on the track of a value, from 0 to 1.
    pub fn place(&self, value: f64) -> f64 {
        let (lo, hi) = self.range;
        let place = match self.scale {
            Scale::Linear => (value - lo) / (hi - lo),
            Scale::Log => (value / lo).ln() / (hi / lo).ln(),
            Scale::Square => ((value - lo) / (hi - lo)).max(0.0).sqrt(),
            Scale::Around(mid) => {
                let at = (mid - lo) / (hi - lo);
                let (end, room) = if value >= mid {
                    (hi, 1.0 - at)
                } else {
                    (lo, -at)
                };
                let part = ((value - mid) / (end - mid)).max(0.0).sqrt();
                at + room * if part.is_finite() { part } else { 0.0 }
            }
        };
        if place.is_finite() {
            place.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The value at a place on the track, before the step.
    fn at(&self, place: f64) -> f64 {
        let (lo, hi) = self.range;
        let place = place.clamp(0.0, 1.0);
        match self.scale {
            Scale::Linear => lo + place * (hi - lo),
            Scale::Log => lo * (hi / lo).powf(place),
            Scale::Square => lo + place * place * (hi - lo),
            Scale::Around(mid) => {
                let at = (mid - lo) / (hi - lo);
                let (end, room) = if place >= at {
                    (hi, 1.0 - at)
                } else {
                    (lo, at)
                };
                let part = (place - at).abs() / room;
                mid + if part.is_finite() {
                    part * part * (end - mid)
                } else {
                    0.0
                }
            }
        }
    }

    /// A value in the range, as a whole number of steps.
    pub fn clean(&self, value: f64) -> f64 {
        if let Steps::Choices(choices) = self.steps {
            let near = |c: &&f64| ((*c - value).abs() * 1e9) as u64;
            return choices.iter().min_by_key(near).copied().unwrap_or(value);
        }
        let (lo, hi) = self.range;
        let value = if self.step > 0.0 {
            let value = (value / self.step).round() * self.step;
            // A step with exact decimals, such as 0.1, gives no float noise.
            match exact_decimals(self.step) {
                Some(d) => {
                    let scale = 10f64.powi(d as i32);
                    (value * scale).round() / scale
                }
                None => value,
            }
        } else {
            value
        };
        value.clamp(lo.min(hi), hi.max(lo))
    }

    /// The decimals of the value on screen.
    fn decimals(&self, shown: f64) -> usize {
        let step = self.step * self.factor;
        if step > 0.0 {
            exact_decimals(step).unwrap_or(4)
        } else {
            // Three significant digits.
            let digits = shown.abs().max(1e-9).log10().floor() as i32;
            (2 - digits).clamp(0, 6) as usize
        }
    }

    /// The number on screen, with no unit, as the keypad shows it.
    pub fn number(&self, value: f64) -> String {
        let shown = value * self.factor;
        let text = format!("{shown:.*}", self.decimals(shown));
        let text = if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        };
        // A value near zero has no sign.
        match text.strip_prefix('-') {
            Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
            _ => text,
        }
    }

    /// The value on screen with its unit.
    pub fn value_text(&self, value: f64) -> String {
        if self.mixed {
            return crate::ui::select::MIXED.to_owned();
        }
        if let Some(text) = &self.text {
            return text(value);
        }
        let number = self.number(value);
        match self.unit {
            "" => number,
            "%" | "×" | "°" => format!("{number}{}", self.unit),
            unit => format!("{number} {unit}"),
        }
    }

    /// The value of a typed text, or `None` if it is not a number.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let clean: String = text
            .trim()
            .chars()
            .filter(|c| *c != ',' && *c != ' ')
            .map(|c| if c == '\u{2212}' { '-' } else { c })
            .collect();
        let shown: f64 = clean.parse().ok().filter(|v: &f64| v.is_finite())?;
        Some(self.clean(shown / self.factor))
    }

    /// Adds the slider as a row of a panel: the label, the track, and the
    /// value. Returns the new value when the user changes it. A drag that
    /// starts up or down on the track scrolls the panel, and on the knob
    /// moves the knob.
    pub fn slider(self, ui: &mut egui::Ui, controls: &mut Controls) -> Option<f64> {
        self.slider_pin(ui, controls).0
    }

    /// Adds the slider as `slider` does. Returns the new value, and true if
    /// a tap on the label of a slider with a pin toggled the pin.
    pub fn slider_pin(self, ui: &mut egui::Ui, controls: &mut Controls) -> (Option<f64>, bool) {
        let enabled = self.enabled;
        let names = if self.ticks.is_empty() {
            0.0
        } else {
            TICK_NAMES
        };
        let width = ui.available_width();
        let (value_width, value_height) = value_box();
        // A narrow desktop panel, such as the left dock, gives the track
        // more of the row.
        let narrow = vale_shell::pad::metrics::density() == vale_shell::pad::metrics::Density::Desk
            && width < NARROW_ROW;
        let (value_width, label_column) = match narrow {
            true => (NARROW_VALUE, NARROW_LABEL),
            false => (value_width, LABEL_COLUMN),
        };
        let text = fade(widgets::row_label_color(), enabled);
        let label = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), theme::body(), text);
        let room = if self.pin.is_some() { 16.0 + PIN } else { 16.0 };
        let label_width = match self.label.is_empty() {
            true => 0.0,
            false => label.size().x + room,
        };
        let field_width = if self.field { value_width + 8.0 } else { 0.0 };
        let one = widgets::fits_one_line(width, label_width, label_column, MIN_TRACK + field_width);
        // A track that does not fit beside the label goes below it. The
        // label of a slider with a pin is a button, so its line is a touch
        // high.
        let head = match (one, self.pin.is_some()) {
            (true, _) => 0.0,
            (false, true) => vale_shell::pad::metrics::touch(),
            (false, false) => widgets::stack_label(ui.ctx()),
        };
        let size = vec2(width, head + widgets::slider_height() + names);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let row = Rect::from_min_size(
            rect.min + vec2(0.0, head),
            vec2(width, widgets::slider_height()),
        );
        let head = rect.with_max_y(row.top());
        widgets::note_row(ui, rect.with_max_y(row.bottom()));
        let cell_height = vale_shell::pad::metrics::touch();
        let y = row.center().y;
        let label_y = if one { y } else { head.center().y };
        let field = if self.field {
            Rect::from_min_max(
                pos2(row.right() - value_width, y - cell_height / 2.0),
                pos2(row.right(), y + cell_height / 2.0),
            )
        } else {
            Rect::from_min_max(pos2(row.right(), y), pos2(row.right(), y))
        };
        let start = if self.label.is_empty() || !one {
            row.left()
        } else {
            row.left() + label_width.max(label_column)
        };
        // The label of a slider with a pin is the button of the pin.
        let pin_end = if one { start } else { row.left() + label_width };
        let cell = match one {
            true => row.with_max_x(start - 4.0),
            false => head.with_max_x(pin_end - 4.0),
        };
        let body = if self.pin.is_some() && one {
            row.with_min_x(cell.right()).with_max_x(field.left())
        } else {
            row.with_max_x(field.left())
        };
        // The slider senses clicks, and takes a drag along its track or on
        // its knob. Another drag up or down scrolls the panel.
        let resp = hit(ui, controls, body, self.name, Sense::click(), enabled, None);
        let mut pinned = false;
        if let Some(on) = self.pin {
            let name = self.pin_name();
            let tap = hit(ui, controls, cell, &name, Sense::click(), true, Some(on));
            pinned = tap.clicked();
            let back = cell.expand2(vec2(8.0, -2.0)).with_max_x(cell.right());
            if tap.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(back, theme::row_radius(back), theme::raise());
            }
            let at =
                Rect::from_center_size(pos2(pin_end - 8.0 - PIN / 2.0, label_y), vec2(PIN, PIN));
            let color = if on {
                theme::accent()
            } else {
                theme::mute().gamma_multiply(0.45)
            };
            super::icons::paint_pin(ui.painter(), at, PIN + 2.0, color, on);
        }
        let end = if self.field {
            field.left() - 8.0
        } else {
            row.right()
        };
        let track = Rect::from_min_max(
            pos2(start, y - track_height() / 2.0),
            pos2(end, y + track_height() / 2.0),
        );
        let left = track.left() + track_inset(track);
        let right = track.right() - track_inset(track);
        let x_of = |v: f64| left + self.place(v) as f32 * (right - left);
        let knob = Some(x_of(self.value));
        let mut out = self.drag(ui, &resp, knob, right - left, |p| (p.x, (p.y - y).abs()));
        let value = out.unwrap_or(self.value);

        let marks: Vec<f32> = (self.default.iter())
            .chain(self.ticks.iter().map(|(v, _)| v))
            .map(|v| x_of(*v))
            .collect();
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        paint_track(
            ui,
            resp.id,
            track,
            x_of(value),
            &marks,
            false,
            enabled,
            held,
        );
        let painter = ui.painter();
        let at = pos2(row.left(), label_y - label.size().y / 2.0);
        painter.galley(at, label, text);
        for (tick, name) in self.ticks {
            let active = (tick - value).abs() <= tick.abs() * 1e-9;
            let color = fade(
                if active {
                    theme::text_color()
                } else {
                    theme::mute()
                },
                enabled,
            );
            let at = pos2(x_of(*tick), row.bottom() - 4.0);
            painter.text(at, Align2::CENTER_TOP, *name, theme::small(), color);
        }

        if self.field {
            let back = field.shrink2(vec2(0.0, (cell_height - value_height) / 2.0));
            let typed = self.field(ui, controls, field, back, value, Look::Box);
            out = typed.or(out);
            self.keypad_beside(ui, controls, row);
        }
        if let Some(drag) = dragging(ui, &resp) {
            self.bubble(ui, value, drag.note, row);
        }
        (out.filter(|v| *v != self.value), pinned)
    }

    /// Adds the slider as a column `height` high, with the value at the top
    /// and the label at the bottom. Returns the new value when the user
    /// changes it. The keypad opens at the side of the card.
    pub fn vertical(self, ui: &mut egui::Ui, controls: &mut Controls, height: f32) -> Option<f64> {
        self.column(ui, controls, height, None)
    }

    /// Adds the slider as a column `height` high, with the track only and
    /// half of `space` above and below it. During a drag, the bubble shows
    /// the label and the value.
    pub fn vertical_bare(
        self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        height: f32,
        space: f32,
    ) -> Option<f64> {
        self.column(ui, controls, height, Some(space))
    }

    /// A vertical slider. With `bare`, the half of it above and below the
    /// track, and no value and no label.
    fn column(
        self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        height: f32,
        bare: Option<f32>,
    ) -> Option<f64> {
        let enabled = self.enabled;
        let width = ui.available_width().min(CELL.0);
        super::widgets::skip_fold(ui, height);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let resp = hit(
            ui,
            controls,
            rect,
            self.name,
            Sense::click_and_drag(),
            enabled,
            None,
        );
        let x = rect.center().x;
        let band = super::geometry::slider_text() / 2.0;
        let inset = bare.map_or(band, |space| space / 2.0);
        let desk = vale_shell::pad::metrics::density() == vale_shell::pad::metrics::Density::Desk;
        let track = Rect::from_min_max(
            pos2(x - COLUMN / 2.0, rect.top() + inset),
            pos2(x + COLUMN / 2.0, rect.bottom() - inset),
        );
        let top = track.top() + track_inset(track);
        let bottom = track.bottom() - track_inset(track);
        let mut out = self.drag(ui, &resp, None, bottom - top, |p| (-p.y, (p.x - x).abs()));
        let value = out.unwrap_or(self.value);

        let y_of = |v: f64| bottom - self.place(v) as f32 * (bottom - top);
        let marks: Vec<f32> = self.default.iter().map(|d| y_of(*d)).collect();
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        paint_track(ui, resp.id, track, y_of(value), &marks, true, enabled, held);
        if bare.is_none() {
            let color = fade(theme::mute(), enabled);
            let painter = ui.painter();
            // On the desktop, the value and the name are in the middle of
            // their bands, and they fit the rail.
            if desk {
                let room = rect.width() + 2.0 * FIT_OVERHANG;
                let galley = fit_small(painter, self.label, room, color);
                let at = pos2(x, rect.bottom() - band / 2.0) - galley.size() / 2.0;
                painter.galley(at, galley, color);
            } else {
                let at = pos2(x, rect.bottom() - 4.0);
                painter.text(at, Align2::CENTER_BOTTOM, self.label, theme::small(), color);
            }

            // The field covers the value at the top. It takes the touches
            // there from the track.
            let (field, back) = match desk {
                true => {
                    let field = Rect::from_min_size(rect.min, vec2(rect.width(), band));
                    let back = Rect::from_center_size(field.center(), vec2(rect.width(), 20.0));
                    (field, back)
                }
                false => (
                    Rect::from_min_size(rect.min, vec2(rect.width(), TOUCH)),
                    Rect::from_min_size(rect.min, vec2(rect.width(), 20.0)),
                ),
            };
            let look = if desk { Look::Fit } else { Look::Plain };
            let typed = self.field(ui, controls, field, back, value, look);
            out = typed.or(out);
            self.keypad_beside(ui, controls, rect);
        }
        if let Some(drag) = dragging(ui, &resp) {
            let named = bare.is_some().then_some(self.label);
            self.bubble_named(ui, value, named, drag.note, rect);
        }
        out.filter(|v| *v != self.value)
    }

    /// Adds the slider as a row `width` wide and a cell high, with the
    /// track alone: no label and no value. During a drag, the bubble shows
    /// the name and the value. Returns the new value when the user changes
    /// it.
    pub fn horizontal_bare(
        self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        width: f32,
    ) -> Option<f64> {
        let enabled = self.enabled;
        let cell = vale_shell::pad::metrics::touch();
        let (rect, _) = ui.allocate_exact_size(vec2(width, cell), Sense::hover());
        // The track starts and ends on the edges of the highlights of the
        // cells of the row.
        let rect = rect.shrink2(vec2(super::geometry::CELL_INSET, 0.0));
        let resp = hit(
            ui,
            controls,
            rect,
            self.name,
            Sense::click_and_drag(),
            enabled,
            None,
        );
        let y = rect.center().y;
        let track = Rect::from_min_max(
            pos2(rect.left(), y - BARE_TRACK / 2.0),
            pos2(rect.right(), y + BARE_TRACK / 2.0),
        );
        let left = track.left() + track_inset(track);
        let right = track.right() - track_inset(track);
        let out = self.drag(ui, &resp, None, right - left, |p| (p.x, (p.y - y).abs()));
        let value = out.unwrap_or(self.value);
        let x_of = |v: f64| left + self.place(v) as f32 * (right - left);
        let marks: Vec<f32> = self.default.iter().map(|d| x_of(*d)).collect();
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        paint_track(
            ui,
            resp.id,
            track,
            x_of(value),
            &marks,
            false,
            enabled,
            held,
        );
        if let Some(drag) = dragging(ui, &resp) {
            self.bubble_named(ui, value, Some(self.label), drag.note, rect);
        }
        out.filter(|v| *v != self.value)
    }

    /// Adds the slider as a row `width` wide, with the label and the value
    /// above the track. Returns the new value when the user changes it. The
    /// keypad opens above the card.
    pub fn horizontal(self, ui: &mut egui::Ui, controls: &mut Controls, width: f32) -> Option<f64> {
        let enabled = self.enabled;
        let (rect, _) = ui.allocate_exact_size(vec2(width, CELL.1), Sense::hover());
        // The track starts and ends on the edges of the highlights of the
        // cells of the row.
        let rect = rect.shrink2(vec2(super::geometry::CELL_INSET, 0.0));
        let resp = hit(
            ui,
            controls,
            rect,
            self.name,
            Sense::click_and_drag(),
            enabled,
            None,
        );
        // The track is on the line of the icons of the cells of the row,
        // and the label and the value are on the baseline of their labels.
        let track = Rect::from_min_max(
            pos2(rect.left(), rect.top() + 9.0),
            pos2(rect.right(), rect.top() + 29.0),
        );
        let baseline = rect.bottom() - 7.0;
        let text_height = ui.fonts_mut(|f| f.row_height(&theme::small()));
        let y = track.center().y;
        let left = track.left() + track_inset(track);
        let right = track.right() - track_inset(track);
        let mut out = self.drag(ui, &resp, None, right - left, |p| (p.x, (p.y - y).abs()));
        let value = out.unwrap_or(self.value);

        let x_of = |v: f64| left + self.place(v) as f32 * (right - left);
        let marks: Vec<f32> = self.default.iter().map(|d| x_of(*d)).collect();
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        paint_track(
            ui,
            resp.id,
            track,
            x_of(value),
            &marks,
            false,
            enabled,
            held,
        );
        let color = fade(theme::mute(), enabled);
        let at = pos2(rect.left(), baseline);
        let painter = ui.painter();
        painter.text(at, Align2::LEFT_BOTTOM, self.label, theme::small(), color);

        // The value is at the right end of the track, on the baseline of the
        // label. The field covers it. It takes the touches there from the
        // track.
        let size = vec2((rect.width() / 2.0).clamp(TOUCH, VALUE_WIDTH), CELL.1);
        let field = Rect::from_min_size(pos2(rect.right() - size.x, rect.top()), size);
        let text_width = ui
            .fonts_mut(|f| f.layout_no_wrap(self.value_text(value), theme::small(), color))
            .size()
            .x;
        let back = Rect::from_min_max(
            pos2(rect.right() - text_width, baseline - text_height),
            pos2(rect.right(), baseline),
        );
        let typed = self.field(ui, controls, field, back, value, Look::Plain);
        out = typed.or(out);
        self.keypad_beside(ui, controls, rect);
        if let Some(drag) = dragging(ui, &resp) {
            self.bubble(ui, value, drag.note, rect);
        }
        out.filter(|v| *v != self.value)
    }

    /// Adds the number as a stepper in a row of a panel: the label, and one
    /// control with the minus button, the value, and the plus button. A
    /// button that you hold repeats. Returns the new value when the user
    /// changes it. A label that does not fit beside the control wraps, and
    /// the row grows to hold it.
    pub fn stepper(self, ui: &mut egui::Ui, controls: &mut Controls) -> Option<f64> {
        let enabled = self.enabled;
        let text = fade(widgets::row_label_color(), enabled);
        // The half length and the width of the minus and the plus, and the
        // space above and below each line between the parts.
        let (arm, weight, inset) = match vale_shell::pad::metrics::density() {
            vale_shell::pad::metrics::Density::Pad => (6.0, 2.0, 8.0),
            vale_shell::pad::metrics::Density::Desk => (4.5, 1.5, 6.0),
        };
        let width = ui.available_width();
        let cell = vale_shell::pad::metrics::touch();
        let (value_width, value_height) = value_box();
        let room = (width - 2.0 * cell - value_width - GAP).max(cell);
        let label = ui.fonts_mut(|f| f.layout(self.label.to_owned(), theme::body(), text, room));
        let height = panel_row().max(label.size().y + panel_row() - value_height);
        let (row, _) = widgets::row_rect_of(ui, height);
        let y = row.center().y;
        let painter = ui.painter();
        let at = pos2(row.left(), y - label.size().y / 2.0);
        painter.galley(at, label, text);
        let whole = Rect::from_min_max(
            pos2(
                row.right() - 2.0 * cell - value_width,
                y - value_height / 2.0,
            ),
            pos2(row.right(), y + value_height / 2.0),
        );
        let radius = theme::capsule(whole);
        painter.rect_filled(whole, radius, fade(theme::raise(), enabled));
        let touch = |left: f32, width: f32| {
            Rect::from_min_size(pos2(left, y - cell / 2.0), vec2(width, cell))
        };
        let minus = touch(whole.left(), cell);
        let field = touch(minus.right(), value_width);
        let plus = touch(field.right(), cell);
        for x in [field.left(), field.right()] {
            let line = Rect::from_min_max(
                pos2(x - 0.5, whole.top() + inset),
                pos2(x + 0.5, whole.bottom() - inset),
            );
            painter.rect_filled(line, 0.0, theme::divider());
        }
        let down = self.step_from(self.value, false);
        let up = self.step_from(self.value, true);
        let mut out = None;
        let r = radius as u8;
        let corners = [
            egui::CornerRadius {
                nw: r,
                sw: r,
                ne: 0,
                se: 0,
            },
            egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: r,
                se: r,
            },
        ];
        for ((rect, name, next, sign), corner) in [
            (minus, self.minus_name(), down, false),
            (plus, self.plus_name(), up, true),
        ]
        .into_iter()
        .zip(corners)
        {
            let on = enabled && next.is_some();
            let resp = hit(ui, controls, rect, &name, Sense::click(), on, None);
            if on && (resp.clicked() || repeats(ui, &resp)) {
                out = next;
            }
            let back = rect.intersect(whole);
            let painter = ui.painter();
            if resp.is_pointer_button_down_on() {
                painter.rect_filled(back, corner, theme::raise());
            }
            let color = fade(theme::text_color(), on);
            let c = back.center();
            let stroke = egui::Stroke::new(weight, color);
            painter.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], stroke);
            if sign {
                painter.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], stroke);
            }
        }
        let value = out.unwrap_or(self.value);
        let back = field.intersect(whole);
        let typed = self.field(ui, controls, field, back, value, Look::Segment);
        out = typed.or(out);
        self.keypad_beside(ui, controls, row);
        out.filter(|v| self.mixed || *v != self.value)
    }

    /// The name of the minus button of a stepper.
    pub fn minus_name(&self) -> String {
        format!("Decrease {}", self.name)
    }

    /// The name of the plus button of a stepper.
    pub fn plus_name(&self) -> String {
        format!("Increase {}", self.name)
    }

    /// The value one step up or down from `value`, or `None` at the end of
    /// the range.
    pub fn step_from(&self, value: f64, up: bool) -> Option<f64> {
        let (lo, hi) = (
            self.range.0.min(self.range.1),
            self.range.0.max(self.range.1),
        );
        let eps = (hi - lo).abs() * 1e-9;
        let next = match self.steps {
            Steps::Choices(choices) => {
                let mut it = choices.iter().copied();
                if up {
                    it.find(|c| *c > value + eps)
                } else {
                    it.rev().find(|c| *c < value - eps)
                }
            }
            Steps::Nice => Some(nice_step(value, up)).map(|v| self.clean(v)),
            Steps::Step => {
                let step = if self.step > 0.0 {
                    self.step
                } else {
                    (hi - lo) / 100.0
                };
                let n = (value / step).round();
                let n = if up { n + 1.0 } else { n - 1.0 };
                Some(self.clean(n * step))
            }
        }?;
        let moved = if up {
            next > value + eps
        } else {
            next < value - eps
        };
        moved.then_some(next)
    }

    /// Moves the value with a drag on `resp`. If `knob` is the place of the
    /// knob along the track, the slider is in a panel that scrolls, and
    /// `resp` senses clicks. It takes a drag that starts on the knob, or
    /// that is more along the track than across it, so another drag
    /// scrolls the panel. `length` is the length of the track. `along` gives, for a place on the screen, its place along the
    /// track and its distance from the track. Returns the value while the
    /// drag moves it.
    fn drag(
        &self,
        ui: &egui::Ui,
        resp: &egui::Response,
        knob: Option<f32>,
        length: f32,
        along: impl Fn(Pos2) -> (f32, f32),
    ) -> Option<f64> {
        let id = resp.id.with("drag");
        let origin = ui.input(|i| i.pointer.press_origin());
        let started = if let Some(knob) = knob {
            widgets::take_drag(ui, resp, |moved| {
                let from = origin.unwrap_or_default();
                let ((a, b), (c, d)) = (along(from), along(from + moved));
                (a - knob).abs() <= TOUCH / 2.0 || (c - a).abs() > (d - b).abs()
            })
        } else {
            resp.drag_started()
        };
        if started {
            let place = self.place(self.value);
            let near =
                |v: &f64| f64::from(length) * (place - self.place(*v)).abs() <= f64::from(DETENT);
            let drag = Drag {
                place,
                free: self.stops().find(near),
                note: None,
            };
            ui.data_mut(|data| data.insert_temp(id, drag));
        }
        let drag: Drag = ui.data(|data| data.get_temp(id))?;
        // In the frame that the slider takes the drag, its response is
        // not dragged yet.
        if !resp.dragged() && !started {
            if resp.drag_stopped() {
                ui.data_mut(|data| data.remove::<Drag>(id));
            }
            return None;
        }
        let pos = (resp.interact_pointer_pos()).or_else(|| ui.input(|i| i.pointer.latest_pos()))?;
        let (now, away) = along(pos);
        // The first frame of a drag counts the move from the touch, so the
        // move before the drag starts is not lost.
        let last = match origin {
            Some(origin) if started => origin,
            _ => pos - resp.drag_delta(),
        };
        let (before, _) = along(last);
        let (speed, note) = speed(away);
        let place = (drag.place + f64::from((now - before) / length) * speed).clamp(0.0, 1.0);
        // The band of a stop is `DETENT` points of the finger, so a slower
        // drag comes nearer to the stop.
        let band = f64::from(DETENT) * speed / f64::from(length);
        let near = |v: f64| (place - self.place(v)).abs() <= band;
        let free = drag.free.filter(|v| near(*v));
        let drag = Drag { place, free, note };
        ui.data_mut(|data| data.insert_temp(id, drag));
        let stop = self.stops().find(|v| near(*v) && Some(*v) != free);
        Some(stop.unwrap_or_else(|| self.clean(self.at(place))))
    }

    /// The values at which a drag stops: the default and the ticks.
    fn stops(&self) -> impl Iterator<Item = f64> + '_ {
        (self.default.iter())
            .chain(self.ticks.iter().map(|(v, _)| v))
            .copied()
    }

    fn field_name(&self) -> String {
        format!("{} value", self.name)
    }

    /// The value field: a tap opens the keypad, and a second tap or Done
    /// closes it. The typed value takes effect when the keypad closes.
    /// `rect` takes the touches, and `back` is the box of the value.
    fn field(
        &self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        rect: Rect,
        back: Rect,
        value: f64,
        look: Look,
    ) -> Option<f64> {
        let ctx = ui.ctx().clone();
        let name = self.field_name();
        let id = ui.id().with(&name);
        let resp = hit(
            ui,
            controls,
            rect,
            &name,
            Sense::click(),
            self.enabled,
            None,
        );
        let mut edit = widgets::key_edit(&ctx).filter(|edit| edit.field == id);
        if resp.clicked() {
            edit = match edit {
                Some(_) => None,
                None => Some(KeyEdit {
                    field: id,
                    name: name.clone(),
                    keys: Keys::Number,
                    text: if self.mixed {
                        String::new()
                    } else {
                        self.number(value)
                    },
                    fresh: true,
                    changed: false,
                    placed: self.keypad,
                    original: None,
                }),
            };
            widgets::set_key_edit(&ctx, edit.clone());
        }
        if edit.is_some() {
            widgets::set_keypad_field_rect(&ctx, rect);
        }
        // The text of the open keypad, kept for the frame in which it
        // closes.
        let typed_id = widgets::typed_id(id);
        let mut out = None;
        match &edit {
            Some(edit) if !edit.fresh => {
                ui.data_mut(|data| data.insert_temp(typed_id, edit.text.clone()));
            }
            Some(_) => {}
            None => {
                let typed = ui.data_mut(|data| data.remove_temp::<String>(typed_id));
                out = typed.and_then(|text| self.parse(&text));
            }
        }

        let painter = ui.painter();
        let pressed = edit.is_some() || resp.is_pointer_button_down_on();
        let radius = theme::capsule(back);
        match look {
            Look::Box => {
                let fill = if pressed {
                    theme::raise().gamma_multiply(1.6)
                } else {
                    theme::raise()
                };
                painter.rect_filled(back, radius, fade(fill, self.enabled));
            }
            Look::Segment if pressed => {
                painter.rect_filled(back, 0.0, theme::raise());
            }
            _ => {}
        }
        if edit.is_some() {
            let stroke = egui::Stroke::new(1.5, theme::accent());
            let kind = egui::StrokeKind::Inside;
            let r = if look == Look::Segment { 0.0 } else { radius };
            painter.rect_stroke(back, r, stroke, kind);
        }
        let (font, color) = match look {
            Look::Plain | Look::Fit => (theme::small(), fade(theme::mute(), self.enabled)),
            _ => (theme::mono(), fade(theme::text_color(), self.enabled)),
        };
        let text = match &edit {
            Some(edit) => {
                let suffix = match self.unit {
                    "" => String::new(),
                    unit => format!(" {unit}"),
                };
                format!("{}{suffix}", edit.text)
            }
            None => self.value_text(value),
        };
        let galley = match look {
            Look::Fit => fit_small(painter, &text, back.width() + 2.0 * FIT_OVERHANG, color),
            _ => painter.layout_no_wrap(text, font, color),
        };
        let at = back.center() - galley.size() / 2.0;
        if let Some(edit) = &edit
            && edit.fresh
        {
            // The text that the next key replaces is selected.
            let shape = Rect::from_min_size(at, galley.size()).expand(2.0);
            painter.rect_filled(shape, 3.0, theme::accent().gamma_multiply(0.45));
        }
        painter.galley(at, galley, color);
        out
    }

    /// The keypad of the field, while it is open, in a card next to the
    /// panel or the card that holds `anchor`, at the height of `anchor`.
    fn keypad_beside(&self, ui: &egui::Ui, controls: &mut Controls, anchor: Rect) {
        let open = widgets::keypad_field(ui.ctx()).as_deref() == Some(&self.field_name());
        if !self.keypad || !open {
            return;
        }
        let ctx = ui.ctx();
        let size = vec2(4.0 * TOUCH * 1.25, KEYPAD) + vec2(2.0 * PAD, 2.0 * PAD);
        let id = format!("{} keypad", self.name);
        let own = keypad_layer(self.name);
        let card = place(
            ctx,
            anchor,
            ui.clip_rect(),
            size,
            anchor.top() - PAD,
            Some(own),
        );
        let backdrop = widgets::backdrop(ctx);
        let radius = theme::CARD_RADIUS.into();
        let origin = anchor.center().clamp(card.min, card.max);
        let order = Order::Foreground;
        widgets::card_from(ctx, backdrop, &id, card, order, radius, origin, |ui| {
            let inner = ui.max_rect().shrink(PAD);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            widgets::keypad(&mut ui, controls, KEYPAD);
        });
    }

    /// The bubble with the value during a drag, with the name of the speed
    /// below it, and the circle of the preview. The bubble is next to the
    /// panel or the card that holds `anchor`, at the height of `anchor`.
    fn bubble(&self, ui: &egui::Ui, value: f64, note: Option<&str>, anchor: Rect) {
        self.bubble_named(ui, value, None, note, anchor);
    }

    /// The text of the bubble: the value, with `name` before it.
    fn bubble_text(&self, value: f64, name: Option<&str>) -> String {
        match name {
            Some(name) => format!("{name} {}", self.value_text(value)),
            None => self.value_text(value),
        }
    }

    /// The bubble, with `name` before the value.
    fn bubble_named(
        &self,
        ui: &egui::Ui,
        value: f64,
        name: Option<&str>,
        note: Option<&str>,
        anchor: Rect,
    ) {
        let ctx = ui.ctx();
        let id = egui::Id::new(("pad slider bubble", self.name));
        let mut painter = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, id));
        painter.set_clip_rect(ctx.viewport_rect());
        let screen = ctx.content_rect();
        if let Some(radius) = &self.preview {
            let (center, r) = (screen.center(), radius(value).max(1.0));
            let dark = egui::Stroke::new(3.0, Color32::from_black_alpha(140));
            painter.circle_stroke(center, r, dark);
            painter.circle_stroke(center, r, egui::Stroke::new(1.5, theme::text_color()));
        }
        let text = painter.layout_no_wrap(
            self.bubble_text(value, name),
            theme::title(),
            theme::text_color(),
        );
        let note =
            note.map(|n| painter.layout_no_wrap(n.to_owned(), theme::small(), theme::mute()));
        let note_size = note.as_ref().map_or(vec2(0.0, -2.0), |n| n.size());
        // A width that does not follow each digit, so the bubble stays put.
        let size = vec2(
            (text.size().x.max(note_size.x) + 28.0).max(BUBBLE_WIDTH),
            text.size().y + note_size.y + 2.0 + 16.0,
        );
        let top = anchor.center().y - size.y / 2.0;
        let rect = place(ctx, anchor, ui.clip_rect(), size, top, None);
        let corner = widgets::card_radius(rect, egui::CornerRadius::from(theme::CARD_RADIUS));
        let identity = egui::emath::TSTransform::IDENTITY;
        widgets::paint_card(&painter, Order::Tooltip, rect, corner, identity);
        let x = rect.center().x;
        let y = rect.top() + 8.0;
        let below = y + text.size().y + 2.0;
        painter.galley(pos2(x - text.size().x / 2.0, y), text, theme::text_color());
        if let Some(note) = note {
            painter.galley(pos2(x - note.size().x / 2.0, below), note, theme::mute());
        }
    }
}

/// The drag of a knob of [`Knobs`].
#[derive(Clone, Copy)]
struct KnobDrag {
    knob: usize,
    /// The place of the knob on the track, from 0 to 1.
    place: f64,
    /// The name of the speed, if it is slower than full speed.
    note: Option<&'static str>,
}

/// A slider with several knobs on one track, such as the black point, sea
/// level, and the white point of an image. The knobs keep their order. A
/// drag moves the knob nearest to the press as a drag moves the knob of a
/// slider: by the distance of the drag, and more slowly away from the
/// track. During the drag, the bubble shows the name and the value.
pub struct Knobs<'a> {
    name: &'a str,
    /// The name and the value of each knob, in order.
    knobs: &'a [(&'a str, f64)],
    range: (f64, f64),
    text: Option<Box<dyn Fn(f64) -> String + 'a>>,
    enabled: bool,
}

impl<'a> Knobs<'a> {
    pub fn new(name: &'a str, knobs: &'a [(&'a str, f64)], range: (f64, f64)) -> Self {
        Self {
            name,
            knobs,
            range,
            text: None,
            enabled: true,
        }
    }

    /// The text of a value in the bubble.
    pub fn text(mut self, text: impl Fn(f64) -> String + 'a) -> Self {
        self.text = Some(Box::new(text));
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The place of a value on the track, from 0 to 1.
    fn place(&self, value: f64) -> f64 {
        let (lo, hi) = self.range;
        ((value - lo) / (hi - lo)).clamp(0.0, 1.0)
    }

    /// The x of each end of the travel of a knob on `track`.
    pub fn ends(track: Rect) -> (f32, f32) {
        let inset = track_inset(track);
        (track.left() + inset, track.right() - inset)
    }

    /// The x of a place from 0 to 1 on `track`.
    pub fn x_of(track: Rect, place: f32) -> f32 {
        let (left, right) = Self::ends(track);
        left + place * (right - left)
    }

    /// Adds the knobs on `track`. `area` takes the touches: the track and
    /// the room above it. `paint` paints the track and the room under the
    /// knobs, with the values after the drag of this frame. Returns the
    /// knob and its new value while a drag moves it. A drag that starts up
    /// or down away from the knobs scrolls the panel.
    pub fn show(
        self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        area: Rect,
        track: Rect,
        paint: impl FnOnce(&egui::Ui, &[f64]),
    ) -> Option<(usize, f64)> {
        let enabled = self.enabled;
        let y = track.center().y;
        let (left, right) = Self::ends(track);
        let xs: Vec<f32> = (self.knobs.iter())
            .map(|(_, v)| Self::x_of(track, self.place(*v) as f32))
            .collect();
        // Each knob is a control of its own, for the touch and for the
        // screen reader. The track below them takes the press.
        let id = ui.id().with(self.name);
        for (i, (name, value)) in self.knobs.iter().enumerate() {
            let rect =
                Rect::from_center_size(pos2(xs[i], y), vec2(TOUCH, TOUCH.max(track.height())));
            if enabled {
                widgets::push(ui, controls, rect, name);
            }
            let knob = ui.interact(rect, id.with(i), Sense::hover());
            knob.widget_info(|| egui::WidgetInfo::slider(enabled, *value, *name));
        }
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(area, id, sense);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, enabled, self.name));
        let out = self.drag(ui, &resp, &xs, right - left, y);
        let mut values: Vec<f64> = self.knobs.iter().map(|(_, v)| *v).collect();
        if let Some((i, v)) = out {
            values[i] = v;
        }
        paint(ui, &values);
        let drag = ui
            .data(|d| d.get_temp::<KnobDrag>(resp.id.with("drag")))
            .filter(|_| resp.dragged());
        for (i, value) in values.iter().enumerate() {
            let x = Self::x_of(track, self.place(*value) as f32);
            let held = drag.is_some_and(|d| d.knob == i);
            if enabled {
                vale_shell::pad::number::paint_knob(ui, resp.id.with(i), track, x, held);
            }
        }
        if let Some(drag) = drag {
            let (name, _) = self.knobs[drag.knob];
            let value = values[drag.knob];
            let mut number = Number::new(self.name, value, self.range.0..=self.range.1);
            if let Some(text) = &self.text {
                number = number.text(text);
            }
            number.bubble_named(ui, value, Some(name), drag.note, area);
        }
        out
    }

    /// The knob of a press at `from` that moved by `moved`: the nearest.
    /// Of knobs at one place, a move to the right takes the last, and a
    /// move to the left takes the first, so the knob can move.
    fn pick(xs: &[f32], from: f32, moved: f32) -> Option<usize> {
        let near = xs
            .iter()
            .map(|x| (x - from).abs())
            .fold(f32::INFINITY, f32::min);
        let mut tied = (0..xs.len()).filter(|&i| (xs[i] - from).abs() <= near + 0.5);
        match moved >= 0.0 {
            true => tied.next_back(),
            false => tied.next(),
        }
    }

    /// Moves a knob with a drag on `resp`, between the knobs next to it.
    /// `length` is the travel of a knob, and `y` is the middle of the
    /// track.
    fn drag(
        &self,
        ui: &egui::Ui,
        resp: &egui::Response,
        xs: &[f32],
        length: f32,
        y: f32,
    ) -> Option<(usize, f64)> {
        let id = resp.id.with("drag");
        let origin = ui.input(|i| i.pointer.press_origin());
        let started = widgets::take_drag(ui, resp, |moved| {
            let from = origin.unwrap_or_default();
            let near = xs.iter().any(|x| (x - from.x).abs() <= TOUCH / 2.0);
            near || moved.x.abs() > moved.y.abs()
        });
        if started {
            let from = origin.unwrap_or_default();
            let latest = ui.input(|i| i.pointer.latest_pos()).unwrap_or(from);
            if let Some(knob) = Self::pick(xs, from.x, latest.x - from.x) {
                let place = self.place(self.knobs[knob].1);
                let drag = KnobDrag {
                    knob,
                    place,
                    note: None,
                };
                ui.data_mut(|data| data.insert_temp(id, drag));
            }
        }
        let drag: KnobDrag = ui.data(|data| data.get_temp(id))?;
        if !resp.dragged() && !started {
            if resp.drag_stopped() {
                ui.data_mut(|data| data.remove::<KnobDrag>(id));
            }
            return None;
        }
        let pos = (resp.interact_pointer_pos()).or_else(|| ui.input(|i| i.pointer.latest_pos()))?;
        // The first frame of a drag counts the move from the touch.
        let last = match origin {
            Some(origin) if started => origin,
            _ => pos - resp.drag_delta(),
        };
        let (speed, note) = speed((pos.y - y).abs());
        let i = drag.knob;
        let low = i
            .checked_sub(1)
            .map_or(0.0, |j| self.place(self.knobs[j].1));
        let high = (self.knobs.get(i + 1)).map_or(1.0, |(_, v)| self.place(*v));
        let moved = f64::from((pos.x - last.x) / length.max(1.0)) * speed;
        let place = (drag.place + moved).max(low).min(high);
        let drag = KnobDrag {
            place,
            note,
            ..drag
        };
        ui.data_mut(|data| data.insert_temp(id, drag));
        let (lo, hi) = self.range;
        Some((i, lo + place * (hi - lo)))
    }
}

/// The decimals of a step, if it has 3 or fewer.
fn exact_decimals(step: f64) -> Option<usize> {
    (0..4).find(|d| {
        let scaled = step * 10f64.powi(*d as i32);
        (scaled - scaled.round()).abs() < 1e-6
    })
}

/// How the buttons of a stepper move the value.
#[derive(Clone, Copy)]
enum Steps<'a> {
    /// One step, or a hundredth of the range with no step.
    Step,
    /// 1, 2, 5, 10, 20, and so on.
    Nice,
    Choices(&'a [f64]),
}

/// The next value of the series 1, 2, 5, 10, 20, … above or below `value`.
/// Zero and the negative values follow the same series.
fn nice_step(value: f64, up: bool) -> f64 {
    if value == 0.0 {
        return if up { 0.01 } else { -0.01 };
    }
    let sign = value.signum();
    let magnitude = value.abs();
    // Away from zero is up for a positive value.
    let away = up == (sign > 0.0);
    let decade = 10f64.powf(magnitude.log10().floor() - 1.0);
    let series = (0..5).flat_map(|k| [1.0, 2.0, 5.0].map(|m| m * decade * 10f64.powi(k)));
    let eps = magnitude * 1e-9;
    let next = if away {
        series.into_iter().find(|v| *v > magnitude + eps)
    } else {
        series.into_iter().rfind(|v| *v < magnitude - eps)
    };
    sign * next.unwrap_or(0.0)
}

/// The layer of the keypad of the field of the slider or the stepper `name`.
pub fn keypad_layer(name: &str) -> egui::LayerId {
    egui::LayerId::new(Order::Foreground, egui::Id::new(format!("{name} keypad")))
}

/// True in the frames in which a button that the user holds repeats: after
/// 0.45 seconds, ten times a second.
fn repeats(ui: &egui::Ui, resp: &egui::Response) -> bool {
    let id = resp.id.with("repeat");
    if !resp.is_pointer_button_down_on() {
        ui.data_mut(|data| data.remove::<(f64, f64)>(id));
        return false;
    }
    let now = ui.input(|i| i.time);
    let (start, last) = ui.data(|data| data.get_temp(id)).unwrap_or((now, now));
    ui.ctx().request_repaint();
    let repeat = now - start >= 0.45 && now - last >= 0.1;
    let last = if repeat { now } else { last };
    ui.data_mut(|data| data.insert_temp(id, (start, last)));
    repeat
}

/// The speed of a drag at a distance from the track, and its name.
pub(crate) fn speed(away: f32) -> (f64, Option<&'static str>) {
    SPEEDS
        .iter()
        .rev()
        .find(|(from, _, _)| away >= *from)
        .map_or((1.0, None), |(_, speed, name)| (*speed, Some(*name)))
}

/// The drag on `resp`, while it moves the slider.
fn dragging(ui: &egui::Ui, resp: &egui::Response) -> Option<Drag> {
    let id = resp.id.with("drag");
    let drag = ui.data(|data| data.get_temp::<Drag>(id))?;
    resp.dragged().then_some(drag)
}

/// The place of a card of `size` next to `panel`, the panel or the card
/// that holds `anchor`, with its top at `top`, over the globe. The place is
/// at the right of the panel, past any other panel there, then at the
/// left, then above the panel. With no such place, the card is below
/// `anchor`, over the panel. `own` is the layer of the card itself.
fn place(
    ctx: &egui::Context,
    anchor: Rect,
    panel: Rect,
    size: egui::Vec2,
    top: f32,
    own: Option<egui::LayerId>,
) -> Rect {
    // On a compact screen, the card keeps out of the top row, the rail,
    // and the card of the rows.
    let screen =
        super::popover::compact_room(ctx, anchor).unwrap_or_else(|| ctx.content_rect().shrink(8.0));
    // A card does not cross the fold of a partially folded device.
    let fold = super::geometry::regions(ctx).fold;
    let fits = |rect: Rect| screen.contains_rect(rect) && !fold.is_some_and(|f| f.intersects(rect));
    let top = top.clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    // At the right, past each panel in the way.
    let mut x = panel.right() + GAP;
    for _ in 0..4 {
        let rect = Rect::from_min_size(pos2(x, top), size);
        if !fits(rect) {
            break;
        }
        match panel_under(ctx, rect, own) {
            None => return rect,
            Some(other) => x = other.right() + GAP,
        }
    }
    // At the left, past each panel in the way.
    let mut right = panel.left() - GAP;
    for _ in 0..4 {
        let rect = Rect::from_min_size(pos2(right - size.x, top), size);
        if !fits(rect) {
            break;
        }
        match panel_under(ctx, rect, own) {
            None => return rect,
            Some(other) => right = other.left() - GAP,
        }
    }
    // Above the panel, past each card in the way, as for a sheet at the
    // bottom of the screen.
    let x = (anchor.center().x - size.x / 2.0).clamp(screen.left(), screen.right() - size.x);
    let mut bottom = panel.top() - GAP;
    for _ in 0..4 {
        let rect = Rect::from_min_size(pos2(x, bottom - size.y), size);
        if !fits(rect) {
            break;
        }
        match panel_under(ctx, rect, own) {
            None => return rect,
            Some(other) => bottom = other.top() - GAP,
        }
    }
    let below = Rect::from_min_size(pos2(anchor.right() - size.x, anchor.bottom() + 4.0), size);
    super::geometry::off_fold(keep_in(below, screen), anchor, fold, screen)
}

/// The rectangle of a panel or a card below a part of `rect`, if there is
/// one. `own` is the layer of the card at `rect`.
fn panel_under(ctx: &egui::Context, rect: Rect, own: Option<egui::LayerId>) -> Option<Rect> {
    let points = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
        rect.center(),
        rect.left_center(),
        rect.right_center(),
    ];
    points.iter().find_map(|p| {
        let layer = ctx.layer_id_at(*p)?;
        if layer.order == Order::Background || Some(layer) == own {
            return None;
        }
        ctx.memory(|m| m.area_rect(layer.id))
    })
}

/// A rectangle moved into `bounds`.
fn keep_in(rect: Rect, bounds: Rect) -> Rect {
    let dx = (bounds.left() - rect.left()).max(0.0) + (bounds.right() - rect.right()).min(0.0);
    let dy = (bounds.top() - rect.top()).max(0.0) + (bounds.bottom() - rect.bottom()).min(0.0);
    rect.translate(vec2(dx, dy))
}

/// How the value field of a control looks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A box of its own, at the right of a slider.
    Box,
    /// The middle part of a stepper.
    Segment,
    /// Small text with no box, above a vertical slider.
    Plain,
    /// `Plain`, fitted to the rail of the desktop layout.
    Fit,
}

/// The space at each side of a vertical slider of the desktop rail that its
/// value and its name can take.
const FIT_OVERHANG: f32 = 2.0;
/// The smallest size of a value or a name of the desktop rail.
const FIT_MIN: f32 = 8.5;

/// `text` in the small font, fitted to `room`: a smaller size, down to
/// `FIT_MIN`, and then cut with "…".
fn fit_small(
    painter: &egui::Painter,
    text: &str,
    room: f32,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let small = theme::small();
    let font = |size: f32| egui::FontId::new(size, small.family.clone());
    let layout = |text: String, size: f32| painter.layout_no_wrap(text, font(size), color);
    let full = layout(text.to_owned(), small.size);
    if full.size().x <= room {
        return full;
    }
    let size = (small.size * room / full.size().x).max(FIT_MIN);
    let fitted = layout(text.to_owned(), size);
    if fitted.size().x <= room {
        return fitted;
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (1..chars.len()).rev() {
        let cut: String = chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
        let galley = layout(cut, size);
        if galley.size().x <= room {
            return galley;
        }
    }
    layout("…".to_owned(), size)
}

#[allow(clippy::too_many_arguments)]
fn paint_track(
    ui: &egui::Ui,
    id: egui::Id,
    track: Rect,
    at: f32,
    marks: &[f32],
    vertical: bool,
    enabled: bool,
    held: bool,
) {
    paint(ui, id, track, at, marks, vertical, enabled, held);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bubble_of_a_bare_slider_shows_its_name() {
        let n = Number::new("Brush size", 2.0, 0.0..=10.0)
            .label("Size")
            .unit("pt");
        assert_eq!(n.bubble_text(2.0, None), "2 pt");
        assert_eq!(n.bubble_text(2.0, Some(n.label)), "Size 2 pt");
    }

    #[test]
    fn a_mixed_value_shows_mixed() {
        let n = Number::new("n", 2.0, 0.0..=10.0).unit("pt");
        assert_eq!(n.value_text(2.0), "2 pt");
        assert_eq!(n.mixed(true).value_text(2.0), "Mixed");
    }

    #[test]
    fn a_place_on_the_track_and_its_value_match_on_each_scale() {
        for scale in [
            Scale::Linear,
            Scale::Log,
            Scale::Square,
            Scale::Around(100.0),
            Scale::Around(1.0),
        ] {
            let n = Number::new("n", 0.0, 1.0..=1000.0).scale(scale);
            for place in [0.0, 0.25, 0.5, 1.0] {
                let back = n.place(n.at(place));
                assert!((back - place).abs() < 1e-9, "{scale:?} {place}");
            }
        }
        let around = Number::new("n", 0.0, -6000.0..=6000.0).scale(Scale::Around(0.0));
        assert_eq!(around.at(0.5), 0.0);
        assert!((around.at(0.75) - 1500.0).abs() < 1e-9);
        assert!((around.at(0.25) + 1500.0).abs() < 1e-9);
        let log = Number::new("n", 0.0, 1.0..=100.0).log();
        assert!((log.at(0.5) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_typed_value_is_in_the_range_and_a_whole_number_of_steps() {
        let n = Number::new("n", 0.0, 0.0..=6000.0).step(50.0).unit("m");
        assert_eq!(n.parse("1,234"), Some(1250.0));
        assert_eq!(n.parse("\u{2212}20"), Some(0.0));
        assert_eq!(n.parse("9000"), Some(6000.0));
        assert_eq!(n.parse("-"), None);
        let percent = Number::new("n", 0.5, 0.0..=1.0).percent();
        assert_eq!(percent.parse("42"), Some(0.42));
        assert_eq!(percent.value_text(0.42), "42%");
        assert_eq!(percent.number(0.42), "42");
    }

    #[test]
    fn the_text_has_the_decimals_of_the_step() {
        let n = Number::new("n", 0.0, 0.0..=10.0).step(0.25).unit("pt");
        assert_eq!(n.value_text(2.5), "2.5 pt");
        assert_eq!(n.value_text(2.25), "2.25 pt");
        let n = Number::new("n", 0.0, 0.0..=10.0).step(0.5).unit("mm");
        assert_eq!(n.value_text(2.5), "2.5 mm");
        let n = Number::new("n", 0.0, 1.0..=500.0).log().unit("km");
        assert_eq!(n.value_text(12.345), "12.3 km");
        let arc = Number::new("n", 0.0, 0.0..=30.0).unit("°");
        assert_eq!(arc.number(1.0 / 3600.0), "0.000278");
        let tenth = Number::new("n", 0.0, 0.0..=10.0).step(0.1);
        assert_eq!(tenth.clean(0.7000001), 0.7);
    }

    #[test]
    fn the_buttons_of_a_stepper_move_one_step_and_stop_at_the_ends() {
        let n = Number::new("n", 0.0, 0.0..=10.0).step(0.5);
        assert_eq!(n.step_from(2.0, true), Some(2.5));
        assert_eq!(n.step_from(2.0, false), Some(1.5));
        assert_eq!(n.step_from(10.0, true), None);
        assert_eq!(n.step_from(0.0, false), None);
        let nice = Number::new("n", 0.0, 0.05..=10.0).nice();
        assert_eq!(nice.step_from(3.0, true), Some(5.0));
        assert_eq!(nice.step_from(3.0, false), Some(2.0));
        assert_eq!(nice.step_from(1.0, false), Some(0.5));
        assert_eq!(nice.step_from(10.0, true), None);
        let choices = [1.0, 5.0, 10.0, 30.0];
        let list = Number::new("n", 0.0, 1.0..=30.0).choices(&choices);
        assert_eq!(list.step_from(5.0, true), Some(10.0));
        assert_eq!(list.step_from(5.0, false), Some(1.0));
        assert_eq!(list.parse("12"), Some(10.0));
    }

    #[test]
    fn a_press_takes_the_nearest_knob_that_can_move_its_way() {
        let xs = [10.0, 50.0, 50.0, 90.0];
        assert_eq!(Knobs::pick(&xs, 12.0, 5.0), Some(0));
        assert_eq!(Knobs::pick(&xs, 80.0, -5.0), Some(3));
        // Of the two knobs at one place, the right one moves right.
        assert_eq!(Knobs::pick(&xs, 50.0, 5.0), Some(2));
        assert_eq!(Knobs::pick(&xs, 50.0, -5.0), Some(1));
    }

    #[test]
    fn a_drag_far_from_the_track_is_slower() {
        assert_eq!(speed(0.0).0, 1.0);
        assert_eq!(speed(70.0), (0.5, Some("Half speed")));
        assert_eq!(speed(130.0).0, 0.25);
        assert_eq!(speed(400.0).0, 0.125);
    }
}
