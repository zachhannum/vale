//! The number rows of the pad layout: a slider and a stepper. Each row is
//! `PANEL_ROW` high, with the label at the left and the value text at the
//! right. The touch area of each control is at least `TOUCH` on each side.

use std::ops::RangeInclusive;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, pos2, vec2};

use super::metrics::TOUCH;
use super::theme;
use super::widgets::{Controls, PANEL_ROW, backdrop, fade, hit, push};
use crate::backdrop::{clear_shape, marker};

/// The height of the back of a stepper.
const HEIGHT: f32 = 36.0;
/// The thickness of the track of a slider row.
pub const TRACK: f32 = 30.0;
/// The space between the knob of a slider and the edges of its track.
const KNOB_INSET: f32 = 4.0;
/// The thickness of the held knob, as a part of the thickness of the
/// track, and its length as a part of its thickness.
const HELD_ACROSS: f32 = 1.5;
const HELD_ALONG: f32 = 1.4;
/// How much thicker the track looks through the held knob.
const LENS: f32 = 1.35;
/// The time of the change of the knob to glass and back, in seconds.
const GLASS_TIME: f32 = 0.16;

/// The space from each end of `track` to the center of the knob at that
/// end: half the thickness of the track.
pub fn track_inset(track: Rect) -> f32 {
    theme::capsule(track)
}

/// The space from each end of a row track to the center of the knob.
pub const TRACK_INSET: f32 = TRACK / 2.0;
/// The smallest width of the label of a row, so that the tracks of the
/// rows line up.
pub const LABEL_COLUMN: f32 = 96.0;
/// The width of the value text at the right of a row.
const VALUE_WIDTH: f32 = 84.0;

/// The distance from a track at which each slower speed of a drag starts,
/// and the speed.
const SPEEDS: [(f32, f64); 3] = [(60.0, 0.5), (120.0, 0.25), (180.0, 0.125)];

/// The speed of a drag with the finger `away` points above or below the
/// track: full speed near the track, and slower further from it.
pub fn drag_speed(away: f32) -> f64 {
    SPEEDS
        .iter()
        .rev()
        .find(|(from, _)| away >= *from)
        .map_or(1.0, |(_, speed)| *speed)
}

/// Moves a place on a track, from 0 to 1, with a drag on `resp`. The place
/// moves by the distance of the drag along the track, at the
/// `drag_speed` of the distance of the finger above or below `track`.
/// `place` is the place at the start of the drag, and `length` is the
/// distance along the track from place 0 to place 1. Returns the place
/// while the drag moves it.
pub fn fine_drag(
    ui: &egui::Ui,
    resp: &egui::Response,
    place: f64,
    track: Rect,
    length: f32,
) -> Option<f64> {
    let id = resp.id.with("fine drag");
    let started = resp.drag_started();
    if started {
        ui.data_mut(|data| data.insert_temp(id, place));
    }
    if resp.drag_stopped() {
        ui.data_mut(|data| data.remove::<f64>(id));
    }
    if !resp.dragged() {
        return None;
    }
    let from: f64 = ui.data(|data| data.get_temp(id))?;
    let pos = resp.interact_pointer_pos()?;
    // The first frame of a drag counts the move from the touch.
    let last = match ui.input(|i| i.pointer.press_origin()) {
        Some(origin) if started => origin,
        _ => pos - resp.drag_delta(),
    };
    let away = (track.top() - pos.y).max(pos.y - track.bottom()).max(0.0);
    let moved = f64::from((pos.x - last.x) / length.max(1.0)) * drag_speed(away);
    let place = (from + moved).clamp(0.0, 1.0);
    ui.data_mut(|data| data.insert_temp(id, place));
    Some(place)
}

/// What a slider did in one frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SliderResponse {
    /// The value changed.
    pub changed: bool,
    /// A drag started. The value is still the value before the drag.
    pub started: bool,
    /// A drag ended.
    pub released: bool,
}

/// The value text at the right of `row`.
fn value_text(ui: &egui::Ui, row: Rect, text: &str, enabled: bool) {
    let at = pos2(row.right(), row.center().y);
    let color = fade(theme::MUTE, enabled);
    ui.painter()
        .text(at, Align2::RIGHT_CENTER, text, theme::body(), color);
}

/// The label at the left of `row`. Returns its width with its space.
fn label_text(ui: &egui::Ui, row: Rect, label: &str, enabled: bool) -> f32 {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), theme::body(), fade(theme::TEXT, enabled));
    let width = (galley.size().x + 16.0).max(LABEL_COLUMN);
    let at = pos2(row.left(), row.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, theme::TEXT);
    width
}

/// A row with `label`, a slider, and `text`, the value as the app shows
/// it. A drag moves the value by the distance of the drag, and slower with
/// the finger away from the track, as in `fine_drag`. The touch area of
/// the slider is as high as the row.
pub fn slider_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    text: &str,
) -> SliderResponse {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
    let y = row.center().y;
    let start = row.left() + label_text(ui, row, label, true);
    let end = row.right() - VALUE_WIDTH - 8.0;
    let body = Rect::from_min_max(
        pos2(start, y - PANEL_ROW / 2.0),
        pos2(end.max(start + TOUCH), y + PANEL_ROW / 2.0),
    );
    let resp = ui.interact(body, ui.id().with(label), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let span = hi - lo;
    let place = |v: f64| match span > 0.0 {
        true => ((v - lo) / span).clamp(0.0, 1.0),
        false => 0.0,
    };
    let track = Rect::from_min_max(
        pos2(body.left(), y - TRACK / 2.0),
        pos2(body.right(), y + TRACK / 2.0),
    );
    let inset = track_inset(track);
    let left = track.left() + inset;
    let length = (track.right() - inset - left).max(1.0);

    let started = resp.drag_started();
    let mut changed = false;
    let line = Rect::from_min_max(pos2(left, y), pos2(left + length, y));
    if let Some(at) = fine_drag(ui, &resp, place(*value), line, length) {
        let next = lo + at * span;
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    let released = resp.drag_stopped();
    let shown = *value;
    resp.widget_info(|| egui::WidgetInfo::slider(true, shown, label));
    push(ui, controls, body, label);

    let held = resp.dragged() || resp.is_pointer_button_down_on();
    let at = left + place(*value) as f32 * length;
    paint_track(ui, resp.id, track, at, &[], false, true, held);
    value_text(ui, row, text, true);
    SliderResponse {
        changed,
        started,
        released,
    }
}

/// The scale of a slider from its range to its track.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Scale {
    #[default]
    Linear,
    /// Equal ratios take equal lengths. The range must be above 0.
    Log,
}

impl Scale {
    /// The place of `value` on a track of `range`, from 0 to 1.
    pub fn place(self, value: f64, range: &RangeInclusive<f64>) -> f64 {
        let (lo, hi) = (*range.start(), *range.end());
        let (v, lo, hi) = match self {
            Scale::Linear => (value, lo, hi),
            Scale::Log => (value.max(f64::MIN_POSITIVE).ln(), lo.ln(), hi.ln()),
        };
        match hi > lo {
            true => ((v - lo) / (hi - lo)).clamp(0.0, 1.0),
            false => 0.0,
        }
    }

    /// The value at `place` on a track of `range`.
    pub fn value(self, place: f64, range: &RangeInclusive<f64>) -> f64 {
        let (lo, hi) = (*range.start(), *range.end());
        match self {
            Scale::Linear => lo + place * (hi - lo),
            Scale::Log => lo * (hi / lo).powf(place),
        }
    }
}

/// The height of the label line of a slider block.
const BLOCK_HEAD: f32 = 28.0;
/// The space above the label line of a slider block.
const BLOCK_TOP: f32 = 4.0;
/// The height of the track of a slider block.
pub const BLOCK_TRACK: f32 = 28.0;
/// The touch area of a slider block: the track and the space around it.
const BLOCK_TOUCH: f32 = 46.0;
/// The width of the tick of a mark.
const TICK_WIDTH: f32 = 1.5;

/// The name of the control at the mark of a slider block.
pub fn mark_name(label: &str) -> String {
    format!("{label} mark")
}

/// A slider with `label` and `text` on one line and the track below it,
/// for touch. A drag moves the value as in `slider_row`. `mark` is a value
/// that gets a small tick on the track, for example the value of the
/// Earth. The control `mark_name(label)` is the touch size and centered on
/// the tick, moved into the slider near its ends.
#[allow(clippy::too_many_arguments)]
pub fn slider_block(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    scale: Scale,
    text: &str,
    mark: Option<f64>,
) -> SliderResponse {
    let height = BLOCK_TOP + BLOCK_HEAD + BLOCK_TOUCH;
    let (block, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let head = Rect::from_min_size(
        block.min + vec2(0.0, BLOCK_TOP),
        vec2(block.width(), BLOCK_HEAD),
    );
    let painter = ui.painter();
    painter.text(
        head.left_center(),
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::TEXT,
    );
    painter.text(
        head.right_center(),
        Align2::RIGHT_CENTER,
        text,
        theme::body(),
        theme::MUTE,
    );
    let body = Rect::from_min_max(pos2(block.left(), head.bottom()), block.max);
    let track = Rect::from_min_size(body.min + vec2(0.0, 4.0), vec2(body.width(), BLOCK_TRACK));
    let resp = ui.interact(body, ui.id().with(label), Sense::click_and_drag());
    let inset = track_inset(track);
    let left = track.left() + inset;
    let length = (track.right() - inset - left).max(1.0);
    let x = |v: f64| left + scale.place(v, &range) as f32 * length;

    let started = resp.drag_started();
    let mut changed = false;
    let line = Rect::from_min_max(
        pos2(left, track.center().y),
        pos2(left + length, track.center().y),
    );
    if let Some(at) = fine_drag(ui, &resp, scale.place(*value, &range), line, length) {
        let next = scale.value(at, &range);
        if next != *value {
            *value = next;
            changed = true;
        }
    }
    let released = resp.drag_stopped();
    let shown = *value;
    resp.widget_info(|| egui::WidgetInfo::slider(true, shown, label));
    push(ui, controls, body, label);

    let mark = mark.map(x);
    if let Some(at) = mark {
        let half = TOUCH / 2.0;
        let center = at.clamp(
            body.left() + half,
            (body.right() - half).max(body.left() + half),
        );
        let rect = Rect::from_center_size(pos2(center, track.center().y), vec2(TOUCH, TOUCH));
        push(ui, controls, rect, &mark_name(label));
    }
    let held = resp.dragged() || resp.is_pointer_button_down_on();
    let marks: Vec<f32> = mark.into_iter().collect();
    paint_track(ui, resp.id, track, x(*value), &marks, false, true, held);
    SliderResponse {
        changed,
        started,
        released,
    }
}

/// The name of the minus button of a stepper.
pub fn minus_name(label: &str) -> String {
    format!("Decrease {label}")
}

/// The name of the plus button of a stepper.
pub fn plus_name(label: &str) -> String {
    format!("Increase {label}")
}

/// A row with `label`, `text`, and a minus button and a plus button that
/// move the value by `step`, in `range`. A button is off at the end of the
/// range. Returns true when the value changed.
pub fn stepper_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    value: &mut f64,
    step: f64,
    range: RangeInclusive<f64>,
    text: &str,
) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
    let y = row.center().y;
    label_text(ui, row, label, true);
    let whole = Rect::from_min_max(
        pos2(row.right() - 2.0 * TOUCH - VALUE_WIDTH, y - HEIGHT / 2.0),
        pos2(row.right(), y + HEIGHT / 2.0),
    );
    let radius = theme::capsule(whole);
    ui.painter().rect_filled(whole, radius, theme::raise());
    let touch = |left: f32, width: f32| {
        Rect::from_min_size(pos2(left, y - TOUCH / 2.0), vec2(width, TOUCH))
    };
    let minus = touch(whole.left(), TOUCH);
    let field = touch(minus.right(), VALUE_WIDTH);
    let plus = touch(field.right(), TOUCH);
    for x in [field.left(), field.right()] {
        let line = Rect::from_min_max(
            pos2(x - 0.5, whole.top() + 8.0),
            pos2(x + 0.5, whole.bottom() - 8.0),
        );
        ui.painter().rect_filled(line, 0.0, theme::divider());
    }
    let (lo, hi) = (*range.start(), *range.end());
    let next = |up: bool| {
        let step = step.abs();
        if step == 0.0 {
            return None;
        }
        // The next multiple of the step, so a value between two steps
        // goes to the nearer one in the direction of the button.
        let at = *value / step;
        let n = match up {
            true => (at + 1e-9).floor() + 1.0,
            false => (at - 1e-9).ceil() - 1.0,
        };
        let next = (n * step).clamp(lo, hi);
        let moved = if up { next > *value } else { next < *value };
        moved.then_some(next)
    };
    let (down, up) = (next(false), next(true));
    let r = radius as u8;
    let mut out = None;
    for (rect, name, next, sign, corner) in [
        (minus, minus_name(label), down, false, (r, 0)),
        (plus, plus_name(label), up, true, (0, r)),
    ] {
        let on = next.is_some();
        let resp = hit(ui, controls, rect, &name, Sense::click(), on, None);
        if resp.clicked() {
            out = next;
        }
        let back = rect.intersect(whole);
        let painter = ui.painter();
        if resp.is_pointer_button_down_on() {
            let corner = egui::CornerRadius {
                nw: corner.0,
                sw: corner.0,
                ne: corner.1,
                se: corner.1,
            };
            painter.rect_filled(back, corner, theme::raise());
        }
        let c = back.center();
        let stroke = egui::Stroke::new(2.0, fade(theme::TEXT, on));
        painter.line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], stroke);
        if sign {
            painter.line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)], stroke);
        }
    }
    ui.painter().text(
        field.center(),
        Align2::CENTER_CENTER,
        text,
        theme::body(),
        theme::TEXT,
    );
    match out {
        Some(next) => {
            *value = next;
            true
        }
        None => false,
    }
}

/// The points of a capsule with its center at `c`, `along` long and
/// `across` thick, in the direction of a `vertical` or horizontal track.
fn capsule_points(c: Pos2, along: f32, across: f32, vertical: bool) -> Vec<Pos2> {
    let r = across.min(along) / 2.0;
    let half = (along / 2.0 - r).max(0.0);
    let mut points = Vec::with_capacity(52);
    for (end, from) in [(half, -90.0f32), (-half, 90.0)] {
        for i in 0..=25 {
            let a = (from + 180.0 * i as f32 / 25.0).to_radians();
            let (u, v) = (end + r * a.cos(), r * a.sin());
            points.push(if vertical {
                pos2(c.x + v, c.y - u)
            } else {
                pos2(c.x + u, c.y + v)
            });
        }
    }
    points
}

/// The part of the convex polygon `points` inside `rect`.
fn clip_polygon(points: &[Pos2], rect: Rect) -> Vec<Pos2> {
    let mut out = points.to_vec();
    // The axis of each edge, its place, and true if the inside is above it.
    type Edge = (fn(Pos2) -> f32, f32, bool);
    let edges: [Edge; 4] = [
        (|p| p.x, rect.left(), true),
        (|p| p.x, rect.right(), false),
        (|p| p.y, rect.top(), true),
        (|p| p.y, rect.bottom(), false),
    ];
    for (axis, limit, low) in edges {
        let inside = |p: Pos2| {
            if low {
                axis(p) >= limit
            } else {
                axis(p) <= limit
            }
        };
        let input = std::mem::take(&mut out);
        for (i, &p) in input.iter().enumerate() {
            let q = input[(i + 1) % input.len()];
            if inside(p) {
                out.push(p);
            }
            if inside(p) != inside(q) {
                let t = (limit - axis(p)) / (axis(q) - axis(p));
                out.push(p + (q - p) * t);
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// The held knob at `rect` as a card of Liquid Glass, over the panel of
/// `ui`, with the solid knob at rest faded in by `1 - t` on top.
fn paint_glass_knob(
    ui: &egui::Ui,
    id: egui::Id,
    format: eframe::egui_wgpu::wgpu::TextureFormat,
    rect: Rect,
    t: f32,
) {
    let ctx = ui.ctx();
    let to_screen = ctx
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    let rect = to_screen * rect;
    let layer = egui::LayerId::new(egui::Order::Tooltip, id.with("glass knob"));
    let painter = ctx.layer_painter(layer);
    let radius = egui::CornerRadius::same(theme::capsule(rect).round() as u8);
    painter.add(marker(egui::Order::Tooltip, rect));
    painter.add(theme::shadow().as_shape(rect, radius));
    painter.add(clear_shape(format, rect, radius, ctx.pixels_per_point()));
    if t < 1.0 {
        painter.rect_filled(rect, radius, theme::TEXT.gamma_multiply(1.0 - t));
    }
}

/// The track, its filled part, the marks of the values at `marks`, and the
/// knob at `at`. `at` and `marks` are places along the track: x, or y for a
/// `vertical` track, which fills from the bottom. A track that is not
/// `enabled` shows no fill and no knob.
///
/// The knob is inside the track, and the fill ends past it. While the knob
/// is `held`, it grows into a pill of clear glass over the track, and the
/// fill ends at its center. The track looks thicker through the glass.
/// `id` keeps the time of the change.
#[allow(clippy::too_many_arguments)]
pub fn paint_track(
    ui: &egui::Ui,
    id: egui::Id,
    track: Rect,
    at: f32,
    marks: &[f32],
    vertical: bool,
    enabled: bool,
    held: bool,
) {
    let painter = ui.painter();
    let radius = theme::capsule(track);
    painter.rect_filled(track, radius, theme::track());
    if !enabled {
        return;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(id.with("glass"), held, GLASS_TIME);
    let thick = 2.0 * radius;
    let c = track.center();
    let rest = thick - 2.0 * KNOB_INSET;
    // The end of the fill, from past the knob at rest to its center.
    let past = (rest / 2.0 + KNOB_INSET) * (1.0 - t);
    let fill_rect = |end: f32, band: f32| {
        let band = Rect::from_center_size(
            c,
            if vertical {
                vec2(band, track.height())
            } else {
                vec2(track.width(), band)
            },
        );
        if vertical {
            band.with_min_y(end)
        } else {
            band.with_max_x(end)
        }
    };
    let end = if vertical { at - past } else { at + past };
    painter.rect_filled(fill_rect(end, thick), radius, theme::ACCENT);
    for &m in marks {
        let on = if vertical { m >= end } else { m <= end };
        let color = if on {
            Color32::from_white_alpha(110)
        } else {
            Color32::from_white_alpha(70)
        };
        let len = thick * 0.4;
        let tick = if vertical {
            Rect::from_center_size(pos2(c.x, m), vec2(len, TICK_WIDTH))
        } else {
            Rect::from_center_size(pos2(m, c.y), vec2(TICK_WIDTH, len))
        };
        painter.rect_filled(tick, TICK_WIDTH / 2.0, color);
    }

    knob_at(ui, id, track, at, vertical, t, true);
}

/// The knob of a slider at `at` on `track`, as [`paint_track`] paints it,
/// for a track that paints its own picture, such as a strip of colors.
/// While the knob is `held`, it grows into a pill of clear glass.
pub fn paint_knob(ui: &egui::Ui, id: egui::Id, track: Rect, at: f32, held: bool) {
    let t = ui
        .ctx()
        .animate_bool_with_time(id.with("glass"), held, GLASS_TIME);
    knob_at(ui, id, track, at, false, t, false);
}

/// The knob at `at`, held by the part `t` from 0 to 1. With `lens`, the
/// knob with no glass shows the track and the fill through it.
fn knob_at(ui: &egui::Ui, id: egui::Id, track: Rect, at: f32, vertical: bool, t: f32, lens: bool) {
    let painter = ui.painter();
    let radius = theme::capsule(track);
    let thick = 2.0 * radius;
    let c = track.center();
    let knob = if vertical {
        pos2(c.x, at)
    } else {
        pos2(at, c.y)
    };
    let rest = thick - 2.0 * KNOB_INSET;
    let across = rest + t * (thick * HELD_ACROSS - rest);
    let along = rest + t * (thick * HELD_ACROSS * HELD_ALONG - rest);
    let fill_rect = |end: f32, band: f32| {
        let band = Rect::from_center_size(
            c,
            if vertical {
                vec2(band, track.height())
            } else {
                vec2(track.width(), band)
            },
        );
        if vertical {
            band.with_min_y(end)
        } else {
            band.with_max_x(end)
        }
    };
    let size = if vertical {
        vec2(across, along)
    } else {
        vec2(along, across)
    };
    let glass = if t > 0.0 { backdrop(ui.ctx()) } else { None };
    if let Some(format) = glass {
        paint_glass_knob(ui, id, format, Rect::from_center_size(knob, size), t);
        return;
    }
    let shape = capsule_points(knob, along, across, vertical);
    let shadow = capsule_points(
        knob + vec2(0.0, 1.0 + 2.0 * t),
        along + 2.0 + 4.0 * t,
        across + 2.0 + 4.0 * t,
        vertical,
    );
    let shadow_alpha = 0.25 - 0.1 * t;
    painter.add(egui::Shape::convex_polygon(
        shadow,
        Color32::BLACK.gamma_multiply(shadow_alpha),
        egui::Stroke::NONE,
    ));
    if t < 1.0 {
        painter.add(egui::Shape::convex_polygon(
            shape.clone(),
            theme::TEXT.gamma_multiply(1.0 - t),
            egui::Stroke::NONE,
        ));
    }
    if t <= 0.0 {
        return;
    }
    // The track through the glass: thicker, with the fill to the center.
    let band = fill_rect(
        if vertical { track.top() } else { track.right() },
        thick * LENS,
    );
    let lens_band = clip_polygon(&shape, band);
    if lens && lens_band.len() > 2 {
        let dark = Color32::from_rgb(26, 29, 32).gamma_multiply(t);
        painter.add(egui::Shape::convex_polygon(
            lens_band,
            dark,
            egui::Stroke::NONE,
        ));
    }
    let lens_fill = clip_polygon(&shape, fill_rect(at, thick * LENS));
    if lens && lens_fill.len() > 2 {
        let lit = Color32::from_rgb(110, 226, 200).gamma_multiply(0.85 * t);
        painter.add(egui::Shape::convex_polygon(
            lens_fill,
            lit,
            egui::Stroke::NONE,
        ));
    }
    // The glass: a light tint, a dark edge inside the rim, and a rim that
    // is bright at the top and faint at the bottom.
    let h = if vertical { along } else { across };
    painter.add(egui::Shape::convex_polygon(
        shape.clone(),
        Color32::from_white_alpha(20).gamma_multiply(t),
        egui::Stroke::NONE,
    ));
    let inner = capsule_points(knob, along - 3.0, across - 3.0, vertical);
    painter.add(egui::Shape::closed_line(
        inner,
        egui::Stroke::new(1.5, Color32::from_black_alpha(45).gamma_multiply(t)),
    ));
    painter.add(egui::Shape::closed_line(
        shape.clone(),
        egui::Stroke::new(1.0, Color32::from_white_alpha(70).gamma_multiply(t)),
    ));
    let mut top: Vec<Pos2> = shape
        .iter()
        .copied()
        .filter(|p| p.y <= knob.y - h * 0.2)
        .collect();
    if top.len() > 1 {
        top.sort_by(|a, b| a.x.total_cmp(&b.x));
        painter.add(egui::Shape::line(
            top,
            egui::Stroke::new(1.5, Color32::from_white_alpha(220).gamma_multiply(t)),
        ));
    }
    let mut bottom: Vec<Pos2> = shape
        .iter()
        .copied()
        .filter(|p| p.y >= knob.y + h * 0.3)
        .collect();
    if bottom.len() > 1 {
        bottom.sort_by(|a, b| a.x.total_cmp(&b.x));
        painter.add(egui::Shape::line(
            bottom,
            egui::Stroke::new(1.0, Color32::from_white_alpha(110).gamma_multiply(t)),
        ));
    }
}
