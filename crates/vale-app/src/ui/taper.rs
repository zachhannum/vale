//! The graph of the taper of the Folds mode: a curve for the width of the
//! belt and a curve for its height, from the tip to the full belt.

use eframe::egui::{self, Align2, Pos2, Rect, Response, Sense, Stroke, Vec2, pos2, vec2};
use vale_terrain::TaperCurve;

use super::pad::geometry::TOUCH;
use super::pad::theme;
use super::pad::widgets::{self, Controls};

/// The name of the graph for a screen reader and for the tests.
pub const GRAPH: &str = "Taper graph";
/// The curves of the graph, in the order of their choices.
pub const CURVES: [&str; 2] = ["Width", "Height"];
/// The buttons that reset the curves, in the order of `CURVES`.
pub const RESETS: [&str; 2] = ["Reset width", "Reset height"];

/// A point that is dragged this far off the graph goes away on release.
const PULL: f32 = 28.0;
/// The space around the graph, so that the points at its edges fit.
const INSET: f32 = 12.0;
const LABELS: f32 = 18.0;

/// The sizes of the graph.
pub struct Metrics {
    pub height: f32,
    /// The radius of a point.
    pub point: f32,
    /// A press this near to a point takes the point.
    pub reach: f32,
}

pub const PAD: Metrics = Metrics {
    height: 168.0,
    point: 7.0,
    reach: TOUCH / 2.0,
};

pub const DESKTOP: Metrics = Metrics {
    height: 132.0,
    point: 5.0,
    reach: 10.0,
};

/// The drag of a point. `off`: the point is off the graph.
#[derive(Clone, Copy, Debug)]
struct Drag {
    index: usize,
    /// From the pointer to the point.
    offset: Vec2,
    off: bool,
}

/// The part of the area of the control that the curves use.
pub fn plot(area: Rect) -> Rect {
    Rect::from_min_max(
        area.min + vec2(INSET, INSET),
        area.max - vec2(INSET, INSET + LABELS),
    )
}

/// The screen place of a point of a curve.
pub fn place(plot: Rect, [x, y]: [f64; 2]) -> Pos2 {
    pos2(
        egui::lerp(plot.x_range(), x as f32),
        egui::lerp(plot.bottom()..=plot.top(), y as f32),
    )
}

/// The point of a curve at a screen place.
fn value(plot: Rect, at: Pos2) -> [f64; 2] {
    let x = (at.x - plot.left()) / plot.width();
    let y = (plot.bottom() - at.y) / plot.height();
    [x, y].map(|v| f64::from(v.clamp(0.0, 1.0)))
}

/// The curve that the graph edits, as an index of `CURVES`.
pub fn active(ctx: &egui::Context) -> usize {
    ctx.data(|data| data.get_temp(active_id())).unwrap_or(0)
}

pub fn set_active(ctx: &egui::Context, index: usize) {
    ctx.data_mut(|data| data.insert_temp(active_id(), index));
}

fn active_id() -> egui::Id {
    egui::Id::new("taper-curve")
}

/// The graph. It edits the active curve and shows the other one dim. A drag
/// moves a point, and a drag off the graph removes it. A tap on the curve
/// adds a point. With `controls`, the graph is a touch control of the iPad
/// layout.
pub fn editor(
    ui: &mut egui::Ui,
    controls: Option<&mut Controls>,
    m: &Metrics,
    curves: [&mut TaperCurve; 2],
) -> Response {
    let size = vec2(ui.available_width(), m.height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = match controls {
        Some(controls) => widgets::tap_area(ui, controls, area, GRAPH, true),
        None => {
            let resp = ui.interact(area, ui.id().with(GRAPH), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, GRAPH));
            resp
        }
    };
    let plot = plot(area);
    let on = active(ui.ctx());
    let [width, height] = curves;
    let (curve, other) = if on == 0 {
        (width, height)
    } else {
        (height, width)
    };

    let hit = |curve: &TaperCurve, at: Pos2| {
        let far = |i: &usize| place(plot, curve.points()[*i]).distance(at);
        (0..curve.points().len())
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .filter(|i| far(i) <= m.reach)
    };
    let drag_id = resp.id.with("drag");
    // The graph takes a press on a point at once, before the panel scrolls.
    let pressed = ui.input(|i| {
        i.pointer
            .primary_pressed()
            .then(|| i.pointer.press_origin())
    });
    if let Some(at) = pressed.flatten()
        && resp.is_pointer_button_down_on()
        && let Some(index) = hit(curve, at)
    {
        let offset = place(plot, curve.points()[index]) - at;
        let off = false;
        ui.data_mut(|data| data.insert_temp(drag_id, Drag { index, offset, off }));
        ui.ctx().set_dragged_id(resp.id);
    }
    let mut drag: Option<Drag> = ui.data(|data| data.get_temp(drag_id));
    if resp.dragged()
        && let (Some(drag), Some(at)) = (&mut drag, resp.interact_pointer_pos())
    {
        // The tip always has a point.
        drag.off = drag.index > 0 && !plot.expand(PULL).contains(at);
        curve.move_to(drag.index, value(plot, at + drag.offset));
        ui.data_mut(|data| data.insert_temp(drag_id, *drag));
    }
    if resp.drag_stopped() {
        if let Some(Drag {
            index, off: true, ..
        }) = drag
        {
            curve.remove(index);
        }
        ui.data_mut(|data| data.remove::<Drag>(drag_id));
    }
    if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos()
        && hit(curve, at).is_none()
    {
        let x = value(plot, at)[0];
        if (place(plot, [x, curve.at(x)]).y - at.y).abs() <= m.reach {
            curve.add(x);
        }
    }
    let off = drag.filter(|drag| drag.off && resp.dragged());

    let painter = ui.painter();
    let text = ui.visuals().text_color();
    let grid = Stroke::new(1.0, text.gamma_multiply(0.15));
    painter.rect_filled(plot, 4.0, text.gamma_multiply(0.05));
    painter.rect_stroke(plot, 4.0, grid, egui::StrokeKind::Outside);
    for part in [0.25, 0.5, 0.75] {
        painter.hline(plot.x_range(), place(plot, [0.0, part]).y, grid);
        painter.vline(place(plot, [part, 0.0]).x, plot.y_range(), grid);
    }
    let line = |curve: &TaperCurve| -> Vec<Pos2> {
        let steps = 96;
        (0..=steps)
            .map(|k| f64::from(k) / f64::from(steps))
            .map(|x| place(plot, [x, curve.at(x)]))
            .collect()
    };
    painter.line(line(other), Stroke::new(1.5, text.gamma_multiply(0.35)));
    painter.line(line(curve), Stroke::new(2.5, theme::accent()));
    for (index, &point) in curve.points().iter().enumerate() {
        let alpha = if off.is_some_and(|drag| drag.index == index) {
            0.3
        } else {
            1.0
        };
        let at = place(plot, point);
        painter.circle(
            at,
            m.point,
            ui.visuals().strong_text_color().gamma_multiply(alpha),
            Stroke::new(2.0, theme::accent().gamma_multiply(alpha)),
        );
    }
    let y = area.bottom() - LABELS / 2.0;
    for (x, align, label) in [
        (plot.left(), Align2::LEFT_CENTER, "Tip"),
        (plot.right(), Align2::RIGHT_CENTER, "Full belt"),
    ] {
        painter.text(pos2(x, y), align, label, theme::font(12.0), text);
    }
    resp
}
