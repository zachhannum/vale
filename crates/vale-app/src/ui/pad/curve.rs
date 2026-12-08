//! The graph of a pressure curve in the Brush panel.

use eframe::egui::{self, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::geometry::TOUCH;
use super::theme;
use super::widgets::{self, BODY_PAD, Controls, fade};
use crate::globe::pressure::PressureCurve;

/// The largest side of the graph.
const MAX_SIDE: f32 = 280.0;
/// The size of the dot of a point.
const DOT: f32 = 12.0;
/// The count of the straight parts that draw the curve.
const SEGMENTS: usize = 64;
/// The distance outside the graph at which a dragged inner point goes away
/// when the finger lifts.
const REMOVE: f32 = 32.0;

/// The name of the graph of the curve `name`.
pub fn curve_name(name: &str) -> String {
    format!("{name} curve")
}

/// The name of the point `index` of the curve `name`, from 1.
pub fn point_name(name: &str, index: usize) -> String {
    format!("{name} point {}", index + 1)
}

/// The point that a finger drags.
#[derive(Clone, Copy)]
struct Held {
    index: usize,
    /// From the finger to the middle of the point.
    offset: Vec2,
    /// The place of the point while it is far outside the graph.
    out: Option<Pos2>,
}

/// A square graph of a pressure curve, with a dot for each point. A drag
/// on a point moves it, and a drag far out of the graph removes an inner
/// point. A tap on a point selects it, and a tap elsewhere in the graph
/// adds a point. A vertical drag elsewhere scrolls the panel. A graph that
/// is not `enabled` is dim and takes no touch. Returns true if the curve
/// changed.
pub fn pressure_curve(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    curve: &mut PressureCurve,
    selected: &mut Option<usize>,
    enabled: bool,
) -> bool {
    let width = ui.available_width();
    let side = (width - 2.0 * BODY_PAD).clamp(TOUCH, MAX_SIDE);
    let (row, _) = ui.allocate_exact_size(vec2(width, side + TOUCH), Sense::hover());
    let square = Rect::from_center_size(row.center(), vec2(side, side));
    // The touch area of a point at an edge reaches past the graph.
    let area = square.expand(TOUCH / 2.0);
    let resp = widgets::hit(
        ui,
        controls,
        area,
        &curve_name(name),
        Sense::click(),
        enabled,
        None,
    );
    let to_screen = |p: [f64; 2]| {
        pos2(
            square.left() + p[0] as f32 * side,
            square.bottom() - p[1] as f32 * side,
        )
    };
    let to_curve = |at: Pos2| {
        let x = (at.x - square.left()) / side;
        let y = (square.bottom() - at.y) / side;
        (f64::from(x.clamp(0.0, 1.0)), f64::from(y.clamp(0.0, 1.0)))
    };
    let dots: Vec<Pos2> = curve.points().iter().map(|p| to_screen(*p)).collect();
    let nearest = |at: Pos2| {
        let reach =
            |d: &Pos2| (at.x - d.x).abs() <= TOUCH / 2.0 && (at.y - d.y).abs() <= TOUCH / 2.0;
        (dots.iter().enumerate())
            .filter(|(_, d)| reach(d))
            .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            .map(|(i, _)| i)
    };
    let inner = |i: usize, len: usize| i > 0 && i + 1 < len;
    if selected.is_some_and(|i| i >= dots.len()) {
        *selected = None;
    }

    let held_id = resp.id.with("held");
    let origin = ui.input(|i| i.pointer.press_origin());
    let pressed = origin.and_then(nearest);
    let taken = widgets::take_drag(ui, &resp, |_| pressed.is_some());
    if taken && let (Some(index), Some(origin)) = (pressed, origin) {
        let held = Held {
            index,
            offset: dots[index] - origin,
            out: None,
        };
        ui.data_mut(|d| d.insert_temp(held_id, held));
        *selected = Some(index);
    }
    let mut held = ui.data(|d| d.get_temp::<Held>(held_id));
    let mut changed = false;
    if resp.dragged()
        && let Some(h) = held.as_mut()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let at = pos + h.offset;
        let far = inner(h.index, dots.len()) && square.distance_to_pos(at) > REMOVE;
        h.out = far.then_some(at);
        if !far {
            let (x, y) = to_curve(at);
            let before = *curve;
            curve.move_point(h.index, x, y);
            changed = *curve != before;
        }
        ui.data_mut(|d| d.insert_temp(held_id, *h));
    }
    if resp.drag_stopped() || !resp.dragged() && !taken && held.is_some() {
        if let Some(h) = held.take()
            && h.out.is_some()
            && curve.remove(h.index)
        {
            *selected = None;
            changed = true;
        }
        ui.data_mut(|d| d.remove::<Held>(held_id));
    }
    if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos()
    {
        match nearest(at) {
            Some(index) => *selected = Some(index),
            None if square.contains(at) => {
                let (x, y) = to_curve(at);
                if let Some(index) = curve.insert(x, y) {
                    *selected = Some(index);
                    changed = true;
                }
            }
            None => {}
        }
    }

    paint(ui, square, curve, held, *selected, enabled);
    if enabled {
        let points = curve.points();
        for (i, p) in points.iter().enumerate() {
            let at = match held {
                Some(Held {
                    index,
                    out: Some(out),
                    ..
                }) if index == i => out,
                _ => to_screen(*p),
            };
            let rect = Rect::from_center_size(at, vec2(TOUCH, TOUCH));
            widgets::push(ui, controls, rect, &point_name(name, i));
        }
    }
    changed
}

/// Paints the graph, the curve, and the dots of the points. A point that
/// a finger holds far outside the graph is faint, and the curve leaves it
/// out.
fn paint(
    ui: &egui::Ui,
    square: Rect,
    curve: &PressureCurve,
    held: Option<Held>,
    selected: Option<usize>,
    enabled: bool,
) {
    let painter = ui.painter();
    let side = square.width();
    painter.rect_filled(square, 8.0, fade(theme::track(), enabled));
    let faint = Stroke::new(1.0, fade(theme::MUTE.gamma_multiply(0.18), enabled));
    for k in 1..4 {
        let t = k as f32 * side / 4.0;
        let x = square.left() + t;
        let y = square.top() + t;
        painter.line_segment([pos2(x, square.top()), pos2(x, square.bottom())], faint);
        painter.line_segment([pos2(square.left(), y), pos2(square.right(), y)], faint);
    }
    let diagonal = Stroke::new(1.0, fade(theme::MUTE.gamma_multiply(0.3), enabled));
    painter.line_segment([square.left_bottom(), square.right_top()], diagonal);

    let leaving = held.and_then(|h| h.out.map(|at| (h.index, at)));
    let mut shown = *curve;
    if let Some((index, _)) = leaving {
        shown.remove(index);
    }
    let to_screen = |x: f64, y: f64| {
        pos2(
            square.left() + x as f32 * side,
            square.bottom() - y as f32 * side,
        )
    };
    let line: Vec<Pos2> = (0..=SEGMENTS)
        .map(|k| {
            let x = k as f64 / SEGMENTS as f64;
            to_screen(x, shown.eval(x))
        })
        .collect();
    let ink = fade(theme::ACCENT, enabled);
    painter.add(egui::Shape::line(line, Stroke::new(2.0, ink)));

    for (i, p) in curve.points().iter().enumerate() {
        let (at, alpha) = match leaving {
            Some((index, at)) if index == i => (at, 0.3),
            _ => (to_screen(p[0], p[1]), 1.0),
        };
        // A selected point is larger, in the accent color with a light ring.
        let (fill, ring, radius) = match selected == Some(i) {
            true => (
                theme::ACCENT,
                Stroke::new(2.0, theme::TEXT),
                DOT / 2.0 + 2.0,
            ),
            false => (theme::TEXT, Stroke::new(1.5, theme::CANVAS), DOT / 2.0),
        };
        painter.circle_filled(at, radius, fade(fill, enabled).gamma_multiply(alpha));
        let ring = Stroke::new(ring.width, fade(ring.color, enabled).gamma_multiply(alpha));
        painter.circle_stroke(at, radius, ring);
    }
}
