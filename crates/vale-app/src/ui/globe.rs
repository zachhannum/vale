//! The globe canvas.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu;
use vale_store::LayerId;

use super::AppState;
use vale_store::Geometry;
use vale_terrain::{ISLANDS_REACH, Mode};

use crate::document::Document;
use crate::globe::Canvas;
use crate::globe::brush::{AreaPaint, FIXED_FLOW, Sample, pen_flow, slerp};
use crate::globe::flat::FlatView;
use crate::globe::math::V3;
use crate::globe::math::{dir_to_lonlat, lonlat_to_dir};
use crate::globe::nav::{Nav, Painting, TAP_SECONDS, TAP_SLOP, Tap, on_canvas};
use crate::globe::select::Pointer;
use crate::globe::shapes::{
    self, Directions, DrawKey, Feature, LayerShapes, OnScreen, Out, ViewKey, Work,
};
use crate::globe::snap::Highlight;
use crate::globe::stroke_group;
use crate::globe::sweep;
use crate::globe::symbol::{GlobeScatter, SymbolMesh, append_missing, view_places};
use crate::globe::vector;
use crate::globe::vertex::VertexPress;
use crate::globe::view::GlobeView;
use crate::globe::{CompileCard, FingerPress, Finish, Globe, Paint, RasterMask, WorldView};
use crate::lod;
use crate::mask::MaskedFeature;
use crate::measure::{DENSIFY_DEG, MOUSE, Measure, TapPress};
use crate::pen::{PenEvent, PenPhase, QUEUE_PEN};
use crate::pipeline::Pipeline;
use crate::raster_values::{LayerRasters, LineFlow};
use crate::scatter::ScatterFill;
use crate::ui::pad::{compile_card, theme};
use vale_render::hatch::offset_ring;
use vale_sphere::LonLat;
use vale_sphere::measure::densify_great_circle;
use vale_style::expr::Context;
use vale_style::{Hatch, MarkerShape, Paint as StylePaint, StrokeKind, scale_denominator};

use crate::pipeline;

const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(22, 25, 31);

#[tracing::instrument(name = "globe_ui.draw", skip_all)]
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| canvas(ui, state, BACKGROUND));
}

/// Starts a stroke, or starts to pick the flatten level.
fn press(globe: &mut Globe) {
    if globe.stroking() {
        globe.line_down();
    } else if globe.placing() {
        globe.point_down();
    } else if globe.pick_level && globe.brush.mode == Mode::Flatten {
        globe.input.picking = true;
    } else {
        globe.pen_down();
    }
}

fn release(globe: &mut Globe) {
    if globe.line_preview().is_some() {
        globe.line_up();
    } else if globe.point_pressed() {
        globe.point_up();
    } else if !std::mem::take(&mut globe.input.picking) {
        globe.pen_up();
    }
}

/// Starts the stroke of the finger that waits, with the places that it
/// touched. The finger no longer moves the view.
fn finger_down(
    globe: &mut Globe,
    time: f64,
    sample: &impl Fn(&mut Globe, egui::Pos2, Option<f32>),
) {
    let Some(finger) = globe.input.finger.take() else {
        return;
    };
    globe.nav.forget(finger.id);
    globe.input.pen = Some(finger.id);
    press(globe);
    for pos in finger.path {
        sample(globe, pos, None);
    }
    globe.pen.stats.sample(time, None, None);
}

/// Reads one touch on a device with no pen. One finger paints with no
/// pressure. It waits until it moves, holds, or lifts, because a second
/// finger in that time gives both fingers to the view. A second finger
/// also ends a stroke and gives both fingers to the view. `started` is true
/// if a finger came down earlier in the frame, before the view reads it.
#[allow(clippy::too_many_arguments)]
fn finger_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    globe: &mut Globe,
    started: &mut bool,
    id: u64,
    phase: egui::TouchPhase,
    pos: egui::Pos2,
    time: f64,
    sample: &impl Fn(&mut Globe, egui::Pos2, Option<f32>),
) {
    let waits = globe.input.finger.as_ref().is_some_and(|f| f.id == id);
    match phase {
        egui::TouchPhase::Start => {
            let alone = !std::mem::replace(started, true) && globe.nav.counts().1 == 0;
            // A touch while the pen is down is a palm.
            if globe.pen.down {
                return;
            }
            if globe.input.finger.take().is_some() {
                return;
            }
            if let Some(painter) = globe.input.pen.take() {
                let last = globe.input.pos.take().unwrap_or(pos);
                release(globe);
                globe.pen.stats.up();
                globe.nav.adopt(painter, last);
                return;
            }
            if alone && !globe.input.mouse && on_canvas(ui, rect, pos) {
                let path = vec![pos];
                globe.input.finger = Some(FingerPress {
                    id,
                    start: time,
                    path,
                });
            }
        }
        egui::TouchPhase::Move if waits => {
            let finger = globe.input.finger.as_mut().unwrap();
            finger.path.push(pos);
            if (pos - finger.path[0]).length() > TAP_SLOP {
                finger_down(globe, time, sample);
            }
        }
        egui::TouchPhase::Move => {
            if globe.input.pen == Some(id) {
                sample(globe, pos, None);
                globe.pen.stats.sample(time, None, None);
            }
        }
        egui::TouchPhase::End | egui::TouchPhase::Cancel => {
            if waits {
                if phase == egui::TouchPhase::End {
                    finger_down(globe, time, sample);
                } else {
                    globe.input.finger = None;
                }
            }
            if globe.input.pen == Some(id) {
                globe.input.pen = None;
                globe.input.pos = None;
                release(globe);
                globe.pen.stats.up();
            }
        }
    }
}

/// Reads the hover events of the pen queue. A hover event can arrive after
/// the pen comes down, so the pen does not hover while it is down.
fn hover_input(globe: &mut Globe, events: &[(egui::Pos2, PenEvent)]) {
    let pen = &mut globe.pen;
    for (pos, event) in events {
        match event.phase {
            PenPhase::Hover if !pen.down => {
                pen.hover = Some(*pos);
                pen.stats.hover(event);
            }
            PenPhase::Down | PenPhase::Up | PenPhase::Cancel | PenPhase::HoverEnd => {
                pen.down = event.phase == PenPhase::Down;
                pen.hover = None;
            }
            _ => {}
        }
    }
}

/// Takes the events of the pen queue, in egui points, and `true` if the pen
/// comes from a queue.
fn pen_queue(ui: &egui::Ui, globe: &mut Globe) -> (Vec<(egui::Pos2, PenEvent)>, bool) {
    // The queue gives view points. A zoom of the UI changes the egui points.
    let zoom = ui.ctx().zoom_factor();
    let queue = globe.pen.queue.as_ref().map(|queue| queue.take());
    let from_queue = queue.is_some();
    let queue: Vec<(egui::Pos2, PenEvent)> = queue
        .unwrap_or_default()
        .into_iter()
        .map(|e| (egui::pos2(e.pos[0] / zoom, e.pos[1] / zoom), e))
        .collect();
    for (_, event) in &queue {
        if event.phase == PenPhase::Down && event.touch != 0 {
            globe.nav.add_pen(event.touch);
        }
    }
    (queue, from_queue)
}

/// Reads the canvas while the fit of a heightmap is open. Nothing paints,
/// and a drag and a pinch move the view. While the pick is on, a tap makes
/// the grey under it the grey of sea level.
fn fit_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    state: &mut AppState,
) -> Painting {
    let globe = &mut state.globe;
    let (queue, from_queue) = pen_queue(ui, globe);
    hover_input(globe, &queue);
    if globe.input.pen.take().is_some() || std::mem::take(&mut globe.input.mouse) {
        release(globe);
        globe.pen.stats.up();
    }
    globe.input.finger = None;
    let tap = tap_input(ui, rect, resp, globe, &queue, from_queue);
    // No brush ring shows.
    globe.input.pos = None;
    let picking = state.height_fit.as_ref().is_some_and(|fit| fit.picking);
    if let Some(dir) = tap
        .filter(|_| picking)
        .and_then(|pos| state.globe.unproject(pos))
    {
        state.fit_pick(dir);
    }
    Painting::default()
}

/// Reads the pen and the mouse for the brush and the line tool. In the
/// brush tool, a pen and the primary mouse button paint a raster layer that
/// the brush can paint. In the line tool, they draw a line in the selected
/// line layer. With a pen queue, the pen comes from the queue and not from
/// egui. Without a queue, a touch with a force is a pen. With the setting
/// "Paint with finger", one finger also paints. While an undo or a redo
/// runs, nothing paints or draws.
fn brush_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    now: Instant,
    stepping: bool,
) -> Painting {
    let (queue, from_queue) = pen_queue(ui, globe);
    hover_input(globe, &queue);
    let brushing = globe.brushing() && globe.format.is_some();
    if !(brushing || globe.stroking() || globe.placing()) || globe.importing() || stepping {
        if globe.input.pen.take().is_some() || std::mem::take(&mut globe.input.mouse) {
            release(globe);
            globe.pen.stats.up();
        }
        globe.input.pos = None;
        globe.input.finger = None;
        if globe.measuring() && !globe.importing() {
            measure_input(ui, rect, resp, globe, &queue, from_queue);
        }
        if globe.sectioning() && !globe.importing() {
            return section_input(ui, rect, resp, globe, &queue, from_queue);
        }
        if (globe.selecting() || globe.region) && !globe.importing() {
            return select_input(ui, rect, resp, globe, &queue, from_queue);
        }
        if globe.vertexing() && !globe.importing() && !stepping {
            return vertex_input(ui, rect, resp, globe, &queue, from_queue);
        }
        return Painting::default();
    }
    let time = ui.input(|i| i.time);
    let radius = globe.brush.radius(globe.radius());
    let sample = |globe: &mut Globe, pos: egui::Pos2, force: Option<f32>| {
        let dir = globe.unproject(pos);
        globe.input.pos = Some(pos);
        let flow = force.map_or(FIXED_FLOW, pen_flow);
        if globe.stroking() {
            let pressure = force.map_or(1.0, |f| (pen_flow(f) as f32).max(sweep::MIN_PRESSURE));
            globe.line_sample(pos, dir, pressure);
        } else if globe.placing() {
            globe.point_sample(dir);
        } else if globe.input.picking {
            globe.pick(dir);
        } else {
            globe.pen_sample(Sample { dir, flow, radius }, now);
        }
    };
    for (pos, event) in &queue {
        let force = Some(event.force);
        let tilt = event.altitude.zip(event.azimuth);
        let ours = globe.input.pen == Some(QUEUE_PEN);
        match event.phase {
            PenPhase::Down => {
                // A finger that waits to paint is a palm.
                globe.input.finger = None;
                let free = globe.input.pen.is_none() && !globe.input.mouse;
                if free && on_canvas(ui, rect, *pos) {
                    globe.input.pen = Some(QUEUE_PEN);
                    press(globe);
                    sample(globe, *pos, force);
                    globe.pen.stats.sample(event.time, Some(event.force), tilt);
                }
            }
            PenPhase::Move | PenPhase::Up if ours => {
                sample(globe, *pos, force);
                globe.pen.stats.sample(event.time, Some(event.force), tilt);
            }
            _ => {}
        }
        if ours && matches!(event.phase, PenPhase::Up | PenPhase::Cancel) {
            globe.input.pen = None;
            globe.input.pos = None;
            release(globe);
            globe.pen.stats.up();
        }
    }

    let fingers = globe.nav.finger_paints;
    let mut started = false;
    let mut touched = false;
    let events = ui.input(|i| i.events.clone());
    for event in &events {
        let egui::Event::Touch {
            id,
            phase,
            pos,
            force,
            ..
        } = event
        else {
            continue;
        };
        touched = true;
        let pen = globe.nav.is_pen(id.0, *force);
        if from_queue && pen {
            continue;
        }
        if fingers {
            let started = &mut started;
            finger_input(ui, rect, globe, started, id.0, *phase, *pos, time, &sample);
            continue;
        }
        match phase {
            egui::TouchPhase::Start => {
                let free = globe.input.pen.is_none() && !globe.input.mouse;
                if pen && free && on_canvas(ui, rect, *pos) {
                    globe.input.pen = Some(id.0);
                    press(globe);
                    sample(globe, *pos, *force);
                    globe.pen.stats.sample(time, *force, None);
                }
            }
            egui::TouchPhase::Move => {
                if globe.input.pen == Some(id.0) {
                    sample(globe, *pos, *force);
                    globe.pen.stats.sample(time, *force, None);
                }
            }
            egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                if globe.input.pen == Some(id.0) {
                    globe.input.pen = None;
                    globe.input.pos = None;
                    release(globe);
                    globe.pen.stats.up();
                }
            }
        }
    }

    if globe
        .input
        .finger
        .as_ref()
        .is_some_and(|f| time - f.start > TAP_SECONDS)
    {
        finger_down(globe, time, &sample);
    }

    let (pos, pressed, down, shift, option, moved) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.modifiers.shift,
            i.modifiers.alt,
            i.pointer.delta() != egui::Vec2::ZERO,
        )
    });
    // Shift and Option choose the mode of the polygon tool, so they start
    // a stroke and do not turn the globe.
    let keys = globe.filling() || globe.sweeping();
    // The first touch is also the egui pointer.
    let touched = touched || globe.nav.touching() || globe.input.pen.is_some();
    match pos {
        Some(pos) if globe.input.mouse && down => {
            if moved {
                sample(globe, pos, None);
                globe.pen.stats.sample(time, None, None);
            }
        }
        _ if globe.input.mouse => {
            globe.input.mouse = false;
            release(globe);
            globe.pen.stats.up();
        }
        Some(pos) if pressed && (keys || !shift) && !touched && resp.contains_pointer() => {
            globe.input.mouse = true;
            press(globe);
            sample(globe, pos, None);
            globe.pen.stats.sample(time, None, None);
        }
        _ => {}
    }
    if keys {
        globe.line_keys(shift, option);
    }
    if globe.input.pen.is_none() {
        let hover = globe.pen.hover.filter(|pos| on_canvas(ui, rect, *pos));
        globe.input.pos = resp.hover_pos().or(hover);
    }
    Painting {
        pen: true,
        mouse: globe.input.mouse,
        finger: globe.input.pen.filter(|_| fingers),
        fingers,
    }
}

/// Reads the taps of the Measure tool. A tap of a pen, a click, and a tap
/// of one finger add a point, and a drag moves the view.
fn measure_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
) {
    if let Some(pos) = tap_input(ui, rect, resp, globe, queue, from_queue) {
        globe.measure_tap(pos);
    }
}

/// Reads a tap of a pen, a click, or a tap of one finger on the canvas, and
/// returns its place. A drag is not a tap. The pointer shows while nothing
/// is down.
fn tap_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
) -> Option<egui::Pos2> {
    let mut tap = None;
    for (pos, event) in queue {
        let press = &mut globe.measure_press;
        match event.phase {
            PenPhase::Down if on_canvas(ui, rect, *pos) => press.down(QUEUE_PEN, *pos, true),
            PenPhase::Move => press.moved(QUEUE_PEN, *pos),
            PenPhase::Up => tap = press.up(QUEUE_PEN, *pos).or(tap),
            PenPhase::Cancel => press.cancel(QUEUE_PEN),
            _ => {}
        }
    }
    let touching = globe.nav.touching();
    let on = |pos| on_canvas(ui, rect, pos);
    let nav = &globe.nav;
    let is_pen = |id, force| nav.is_pen(id, force);
    let press = &mut globe.measure_press;
    tap = press_input(ui, resp, press, on, is_pen, from_queue, touching).or(tap);
    let down = globe.measure_press.is_down() || globe.nav.touching();
    let down = down || ui.input(|i| i.pointer.any_down());
    let hover = globe.pen.hover.filter(|pos| on_canvas(ui, rect, *pos));
    globe.input.pos = resp.hover_pos().or(hover).filter(|_| !down);
    tap
}

/// Reads the pen, the touches, and the mouse for the Select tool. A pen
/// and the mouse belong to the tool, and fingers still move the view. A
/// finger that holds still as Shift does not move the view.
fn select_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
) -> Painting {
    let on = |pos| on_canvas(ui, rect, pos);
    let press = &mut globe.select_press;
    press.time = ui.input(|i| i.time);
    for (pos, event) in queue {
        match event.phase {
            PenPhase::Down if on(*pos) => press.down(QUEUE_PEN, *pos, Pointer::Pen),
            PenPhase::Move => press.moved(QUEUE_PEN, *pos),
            PenPhase::Up => press.up(QUEUE_PEN, *pos),
            PenPhase::Cancel => press.cancel(QUEUE_PEN),
            _ => {}
        }
    }
    let mut touched = false;
    let events = ui.input(|i| i.events.clone());
    for event in &events {
        let egui::Event::Touch {
            id,
            phase,
            pos,
            force,
            ..
        } = event
        else {
            continue;
        };
        touched = true;
        let pen = globe.nav.is_pen(id.0, *force);
        if from_queue && pen {
            continue;
        }
        let pointer = if pen { Pointer::Pen } else { Pointer::Finger };
        match phase {
            egui::TouchPhase::Start if on(*pos) => press.down(id.0, *pos, pointer),
            egui::TouchPhase::Move => press.moved(id.0, *pos),
            egui::TouchPhase::End => press.up(id.0, *pos),
            egui::TouchPhase::Cancel => press.cancel(id.0),
            egui::TouchPhase::Start => {}
        }
    }
    // The first touch is also the egui pointer. A click with Shift adds to
    // the selection, and a drag with Shift turns the view.
    if !touched && !globe.nav.touching() {
        let (pos, pressed, released, shift) = ui.input(|i| {
            let p = &i.pointer;
            let (pressed, released) = (p.primary_pressed(), p.primary_released());
            (p.latest_pos(), pressed, released, i.modifiers.shift)
        });
        match pos {
            Some(pos) => {
                if pressed && resp.contains_pointer() {
                    if shift {
                        press.shift_down(MOUSE, pos);
                    } else {
                        press.down(MOUSE, pos, Pointer::Mouse);
                    }
                }
                press.moved(MOUSE, pos);
                if released {
                    press.up(MOUSE, pos);
                }
            }
            None if released => press.cancel(MOUSE),
            None => {}
        }
    }
    // The finger of a double tap and drag zooms, so it is not a hold.
    if let Some(id) = globe.nav.zoom_finger() {
        globe.select_press.cancel(id);
    }
    let hover = globe.pen.hover.filter(|pos| on(*pos));
    globe.input.pos = resp.hover_pos().or(hover);
    let held = globe.select_press.held();
    if let Some(id) = held {
        globe.nav.forget(id);
    }
    Painting {
        pen: true,
        mouse: globe.select_press.mouse(),
        finger: held,
        fingers: held.is_some(),
    }
}

/// Reads the pen, the touches, and the mouse for the Vertex tool. A pen and
/// the mouse belong to the tool. A finger that starts on a handle drags
/// it, and other fingers move the view.
fn vertex_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
) -> Painting {
    let handles = std::mem::take(&mut globe.vertex.handles);
    let on_handle = |pos: egui::Pos2| {
        let reach = super::vertex::HANDLE_REACH;
        Some(handles.iter().any(|h| h.distance(pos) <= reach))
    };
    let mut press = std::mem::take(&mut globe.vertex.press);
    let painting = handle_input(
        ui, rect, resp, globe, queue, from_queue, &mut press, on_handle,
    );
    globe.vertex.press = press;
    globe.vertex.handles = handles;
    painting
}

/// Reads the pen, the touches, and the mouse for the Cross section tool. A
/// press on the line belongs to the tool, and so does each press while there
/// is no line. The other presses move the view.
fn section_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
) -> Painting {
    let line = super::section::ScreenLine::new(globe, ui.ctx().pixels_per_point());
    let on_line = |pos| {
        let ours = (line.as_ref()).is_none_or(|line| line.grab(pos).is_some());
        ours.then_some(true)
    };
    let mut press = std::mem::take(&mut globe.section.press);
    let painting = handle_input(
        ui, rect, resp, globe, queue, from_queue, &mut press, on_line,
    );
    let pen = press.pen();
    globe.section.press = press;
    // One finger draws the line and moves it. Two fingers move the view.
    Painting {
        pen,
        finger: None,
        fingers: line.is_none() || painting.finger.is_some(),
        ..painting
    }
}

/// Reads the pen, the touches, and the mouse for a tool with handles.
/// `on_handle` tells if a press starts on a handle. `None`: the press does
/// not belong to the tool.
#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &egui::Ui,
    rect: egui::Rect,
    resp: &egui::Response,
    globe: &mut Globe,
    queue: &[(egui::Pos2, PenEvent)],
    from_queue: bool,
    press: &mut VertexPress,
    on_handle: impl Fn(egui::Pos2) -> Option<bool>,
) -> Painting {
    let on = |pos| on_canvas(ui, rect, pos);
    let down = |press: &mut VertexPress, id, pos, pointer| {
        if let Some(on_handle) = on_handle(pos) {
            press.down(id, pos, pointer, on_handle);
        } else if press.held() {
            // A second finger ends the drag, and the two fingers move the
            // view.
            press.down(id, pos, pointer, false);
        }
    };
    for (pos, event) in queue {
        match event.phase {
            PenPhase::Down if on(*pos) => down(press, QUEUE_PEN, *pos, Pointer::Pen),
            PenPhase::Move => press.moved(QUEUE_PEN, *pos),
            PenPhase::Up => press.up(QUEUE_PEN, *pos),
            PenPhase::Cancel => press.cancel(QUEUE_PEN),
            _ => {}
        }
    }
    let mut touched = false;
    let events = ui.input(|i| i.events.clone());
    for event in &events {
        let egui::Event::Touch {
            id,
            phase,
            pos,
            force,
            ..
        } = event
        else {
            continue;
        };
        touched = true;
        let pen = globe.nav.is_pen(id.0, *force);
        if from_queue && pen {
            continue;
        }
        let pointer = if pen { Pointer::Pen } else { Pointer::Finger };
        match phase {
            egui::TouchPhase::Start if on(*pos) => down(press, id.0, *pos, pointer),
            egui::TouchPhase::Move => press.moved(id.0, *pos),
            egui::TouchPhase::End => press.up(id.0, *pos),
            egui::TouchPhase::Cancel => press.cancel(id.0),
            egui::TouchPhase::Start => {}
        }
    }
    // The first touch is also the egui pointer, and the view does not have
    // the finger on a handle. A drag with Shift turns the view.
    if !touched && !globe.nav.touching() && press.claimed_finger().is_none() {
        let (pos, pressed, released, shift) = ui.input(|i| {
            let p = &i.pointer;
            let (pressed, released) = (p.primary_pressed(), p.primary_released());
            (p.latest_pos(), pressed, released, i.modifiers.shift)
        });
        match pos {
            Some(pos) => {
                if pressed && !shift && resp.contains_pointer() {
                    down(press, MOUSE, pos, Pointer::Mouse);
                }
                press.moved(MOUSE, pos);
                if released {
                    press.up(MOUSE, pos);
                }
            }
            None if released => press.cancel(MOUSE),
            None => {}
        }
    }
    let hover = globe.pen.hover.filter(|pos| on(*pos));
    globe.input.pos = resp.hover_pos().or(hover);
    Painting {
        pen: true,
        mouse: press.mouse(),
        finger: press.claimed_finger(),
        fingers: false,
    }
}

/// Feeds the touches and the mouse of this frame to a press of the Measure
/// tool, and returns the position of a tap. A press starts where `on` is
/// true. `is_pen` tells a pen from a finger by the touch id and the force.
/// With `skip_pen`, the pen queue has the touches of the pen.
/// `touching` is true while a finger or a pen is down on the canvas.
pub(super) fn press_input(
    ui: &egui::Ui,
    resp: &egui::Response,
    press: &mut TapPress,
    on: impl Fn(egui::Pos2) -> bool,
    is_pen: impl Fn(u64, Option<f32>) -> bool,
    skip_pen: bool,
    touching: bool,
) -> Option<egui::Pos2> {
    let mut tap = None;
    let mut touched = false;
    let events = ui.input(|i| i.events.clone());
    for event in &events {
        let egui::Event::Touch {
            id,
            phase,
            pos,
            force,
            ..
        } = event
        else {
            continue;
        };
        touched = true;
        let pen = is_pen(id.0, *force);
        if skip_pen && pen {
            continue;
        }
        match phase {
            egui::TouchPhase::Start if on(*pos) => press.down(id.0, *pos, pen),
            egui::TouchPhase::Move => press.moved(id.0, *pos),
            egui::TouchPhase::End => tap = press.up(id.0, *pos).or(tap),
            egui::TouchPhase::Cancel => press.cancel(id.0),
            egui::TouchPhase::Start => {}
        }
    }
    // The first touch is also the egui pointer.
    if !touched && !touching {
        let (pos, pressed, released, shift) = ui.input(|i| {
            let p = &i.pointer;
            let (pressed, released) = (p.primary_pressed(), p.primary_released());
            (p.latest_pos(), pressed, released, i.modifiers.shift)
        });
        match pos {
            Some(pos) => {
                if pressed && !shift && resp.contains_pointer() {
                    press.down(MOUSE, pos, false);
                }
                press.moved(MOUSE, pos);
                if released {
                    tap = press.up(MOUSE, pos).or(tap);
                }
            }
            None if released => press.cancel(MOUSE),
            None => {}
        }
    }
    tap
}

/// Reads the keys of the Measure tool in both workspaces. M chooses the
/// tool. While it is the tool, Return closes the path and Escape clears the
/// path.
pub(super) fn measure_keys(ui: &egui::Ui, state: &mut AppState) {
    use egui::{Key, Modifiers};
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if key(Key::M) && !state.measuring() {
        super::pad::toggle_measure(state);
    }
    if !state.measuring() {
        return;
    }
    if key(Key::Enter) {
        state.measure.close();
    }
    if key(Key::Escape) {
        state.measure.clear();
    }
}

/// Reads the keys of a held ocean ridge or basin. Return applies it, and
/// Escape discards it.
fn held_keys(ui: &egui::Ui, state: &mut AppState) {
    use egui::{Key, Modifiers};
    if ui.ctx().egui_wants_keyboard_input() || state.globe.holding().is_none() {
        return;
    }
    let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if key(Key::Enter) {
        state.globe.apply_held();
    }
    if key(Key::Escape) {
        state.globe.discard_held();
    }
}

/// Reads the undo and redo commands. A tap of two fingers and Command+Z
/// undo. A tap of three fingers, Shift+Command+Z, and Command+Y redo. On
/// Windows and Linux, Ctrl is the Command key.
/// Returns `Some(true)` for a redo and `Some(false)` for an undo.
pub(super) fn history_input(ui: &egui::Ui, nav: &mut Nav) -> Option<bool> {
    use egui::{Key, KeyboardShortcut, Modifiers};
    let tap = nav.take_tap();
    let typing = ui.ctx().egui_wants_keyboard_input();
    let key = |modifiers, key| {
        let shortcut = KeyboardShortcut::new(modifiers, key);
        !typing && ui.input_mut(|i| i.consume_shortcut(&shortcut))
    };
    // A shortcut without Shift also matches the keys with Shift, so the
    // shortcut with Shift comes first.
    let redo =
        key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y);
    let undo = key(Modifiers::COMMAND, Key::Z);
    if redo || tap == Some(Tap::Three) {
        Some(true)
    } else if undo || tap == Some(Tap::Two) {
        Some(false)
    } else {
        None
    }
}

/// Paints a marker at each of `points`: the fills, then the hatches, then the
/// strokes, as the page draws them. The stroke is outside the fill, as in the
/// pipeline.
fn paint_markers(
    sink: &mut Sink,
    points: &[egui::Pos2],
    radius: f64,
    shape: MarkerShape,
    fill: Option<vale_style::Color>,
    hatch: Option<Hatch>,
    stroke: Option<vale_style::Stroke>,
) {
    if radius <= 0.0 || points.is_empty() {
        return;
    }
    let to_pos = |p: &kurbo::Point| egui::pos2(p.x as f32, p.y as f32);
    let center = |pos: egui::Pos2| kurbo::Point::new(f64::from(pos.x), f64::from(pos.y));
    let outline = |pos| pipeline::marker_outline(shape, center(pos), radius);
    match (fill, hatch) {
        (Some(c), None) if shape == MarkerShape::Circle => {
            for &pos in points {
                sink.add(egui::Shape::circle_filled(pos, radius as f32, color(c)));
            }
        }
        (Some(c), None) => {
            // Each shape is star-shaped around its center, so a fan from the center fills it.
            let c = color(c);
            for &pos in points {
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(pos, c);
                let outline = outline(pos);
                for p in &outline {
                    mesh.colored_vertex(to_pos(p), c);
                }
                let n = outline.len() as u32;
                for i in 0..n {
                    mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
                }
                sink.add(mesh);
            }
        }
        (Some(c), Some(h)) => {
            let (opaque, alpha) = opaque(c);
            let line = egui::Stroke::new(h.line_width as f32, opaque);
            let shapes = points
                .iter()
                .flat_map(|&pos| pipeline::marker_hatch(&outline(pos), &h, center(pos)))
                .map(|(a, b)| egui::Shape::line_segment([to_pos(&a), to_pos(&b)], line))
                .collect();
            let paint = vale_style::Stroke::solid(c, h.line_width);
            sink.stroke(paint, (shapes, alpha));
        }
        (None, _) => {}
    }
    if let Some(s) = stroke {
        let (opaque, alpha) = opaque(s.color);
        let line = egui::Stroke::new(s.width as f32, opaque);
        let shapes = points
            .iter()
            .map(|&pos| {
                if shape == MarkerShape::Circle {
                    egui::Shape::circle_stroke(pos, (radius + s.width / 2.0) as f32, line)
                } else {
                    let ring = offset_ring(&outline(pos), s.width / 2.0);
                    let ring = ring.iter().map(to_pos).collect();
                    egui::epaint::PathShape::closed_line(ring, line).into()
                }
            })
            .collect();
        sink.stroke(s, (shapes, alpha));
    }
}

/// The color `c` with full alpha, and the alpha of `c` from 0 to 1.
fn opaque(c: vale_style::Color) -> (egui::Color32, f32) {
    (
        egui::Color32::from_rgb(c.r, c.g, c.b),
        f32::from(c.a) / 255.0,
    )
}

/// A shape that a raster mask cuts.
#[derive(Clone)]
pub enum Cut {
    Shape(egui::Shape),
    /// The opaque shapes of a translucent stroke, which draw as one group
    /// with the alpha.
    Group(f32, Vec<egui::Shape>),
}

/// The shapes of a vector layer on their way to the painter, in draw order.
/// The symbols wait in one mesh, and the translucent strokes of one paint
/// wait in one group, until a shape of another kind comes. With a cut, the
/// fills, the strokes, and the groups go to the list of shapes that a raster
/// mask cuts. The sink keeps the shapes, and `paint` sends them on.
struct Sink {
    /// The format of the render target. `None`: no wgpu renderer, and a
    /// translucent stroke goes to the painter shape by shape.
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    /// The shapes go to a cut.
    cut: bool,
    symbols: egui::Mesh,
    /// The paint of the open group, its alpha, and its opaque shapes.
    group: Option<(vale_style::Stroke, f32, Vec<egui::Shape>)>,
    out: Vec<Out>,
}

impl Sink {
    fn new(format: Option<egui_wgpu::wgpu::TextureFormat>, cut: bool) -> Self {
        Sink {
            format,
            cut,
            symbols: egui::Mesh::default(),
            group: None,
            out: Vec::new(),
        }
    }

    /// Sends the waiting symbols or the open group on.
    fn flush(&mut self) {
        if !self.symbols.is_empty() {
            let symbols = std::mem::take(&mut self.symbols);
            self.out.push(Out::Shape(symbols.into()));
        }
        if let Some((_, alpha, shapes)) = self.group.take() {
            if self.cut {
                self.out.push(Out::Cut(Cut::Group(alpha, shapes)));
            } else if self.format.is_some() {
                self.out.push(Out::Group(alpha, shapes));
            }
        }
    }

    /// Sends the open group on, if there is one.
    fn end_group(&mut self) {
        if self.group.is_some() {
            self.flush();
        }
    }

    fn add(&mut self, shape: impl Into<egui::Shape>) {
        self.flush();
        let shape = shape.into();
        self.out.push(match self.cut {
            true => Out::Cut(Cut::Shape(shape)),
            false => Out::Shape(shape),
        });
    }

    /// Sends the next shapes to the cut, or to the painter.
    fn set_cut(&mut self, cut: bool) {
        if self.cut != cut {
            self.flush();
            self.cut = cut;
        }
    }

    /// Sends the shapes that `paint` gives to the painter, also with a cut.
    fn uncut(&mut self, paint: impl FnOnce(&mut Self)) {
        let cut = std::mem::replace(&mut self.cut, false);
        paint(self);
        self.flush();
        self.cut = cut;
    }

    /// The mesh of the waiting symbols.
    fn symbols(&mut self) -> &mut egui::Mesh {
        self.end_group();
        &mut self.symbols
    }

    /// Paints the shapes of a stroke with the paint `paint`, as
    /// `vector::stroke_shapes` gives them.
    fn stroke(&mut self, paint: vale_style::Stroke, (shapes, alpha): (Vec<egui::Shape>, f32)) {
        if alpha >= 1.0 {
            self.flush();
            let cut = self.cut;
            self.out.extend(shapes.into_iter().map(|shape| match cut {
                true => Out::Cut(Cut::Shape(shape)),
                false => Out::Shape(shape),
            }));
            return;
        }
        if self.format.is_none() && !self.cut {
            self.flush();
            self.out.push(Out::Faded(alpha, shapes));
            return;
        }
        match &mut self.group {
            Some((open, _, group)) if *open == paint => group.extend(shapes),
            _ => {
                self.flush();
                self.group = Some((paint, alpha, shapes));
            }
        }
    }

    /// The shapes, in draw order.
    fn finish(mut self) -> Vec<Out> {
        self.flush();
        self.out
    }
}

/// Sends the shapes of a sink to the painter and to the cut. With `tee`, a
/// copy of each shape for the painter goes to `tee`, except the symbols.
/// The place of the cut in the draw order is a placeholder shape at the
/// first shape of the cut. `None`: no shape goes to the cut.
fn paint_out(
    painter: &egui::Painter,
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    mut cut: Option<&mut Vec<Cut>>,
    mut tee: Option<&mut Vec<Cut>>,
    (layer, out): (LayerId, &[Out]),
) -> Option<egui::layers::ShapeIdx> {
    if !super::budget::spend(painter.ctx(), layer, out_cost(out)) {
        return None;
    }
    let mut slot = None;
    for out in out {
        if let Some(tee) = &mut tee {
            match out {
                Out::Shape(egui::Shape::Mesh(mesh))
                    if mesh.texture_id != egui::TextureId::default() => {}
                Out::Shape(shape) => tee.push(Cut::Shape(shape.clone())),
                Out::Faded(alpha, shapes) | Out::Group(alpha, shapes) => {
                    tee.push(Cut::Group(*alpha, shapes.clone()));
                }
                Out::Cut(_) => {}
            }
        }
        match out {
            Out::Shape(shape) => {
                painter.add(shape.clone());
            }
            Out::Faded(alpha, shapes) => {
                let mut painter = painter.clone();
                painter.multiply_opacity(*alpha);
                painter.extend(shapes.iter().cloned());
            }
            Out::Group(alpha, shapes) => {
                let Some(format) = format else { continue };
                let clip = painter.clip_rect();
                let shapes = shapes.clone();
                let shape = stroke_group::group_shape(painter.ctx(), format, shapes, *alpha, clip);
                if let Some(shape) = shape {
                    painter.add(shape);
                }
            }
            Out::Cut(shape) => {
                if let Some(cut) = &mut cut {
                    slot.get_or_insert_with(|| painter.add(egui::Shape::Noop));
                    cut.push(shape.clone());
                }
            }
        }
    }
    slot
}

/// The size of the meshes of the shapes of a sink, as `budget::cost` gives
/// it.
fn out_cost(out: &[Out]) -> super::budget::Cost {
    use super::budget::{add, cost};
    let shapes = |shapes: &[egui::Shape]| shapes.iter().map(cost).fold((0, 0), add);
    (out.iter())
        .map(|out| match out {
            Out::Shape(shape) | Out::Cut(Cut::Shape(shape)) => cost(shape),
            Out::Faded(_, s) | Out::Group(_, s) | Out::Cut(Cut::Group(_, s)) => shapes(s),
        })
        .fold((0, 0), add)
}

fn color(c: vale_style::Color) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Draws the target that a stroke snaps to or traces.
fn snap_highlight(
    painter: &egui::Painter,
    rect: egui::Rect,
    globe: &Globe,
    highlight: &Highlight,
    width: f32,
) {
    let [r, g, b, _] = theme::accent().to_array();
    let color = egui::Color32::from_rgba_unmultiplied(r, g, b, 160);
    let stroke = egui::Stroke::new(width, color);
    let ppp = painter.ctx().pixels_per_point();
    for part in globe.screen_lines(rect, ppp, &highlight.span) {
        painter.line(part, stroke);
    }
    if let Some(pos) = highlight.point.and_then(|p| globe.project(p)) {
        painter.circle_stroke(pos, 6.0, stroke);
    }
}

fn dirs(path: &[LonLat]) -> Vec<V3> {
    path.iter().map(|p| lonlat_to_dir(p[0], p[1])).collect()
}

/// The parts on screen of each segment of the path of the Measure tool.
pub fn measure_lines(
    globe: &Globe,
    rect: egui::Rect,
    pixels_per_point: f32,
    measure: &Measure,
) -> Vec<Vec<Vec<egui::Pos2>>> {
    let segment = |(a, b)| dirs(&densify_great_circle(&[a, b], DENSIFY_DEG, false));
    let lines = |(a, b)| globe.screen_lines(rect, pixels_per_point, &segment((a, b)));
    measure.segments().into_iter().map(lines).collect()
}

/// Draws the path of the Measure tool: the arcs, the points, the length of
/// each segment, and a dashed line from the last point to the cursor.
/// The outline of the extent of a map: a dashed line over a shadow, with
/// the same width on the screen at each zoom.
fn extent_overlay(painter: &egui::Painter, rect: egui::Rect, globe: &Globe, outline: &[Vec<V3>]) {
    let ppp = painter.ctx().pixels_per_point();
    let shadow = egui::Stroke::new(3.5, egui::Color32::from_black_alpha(110));
    let line = egui::Stroke::new(EXTENT_WIDTH, theme::accent());
    let parts: Vec<_> = (outline.iter())
        .flat_map(|run| globe.screen_lines(rect, ppp, run))
        .filter(|part| part.len() > 1)
        .collect();
    for part in &parts {
        painter.line(part.clone(), shadow);
    }
    for part in &parts {
        painter.extend(egui::Shape::dashed_line(part, line, 8.0, 5.0));
    }
}

/// The width of the outline of an extent, in points.
pub const EXTENT_WIDTH: f32 = 2.0;

fn measure_overlay(
    painter: &egui::Painter,
    rect: egui::Rect,
    globe: &Globe,
    measure: &Measure,
    world: &vale_store::World,
) {
    if measure.is_empty() {
        return;
    }
    let ppp = painter.ctx().pixels_per_point();
    let shadow = egui::Stroke::new(4.5, egui::Color32::from_black_alpha(110));
    let line = egui::Stroke::new(2.5, theme::accent());
    let segments = measure_lines(globe, rect, ppp, measure);
    if let (false, Some(last), Some(pos)) = (measure.closed, measure.points.last(), globe.input.pos)
        && let Some(cursor) = globe.unproject(pos)
    {
        let path = densify_great_circle(&[last.pos, lonlat(cursor)], DENSIFY_DEG, false);
        let dash = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(200));
        for part in globe.screen_lines(rect, ppp, &dirs(&path)) {
            painter.extend(egui::Shape::dashed_line(&part, dash, 6.0, 4.0));
        }
    }
    for part in segments.iter().flatten() {
        painter.line(part.clone(), shadow);
    }
    for part in segments.iter().flatten() {
        painter.line(part.clone(), line);
    }
    let ends = measure.segments();
    let lengths = measure.segment_labels(world.radius_km, world.units);
    for ((parts, (a, b)), text) in segments.iter().zip(ends).zip(lengths) {
        let on_screen: f32 = parts
            .iter()
            .flat_map(|p| p.windows(2))
            .map(|w| w[0].distance(w[1]))
            .sum();
        let (a, b) = (lonlat_to_dir(a[0], a[1]), lonlat_to_dir(b[0], b[1]));
        let Some(mid) = globe.project(slerp(a, b, 0.5)) else {
            continue;
        };
        let font = theme::font(12.0);
        let galley = painter.layout_no_wrap(text, font, theme::text_color());
        let pill = egui::Rect::from_center_size(mid, galley.size() + egui::vec2(12.0, 4.0));
        if on_screen < pill.width() + 8.0 {
            continue;
        }
        let fill = egui::Color32::from_black_alpha(190);
        painter.rect_filled(pill, pill.height() / 2.0, fill);
        painter.galley(
            pill.center() - galley.size() / 2.0,
            galley,
            theme::text_color(),
        );
    }
    let dot = egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160));
    for (i, point) in measure.points.iter().enumerate() {
        let Some(pos) = globe.project(lonlat_to_dir(point.pos[0], point.pos[1])) else {
            continue;
        };
        if i == 0 {
            painter.circle_stroke(pos, 8.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
        }
        painter.circle(pos, 4.0, egui::Color32::WHITE, dot);
    }
}

fn lonlat(dir: V3) -> LonLat {
    let (lon, lat) = dir_to_lonlat(dir);
    [lon, lat]
}

/// Draws one vector layer over the globe, in the draw order of the page:
/// rule by rule and symbolizer by symbolizer, and the features of one paint
/// together. The symbols go to one mesh, which goes to the painter before the
/// next shape that is not a symbol. The translucent strokes of one paint go
/// to one group. A layer with a mask draws the parts of its features inside
/// the mask.
pub fn vector_layer(
    painter: &egui::Painter,
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    rect: egui::Rect,
    doc: &Document,
    view: &GlobeView,
    id: LayerId,
    pipeline: &mut Pipeline,
) {
    vector_layer_cut(painter, format, None, None, rect, doc, view, id, pipeline);
}

/// A part of the work of a draw: the cut of one polygon of a feature, and
/// the rest of a feature.
enum Job {
    Polygon(usize, usize),
    Feature(usize),
}

/// The result of a `Job`. The parts on the screen of a polygon feature
/// come without the polygons.
enum Done {
    Polygon(vector::Clipped, Option<(Vec<vector::P2>, Vec<u32>)>),
    Feature(OnScreen),
}

/// The drainage of the lines of a layer, for its Flow strokes.
struct Flows {
    lines: Vec<Option<Arc<LineFlow>>>,
    /// The largest area of the lines of the layer.
    largest: Option<f64>,
}

impl Flows {
    /// The drainage of the lines `features` if a batch has a Flow stroke.
    fn of(
        rasters: &LayerRasters<'_>,
        (features, height): (&[vale_store::Feature], Option<&str>),
        batches: &[&pipeline::Batch],
    ) -> Flows {
        let flow = |b: &&pipeline::Batch| matches!(&b.paint, StylePaint::Stroke(s) if matches!(s.kind, StrokeKind::Flow { .. }));
        if !batches.iter().any(flow) {
            return Flows {
                lines: Vec::new(),
                largest: None,
            };
        }
        Flows {
            lines: (features.iter().enumerate())
                .map(|(i, f)| rasters.flow_line(height, i, &f.geometry))
                .collect(),
            largest: rasters.flow_largest(height, features),
        }
    }

    fn any(&self) -> bool {
        !self.lines.is_empty()
    }

    /// The width of a Flow stroke at places along line `index`, on screen.
    /// `place` gives the screen point of a position, or `None` where it does
    /// not show. `None` for another kind, or before the flow arrives.
    fn widths(
        &self,
        index: usize,
        stroke: &vale_style::Stroke,
        place: impl Fn(vale_store::LonLat) -> Option<kurbo::Point>,
    ) -> Option<Vec<(kurbo::Point, f64)>> {
        if !matches!(stroke.kind, StrokeKind::Flow { .. }) {
            return None;
        }
        let (line, largest) = (self.lines.get(index)?.as_ref()?, self.largest?);
        let out = (line.samples.iter())
            .filter_map(|&(ll, area)| {
                Some((
                    place(ll)?,
                    stroke.width_at(area, pipeline::flow_range(largest)),
                ))
            })
            .collect();
        Some(out)
    }
}

/// Draws one vector layer over the globe, as `vector_layer`. With `cut`,
/// the fills and the strokes that the mask cuts go to `cut`, and the other
/// shapes go to the painter. The result is the place of the cut in the
/// draw order, as `paint_out` gives it. With `tee`, a copy of the shapes
/// for the painter goes to `tee`, except the symbols. The layer keeps its
/// shapes between frames, and a draw with no change to the view, the
/// layer, or its style sends the kept shapes again.
#[expect(clippy::too_many_arguments)]
pub fn vector_layer_cut(
    painter: &egui::Painter,
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    cut: Option<&mut Vec<Cut>>,
    tee: Option<&mut Vec<Cut>>,
    rect: egui::Rect,
    doc: &Document,
    view: &GlobeView,
    id: LayerId,
    pipeline: &mut Pipeline,
) -> Option<egui::layers::ShapeIdx> {
    let layer = doc.layer(id)?;
    let radius = view.radius(rect);
    let radius_m = doc.project.world.radius_km * 1000.0;
    let scale = scale_denominator(radius_m / radius);
    let pixels_per_point = painter.ctx().pixels_per_point();
    let features = &layer.features;
    let entries: Vec<_> = (doc.frame.entries.iter())
        .filter(|e| e.layer == id && layer.visible)
        .collect();
    let rasters = pipeline.rasters().for_layer(id);
    let batches: Vec<_> = (entries.iter())
        .map(|entry| {
            let size = entry.style.size_factor(scale);
            pipeline::style_batches(&entry.style.style, scale, size, features.len(), |i| {
                Context {
                    attributes: &features[i].attributes,
                    scale,
                    geometry: features[i].geometry.kind(),
                    shape: Some(&features[i].geometry),
                    radius_km: doc.project.world.radius_km,
                    page: None,
                    rasters: Some(&rasters),
                    index: i,
                }
            })
        })
        .collect();
    let margin = (batches.iter().flatten())
        .map(|batch: &pipeline::Batch| {
            let extent = vale_style::extent_of(std::slice::from_ref(&batch.paint));
            (extent.stroke_width + extent.marker_radius) as f32 + 2.0
        })
        .fold(0.0, f32::max);
    let view_key = ViewKey {
        view: *view,
        rect,
        pixels_per_point,
        margin,
    };
    let height = entries.first().and_then(|e| e.style.flow_height.as_deref());
    let flows = Flows::of(
        &rasters,
        (features, height),
        &batches.iter().flatten().collect::<Vec<_>>(),
    );
    let key = DrawKey {
        view: view_key,
        clip: painter.clip_rect(),
        batches,
        symbols: Arc::as_ptr(doc.symbols()) as usize,
        format,
        cut: cut.is_some(),
        flow: if flows.any() {
            pipeline.rasters().arrived()
        } else {
            0
        },
    };
    // One pixel at the center of the globe, in radians.
    let pixel = 1.0 / (radius * f64::from(pixels_per_point));
    // A masked layer draws the paints that the mask does not cut from the
    // whole geometry.
    // A large layer draws when its first level is ready. A mask cuts the
    // level.
    let detail = match pipeline.lod_mut().level_or_wait(layer, pixel) {
        Ok(detail) => detail,
        Err(crate::lod::Wait) => return None,
    };
    let masked = pipeline.masked(doc, id, detail.as_ref());
    // Each paint draws the parts of an erase.
    let whole = masked.as_ref().is_some_and(|m| !m.erase)
        && (key.batches.iter().flatten())
            .any(|b| !b.masked && matches!(b.paint, StylePaint::Fill(_) | StylePaint::Stroke(_)));
    let (scatter, cache) = pipeline.globe_caches_mut();
    let (shapes, whole_shapes, work) = cache.layer(layer, masked.as_ref(), detail.as_ref(), whole);
    if let Some(out) = shapes.drawn(&key) {
        return paint_out(painter, format, cut, tee, (id, out));
    }
    work.draws += 1;
    let step = vector::step(radius * f64::from(pixels_per_point));
    let center = rect.center();
    let to_screen = |p: &vector::P2| {
        egui::pos2(
            center.x + (p[0] * radius) as f32,
            center.y - (p[1] * radius) as f32,
        )
    };
    let point = |p: &vector::P2| {
        let q = to_screen(p);
        kurbo::Point::new(f64::from(q.x), f64::from(q.y))
    };
    // The screen in disc space, for the fills.
    let shown = rect.expand(1.0);
    let to_disc = |q: egui::Pos2| {
        [
            f64::from(q.x - center.x) / radius,
            f64::from(center.y - q.y) / radius,
        ]
    };
    let (min, max) = (to_disc(shown.left_bottom()), to_disc(shown.right_top()));
    let symbols = doc.symbols();
    let mut places = None;
    let mut sink = Sink::new(format, key.cut);
    let on_whole = |batch: &pipeline::Batch| whole && !batch.masked;
    let all = || key.batches.iter().flatten();
    let projector = Projector {
        view,
        rect,
        step,
        bounds: (min, max),
        point: &point,
    };
    let (dirs, screens) = projector.screens(shapes, work, view_key, all().filter(|b| !on_whole(b)));
    let mut whole_view =
        whole_shapes.map(|w| projector.screens(w, work, view_key, all().filter(|b| on_whole(b))));
    for (entry, batches) in entries.iter().zip(&key.batches) {
        let mut count = 0;
        for batch in batches {
            let paint = &batch.paint;
            sink.set_cut(key.cut && batch.masked);
            let (dirs, screens): (&[Feature], &mut [Option<OnScreen>]) = match &mut whole_view {
                Some((dirs, screens)) if on_whole(batch) => (dirs, screens),
                _ => (dirs, &mut *screens),
            };
            // A dashed stroke draws the lines of all features of the batch at
            // the end, so that an edge of two features draws one time.
            let dashed = match paint {
                StylePaint::Stroke(s) if matches!(s.kind, StrokeKind::Dashed(_)) => Some(*s),
                _ => None,
            };
            let mut joined: Vec<Vec<(kurbo::Point, f64)>> = Vec::new();
            for &index in &batch.features {
                let feature = &features[index];
                if !view_key.shows(&dirs[index].cap) {
                    continue;
                }
                let Some(screen) = &mut screens[index] else {
                    continue;
                };
                let seed = index as u64;
                match (screen, paint) {
                    (OnScreen::Points(_), StylePaint::Marker { .. }) => {}
                    (
                        OnScreen::Points(points),
                        StylePaint::Symbol {
                            symbol,
                            size,
                            rotation,
                            tint,
                        },
                    ) if *size > 0.0 => {
                        let size = *size as f32;
                        for &pos in points.iter().filter(|p| shown.expand(size).contains(**p)) {
                            match symbols.get(symbol) {
                                Some(s) => SymbolMesh::of(s).append(
                                    sink.symbols(),
                                    pos,
                                    size,
                                    *rotation as f32,
                                    *tint,
                                ),
                                None => append_missing(sink.symbols(), pos, size, *tint),
                            }
                        }
                    }
                    (OnScreen::Lines(parts), StylePaint::Stroke(_)) if dashed.is_some() => {
                        joined.extend(parts.iter().cloned());
                    }
                    (OnScreen::Lines(parts), StylePaint::Stroke(stroke)) if !parts.is_empty() => {
                        let flow = flows.widths(index, stroke, |ll| {
                            let v = view.rot.mul_vec(lonlat_to_dir(ll[0], ll[1]));
                            (v[2] > 0.0).then(|| point(&[v[0], v[1]]))
                        });
                        let shapes = vector::stroke_shapes(parts, stroke, seed, flow.as_deref());
                        sink.stroke(*stroke, shapes);
                    }
                    (OnScreen::Polygons(clipped, triangles, _), StylePaint::Fill(c)) => {
                        for (part, triangles) in clipped.iter().zip(triangles) {
                            let (points, indices) = triangles.get_or_insert_with(|| {
                                vector::triangulate(&vector::clip_loops(&part.loops, min, max))
                            });
                            let vertices = points
                                .iter()
                                .map(|p| egui::epaint::Vertex {
                                    pos: to_screen(p),
                                    uv: egui::epaint::WHITE_UV,
                                    color: color(*c),
                                })
                                .collect();
                            sink.add(egui::Mesh {
                                indices: indices.clone(),
                                vertices,
                                ..Default::default()
                            });
                        }
                    }
                    (OnScreen::Polygons(clipped, _, outlines), StylePaint::Stroke(stroke)) => {
                        let mut stroke = *stroke;
                        // A polygon outline has no start and no end to taper.
                        if stroke.kind.along_line() {
                            stroke.kind = StrokeKind::Solid;
                        }
                        if dashed.is_some() {
                            match outlines {
                                Some(outlines) => joined.extend(outlines.iter().cloned()),
                                None => joined.extend(clipped.iter().flat_map(|part| {
                                    (part.outlines.iter())
                                        .map(|o| o.iter().map(|p| (point(p), 0.0)).collect())
                                })),
                            }
                            continue;
                        }
                        if let Some(outlines) = outlines {
                            let shapes = vector::stroke_shapes(outlines, &stroke, seed, None);
                            sink.stroke(stroke, shapes);
                            continue;
                        }
                        for part in clipped.iter() {
                            let outlines: Vec<_> = part
                                .outlines
                                .iter()
                                .map(|o| o.iter().map(|p| (point(p), 0.0)).collect())
                                .collect();
                            let shapes = vector::stroke_shapes(&outlines, &stroke, seed, None);
                            sink.stroke(stroke, shapes);
                        }
                    }
                    (OnScreen::Polygons(..), StylePaint::Scatter { symbol, tint, .. }) => {
                        let Some(fill) = ScatterFill::of(paint) else {
                            continue;
                        };
                        let places = places.get_or_insert_with(|| view_places(view, rect));
                        let mut on_globe = GlobeScatter {
                            cache: scatter,
                            view,
                            rect,
                            radius_m,
                            places,
                            count,
                            size: entry.style.size_factor(scale),
                        };
                        let instances = on_globe.instances(entry.layer, index, feature, &fill);
                        count = on_globe.count;
                        let mesh = symbols.get(symbol).map(SymbolMesh::of);
                        for i in instances {
                            match &mesh {
                                Some(m) => {
                                    m.append(sink.symbols(), i.pos, i.size, i.rotation, *tint)
                                }
                                None => append_missing(sink.symbols(), i.pos, i.size, *tint),
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(stroke) = dashed.filter(|_| !joined.is_empty()) {
                let plain: Vec<Vec<kurbo::Point>> = (joined.iter())
                    .map(|part| part.iter().map(|(p, _)| *p).collect())
                    .collect();
                let chains: Vec<Vec<(kurbo::Point, f64)>> =
                    (vale_render::stroke::join_shared(&plain))
                        .into_iter()
                        .map(|chain| chain.into_iter().map(|p| (p, 0.0)).collect())
                        .collect();
                sink.stroke(stroke, vector::stroke_shapes(&chains, &stroke, 0, None));
            }
            // The markers of a paint draw as on the page: the fills of all
            // points, then their hatches, then their strokes.
            if let StylePaint::Marker {
                radius,
                shape,
                fill,
                hatch,
                stroke,
            } = paint
            {
                let points: Vec<egui::Pos2> = batch
                    .features
                    .iter()
                    .filter_map(|&i| match &screens[i] {
                        Some(OnScreen::Points(points)) => Some(points),
                        _ => None,
                    })
                    .flatten()
                    .copied()
                    .collect();
                // A mask does not cut the points.
                sink.uncut(|sink| {
                    paint_markers(sink, &points, *radius, *shape, *fill, *hatch, *stroke);
                });
            }
            // Two batches with the same paint are two layers on the page too.
            sink.end_group();
        }
    }
    let out = sink.finish();
    let slot = paint_out(painter, format, cut, tee, (id, &out));
    shapes.keep(key, out);
    slot
}

/// What puts the features of a layer on the globe on the screen.
struct Projector<'a> {
    view: &'a GlobeView,
    rect: egui::Rect,
    step: f64,
    /// The screen in disc space.
    bounds: (vector::P2, vector::P2),
    /// A point in disc space on the screen.
    point: &'a (dyn Fn(&vector::P2) -> kurbo::Point + Sync),
}

impl Projector<'_> {
    /// The parts on the screen in `view_key` of the features of `shapes`,
    /// with the parts that `batches` draw and the view does not keep yet.
    fn screens<'s, 'b>(
        &self,
        shapes: &'s mut LayerShapes,
        work: &mut Work,
        view_key: ViewKey,
        batches: impl Iterator<Item = &'b pipeline::Batch>,
    ) -> (&'s [Feature], &'s mut [Option<OnScreen>]) {
        let (view, rect, step, point) = (self.view, self.rect, self.step, self.point);
        let (min, max) = self.bounds;
        let measured = |lines: &[Vec<V3>]| -> Vec<Vec<(kurbo::Point, f64)>> {
            (lines.iter())
                .flat_map(|line| vector::clip_line_measured(&view.rot, line, step))
                .map(|part| part.iter().map(|(p, f)| (point(p), *f)).collect())
                .collect()
        };
        let (dirs, screens) = shapes.view(view_key, work);
        // The parts on the screen that the draw needs and the view does not
        // keep yet, and the polygons that it fills.
        let mut needed = vec![false; dirs.len()];
        let mut filled = vec![false; dirs.len()];
        for batch in batches {
            let fill = matches!(batch.paint, StylePaint::Fill(_));
            for &i in &batch.features {
                if screens[i].is_none() && view_key.shows(&dirs[i].cap) {
                    needed[i] = true;
                    filled[i] |= fill;
                }
            }
        }
        let mut jobs = Vec::new();
        for (i, feature) in dirs.iter().enumerate().filter(|(i, _)| needed[*i]) {
            if let Directions::Polygons(polygons, _) = &feature.directions {
                let shown = (0..polygons.len()).filter(|&k| view_key.shows(&feature.parts[k]));
                jobs.extend(shown.map(|k| Job::Polygon(i, k)));
            }
            jobs.push(Job::Feature(i));
        }
        let cost = |job: &Job| match *job {
            Job::Polygon(i, k) => match &dirs[i].directions {
                Directions::Polygons(polygons, _) => polygons[k].iter().map(Vec::len).sum(),
                _ => 0,
            },
            Job::Feature(i) => match &dirs[i].directions {
                Directions::Points(points) => points.len(),
                Directions::Lines(lines) => lines.iter().map(Vec::len).sum(),
                Directions::Polygons(_, outlines) => outlines.iter().flatten().map(Vec::len).sum(),
            },
        };
        let done = shapes::par_map(&jobs, cost, |job| match *job {
            Job::Polygon(i, k) => {
                let Directions::Polygons(polygons, _) = &dirs[i].directions else {
                    unreachable!()
                };
                let clipped = vector::clip_polygon(&view.rot, &polygons[k], step);
                let triangles = (filled[i])
                    .then(|| vector::triangulate(&vector::clip_loops(&clipped.loops, min, max)));
                Done::Polygon(clipped, triangles)
            }
            Job::Feature(i) => Done::Feature(match &dirs[i].directions {
                Directions::Points(points) => OnScreen::Points(
                    (points.iter())
                        .filter_map(|d| view.project(rect, *d))
                        .collect(),
                ),
                Directions::Lines(lines) => {
                    let shown: Vec<_> = (lines.iter().zip(&dirs[i].parts))
                        .filter(|(_, cap)| view_key.shows(cap))
                        .map(|(line, _)| line.clone())
                        .collect();
                    OnScreen::Lines(measured(&shown))
                }
                Directions::Polygons(_, outlines) => {
                    let outlines = outlines.as_ref().map(|lines| {
                        (lines.iter())
                            .flat_map(|line| vector::clip_line(&view.rot, line, step))
                            .map(|o| o.iter().map(|p| (point(p), 0.0)).collect())
                            .collect()
                    });
                    OnScreen::Polygons(Vec::new(), Vec::new(), outlines)
                }
            }),
        });
        let mut parts = (Vec::new(), Vec::new());
        for (job, done) in jobs.iter().zip(done) {
            match (job, done) {
                (_, Done::Polygon(clipped, triangles)) => {
                    parts.0.push(clipped);
                    parts.1.push(triangles);
                }
                (Job::Feature(i), Done::Feature(mut screen)) => {
                    if let OnScreen::Polygons(clipped, triangles, _) = &mut screen {
                        (*clipped, *triangles) = std::mem::take(&mut parts);
                    }
                    work.clipped += 1;
                    screens[*i] = Some(screen);
                }
                _ => {}
            }
        }
        (dirs, screens)
    }
}

/// The geometry of a feature in the flat view: the rings of the fill, the
/// outline, and the triangles of the fill, made at the first fill.
struct FlatScreen {
    fill: Option<Vec<Vec<vector::P2>>>,
    outline: Vec<Vec<(kurbo::Point, f64)>>,
    triangles: Option<(Vec<vector::P2>, Vec<u32>)>,
}

/// Draws the fills and the strokes of one vector layer over the flat view,
/// in the draw order of `vector_layer`. The points, the symbols, and the
/// scatter fills do not draw there. A layer with a mask draws the parts of
/// its features inside the mask.
pub fn flat_vector_layer(
    painter: &egui::Painter,
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    rect: egui::Rect,
    doc: &Document,
    flat: &FlatView,
    id: LayerId,
    pipeline: &mut Pipeline,
) {
    flat_vector_layer_cut(painter, format, None, rect, doc, flat, id, pipeline);
}

/// Draws one vector layer over the flat view, as `flat_vector_layer`. With
/// `cut`, the shapes that the mask cuts go to `cut`. The result is the
/// place of the cut in the draw order, as `paint_out` gives it.
#[expect(clippy::too_many_arguments)]
pub fn flat_vector_layer_cut(
    painter: &egui::Painter,
    format: Option<egui_wgpu::wgpu::TextureFormat>,
    cut: Option<&mut Vec<Cut>>,
    rect: egui::Rect,
    doc: &Document,
    flat: &FlatView,
    id: LayerId,
    pipeline: &mut Pipeline,
) -> Option<egui::layers::ShapeIdx> {
    let entry = doc.entry(id)?;
    let layer = doc.layer(id).filter(|l| l.visible)?;
    let projection = flat.projection();
    let radius_km = doc.project.world.radius_km;
    let scale = scale_denominator(radius_km * 1000.0 / flat.scale(rect));
    let features = &layer.features;
    let rasters = pipeline.rasters().for_layer(id);
    let size = entry.style.size_factor(scale);
    let batches = pipeline::style_batches(&entry.style.style, scale, size, features.len(), |i| {
        Context {
            attributes: &features[i].attributes,
            scale,
            geometry: features[i].geometry.kind(),
            shape: Some(&features[i].geometry),
            radius_km,
            page: None,
            rasters: Some(&rasters),
            index: i,
        }
    });
    let height = entry.style.flow_height.as_deref();
    let flat_flows = Flows::of(
        &rasters,
        (features, height),
        &batches.iter().collect::<Vec<_>>(),
    );
    let pixel = flat_pixel(flat, rect, painter.ctx().pixels_per_point());
    // A large layer draws when its first level is ready. A mask cuts the
    // level.
    let detail = match pixel {
        Some(pixel) => match pipeline.lod_mut().level_or_wait(layer, pixel) {
            Ok(detail) => detail,
            Err(crate::lod::Wait) => return None,
        },
        None => None,
    };
    let masked = pipeline.masked(doc, id, detail.as_ref());
    let erase = masked.as_ref().is_some_and(|m| m.erase);
    // A masked layer draws the paints that the mask does not cut from the
    // whole geometry. Each paint draws the parts of an erase.
    let on_whole = |batch: &pipeline::Batch| masked.is_some() && !erase && !batch.masked;
    let to_screen = |p: &vale_sphere::Point| flat.screen(rect, *p);
    let measured = |lines: Vec<Vec<vale_sphere::Point>>| -> Vec<Vec<(kurbo::Point, f64)>> {
        (lines.into_iter())
            .map(|line| {
                let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
                let mut along = 0.0;
                (0..line.len())
                    .map(|i| {
                        if i > 0 {
                            along += line[i - 1].distance(line[i]);
                        }
                        let q = to_screen(&line[i]);
                        let f = if length > 0.0 { along / length } else { 0.0 };
                        (kurbo::Point::new(f64::from(q.x), f64::from(q.y)), f)
                    })
                    .collect()
            })
            .collect()
    };
    let on_screen = |geometry: &Geometry, part: Option<&MaskedFeature>| match geometry {
        Geometry::Points(_) => None,
        Geometry::Lines(lines) => {
            let lines = part.map_or(lines, |p| &p.lines);
            let outline = (lines.iter())
                .flat_map(|l| projection.project_line(l))
                .collect();
            Some(FlatScreen {
                fill: None,
                outline: measured(outline),
                triangles: None,
            })
        }
        Geometry::Polygons(polygons) => {
            let rings: Vec<Vec<vector::P2>> = (part.map_or(polygons, |p| &p.polygons).iter())
                .flat_map(|p| projection.project_polygon(p))
                .map(|r| r.iter().map(|p| [p.x, p.y]).collect())
                .collect();
            // The outline of a masked polygon is its own outline cut by the
            // mask.
            let outline: Vec<_> = match part {
                Some(p) => (p.lines.iter())
                    .flat_map(|l| projection.project_line(l))
                    .collect(),
                None => (polygons.iter())
                    .flat_map(|p| projection.project_outline_of(p))
                    .collect(),
            };
            Some(FlatScreen {
                fill: Some(rings),
                outline: measured(outline),
                triangles: None,
            })
        }
    };
    let mut screens: Vec<Option<Option<FlatScreen>>> = features.iter().map(|_| None).collect();
    let mut whole_screens: Vec<Option<Option<FlatScreen>>> = Vec::new();
    let mut sink = Sink::new(format, cut.is_some());
    for batch in &batches {
        sink.set_cut(cut.is_some() && batch.masked);
        let whole = on_whole(batch);
        // A cut has the geometry of the mask, not of the level of detail.
        let (detail, screens) = match (whole, masked.is_some() && !erase) {
            (true, _) => {
                whole_screens.resize_with(features.len(), || None);
                (detail.as_deref(), &mut whole_screens)
            }
            (false, true) => (None, &mut screens),
            (false, false) => (detail.as_deref(), &mut screens),
        };
        for &index in &batch.features {
            let feature = &features[index];
            let part = (masked.as_ref())
                .filter(|_| !whole)
                .and_then(|m| m.features.get(index)?.as_ref());
            let screen = screens[index].get_or_insert_with(|| {
                lod::geometry(detail, index, &feature.geometry).and_then(|g| on_screen(g, part))
            });
            let Some(screen) = screen else {
                continue;
            };
            let seed = index as u64;
            match &batch.paint {
                StylePaint::Fill(c) => {
                    let Some(rings) = &screen.fill else { continue };
                    let (points, indices) = screen.triangles.get_or_insert_with(|| {
                        vector::triangulate(&vector::even_odd_loops(rings.clone()))
                    });
                    let vertices = (points.iter())
                        .map(|p| egui::epaint::Vertex {
                            pos: to_screen(&vale_sphere::Point::new(p[0], p[1])),
                            uv: egui::epaint::WHITE_UV,
                            color: color(*c),
                        })
                        .collect();
                    sink.add(egui::Mesh {
                        indices: indices.clone(),
                        vertices,
                        ..Default::default()
                    });
                }
                StylePaint::Stroke(stroke) if !screen.outline.is_empty() => {
                    let mut stroke = *stroke;
                    // A polygon outline has no start and no end to taper.
                    if screen.fill.is_some() && stroke.kind.along_line() {
                        stroke.kind = StrokeKind::Solid;
                    }
                    let flow = (screen.fill.is_none())
                        .then(|| {
                            flat_flows.widths(index, &stroke, |ll| {
                                let p = projection.forward(ll)?;
                                let q = flat.screen(rect, p);
                                Some(kurbo::Point::new(f64::from(q.x), f64::from(q.y)))
                            })
                        })
                        .flatten();
                    sink.stroke(
                        stroke,
                        vector::stroke_shapes(&screen.outline, &stroke, seed, flow.as_deref()),
                    );
                }
                _ => {}
            }
        }
        sink.end_group();
    }
    paint_out(painter, format, cut, None, (id, &sink.finish()))
}

/// The smallest pixel of the flat view in radians, from the center, the
/// corners, and the middles of the edges of `rect`. `None`: the full
/// geometry.
fn flat_pixel(flat: &FlatView, rect: egui::Rect, pixels_per_point: f32) -> Option<f64> {
    let pixels = flat.scale(rect) * f64::from(pixels_per_point);
    let projection = flat.projection();
    let samples = [0.0, 0.5, 1.0]
        .into_iter()
        .flat_map(|x| [0.0, 0.5, 1.0].map(|y| rect.lerp_inside(egui::vec2(x, y))));
    (samples.filter_map(|pos| {
        let [lon, lat] = projection.inverse(flat.point_at(rect, pos))?;
        lod::projected_pixel(projection, [lon, lat], pixels)
    }))
    .reduce(f64::min)
}

/// Draws the globe in the free space of `ui` and reads its input.
pub(super) fn canvas(ui: &mut egui::Ui, state: &mut AppState, background: egui::Color32) {
    if let Some(rect) = canvas_input(ui, state, background) {
        paint_canvas(ui, state, rect, background);
        held_buttons(ui, state, rect);
        map_card(ui, state, rect);
        super::section::card(ui.ctx(), state, &mut Vec::new(), rect.shrink(8.0));
    }
}

/// The name of the map on the globe and its Close map button, at the top
/// of the canvas.
fn map_card(ui: &egui::Ui, state: &mut AppState, rect: egui::Rect) {
    use super::pad::map_card::CLOSE_MAP;
    let Some(map) = state.map_on_globe() else {
        return;
    };
    use super::frame_break_pick::{self, CANCEL, DONE};
    let name = (state.doc.project.atlas.map(map)).map_or_else(String::new, |m| m.name.clone());
    // While the globe chooses the features of a frame break, the card has
    // their count and the Cancel and Done buttons.
    let pick = frame_break_pick::count_text(state);
    let (mut close, mut done) = (false, false);
    egui::Area::new(egui::Id::new("map-card"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(rect.center_top() + egui::vec2(0.0, 8.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| match &pick {
                    Some(count) => {
                        ui.label(count);
                        close = ui.button(CANCEL).clicked();
                        done = ui.button(DONE).clicked();
                    }
                    None => {
                        ui.label(&name);
                        close = ui.button(CLOSE_MAP).clicked();
                    }
                });
            });
        });
    match (pick.is_some(), done, close) {
        (true, true, _) => frame_break_pick::done(state),
        (true, _, true) => frame_break_pick::cancel(state),
        (false, _, true) => state.close_map_on_globe(),
        _ => {}
    }
}

/// The state and the Discard and Apply buttons of a held ocean ridge or
/// basin, at the bottom of the canvas. A held basin with a river also has
/// the Undo river button.
fn held_buttons(ui: &egui::Ui, state: &mut AppState, rect: egui::Rect) {
    use super::panels::{APPLY, DISCARD, FLIP_SIDE, READY, UPDATING, peak_text};
    let loading = state.open_progress();
    if compile_state(ui, state, rect) {
        return;
    }
    let globe = &mut state.globe;
    if globe.holding().is_none() {
        return finish_state(ui, globe, rect, loading);
    }
    let at = rect.center_bottom() - egui::vec2(0.0, 24.0);
    egui::Area::new(egui::Id::new("held-buttons"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(peak) = globe.held_peak_m() {
                        ui.label(peak_text(peak));
                        ui.separator();
                    }
                    // A spinner shows while the stroke follows the settings.
                    if globe.held_updating() {
                        ui.add(egui::Spinner::new());
                        ui.label(UPDATING);
                    } else {
                        ui.label(READY);
                    }
                    if ui.button(DISCARD).clicked() {
                        globe.discard_held();
                    }
                    if globe.holding() == Some(Mode::Trench) && ui.button(FLIP_SIDE).clicked() {
                        globe.flip_trench();
                    }
                    if ui.button(APPLY).clicked() {
                        globe.apply_held();
                    }
                });
            });
        });
}

/// The card of the shaders that compile or failed: of the globe in the
/// middle of the canvas, or of a brush at its bottom. True if a card is at
/// the bottom.
fn compile_state(ui: &egui::Ui, state: &mut AppState, rect: egui::Rect) -> bool {
    let Some(card) = compile_card::card(ui.ctx(), &mut state.globe) else {
        return false;
    };
    let (at, pivot) = match card {
        CompileCard::Globe | CompileCard::GlobeFailed => {
            (rect.center(), egui::Align2::CENTER_CENTER)
        }
        CompileCard::Brush | CompileCard::BrushFailed | CompileCard::RockFull => (
            rect.center_bottom() - egui::vec2(0.0, 24.0),
            egui::Align2::CENTER_BOTTOM,
        ),
    };
    egui::Area::new(egui::Id::new("compile-state"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .pivot(pivot)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if compile_card::spins(card) {
                        ui.add(egui::Spinner::new());
                    }
                    ui.label(compile_card::text(card));
                });
            });
        });
    matches!(
        card,
        CompileCard::Brush | CompileCard::BrushFailed | CompileCard::RockFull
    )
}

/// The state of a stroke that works after the pen goes up, at the bottom of
/// the canvas: a spinner, the state, the progress of a line that goes to
/// the GPU, and the Cancel button of a stroke that can stop.
/// The state of a stroke that finishes at the bottom of the canvas, or
/// else the part of the layers of a world that opens that `loading` gives.
fn finish_state(ui: &egui::Ui, globe: &mut Globe, rect: egui::Rect, loading: Option<f32>) {
    use super::panels::{CANCEL_FINISH, DRAWING, ERODING, FINISHING, LOADING_LAYERS};
    let finish = match (globe.finishing(), loading) {
        (Some(finish), _) => Some(finish),
        (None, Some(_)) => None,
        (None, None) => return,
    };
    let cancel = finish.is_some() && globe.can_cancel_finish();
    let mut canceled = false;
    let at = rect.center_bottom() - egui::vec2(0.0, 24.0);
    egui::Area::new(egui::Id::new("finish-state"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .interactable(cancel)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    let bar = |ui: &mut egui::Ui, share| {
                        ui.add(egui::ProgressBar::new(share).desired_width(96.0));
                    };
                    match finish {
                        Some(Finish::Drawing(share)) => {
                            ui.label(DRAWING);
                            bar(ui, share);
                        }
                        Some(Finish::Eroding) => _ = ui.label(ERODING),
                        Some(Finish::Finishing) => _ = ui.label(FINISHING),
                        None => {
                            ui.label(LOADING_LAYERS);
                            bar(ui, loading.unwrap_or(0.0));
                        }
                    }
                    canceled = cancel && ui.button(CANCEL_FINISH).clicked();
                });
            });
        });
    if canceled {
        globe.cancel_finish();
    }
}

/// Fills the free space of `ui` with the background and reads the input of
/// the globe. Returns the rectangle of the canvas, or `None` if it is too
/// small to draw.
pub(super) fn canvas_input(
    ui: &mut egui::Ui,
    state: &mut AppState,
    background: egui::Color32,
) -> Option<egui::Rect> {
    let now = Instant::now();
    if state.globe.snapping() && state.globe.line_preview().is_none() {
        state.refresh_targets();
    }
    state.globe.nav.finger_paints = state.finger_paints();
    let taps =
        state.globe.measuring() || state.globe.sectioning() && state.globe.section.line().is_none();
    state.globe.nav.double_tap_zooms = !taps;
    let globe = &mut state.globe;
    globe.world_km = state.doc.project.world.radius_km;
    globe.brush.world_km = globe.world_km;
    globe.world_seed = state.doc.project.world.seed;
    let world = &state.doc.project.world;
    globe.world_rain = vale_terrain::Rain {
        wind: world.wind_deg,
        shadow: world.rain_shadow.clamp(0.0, 1.0),
    };
    let project = &state.doc.project;
    globe.folds_rock = crate::rock_sets::resolve(project, globe.brush.folds_rock);
    globe.strata_rock = globe.brush.strata_rock.strata(project);
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    globe.rect = rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, background);
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return None;
    }
    state.refresh_vertex_handles();
    let stepping = state.stepping();
    let painting = match state.height_fit.is_some() {
        true => fit_input(ui, rect, &resp, state),
        false => brush_input(ui, rect, &resp, &mut state.globe, now, stepping),
    };
    let globe = &mut state.globe;
    match globe.world_view {
        WorldView::Globe => globe.nav.update(ui, rect, &resp, &mut globe.view, painting),
        WorldView::Flat => {
            globe.flat.clamp();
            globe.nav.update(ui, rect, &resp, &mut globe.flat, painting);
        }
    }
    let input = &globe.input;
    let touched = input.pen.is_some() || input.finger.is_some() || globe.pen.down;
    state.pad.canvas_down = touched || resp.is_pointer_button_down_on();
    let hover = globe.pen.hover.filter(|pos| on_canvas(ui, rect, *pos));
    state.pad.pen_hover = hover.is_some();
    state.poll_line();
    state.poll_erase();
    if state.eraser.pending() {
        ui.ctx().request_repaint();
    }
    state.poll_point();
    state.poll_measure();
    state.poll_region();
    state.poll_select();
    state.poll_vertex();
    super::section::poll(state, ui.ctx().pixels_per_point());
    measure_keys(ui, state);
    super::section::keys(ui, state);
    held_keys(ui, state);
    super::select::keys(ui, state);
    super::vertex::keys(ui, state);
    // An undo, for example a tap of two fingers, stops an island chain
    // before it is done.
    let cancel = state.globe.can_cancel_finish();
    match history_input(ui, &mut state.globe.nav) {
        Some(true) => state.redo(),
        Some(false) if cancel => state.globe.cancel_finish(),
        Some(false) => state.undo(),
        None => {}
    }
    let globe = &mut state.globe;
    let cursor = resp
        .hover_pos()
        .or(globe.input.pos)
        .or(hover)
        .and_then(|pos| globe.unproject(pos));
    state.cursor_lonlat = cursor.map(|dir| dir_to_lonlat(dir).into());
    // The value is that of the raster layer of the readout.
    let shown = state.shown_raster().map(|raster| raster.id);
    let globe = &mut state.globe;
    let map = shown.and_then(|id| globe.display_map(id));
    // The heightmap under fit holds the greys of the image.
    let fit = (state.height_fit.as_ref()).filter(|fit| Some(fit.raster) == shown);
    let value = |(dir, map): (_, &vale_terrain::Heightmap)| {
        let level = map.sample(dir);
        let level = fit.map_or(level, |fit| fit.fit.level(level));
        map.bands.value(level)
    };
    state.cursor_value = cursor.zip(map).map(value);
    Some(rect)
}

/// The raster mask of each vector layer whose mask is a raster layer that
/// the globe holds.
fn raster_masks(doc: &Document, globe: &Globe) -> Vec<(LayerId, RasterMask)> {
    let project = &doc.project;
    let layers = project.layers();
    let raster_of = |id: LayerId| {
        layers
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| match l.kind {
                vale_store::LayerKind::Raster(raster) => Some(raster),
                _ => None,
            })
    };
    (doc.frame.entries.iter())
        .filter_map(|entry| {
            let vale_style::Mask::Raster {
                layer,
                min,
                max,
                offset,
            } = entry.style.style.mask?
            else {
                return None;
            };
            let raster = raster_of(layer).filter(|&r| globe.holds(r))?;
            let smoothing = project.raster(raster)?.smoothing;
            let mask = RasterMask {
                raster,
                min,
                max,
                offset,
                smoothing,
            };
            Some((entry.layer, mask))
        })
        .collect()
}

/// The vector layers with a markers mask whose point layer the globe
/// draws.
pub fn marker_masks(doc: &Document) -> Vec<LayerId> {
    let drawn = doc.project.drawn_layer_ids();
    let points = |id: LayerId| {
        let layer = doc.layer(id).filter(|l| l.visible && drawn.contains(&id));
        layer.is_some_and(|l| l.geometry() == Some(vale_store::GeometryKind::Point))
    };
    (doc.frame.entries.iter())
        .filter(|entry| {
            let own = doc.layer(entry.layer).and_then(|l| l.geometry());
            let own = own.is_some_and(|k| k != vale_store::GeometryKind::Point);
            matches!(entry.style.style.mask, Some(vale_style::Mask::Markers { layer, .. }) if own && points(layer))
        })
        .map(|entry| entry.layer)
        .collect()
}

/// The holes of the markers mask of the layer `id`: a fan for the footprint
/// of each marker and each point symbol that the point layer of the mask
/// draws at the scale denominator `scale`, in black. `project` puts a
/// direction on the screen, or gives `None` where the view does not show
/// it.
pub fn marker_holes(
    doc: &Document,
    id: LayerId,
    scale: f64,
    pipeline: &Pipeline,
    project: impl Fn(V3) -> Option<egui::Pos2>,
) -> Vec<Cut> {
    use crate::mask::knockout::{Mark, footprint};
    let mask = doc.entry(id).and_then(|e| e.style.style.mask);
    let Some(vale_style::Mask::Markers { layer: of, gap }) = mask else {
        return Vec::new();
    };
    let (Some(entry), Some(layer)) = (doc.entry(of), doc.layer(of).filter(|l| l.visible)) else {
        return Vec::new();
    };
    let features = &layer.features;
    let rasters = pipeline.rasters().for_layer(of);
    let radius_km = doc.project.world.radius_km;
    let size = entry.style.size_factor(scale);
    let batches = pipeline::style_batches(&entry.style.style, scale, size, features.len(), |i| {
        Context {
            attributes: &features[i].attributes,
            scale,
            geometry: features[i].geometry.kind(),
            shape: Some(&features[i].geometry),
            radius_km,
            page: None,
            rasters: Some(&rasters),
            index: i,
        }
    });
    let symbols = doc.symbols();
    let mut mesh = egui::Mesh::default();
    for batch in &batches {
        let Some(mark) = Mark::of(&batch.paint, symbols) else {
            continue;
        };
        for &i in &batch.features {
            let Geometry::Points(points) = &features[i].geometry else {
                continue;
            };
            for pos in points
                .iter()
                .filter_map(|p| project(lonlat_to_dir(p[0], p[1])))
            {
                let center = kurbo::Point::new(f64::from(pos.x), f64::from(pos.y));
                // A marker and a symbol draw their sizes in points.
                let ring = footprint(mark, center, 1.0, f64::from(gap));
                // A footprint is star-shaped around its center.
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(pos, egui::Color32::BLACK);
                for p in &ring {
                    mesh.colored_vertex(egui::pos2(p.x as f32, p.y as f32), egui::Color32::BLACK);
                }
                let n = ring.len() as u32;
                for k in 0..n {
                    mesh.add_triangle(base, base + 1 + k, base + 1 + (k + 1) % n);
                }
            }
        }
    }
    if mesh.is_empty() {
        return Vec::new();
    }
    vec![Cut::Shape(mesh.into())]
}

/// The meshes of `cuts` in their order, each with the clip rectangle `clip`
/// in points and its alpha. The meshes read no texture, so a disc is a
/// polygon and not a picture of the font atlas.
pub fn tessellate(
    ctx: &egui::Context,
    clip: egui::Rect,
    cuts: Vec<Cut>,
) -> Vec<(egui::Rect, egui::Mesh, f32)> {
    let options = ctx.tessellation_options(|o| *o);
    tessellate_at(ctx.pixels_per_point(), options, clip, cuts)
}

/// The meshes of the shapes of the vector layer `id` for the picture of
/// the globe of `size` by `size` pixels, at zoom 1. A mesh is in the pixels
/// of the picture, and it has no symbols. A group gets its alpha in the
/// colors of its vertices, so the overlaps of its shapes get the alpha twice.
pub fn picture_meshes(
    doc: &Document,
    view: &GlobeView,
    id: LayerId,
    size: u32,
    pipeline: &mut Pipeline,
) -> Vec<egui::Mesh> {
    let view = GlobeView { zoom: 1.0, ..*view };
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(size as f32));
    let mut painter =
        egui::Painter::new(egui::Context::default(), egui::LayerId::background(), rect);
    painter.set_invisible();
    let mut shapes = Vec::new();
    let tee = Some(&mut shapes);
    vector_layer_cut(&painter, None, None, tee, rect, doc, &view, id, pipeline);
    let options = egui::epaint::TessellationOptions::default();
    (tessellate_at(1.0, options, rect, shapes).into_iter())
        .map(|(_, mut mesh, alpha)| {
            if alpha < 1.0 {
                for vertex in &mut mesh.vertices {
                    vertex.color = vertex.color.gamma_multiply(alpha);
                }
            }
            mesh
        })
        .collect()
}

/// The meshes of `cuts`, as `tessellate` makes them, at `ppp` pixels for
/// each point.
fn tessellate_at(
    ppp: f32,
    options: egui::epaint::TessellationOptions,
    clip: egui::Rect,
    cuts: Vec<Cut>,
) -> Vec<(egui::Rect, egui::Mesh, f32)> {
    let mut out = Vec::new();
    let mut shapes = Vec::new();
    let push = |out: &mut Vec<_>, shapes: Vec<egui::Shape>, alpha| {
        let mesh = stroke_group::tessellate(shapes, ppp, options, clip);
        if !mesh.is_empty() {
            out.push((clip, mesh, alpha));
        }
    };
    for cut in cuts {
        match cut {
            Cut::Shape(shape) => shapes.push(shape),
            Cut::Group(alpha, group) => {
                if !shapes.is_empty() {
                    push(&mut out, std::mem::take(&mut shapes), 1.0);
                }
                push(&mut out, group, alpha);
            }
        }
    }
    if !shapes.is_empty() {
        push(&mut out, shapes, 1.0);
    }
    out
}

/// Paints the globe into `rect`. A change of the state before this call
/// shows in the same frame.
#[tracing::instrument(name = "globe_ui.paint_canvas", skip_all)]
pub(super) fn paint_canvas(
    ui: &egui::Ui,
    state: &mut AppState,
    rect: egui::Rect,
    background: egui::Color32,
) {
    let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), rect);
    let layer = state.selected_vector();
    let (_, extent) = state.update_extent();
    let globe = &mut state.globe;
    let more = globe.advance(Instant::now());
    let pixels_per_point = ui.ctx().pixels_per_point();
    // The passes of the raster layers and the shapes of the vector layers
    // go to the painter in the draw order.
    let globe_view = globe.world_view == WorldView::Globe;
    let canvas = Canvas {
        background,
        pixels_per_point,
    };
    let doc = &state.doc;
    let pipeline = &mut state.pipeline;
    (pipeline.scatter_cache_mut()).retain(|id| doc.layer(id).is_some());
    (pipeline.lod_mut()).retain(|id| doc.layer(id).is_some());
    globe.set_raster_masks(raster_masks(doc, globe));
    globe.set_marker_masks(marker_masks(doc));
    // A large vector layer draws from tiles.
    pipeline.vtiles_mut().begin();
    for layer in doc.project.drawn_layers() {
        if matches!(layer.kind, vale_store::LayerKind::Vector(_)) {
            pipeline.show_tiles(doc, layer.id, pixels_per_point);
        }
    }
    globe.set_vector_tiles(pipeline.vtiles().shown());
    globe.plan_vector_tiles(pipeline.vtiles_mut(), pixels_per_point, false);
    if pipeline.vtiles().loading() {
        ui.ctx().request_repaint();
    }
    let format = globe.format;
    match globe.paint(canvas) {
        Some(paints) => {
            for paint in paints {
                match paint {
                    Paint::Callback(callback) => {
                        painter.add(egui_wgpu::Callback::new_paint_callback(rect, callback));
                    }
                    Paint::Vector(id) if globe_view => {
                        vector_layer(&painter, format, rect, doc, &globe.view, id, pipeline);
                    }
                    Paint::Vector(id) => {
                        let flat = &globe.flat;
                        flat_vector_layer(&painter, format, rect, doc, flat, id, pipeline);
                    }
                    Paint::Masked(id, mut pass) => {
                        if pass.markers() {
                            let (view, flat) = (&globe.view, &globe.flat);
                            let radius_m = doc.project.world.radius_km * 1000.0;
                            let holes = if globe_view {
                                let scale = scale_denominator(radius_m / view.radius(rect));
                                marker_holes(doc, id, scale, pipeline, |d| view.project(rect, d))
                            } else {
                                let scale = scale_denominator(radius_m / flat.scale(rect));
                                marker_holes(doc, id, scale, pipeline, |d| flat.project(rect, d))
                            };
                            let holes = tessellate(ui.ctx(), painter.clip_rect(), holes);
                            pass.set_holes(pixels_per_point, holes);
                        }
                        // The cut shapes go at the place of the masked
                        // paints in the draw order of the layer.
                        let mut shapes = Vec::new();
                        let cut = Some(&mut shapes);
                        let (view, flat) = (&globe.view, &globe.flat);
                        let slot = if globe_view {
                            vector_layer_cut(
                                &painter, format, cut, None, rect, doc, view, id, pipeline,
                            )
                        } else {
                            flat_vector_layer_cut(
                                &painter, format, cut, rect, doc, flat, id, pipeline,
                            )
                        };
                        let meshes = tessellate(ui.ctx(), painter.clip_rect(), shapes);
                        let callback = pass.callback(pixels_per_point, meshes);
                        let callback = egui_wgpu::Callback::new_paint_callback(rect, callback);
                        match slot {
                            Some(slot) => painter.set(slot, callback),
                            None => {
                                painter.add(callback);
                            }
                        }
                    }
                }
            }
        }
        None => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "The globe needs the wgpu renderer.",
                egui::FontId::default(),
                egui::Color32::GRAY,
            );
        }
    }
    // The pen draws the center line of an ocean ridge or a trench, and a
    // river of a basin, so they have no brush circle.
    let river = globe.brush.mode == Mode::Basin && globe.brush.area_paint == AreaPaint::River;
    let line = river || matches!(globe.brush.mode, Mode::OceanRidge | Mode::Trench);
    let circle = globe.brushing() && !line;
    if let Some(pos) = globe.input.pos.filter(|_| circle) {
        let globe_radius = globe.radius();
        let radius = globe.brush.radius(globe_radius);
        let stroke = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(170));
        // Ground below the floor or above the ceiling does not change.
        let lock = egui::Stroke::new(2.0, crate::ui::pad::theme::WARN);
        let locked = |at: egui::Pos2| globe.unproject(at).is_some_and(|dir| globe.locked(dir));
        let faint = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(70));
        // An irregular uplift raises only the ground in its outline. Its
        // erosion works in the full circle, which is faint.
        let outline = globe.uplift_outline(pos);
        let (stroke, lock) = match &outline {
            Some(lines) => {
                for line in lines {
                    paint_ring(&painter, line, false, locked, stroke, lock);
                }
                (faint, faint)
            }
            None => (stroke, lock),
        };
        match globe.world_view {
            WorldView::Globe => {
                let r = (radius * globe_radius) as f32;
                let ring: Vec<egui::Pos2> = (0..RING_POINTS)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / RING_POINTS as f32;
                        pos + r * egui::vec2(a.cos(), a.sin())
                    })
                    .collect();
                paint_ring(&painter, &ring, true, locked, stroke, lock);
                // The ground of an island chain changes past the islands.
                if globe.brush.mode == Mode::IslandChain {
                    let reach = (ISLANDS_REACH * radius * globe_radius) as f32;
                    painter.circle_stroke(pos, reach, faint);
                }
            }
            // The stamp is round on the sphere, so its outline is not round
            // on the flat map.
            WorldView::Flat => {
                let (flat, center) = (&globe.flat, globe.flat.unproject(rect, pos));
                let lines = center.map(|dir| flat.outline(rect, dir, radius));
                for line in lines.unwrap_or_default() {
                    paint_ring(&painter, &line, false, locked, stroke, lock);
                }
                if globe.brush.mode == Mode::IslandChain {
                    let lines = center.map(|dir| flat.outline(rect, dir, ISLANDS_REACH * radius));
                    for line in lines.unwrap_or_default() {
                        painter.line(line, faint);
                    }
                }
            }
        }
    }
    // The Polygon brush has a radius in points, on the globe and on the flat
    // map. A Subtract stroke shows the circle while the pen is down.
    if let Some(pos) = globe
        .input
        .pos
        .filter(|_| globe.sweeping())
        .filter(|_| globe.line_preview().is_none() || globe.erase_stroke().is_some())
    {
        let stroke = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(170));
        painter.circle_stroke(pos, globe.line.brush_size, stroke);
    }
    if let Some(preview) = globe.area_preview() {
        area_preview(&painter, &preview);
    }
    if let Some(axis) = globe.trench_axis() {
        // The line and the teeth are one path, so one shade goes around
        // both. The fill of a tooth ends at the inner edge of the line, so
        // the white does not overlap itself.
        let shade = egui::Stroke::new(3.5, egui::Color32::from_black_alpha(90));
        let white = egui::Color32::from_white_alpha(220);
        painter.line(axis.outline.clone(), shade);
        painter.line(axis.outline, egui::Stroke::new(1.5, white));
        for tooth in axis.teeth {
            let fill = tooth_fill(tooth, 0.75);
            painter.add(egui::Shape::convex_polygon(
                fill.to_vec(),
                white,
                egui::Stroke::NONE,
            ));
        }
    } else if let Some(axis) = globe.ridge_preview().filter(|a| a.len() > 1) {
        let shade = egui::Stroke::new(3.5, egui::Color32::from_black_alpha(90));
        let line = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(220));
        painter.line(axis.clone(), shade);
        painter.line(axis, line);
    }
    for zone in globe.fracture_preview().into_iter().filter(|z| z.len() > 1) {
        let shade = egui::Stroke::new(3.5, egui::Color32::from_black_alpha(90));
        let line = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(220));
        painter.line(zone.clone(), shade);
        painter.line(zone, line);
    }
    // The stroke of the layer, or a plain white one.
    let entries = state.doc.frame.entries.iter();
    let style = entries
        .filter(|e| Some(e.layer) == layer)
        .find_map(|e| e.style.stroke());
    let stroke = style.map_or(egui::Stroke::new(2.0, egui::Color32::WHITE), |s| {
        egui::Stroke::new((s.width as f32).max(1.0), color(s.color))
    });
    if let Some(highlight) = globe.snap_highlight() {
        snap_highlight(&painter, rect, globe, &highlight, stroke.width + 4.0);
    }
    if let Some(outline) = &extent {
        extent_overlay(&painter, rect, globe, outline);
    }
    measure_overlay(
        &painter,
        rect,
        globe,
        &state.measure,
        &state.doc.project.world,
    );
    super::section::overlay(&painter, globe);
    if let Some(band) = globe.sweep_preview() {
        sweep_preview(&painter, &band, stroke.color);
    } else if let Some(line) = globe
        .line_preview()
        .filter(|_| globe.erase_stroke().is_none())
    {
        let mut line = line.to_vec();
        let reshape = globe.reshape_preview();
        // The stroke of the polygon tool closes, and a stroke that reshapes
        // stays open.
        if globe.filling() && reshape.is_none() && line.len() > 2 {
            line.push(line[0]);
        }
        // The outline that the stroke reshapes shows in gray.
        let layer = layer.and_then(|id| state.doc.layer(id));
        let feature = layer.and_then(|l| l.features.iter().find(|f| Some(f.uuid()) == reshape));
        if let Some(feature) = feature {
            let outline = egui::Stroke::new(3.0, theme::outline());
            for run in crate::globe::select::shape(globe, &feature.geometry).lines {
                painter.line(run, outline);
            }
        }
        // A cut is not layer data, so it draws as a sketch.
        if globe.splitting() {
            painter.line(
                line.clone(),
                egui::Stroke::new(3.5, egui::Color32::from_black_alpha(90)),
            );
            painter.line(
                line,
                egui::Stroke::new(1.5, egui::Color32::from_white_alpha(220)),
            );
        } else {
            painter.line(line, stroke);
        }
    }
    super::select::paint(&painter, state);
    super::vertex::paint(&painter, state);
    super::region::paint(&painter, state);
    if state.globe.nav.active() || more {
        ui.ctx().request_repaint();
    }
}

/// The outline of the area of an area mode, the band of the stroke, and the
/// rivers of a basin.
/// The number of points of the brush circle on the globe.
const RING_POINTS: usize = 64;

/// Draws a line through points. A part of the line over locked ground has
/// the `lock` stroke.
fn paint_ring(
    painter: &egui::Painter,
    points: &[egui::Pos2],
    closed: bool,
    locked: impl Fn(egui::Pos2) -> bool,
    normal: egui::Stroke,
    lock: egui::Stroke,
) {
    let count = match closed {
        true => points.len(),
        false => points.len().saturating_sub(1),
    };
    let ends = |i: usize| (points[i], points[(i + 1) % points.len()]);
    let mut part: Vec<egui::Pos2> = Vec::new();
    let mut part_locked = false;
    for i in 0..count {
        let (a, b) = ends(i);
        let is_locked = locked(a.lerp(b, 0.5));
        if part.is_empty() || is_locked != part_locked {
            if part.len() > 1 {
                let stroke = if part_locked { lock } else { normal };
                painter.line(std::mem::take(&mut part), stroke);
            }
            part = vec![a];
            part_locked = is_locked;
        }
        part.push(b);
    }
    if part.len() > 1 {
        painter.line(part, if part_locked { lock } else { normal });
    }
}

fn area_preview(painter: &egui::Painter, preview: &crate::globe::AreaPreview) {
    let shade = egui::Stroke::new(3.5, egui::Color32::from_black_alpha(90));
    let line = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(220));
    // An open path cuts off a sharp corner. A closed path in egui does not,
    // and the corner of a thin ring gets a spike across the screen.
    for part in (preview.outline.iter())
        .chain(&preview.rivers)
        .chain(&preview.band)
    {
        painter.line(part.clone(), shade);
        painter.line(part.clone(), line);
    }
}

/// The band of a stroke of the Polygon brush: a disk at each sample, and a
/// wide segment between two samples. The color is opaque, so the overlaps
/// do not get darker.
fn sweep_preview(painter: &egui::Painter, band: &[(egui::Pos2, f32)], color: egui::Color32) {
    let color = color.to_opaque();
    for w in band.windows(2) {
        let ((a, ra), (b, rb)) = (w[0], w[1]);
        painter.line_segment([a, b], egui::Stroke::new(ra + rb, color));
    }
    for &(p, r) in band {
        painter.circle_filled(p, r, color);
    }
}

/// The fill of a tooth of the axis of a trench, for a white stroke `half`
/// points on each side of its outline. `tooth` holds the start and the end
/// of the base and the tip. The two sides move `half` points in, so the fill
/// meets the inner edge of the stroke, and the base moves `half` points out,
/// so the fill covers the line under the tooth.
fn tooth_fill(tooth: [egui::Pos2; 3], half: f32) -> [egui::Pos2; 3] {
    let [start, end, tip] = tooth;
    let middle = start.lerp(end, 0.5);
    // A line through `p` toward `q`, moved `by` points toward `toward`.
    let moved = |p: egui::Pos2, q: egui::Pos2, toward: egui::Pos2, by: f32| {
        let u = (q - p).normalized();
        let mut w = egui::vec2(-u.y, u.x);
        if w.dot(toward - p) < 0.0 {
            w = -w;
        }
        (p + w * by, u)
    };
    let meet = |(p, u): (egui::Pos2, egui::Vec2), (q, v): (egui::Pos2, egui::Vec2)| {
        let det = u.x * v.y - u.y * v.x;
        if det.abs() < 1e-6 {
            return p;
        }
        let t = ((q - p).x * v.y - (q - p).y * v.x) / det;
        p + u * t
    };
    let left = moved(start, tip, end, half);
    let right = moved(end, tip, start, half);
    let base = moved(start, end, middle + (middle - tip), half);
    [meet(base, left), meet(base, right), meet(left, right)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use vale_style::{Color, Stroke};

    const FORMAT: Option<egui_wgpu::wgpu::TextureFormat> =
        Some(egui_wgpu::wgpu::TextureFormat::Rgba8Unorm);

    /// The shapes that `vector_layer` gives for a line layer with `stroke`.
    fn line_shapes(
        stroke: Stroke,
        format: Option<egui_wgpu::wgpu::TextureFormat>,
    ) -> Vec<egui::Shape> {
        let text = r#"{"type":"MultiLineString","coordinates":[[[-30,0],[0,0],[0,30]],[[10,-10],[30,-10]]]}"#;
        layer_shapes(text, format, |style| {
            style.set_fill(None);
            style.set_stroke(Some(stroke));
        })
    }

    /// The shapes that `vector_layer` gives for the GeoJSON `text` with the
    /// style that `set` makes.
    fn layer_shapes(
        text: &str,
        format: Option<egui_wgpu::wgpu::TextureFormat>,
        set: impl FnOnce(&mut vale_style::LayerStyle),
    ) -> Vec<egui::Shape> {
        let mut doc = Document::empty();
        let id = doc.add_imported(vale_import::geojson::read_str("shapes", text).unwrap())[0];
        set(&mut doc.entry_mut(id).unwrap().style);
        let view = GlobeView::centered(0.0, 0.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        let mut pipeline = Pipeline::new();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::background());
            vector_layer(&painter, format, rect, &doc, &view, id, &mut pipeline);
        });
        output.textures_delta.clear();
        output.shapes.into_iter().map(|s| s.shape).collect()
    }

    #[test]
    fn a_translucent_stroke_goes_to_one_group_and_an_opaque_stroke_goes_directly() {
        let format = FORMAT;
        let translucent = Stroke::solid(Color::rgba(0, 0, 255, 128), 6.0);
        let shapes = line_shapes(translucent, format);
        // Both lines share the paint, so they share one group.
        assert_eq!(shapes.len(), 1);
        assert_eq!(callbacks(&shapes), 1);
        let opaque = Stroke::solid(Color::rgb(0, 0, 255), 6.0);
        let shapes = line_shapes(opaque, format);
        assert_eq!(shapes.len(), 2);
        assert_eq!(callbacks(&shapes), 0);
        // Without wgpu, the translucent lines go to the painter with the
        // alpha in their color.
        let shapes = line_shapes(translucent, None);
        assert_eq!(callbacks(&shapes), 0);
        assert!(shapes.iter().all(|s| matches!(
            s,
            egui::Shape::Path(p) if matches!(
                p.stroke.color,
                egui::epaint::ColorMode::Solid(c) if c.a() == 128
            )
        )));
    }

    /// Three squares in a row, each one a feature.
    const SQUARES: &str = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[-30,-5],[-20,-5],[-20,5],[-30,5],[-30,-5]]]}},
        {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[-5,-5],[5,-5],[5,5],[-5,5],[-5,-5]]]}},
        {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[20,-5],[30,-5],[30,5],[20,5],[20,-5]]]}}
    ]}"#;

    fn callbacks(shapes: &[egui::Shape]) -> usize {
        shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Callback(_)))
            .count()
    }

    #[test]
    fn the_translucent_strokes_of_a_polygon_layer_go_to_one_group_after_the_fills() {
        let shapes = layer_shapes(SQUARES, FORMAT, |style| {
            style.set_fill(Some(Color::rgb(255, 0, 0)));
            style.set_stroke(Some(Stroke::solid(Color::rgba(0, 0, 255, 128), 4.0)));
        });
        assert_eq!(shapes.len(), 4, "{shapes:?}");
        assert!(
            shapes[..3]
                .iter()
                .all(|s| matches!(s, egui::Shape::Mesh(_)))
        );
        assert!(matches!(shapes[3], egui::Shape::Callback(_)));
    }

    #[test]
    fn the_globe_draws_the_fills_of_a_layer_before_its_strokes() {
        let shapes = layer_shapes(SQUARES, FORMAT, |style| {
            style.set_fill(Some(Color::rgb(255, 0, 0)));
            style.set_stroke(Some(Stroke::solid(Color::rgb(0, 0, 255), 4.0)));
        });
        let kinds: Vec<_> = shapes
            .iter()
            .map(|s| match s {
                egui::Shape::Mesh(_) => "fill",
                egui::Shape::Path(_) => "stroke",
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            ["fill", "fill", "fill", "stroke", "stroke", "stroke"]
        );
    }

    #[test]
    fn the_translucent_hatches_and_strokes_of_markers_go_to_one_group_each() {
        use vale_style::expr::Property;
        use vale_style::{Hatch, MarkerShape, Rule, StrokeSymbolizer, Style, Symbolizer};
        let text = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[-20,0]}},
            {"type":"Feature","properties":{},"geometry":{"type":"MultiPoint","coordinates":[[0,0],[20,0]]}}
        ]}"#;
        let marker = |fill, stroke| {
            layer_shapes(text, FORMAT, |style| {
                style.style = Style {
                    rules: vec![Rule::new(
                        "markers",
                        vec![Symbolizer::Marker {
                            radius: Property::constant(10.0),
                            shape: MarkerShape::Square,
                            fill: Some(Property::constant(fill)),
                            hatch: Some(Hatch {
                                cross: true,
                                angle: 45.0,
                                spacing: 3.0,
                                line_width: 1.0,
                            }),
                            stroke: Some(StrokeSymbolizer::constant(Stroke::solid(stroke, 2.0))),
                        }],
                    )],
                    mask: None,
                };
            })
        };
        let translucent = marker(Color::rgba(255, 0, 0, 128), Color::rgba(0, 0, 255, 128));
        assert_eq!(translucent.len(), 2, "{translucent:?}");
        assert_eq!(callbacks(&translucent), 2);
        // Opaque markers draw all hatch lines, then the three strokes.
        let opaque = marker(Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
        assert_eq!(callbacks(&opaque), 0);
        let strokes = opaque
            .iter()
            .rposition(|s| !matches!(s, egui::Shape::Path(p) if p.closed))
            .unwrap();
        assert_eq!(opaque.len() - strokes - 1, 3);
        assert!(
            opaque[..=strokes]
                .iter()
                .all(|s| matches!(s, egui::Shape::LineSegment { .. }))
        );
    }
}
