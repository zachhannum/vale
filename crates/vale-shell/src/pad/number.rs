//! The track and the knob of a slider of the pad layout.

use eframe::egui::{self, Color32, Pos2, Rect, pos2, vec2};

use crate::backdrop::DOME_RIM;

use super::metrics;
use super::theme;
use super::widgets::{GLASS_TIME, backdrop, glass_knob};

/// The thickness of the track of a slider row.
pub const TRACK: f32 = 26.0;
/// The thickness of the track of a slider row in the desktop layout.
pub const DESK_TRACK: f32 = 22.0;

/// The thickness of the track of a slider row at the density.
pub fn track_height() -> f32 {
    match metrics::density() {
        metrics::Density::Pad => TRACK,
        metrics::Density::Desk => DESK_TRACK,
    }
}

/// The space between the knob of a slider and the edges of its track.
const KNOB_INSET: f32 = 4.0;
/// How far the held knob reaches past each edge of the track, and its
/// length as a part of its thickness.
const HELD_PAST: f32 = 3.0;
const HELD_ALONG: f32 = 1.35;
/// How much thicker the track looks through the held knob.
const LENS: f32 = 1.35;

/// The space from each end of `track` to the center of the knob at that
/// end: half the thickness of the track.
pub fn track_inset(track: Rect) -> f32 {
    theme::capsule(track)
}

/// The space from each end of a row track to the center of the knob.
pub const TRACK_INSET: f32 = TRACK / 2.0;
/// The width of the tick of a mark.
const TICK_WIDTH: f32 = 1.5;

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
    painter.rect_filled(fill_rect(end, thick), radius, theme::accent());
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
    // Whole points keep the ends of the held glass round.
    let held_across = (thick + 2.0 * HELD_PAST).round();
    let held_along = (held_across * HELD_ALONG).round();
    let across = rest + t * (held_across - rest);
    let along = rest + t * (held_along - rest);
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
        glass_knob(
            ui,
            id,
            format,
            Rect::from_center_size(knob, size),
            theme::text_color(),
            t,
            DOME_RIM,
        );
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
            theme::knob().gamma_multiply(1.0 - t),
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
        let lit = theme::accent_lit().gamma_multiply(0.85 * t);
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
