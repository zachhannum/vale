//! The cards of the shaders that compile, in the desktop layout.

use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, vec2};
use egui_kittest::kittest::Queryable;
use vale_app::globe::Tool;
use vale_app::globe::gpu::CompileState;
use vale_app::ui::panels::{BRUSH_FAILED, COMPILING_BRUSH, COMPILING_GLOBE, GLOBE_FAILED};
use vale_app::ui::{Screen, Workspace};
use vale_shell::pad::theme;
use vale_terrain::Mode;

use crate::{Desk, WINDOW, desk, state};

/// A compile that started `ms` milliseconds ago.
fn compiling(ms: u64) -> Option<CompileState> {
    Some(CompileState::Compiling {
        share: 0.6,
        since: Instant::now() - Duration::from_millis(ms),
    })
}

fn set_view(h: &Desk, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_view_state_for_test(state);
}

fn set_brush(h: &Desk, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_brush_state_for_test(state);
}

fn card(h: &Desk, text: &str) -> Option<Rect> {
    h.query_by_label(text).map(|node| node.rect())
}

/// The fills of the bars of 6 points in the last frame.
fn bars(h: &Desk) -> Vec<Rect> {
    let accent = theme::accent();
    let shapes = h.output().shapes.iter();
    let bars = shapes.filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.fill == accent && r.rect.height() == 6.0 => Some(r.rect),
        _ => None,
    });
    bars.collect()
}

/// Chooses a brush that takes strokes.
fn choose_brush(h: &mut Desk) {
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Raise;
    h.run_steps(3);
}

/// A drag of the mouse on the canvas, away from the cards.
fn try_to_paint(h: &mut Desk) {
    let at = h.state().desk.rects.unwrap().free.center() - vec2(0.0, 150.0);
    h.event(egui::Event::PointerMoved(at));
    for (pressed, pos) in [(true, at), (false, at + vec2(30.0, 0.0))] {
        h.event(egui::Event::PointerMoved(pos));
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
    }
}

#[test]
fn the_globe_card_is_in_the_free_canvas_with_a_bar_and_then_with_an_error() {
    let mut h = desk();
    let before = bars(&h).len();
    set_view(&h, compiling(0));
    h.run_steps(2);
    assert!(card(&h, COMPILING_GLOBE).is_none(), "too early");
    set_view(&h, compiling(600));
    h.run_steps(2);
    let text = card(&h, COMPILING_GLOBE).expect("the card");
    let free = h.state().desk.rects.unwrap().free;
    assert!(free.contains_rect(text));
    let c = h.state().globe.rect.center();
    assert!((text.center().x - c.x).abs() < 1.0, "{text:?} {c:?}");
    assert_eq!(bars(&h).len(), before + 1);

    set_view(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(card(&h, GLOBE_FAILED).is_some());
    assert!(card(&h, COMPILING_GLOBE).is_none());
    assert_eq!(bars(&h).len(), before);

    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(3);
    assert!(card(&h, GLOBE_FAILED).is_none());
    h.state_mut().workspace = Workspace::Globe;
    h.state_mut().screen = Screen::Browser;
    h.run_steps(3);
    assert!(card(&h, GLOBE_FAILED).is_none());
}

#[test]
fn the_brush_card_shows_after_a_press_and_goes_away_when_the_brush_is_ready() {
    let mut h = desk();
    h.state_mut().globe.format = Some(eframe::wgpu::TextureFormat::Bgra8Unorm);
    h.state_mut().globe.glass = false;
    choose_brush(&mut h);
    set_brush(&h, compiling(1000));
    h.run_steps(3);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "no press");
    try_to_paint(&mut h);
    let text = card(&h, COMPILING_BRUSH).expect("the card");
    let view = h.state().desk.rects.unwrap().view_control;
    assert!(text.bottom() < view.top());
    set_brush(&h, Some(CompileState::Ready));
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_none());

    set_brush(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(card(&h, BRUSH_FAILED).is_none(), "no press");
    try_to_paint(&mut h);
    assert!(card(&h, BRUSH_FAILED).is_some());
}

/// Saves the pictures of the two cards of the desktop layout.
#[test]
#[ignore = "gpu"]
fn manual_compile_cards_on_the_desktop() {
    use vale_app::headless;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(WINDOW.0), f64::from(WINDOW.1));
    let mut h = headless::ui_harness(state(), size, 1.0, setup);
    h.set_render_every_step(true);
    choose_brush(&mut h);
    set_brush(&h, compiling(1000));
    try_to_paint(&mut h);
    h.run_steps(10);
    h.remove_cursor();
    crate::screenshot::save(&mut h, "desk-compile-brush");
    set_view(&h, compiling(1000));
    h.run_steps(10);
    crate::screenshot::save(&mut h, "desk-compile-globe");
}
