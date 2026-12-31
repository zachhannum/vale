//! The graphs that edit curves. The graph of the taper of the Folds mode has a
//! curve for the width of the belt and a curve for its height, from the tip to
//! the full belt. The graph of the profile of the Coastline mode has a curve
//! for the land and a curve for the sea floor.

use eframe::egui::{self, Align2, Pos2, Rect, Response, Sense, Stroke, Vec2, pos2, vec2};
use vale_terrain::TaperCurve;

use crate::globe::brush::CoastSides;

use super::pad::geometry::TOUCH;
use super::pad::theme;
use super::pad::widgets::{self, Controls};

/// The name of the graph for a screen reader and for the tests.
pub const GRAPH: &str = "Taper graph";
pub const COAST_GRAPH: &str = "Profile graph";
/// The curves of the graph, in the order of their choices.
pub const CURVES: [&str; 2] = ["Width", "Height"];
/// The buttons that reset the curves, in the order of `CURVES`.
pub const RESETS: [&str; 2] = ["Reset width", "Reset height"];

/// A point that is dragged this far off the graph goes away on release.
const PULL: f32 = 28.0;
/// The space around the graph, so that the points at its edges fit.
const INSET: f32 = 12.0;
const LABELS: f32 = 18.0;
/// The height of the graph of a coast, in heights of the graph of the taper.
const COAST_HEIGHT: f32 = 1.3;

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
    curve: usize,
    index: usize,
    /// From the pointer to the point.
    offset: Vec2,
    off: bool,
    /// The curve and the index of a point at the same place, until the drag
    /// shows which of the two moves.
    twin: Option<(usize, usize)>,
}

/// The part of the area of the control that the curves use.
pub fn plot(area: Rect) -> Rect {
    Rect::from_min_max(
        area.min + vec2(INSET, INSET),
        area.max - vec2(INSET, INSET + LABELS),
    )
}

/// Where a curve is on the screen: the place of (0, 0), and the way from
/// there to (1, 1).
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    origin: Pos2,
    extent: Vec2,
}

impl Frame {
    /// The screen place of a point of the curve.
    pub fn place(self, [x, y]: [f64; 2]) -> Pos2 {
        self.origin + self.extent * vec2(x as f32, y as f32)
    }

    /// The point of the curve at a screen place. It can be off the graph.
    fn value(self, at: Pos2) -> [f64; 2] {
        let part = (at - self.origin) / self.extent;
        [f64::from(part.x), f64::from(part.y)]
    }
}

/// The frame of a curve of the taper.
fn taper_frame(plot: Rect) -> Frame {
    Frame {
        origin: plot.left_bottom(),
        extent: vec2(plot.width(), -plot.height()),
    }
}

/// The screen place of a point of a curve of the taper.
pub fn place(plot: Rect, point: [f64; 2]) -> Pos2 {
    taper_frame(plot).place(point)
}

/// The frames of the land and of the sea in the graph of a coast. The sea is
/// at the left and goes down from the shore. A side alone fills the graph.
pub fn coast_frames(plot: Rect, sides: CoastSides) -> [Frame; 2] {
    let size = plot.size();
    match sides {
        CoastSides::Both => {
            let origin = plot.center();
            [vec2(0.5, -0.5), vec2(-0.5, 0.5)].map(|part| Frame {
                origin,
                extent: size * part,
            })
        }
        CoastSides::Land | CoastSides::Sea => [
            taper_frame(plot),
            Frame {
                origin: plot.right_top(),
                extent: size * vec2(-1.0, 1.0),
            },
        ],
    }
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

/// Adds the area of a graph. With `controls`, the graph is a touch control of
/// the iPad layout.
fn add_area(
    ui: &mut egui::Ui,
    controls: Option<&mut Controls>,
    height: f32,
    name: &str,
) -> (Response, Rect) {
    let size = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = match controls {
        Some(controls) => widgets::tap_area(ui, controls, area, name, true),
        None => {
            let resp = ui.interact(area, ui.id().with(name), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, name));
            resp
        }
    };
    (resp, area)
}

/// Edits the curves of a graph. A drag moves a point, and a drag off the
/// graph removes it. A tap on a curve adds a point. Returns the drag of a
/// point that is off the graph.
fn edit(
    ui: &egui::Ui,
    resp: &Response,
    plot: Rect,
    m: &Metrics,
    curves: &mut [(&mut TaperCurve, Frame)],
) -> Option<Drag> {
    // The points within reach of a place, the nearest first.
    let hits = |curves: &[(&mut TaperCurve, Frame)], at: Pos2| {
        let mut hits: Vec<(f32, usize, usize)> = Vec::new();
        for (c, (curve, frame)) in curves.iter().enumerate() {
            for (index, &point) in curve.points().iter().enumerate() {
                let far = frame.place(point).distance(at);
                if far <= m.reach {
                    hits.push((far, c, index));
                }
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits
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
        && let hits = hits(curves, at)
        && let Some(&(far, curve, index)) = hits.first()
    {
        let (points, frame) = &curves[curve];
        let drag = Drag {
            curve,
            index,
            offset: frame.place(points.points()[index]) - at,
            off: false,
            twin: hits
                .get(1)
                .filter(|hit| hit.1 != curve && hit.0 - far < 1.0)
                .map(|hit| (hit.1, hit.2)),
        };
        ui.data_mut(|data| data.insert_temp(drag_id, drag));
        ui.ctx().set_dragged_id(resp.id);
    }
    let mut drag: Option<Drag> = ui.data(|data| data.get_temp(drag_id));
    if resp.dragged()
        && let (Some(drag), Some(at)) = (&mut drag, resp.interact_pointer_pos())
    {
        let to = at + drag.offset;
        if let Some((curve, index)) = drag.twin {
            let y = curves[drag.curve].1.value(to)[1];
            let twin = curves[curve].1.value(to)[1];
            if twin > y {
                (drag.curve, drag.index) = (curve, index);
            }
            if twin != y {
                drag.twin = None;
            }
        }
        // The first point always stays.
        drag.off = drag.index > 0 && !plot.expand(PULL).contains(at);
        let (curve, frame) = &mut curves[drag.curve];
        let value = frame.value(to).map(|v| v.clamp(0.0, 1.0));
        curve.move_to(drag.index, value);
        ui.data_mut(|data| data.insert_temp(drag_id, *drag));
    }
    if resp.drag_stopped() {
        if let Some(drag) = drag.filter(|drag| drag.off) {
            curves[drag.curve].0.remove(drag.index);
        }
        ui.data_mut(|data| data.remove::<Drag>(drag_id));
    }
    if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos()
        && hits(curves, at).is_empty()
    {
        for (curve, frame) in curves {
            let x = frame.value(at)[0];
            if (0.0..=1.0).contains(&x) && (frame.place([x, curve.at(x)]).y - at.y).abs() <= m.reach
            {
                curve.add(x);
                break;
            }
        }
    }
    drag.filter(|drag| drag.off && resp.dragged())
}

/// Paints the grid of a graph.
fn paint_grid(ui: &egui::Ui, plot: Rect) {
    let text = ui.visuals().text_color();
    let grid = Stroke::new(1.0, text.gamma_multiply(0.15));
    let painter = ui.painter();
    painter.rect_filled(plot, 4.0, text.gamma_multiply(0.05));
    painter.rect_stroke(plot, 4.0, grid, egui::StrokeKind::Outside);
    for part in [0.25, 0.5, 0.75] {
        let at = plot.lerp_inside(vec2(part, part));
        painter.hline(plot.x_range(), at.y, grid);
        painter.vline(at.x, plot.y_range(), grid);
    }
}

fn paint_line(ui: &egui::Ui, curve: &TaperCurve, frame: Frame, stroke: Stroke) {
    let steps = 96;
    let line = (0..=steps)
        .map(|k| f64::from(k) / f64::from(steps))
        .map(|x| frame.place([x, curve.at(x)]))
        .collect();
    ui.painter().line(line, stroke);
}

/// Paints the curves that the graph edits, with their points. `off`: the
/// point that goes away on release.
fn paint_curves(
    ui: &egui::Ui,
    m: &Metrics,
    curves: &[(&mut TaperCurve, Frame)],
    off: Option<Drag>,
) {
    for (curve, frame) in curves {
        paint_line(ui, curve, *frame, Stroke::new(2.5, theme::accent()));
    }
    for (c, (curve, frame)) in curves.iter().enumerate() {
        for (index, &point) in curve.points().iter().enumerate() {
            let alpha = if off.is_some_and(|drag| (drag.curve, drag.index) == (c, index)) {
                0.3
            } else {
                1.0
            };
            ui.painter().circle(
                frame.place(point),
                m.point,
                ui.visuals().strong_text_color().gamma_multiply(alpha),
                Stroke::new(2.0, theme::accent().gamma_multiply(alpha)),
            );
        }
    }
}

/// Paints the labels of the two ends of a graph.
fn paint_ends(ui: &egui::Ui, area: Rect, plot: Rect, [left, right]: [&str; 2]) {
    let y = area.bottom() - LABELS / 2.0;
    let text = ui.visuals().text_color();
    for (x, align, label) in [
        (plot.left(), Align2::LEFT_CENTER, left),
        (plot.right(), Align2::RIGHT_CENTER, right),
    ] {
        let font = theme::font(12.0);
        ui.painter().text(pos2(x, y), align, label, font, text);
    }
}

/// The graph of the taper. It edits the active curve and shows the other one
/// dim.
pub fn editor(
    ui: &mut egui::Ui,
    controls: Option<&mut Controls>,
    m: &Metrics,
    curves: [&mut TaperCurve; 2],
) -> Response {
    let (resp, area) = add_area(ui, controls, m.height, GRAPH);
    let plot = plot(area);
    let on = active(ui.ctx());
    let [width, height] = curves;
    let (curve, other) = if on == 0 {
        (width, height)
    } else {
        (height, width)
    };
    let frame = taper_frame(plot);
    let mut curves = [(curve, frame)];
    let off = edit(ui, &resp, plot, m, &mut curves);
    paint_grid(ui, plot);
    let dim = ui.visuals().text_color().gamma_multiply(0.35);
    paint_line(ui, other, frame, Stroke::new(1.5, dim));
    paint_curves(ui, m, &curves, off);
    paint_ends(ui, area, plot, ["Tip", "Full belt"]);
    resp
}

/// The graph of the profile of a coast: a section with the sea at the left
/// and the land at the right.
pub fn coast_editor(
    ui: &mut egui::Ui,
    controls: Option<&mut Controls>,
    m: &Metrics,
    sides: CoastSides,
    [land, sea]: [&mut TaperCurve; 2],
) -> Response {
    let (resp, area) = add_area(ui, controls, m.height * COAST_HEIGHT, COAST_GRAPH);
    let plot = plot(area);
    let [land_frame, sea_frame] = coast_frames(plot, sides);
    let mut curves = Vec::new();
    if sides.land() {
        curves.push((land, land_frame));
    }
    if sides.sea() {
        curves.push((sea, sea_frame));
    }
    let off = edit(ui, &resp, plot, m, &mut curves);
    paint_grid(ui, plot);
    // The sea level and the shore.
    let axis = Stroke::new(1.5, ui.visuals().text_color().gamma_multiply(0.45));
    let shore = curves[0].1.origin;
    ui.painter().hline(plot.x_range(), shore.y, axis);
    ui.painter().vline(shore.x, plot.y_range(), axis);
    paint_curves(ui, m, &curves, off);
    let ends = match sides {
        CoastSides::Both => ["Sea", "Land"],
        CoastSides::Land => ["Shore", "Land"],
        CoastSides::Sea => ["Sea", "Shore"],
    };
    paint_ends(ui, area, plot, ends);
    resp
}
