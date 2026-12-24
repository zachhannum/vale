//! The shaders that compile: the press on a brush that is not ready, and
//! the cards of the plain layout.

use std::time::{Duration, Instant};

use vale_app::globe::gpu::CompileState;
use vale_app::ui::panels::{BRUSH_FAILED, COMPILING_BRUSH, COMPILING_GLOBE, GLOBE_FAILED};

use crate::*;

type Globe = Harness<'static, AppState>;

/// A compile that started one second ago.
fn compiling() -> Option<CompileState> {
    Some(CompileState::Compiling {
        share: 0.6,
        since: Instant::now() - Duration::from_secs(1),
    })
}

fn set_view(h: &Globe, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_view_state_for_test(state);
}

fn set_brush(h: &Globe, state: Option<CompileState>) {
    let link = h.state().globe.link_for_test();
    link.set_brush_state_for_test(state);
}

#[test]
fn the_plain_layout_shows_the_cards_of_the_shaders() {
    let mut h = harness();
    h.state_mut().globe.format = Some(eframe::wgpu::TextureFormat::Bgra8Unorm);
    let shows = |h: &Globe, text: &str| h.query_by_label(text).is_some();
    set_view(&h, compiling());
    h.run_steps(2);
    assert!(shows(&h, COMPILING_GLOBE));
    set_view(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(shows(&h, GLOBE_FAILED) && !shows(&h, COMPILING_GLOBE));
    set_view(&h, None);
    set_brush(&h, compiling());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(!shows(&h, COMPILING_BRUSH));
    mouse_stroke(&mut h);
    h.run_steps(2);
    assert!(shows(&h, COMPILING_BRUSH));
    set_brush(&h, Some(CompileState::Failed));
    h.run_steps(2);
    assert!(shows(&h, BRUSH_FAILED) && !shows(&h, COMPILING_BRUSH));
}

/// The globe draws while the brush compiles. A stroke with the mouse or the
/// pen changes no texel, and the same stroke with a brush that is ready
/// changes the heightmap.
#[test]
#[ignore = "gpu"]
fn the_globe_draws_and_a_stroke_changes_no_texel_while_a_brush_compiles() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    set_view(&h, compiling());
    let (empty, _) = canvas_colors(&mut h);
    set_view(&h, None);
    set_brush(&h, compiling());
    let (globe, corner) = canvas_colors(&mut h);
    assert_ne!(globe, corner, "the globe");
    assert_eq!(empty, corner, "no globe before its shaders");

    let by_mouse: fn(&mut Globe) = |h| {
        mouse_stroke(h);
    };
    let before = all_levels(&h);
    for stroke in [pen_stroke, by_mouse] {
        set_brush(&h, compiling());
        stroke(&mut h);
        h.run_steps(5);
        assert!(all_levels(&h) == before);
        set_brush(&h, None);
        h.run_steps(5);
        assert!(all_levels(&h) == before);
    }
    mouse_stroke(&mut h);
    settle(&mut h);
    assert!(all_levels(&h) != before);
}

/// The colors away from the cards: near the middle of the globe, and in the
/// corner of the canvas.
fn canvas_colors(h: &mut Globe) -> ([u8; 4], [u8; 4]) {
    h.run_steps(3);
    let image = canvas_image(h);
    let (w, height) = image.dimensions();
    let globe = image.get_pixel(w / 2, height / 4).0;
    (globe, image.get_pixel(2, 2).0)
}
