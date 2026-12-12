//! The frame of the desktop layout: the canvas fills the window, and the
//! window shows only the information that you need.

use egui_kittest::kittest::Queryable;

use crate::{WINDOW, desk, painted_texts};

#[test]
fn the_canvas_covers_the_window() {
    let h = desk();
    let rects = h.state().desk.rects.expect("the layout ran");
    assert_eq!(rects.canvas.min, eframe::egui::pos2(0.0, 0.0));
    assert_eq!(rects.canvas.size(), eframe::egui::vec2(WINDOW.0, WINDOW.1));
    assert!(rects.left_dock.is_some() && rects.right_dock.is_some());
}

#[test]
fn the_window_shows_no_save_state() {
    let h = desk();
    assert!(h.query_by_label_contains("Saved").is_none());
    let texts = painted_texts(&h);
    assert!(texts.iter().all(|t| !t.contains("Saved")), "{texts:?}");
}

#[test]
fn the_canvas_has_no_zoom_percentage_and_no_scale_bar() {
    let h = desk();
    assert!(h.query_by_label_contains("%").is_none());
    let texts = painted_texts(&h);
    assert!(texts.iter().all(|t| !t.contains('%')), "{texts:?}");
    let units = [" km", " mi", " m", " ft", " lea"];
    let scale = texts.iter().find(|t| units.iter().any(|u| t.ends_with(u)));
    assert!(scale.is_none(), "a scale bar shows {scale:?}");
}
