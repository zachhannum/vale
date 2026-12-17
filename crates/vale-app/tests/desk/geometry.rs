//! The sizes, the insets, and the radii of the desktop layout.

use eframe::egui::{Rect, pos2};
use vale_app::ui::desk::geometry::*;

fn window() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0))
}

fn input(bottom: Option<f32>) -> Input {
    Input {
        bottom,
        ..Input::new(window())
    }
}

#[test]
fn the_sizes_are_those_of_the_mockup() {
    assert_eq!(TITLE_BAR, 40.0);
    assert_eq!(MARGIN, 6.0);
    assert_eq!(LEFT_DOCK, 280.0);
    assert_eq!(RIGHT_DOCK, 300.0);
    assert_eq!(RAIL, 40.0);
    assert_eq!(VIEW_CONTROL, 40.0);
    assert_eq!(SLIDER_TRACK, 22.0);
}

#[test]
fn the_corners_are_concentric() {
    assert_eq!(WINDOW_RADIUS, 26.0);
    assert_eq!(SURFACE_RADIUS, 20.0);
    assert_eq!(SURFACE_RADIUS, WINDOW_RADIUS - MARGIN);
    assert_eq!(GROUP_INSET, 8.0);
    assert_eq!(GROUP_RADIUS, 12.0);
    assert_eq!(GROUP_RADIUS, SURFACE_RADIUS - GROUP_INSET);
    // The ends of the rail and the view control are half circles.
    assert_eq!(RAIL / 2.0, SURFACE_RADIUS);
    assert_eq!(VIEW_CONTROL / 2.0, SURFACE_RADIUS);
}

#[test]
fn the_docks_are_inset_from_the_window() {
    let r = layout(&input(None));
    assert_eq!(r.canvas, window());
    assert_eq!(
        r.title_bar,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 40.0))
    );
    let left = r.left_dock.unwrap();
    assert_eq!(
        left,
        Rect::from_min_max(pos2(6.0, 40.0), pos2(286.0, 894.0))
    );
    let right = r.right_dock.unwrap();
    assert_eq!(
        right,
        Rect::from_min_max(pos2(1134.0, 40.0), pos2(1434.0, 894.0))
    );
    assert!(r.bottom_dock.is_none());
    assert_eq!(
        r.free,
        Rect::from_min_max(pos2(292.0, 40.0), pos2(1128.0, 900.0))
    );
}

#[test]
fn the_rail_and_the_view_control_are_on_the_free_canvas() {
    let r = layout(&input(None));
    assert_eq!(r.rail.min, pos2(292.0, 40.0));
    assert_eq!(r.rail.width(), RAIL);
    assert_eq!(r.view_control.right(), 1128.0);
    assert_eq!(r.view_control.bottom(), 894.0);
    assert_eq!(r.view_control.height(), VIEW_CONTROL);
}

#[test]
fn the_bottom_dock_lies_between_the_side_docks() {
    let r = layout(&input(Some(260.0)));
    let bottom = r.bottom_dock.unwrap();
    assert_eq!(
        bottom,
        Rect::from_min_max(pos2(292.0, 634.0), pos2(1128.0, 894.0))
    );
    assert_eq!(r.free.bottom(), 628.0);
    assert_eq!(r.view_control.bottom(), 628.0);
}

#[test]
fn closed_docks_free_the_canvas() {
    let r = layout(&Input {
        left: DockIn::closed(LEFT_DOCK),
        right: DockIn::closed(RIGHT_DOCK),
        ..Input::new(window())
    });
    assert!(r.left_dock.is_none() && r.right_dock.is_none());
    assert_eq!(
        r.free,
        Rect::from_min_max(pos2(6.0, 40.0), pos2(1434.0, 900.0))
    );
}

#[test]
fn a_dock_has_its_width_and_slides_out_past_the_edge() {
    let r = layout(&Input {
        left: DockIn::open(400.0),
        right: DockIn {
            width: 300.0,
            shown: 0.5,
        },
        ..Input::new(window())
    });
    let left = r.left_dock.unwrap();
    assert_eq!(left.width(), 400.0);
    assert_eq!(r.free.left(), left.right() + MARGIN);
    let right = r.right_dock.unwrap();
    assert_eq!(right.width(), 300.0);
    assert_eq!(right.right(), 1440.0 - MARGIN + 153.0);
    assert_eq!(r.free.right(), right.left() - MARGIN);
}
