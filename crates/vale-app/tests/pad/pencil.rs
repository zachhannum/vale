//! A Pencil tap and a Pencil drag while a palm rests on the screen.

use crate::*;
use vale_app::pen::pointer::TouchPointer;

/// Gives `events` to `pointer`, as the iOS app does, and runs one frame.
fn send(h: &mut Pad, queue: &PenQueue, pointer: &mut TouchPointer, mut events: Vec<egui::Event>) {
    pointer.rewrite(&mut events, egui::Modifiers::NONE, |id| queue.is_pen(id));
    h.input_mut().events.extend(events);
    h.step();
}

fn pointer_button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn touch_event(id: u64, phase: egui::TouchPhase, pos: Pos2, force: Option<f32>) -> egui::Event {
    egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force,
    }
}

/// A palm on the globe comes down or goes up. It is the first touch, so
/// egui-winit gives it the pointer.
fn palm(h: &mut Pad, queue: &PenQueue, pointer: &mut TouchPointer, down: bool) {
    let at = h.state().globe.rect.center() + vec2(0.0, 200.0);
    let events = if down {
        vec![
            touch_event(2, egui::TouchPhase::Start, at, None),
            egui::Event::PointerMoved(at),
            pointer_button(at, true),
        ]
    } else {
        vec![
            touch_event(2, egui::TouchPhase::End, at, None),
            pointer_button(at, false),
            egui::Event::PointerGone,
        ]
    };
    send(h, queue, pointer, events);
}

/// A pencil tap on control `name`, with a small movement and a low force.
fn pencil_tap(h: &mut Pad, queue: &PenQueue, pointer: &mut TouchPointer, name: &str, palm: bool) {
    let at = control(h, name)
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    let path: Vec<Pos2> = (0..4)
        .map(|step| at + vec2(step as f32, 0.5 * step as f32))
        .collect();
    pencil_stroke(h, queue, pointer, &path, 0.02, palm);
}

/// A pencil stroke along `path`, one point in each frame, in the events of
/// egui-winit and the pen queue. With `palm`, a palm holds the pointer of
/// egui-winit, and egui-winit gives the pen no pointer events.
fn pencil_stroke(
    h: &mut Pad,
    queue: &PenQueue,
    pointer: &mut TouchPointer,
    path: &[Pos2],
    force: f32,
    palm: bool,
) {
    use egui::TouchPhase::{End, Move, Start};
    let sample = |phase, pos: Pos2| PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force,
        altitude: Some(1.0),
        azimuth: Some(2.0),
        height: None,
        time: 0.0,
        touch: 1,
    };
    let with = |touch: egui::Event, events: Vec<egui::Event>| {
        let mut all = vec![touch];
        if !palm {
            all.extend(events);
        }
        all
    };
    let (first, last) = (path[0], path[path.len() - 1]);
    queue.push([sample(PenPhase::Down, first)]);
    let start = touch_event(1, Start, first, Some(force));
    let events = with(
        start,
        vec![
            egui::Event::PointerMoved(first),
            pointer_button(first, true),
        ],
    );
    send(h, queue, pointer, events);
    for &pos in &path[1..] {
        queue.push([sample(PenPhase::Move, pos)]);
        let moved = touch_event(1, Move, pos, Some(force));
        send(
            h,
            queue,
            pointer,
            with(moved, vec![egui::Event::PointerMoved(pos)]),
        );
    }
    queue.push([sample(PenPhase::Up, last)]);
    let end = touch_event(1, End, last, Some(force));
    let events = with(
        end,
        vec![pointer_button(last, false), egui::Event::PointerGone],
    );
    send(h, queue, pointer, events);
    queue.end(1);
    h.run_steps(3);
}

#[test]
fn one_pencil_tap_with_a_small_movement_and_a_low_force_activates_a_button() {
    for with_palm in [false, true] {
        // The frame time of an iPad.
        let mut h = Harness::builder()
            .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
            .with_pixels_per_point(1.0)
            .with_step_dt(1.0 / 120.0)
            .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
        let queue = PenQueue::default();
        h.state_mut().globe.pen.queue = Some(queue.clone());
        h.run_steps(3);
        let mut pointer = TouchPointer::default();
        if with_palm {
            palm(&mut h, &queue, &mut pointer, true);
        }
        pencil_tap(&mut h, &queue, &mut pointer, PANELS, with_palm);
        assert!(h.state().pad.panels_menu, "palm: {with_palm}");
        pencil_tap(&mut h, &queue, &mut pointer, "Brush", with_palm);
        assert!(h.state().pad.is_open(Panel::Brush), "palm: {with_palm}");
        if with_palm {
            palm(&mut h, &queue, &mut pointer, false);
        }
    }
}

#[test]
fn a_pencil_drag_draws_on_the_globe_while_a_palm_rests_on_it() {
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.run_steps(2);
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    let path: Vec<Pos2> = (0..=6)
        .map(|i| (c - vec2(60.0, 0.0)).lerp(c + vec2(60.0, 40.0), i as f32 / 6.0))
        .collect();
    let mut pointer = TouchPointer::default();
    palm(&mut h, &queue, &mut pointer, true);
    pencil_stroke(&mut h, &queue, &mut pointer, &path, 0.5, true);
    palm(&mut h, &queue, &mut pointer, false);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);
}
