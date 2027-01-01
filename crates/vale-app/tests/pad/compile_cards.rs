//! The cards of the shaders that compile, and the press on a brush that is
//! not ready.

use std::time::{Duration, Instant};

use vale_app::globe::gpu::CompileState;
use vale_app::ui::Workspace;
use vale_app::ui::panels::{
    BRUSH_FAILED, COMPILING_BRUSH, COMPILING_GLOBE, GLOBE_FAILED, ROCK_FULL,
};

use crate::*;

/// A compile that started `ms` milliseconds ago.
fn compiling(ms: u64) -> Option<CompileState> {
    Some(CompileState::Compiling {
        since: Instant::now() - Duration::from_millis(ms),
    })
}

fn set_view(h: &Pad, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_view_state_for_test(state);
}

fn set_brush(h: &Pad, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_brush_state_for_test(state);
}

/// A layout whose brush takes strokes, with no renderer. A stroke that
/// starts does not end, so `busy` tells that one started.
fn brush_pad(size: (f32, f32)) -> Pad {
    let mut h = pad(size);
    let globe = &mut h.state_mut().globe;
    globe.format = Some(eframe::wgpu::TextureFormat::Bgra8Unorm);
    globe.glass = false;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Raise;
    globe.view = GlobeView::centered(0.0, 0.0);
    h.run_steps(3);
    assert!(!h.state().globe.busy());
    h
}

fn card(h: &Pad, text: &str) -> Option<Rect> {
    h.query_by_label(text).map(|node| node.rect())
}

fn spinners(h: &Pad) -> usize {
    use egui::accesskit::Role;
    h.query_all_by_role(Role::ProgressIndicator).count()
}

#[derive(Clone, Copy, Debug)]
enum By {
    Mouse,
    Finger,
    Pen,
}

/// One event of a stroke with this device at `pos`.
fn point(h: &mut Pad, by: By, phase: egui::TouchPhase, pos: Pos2) {
    match by {
        By::Finger => touch(h, phase, pos, None),
        By::Pen => touch(h, phase, pos, Some(0.5)),
        By::Mouse => {
            h.event(egui::Event::PointerMoved(pos));
            if phase != egui::TouchPhase::Move {
                h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: phase == egui::TouchPhase::Start,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
    }
    h.step();
}

fn moves(h: &mut Pad, by: By, x: std::ops::Range<i32>) {
    let c = h.state().globe.rect.center();
    for x in x {
        point(
            h,
            by,
            egui::TouchPhase::Move,
            c + vec2(12.0 * x as f32, 0.0),
        );
    }
}

#[test]
fn a_press_on_a_brush_that_is_not_ready_never_paints_and_the_next_press_does() {
    use egui::TouchPhase::{End, Start};
    let failed = Some(CompileState::Failed);
    for by in [By::Mouse, By::Finger, By::Pen] {
        for waits in [compiling(0), failed] {
            for view in [false, true] {
                let mut h = brush_pad(BOARDS[0]);
                h.state_mut().tools.finger_paints = Some(true);
                match view {
                    false => set_brush(&h, waits),
                    true => set_view(&h, waits),
                }
                let c = h.state().globe.rect.center();
                let what = format!("{by:?} {waits:?} view {view}");
                point(&mut h, by, Start, c);
                moves(&mut h, by, 0..4);
                assert!(!h.state().globe.busy(), "{what}");
                // The shaders are ready while the press is down.
                set_brush(&h, Some(CompileState::Ready));
                set_view(&h, Some(CompileState::Ready));
                moves(&mut h, by, 4..8);
                assert!(!h.state().globe.busy(), "{what}");
                point(&mut h, by, End, c);
                h.run_steps(2);
                assert!(!h.state().globe.busy(), "{what}");

                point(&mut h, by, Start, c);
                moves(&mut h, by, 0..4);
                assert!(h.state().globe.busy(), "{what}: the next press");
            }
        }
    }
}

#[test]
fn two_fingers_turn_and_zoom_the_globe_while_a_brush_compiles() {
    let mut h = brush_pad(BOARDS[0]);
    h.state_mut().tools.finger_paints = Some(true);
    set_brush(&h, compiling(1000));
    let c = h.state().globe.rect.center();
    let zoom = h.state().globe.view.zoom;
    let before = h.state().globe.view.unproject(h.state().globe.rect, c);
    pinch(&mut h, 0);
    assert!(h.state().globe.view.zoom > zoom * 1.5);
    // One finger presses on the brush first.
    finger(&mut h, 1, egui::TouchPhase::Start, c);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::Move, c + vec2(30.0, 0.0));
    h.step();
    assert!(card(&h, COMPILING_BRUSH).is_some());
    finger(&mut h, 2, egui::TouchPhase::Start, c + vec2(130.0, 0.0));
    h.step();
    for i in 1..=6 {
        let by = vec2(30.0, 15.0 * i as f32);
        finger(&mut h, 1, egui::TouchPhase::Move, c + by);
        finger(&mut h, 2, egui::TouchPhase::Move, c + by + vec2(100.0, 0.0));
        h.step();
    }
    let after = h.state().globe.view.unproject(h.state().globe.rect, c);
    let turn = vale_app::globe::math::angle(before.unwrap(), after.unwrap());
    assert!(turn.to_degrees() > 3.0, "{turn}");
    assert!(!h.state().globe.busy());
}

#[test]
fn the_globe_card_has_a_spinner_and_shows_after_the_wait_in_the_middle_of_the_globe() {
    for size in BOARDS.into_iter().chain([(393.0, 852.0)]) {
        let mut h = brush_pad(size);
        set_view(&h, compiling(0));
        h.run_steps(2);
        assert!(card(&h, COMPILING_GLOBE).is_none(), "{size:?}: too early");
        set_view(&h, compiling(600));
        for view in WORLD_VIEWS {
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let text = card(&h, COMPILING_GLOBE).expect("the card");
            assert_eq!(spinners(&h), 1, "{size:?}");
            let c = h.state().globe.rect.center();
            assert!((text.center().x - c.x).abs() < 20.0, "{size:?} {text:?}");
            assert!((text.center().y - c.y).abs() < 20.0, "{size:?} {text:?}");
        }
        set_view(&h, Some(CompileState::Ready));
        h.run_steps(2);
        assert!(card(&h, COMPILING_GLOBE).is_none());
    }
}

#[test]
fn the_wait_for_the_globe_card_asks_for_a_frame_at_its_end() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(10);
    let delay = |h: &Pad| {
        let output = &h.output().viewport_output;
        output[&egui::ViewportId::ROOT].repaint_delay
    };
    set_brush(&h, compiling(1000));
    h.step();
    assert!(
        delay(&h) > Duration::from_secs(1),
        "a brush with no press: {:?}",
        delay(&h)
    );
    set_view(&h, compiling(0));
    h.step();
    let wait = delay(&h);
    assert!(
        !wait.is_zero() && wait <= Duration::from_millis(500),
        "{wait:?}"
    );
}

#[test]
fn the_globe_card_is_not_in_the_atlas_and_not_in_the_worlds_browser() {
    let mut h = brush_pad(BOARDS[0]);
    set_view(&h, compiling(1000));
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(3);
    assert!(card(&h, COMPILING_GLOBE).is_none());
    h.state_mut().workspace = Workspace::Globe;
    h.run_steps(3);
    assert!(card(&h, COMPILING_GLOBE).is_some());
    h.state_mut().screen = vale_app::ui::Screen::Browser;
    h.run_steps(3);
    assert!(card(&h, COMPILING_GLOBE).is_none());
}

/// A press and a small drag on the canvas, away from the cards.
fn try_to_paint(h: &mut Pad) {
    let at = h.state().globe.rect.center() - vec2(0.0, 150.0);
    drag(h, at, at + vec2(30.0, 0.0), Some(0.5));
}

#[test]
fn the_brush_card_shows_after_a_press_until_the_brush_is_ready_or_changes() {
    let mut h = brush_pad(BOARDS[0]);
    set_brush(&h, compiling(1000));
    h.run_steps(3);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "no press");
    assert_eq!(spinners(&h), 0);

    try_to_paint(&mut h);
    assert!(card(&h, COMPILING_BRUSH).is_some());
    assert_eq!(spinners(&h), 1);
    set_brush(&h, Some(CompileState::Ready));
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "ready");

    set_brush(&h, compiling(0));
    try_to_paint(&mut h);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "too early");
    set_brush(&h, compiling(1000));
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_some());

    h.state_mut().globe.brush.mode = Mode::Smooth;
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "another mode");
    h.state_mut().globe.brush.mode = Mode::Raise;
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "no press again");

    try_to_paint(&mut h);
    assert!(card(&h, COMPILING_BRUSH).is_some());
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    assert!(card(&h, COMPILING_BRUSH).is_none(), "another tool");
}

#[test]
fn a_failed_compile_shows_an_error_with_no_progress() {
    let mut h = brush_pad(BOARDS[0]);
    set_brush(&h, compiling(1000));
    try_to_paint(&mut h);
    assert!(card(&h, COMPILING_BRUSH).is_some());
    set_brush(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(card(&h, BRUSH_FAILED).is_some());
    assert!(card(&h, COMPILING_BRUSH).is_none());
    assert_eq!(spinners(&h), 0);

    // The card of the globe comes first.
    set_view(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(card(&h, GLOBE_FAILED).is_some());
    assert!(card(&h, BRUSH_FAILED).is_none());
    assert_eq!(spinners(&h), 0);
}

/// Rock with a full list of types, where the first tile has a cell of each
/// type.
fn full_rock(face_size: usize) -> vale_terrain::RockMap {
    use std::io::Write;
    const CELLS: usize = 256 * 256;
    let types = (1..=u8::MAX).map(|k| (k, f64::from(k) / 1000.0 + 0.0005));
    let mut rock =
        vale_terrain::RockMap::with_types(face_size, 1, types.collect()).expect("valid types");
    let mut blob = vec![2, 1];
    blob.extend(255u32.to_le_bytes());
    let mut deflate = flate2::write::DeflateEncoder::new(blob, flate2::Compression::fast());
    let mut data = vec![0; CELLS];
    data[..255].fill(1);
    data.extend(1..=u8::MAX);
    data.extend([100; 255]);
    data.extend([0; 255]);
    deflate.write_all(&data).unwrap();
    assert!(rock.load_tile((0, 0, 0), Some(deflate.finish().unwrap().into())));
    rock
}

#[test]
fn a_full_list_of_rock_types_starts_no_stroke_and_shows_an_error() {
    for mode in [Mode::Folds, Mode::Uplift, Mode::Range] {
        full_list_refuses(mode);
    }
}

fn full_list_refuses(mode: Mode) {
    let mut h = brush_pad(BOARDS[0]);
    let globe = &mut h.state_mut().globe;
    globe.brush.mode = mode;
    let rock = full_rock(globe.map.face_size());
    globe.map.load_rock(Some(rock.clone()));
    h.run_steps(2);
    try_to_paint(&mut h);
    assert!(card(&h, ROCK_FULL).is_some());
    assert_eq!(spinners(&h), 0);
    assert!(!h.state().globe.busy());
    assert!(h.state().globe.map.rock() == Some(&rock));

    // Another mode does not lay the set.
    h.state_mut().globe.brush.mode = Mode::Raise;
    h.run_steps(2);
    assert!(card(&h, ROCK_FULL).is_none());
    try_to_paint(&mut h);
    assert!(card(&h, ROCK_FULL).is_none() && h.state().globe.busy());
}

#[test]
fn a_touch_on_the_globe_card_does_not_reach_the_globe() {
    let mut h = brush_pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Pan;
    set_view(&h, compiling(1000));
    h.run_steps(3);
    let on_card = card(&h, COMPILING_GLOBE).unwrap().center();
    let place = |h: &Pad| {
        h.state()
            .globe
            .view
            .unproject(h.state().globe.rect, on_card)
    };
    let before = place(&h);
    drag(&mut h, on_card, on_card + vec2(120.0, 0.0), None);
    assert_eq!(place(&h), before);
    let beside = on_card - vec2(0.0, 150.0);
    drag(&mut h, beside, beside + vec2(120.0, 0.0), None);
    assert_ne!(place(&h), before);
}

/// Saves the pictures of the two cards of the iPad layout.
#[test]
#[ignore = "gpu"]
fn manual_compile_cards_on_an_ipad() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad_at(BOARDS[0], 2.0);
    h.state_mut().globe.tool = Tool::Brush;
    set_brush(&h, compiling(1000));
    try_to_paint(&mut h);
    h.run_steps(10);
    h.remove_cursor();
    screenshot::save(&mut h, "pad-compile-brush");
    set_view(&h, compiling(1000));
    h.run_steps(10);
    screenshot::save(&mut h, "pad-compile-globe");
}
