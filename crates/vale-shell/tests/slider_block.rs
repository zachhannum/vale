//! The stacked slider of the pad layout, with its mark.

use std::ops::RangeInclusive;

use eframe::egui::{self, Pos2, Rect, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_shell::pad::metrics::TOUCH;
use vale_shell::pad::number::{self, Scale, SliderResponse};
use vale_shell::pad::widgets::Controls;

struct State {
    value: f64,
    range: RangeInclusive<f64>,
    scale: Scale,
    mark: Option<f64>,
    controls: Controls,
    /// Each response of the slider that was not empty.
    events: Vec<SliderResponse>,
}

fn block(
    value: f64,
    range: RangeInclusive<f64>,
    scale: Scale,
    mark: Option<f64>,
) -> Harness<'static, State> {
    let state = State {
        value,
        range,
        scale,
        mark,
        controls: Controls::new(),
        events: Vec::new(),
    };
    Harness::builder()
        .with_size(vec2(400.0, 300.0))
        .build_ui_state(
            |ui, state: &mut State| {
                state.controls.clear();
                let text = format!("{:.2}", state.value);
                let resp = number::slider_block(
                    ui,
                    &mut state.controls,
                    "Distance",
                    &mut state.value,
                    state.range.clone(),
                    state.scale,
                    &text,
                    state.mark,
                );
                if resp != SliderResponse::default() {
                    state.events.push(resp);
                }
            },
            state,
        )
}

fn control(h: &Harness<State>, name: &str) -> Option<Rect> {
    let controls = &h.state().controls;
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

/// The fraction of the center of the mark control along the slider.
fn mark_fraction(h: &Harness<State>) -> f32 {
    let body = control(h, "Distance").unwrap();
    let mark = control(h, &number::mark_name("Distance")).unwrap();
    assert!(mark.width() >= TOUCH && mark.height() >= TOUCH, "{mark:?}");
    assert!(body.y_range().contains(mark.center().y), "{mark:?}");
    // The knob stops half the thickness of the track in from each end.
    let inset = number::BLOCK_TRACK / 2.0;
    (mark.center().x - body.left() - inset) / (body.width() - 2.0 * inset)
}

#[test]
fn the_mark_sits_at_its_value_on_a_linear_track() {
    let mut h = block(0.2, 0.0..=2.0, Scale::Linear, Some(1.5));
    h.run();
    let at = mark_fraction(&h);
    assert!((at - 0.75).abs() < 0.005, "{at}");
}

#[test]
fn the_mark_sits_at_its_value_on_a_log_track() {
    let mut h = block(1.0, 0.1..=10.0, Scale::Log, Some(3.1622777));
    h.run();
    let at = mark_fraction(&h);
    assert!((at - 0.75).abs() < 0.005, "{at}");
}

#[test]
fn a_slider_without_a_mark_has_no_mark_control() {
    let mut h = block(0.2, 0.0..=2.0, Scale::Linear, None);
    h.run();
    assert!(control(&h, "Distance").is_some());
    assert!(control(&h, &number::mark_name("Distance")).is_none());
}

#[test]
fn the_slider_is_a_touch_control() {
    let mut h = block(0.2, 0.0..=2.0, Scale::Linear, None);
    h.run();
    let rect = control(&h, "Distance").unwrap();
    assert!(rect.width() >= TOUCH && rect.height() >= TOUCH, "{rect:?}");
}

fn pointer(h: &mut Harness<State>, pos: Pos2, pressed: Option<bool>) {
    h.event(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
}

#[test]
fn a_drag_reports_its_start_and_its_end() {
    let mut h = block(1.0, 0.1..=10.0, Scale::Log, Some(1.0));
    h.run();
    let from = h.get_by_label("Distance").rect().center();
    pointer(&mut h, from, Some(true));
    for i in 1..=5 {
        pointer(&mut h, from + vec2(8.0 * i as f32, 0.0), None);
    }
    pointer(&mut h, from + vec2(40.0, 0.0), Some(false));
    h.run();
    let state = h.state();
    assert!(state.value > 1.0 && state.value <= 10.0, "{}", state.value);
    let started = state.events.iter().position(|e| e.started).unwrap();
    let changed = state.events.iter().position(|e| e.changed).unwrap();
    let released = state.events.iter().position(|e| e.released).unwrap();
    assert!(
        started <= changed && changed <= released,
        "{:?}",
        state.events
    );
    assert_eq!(state.events.iter().filter(|e| e.started).count(), 1);
    assert_eq!(state.events.iter().filter(|e| e.released).count(), 1);
}
