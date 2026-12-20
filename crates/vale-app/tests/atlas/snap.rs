//! The snap of frames, items, and vertices.

use crate::*;

#[test]
fn a_point_in_a_frame_snaps_to_a_vertex_only_when_snap_is_on() {
    for on in [true, false] {
        let mut h = measure_pad(1);
        let layers = h.state().doc.project.layers();
        let places = layers.iter().find(|l| l.name == "Places").unwrap();
        let target = match &places.features[0].geometry {
            Geometry::Points(points) => points[0],
            _ => panic!("not a point"),
        };
        let state = h.state_mut();
        state.globe.snap.on = on;
        // The frame shows the place at a large scale, away from the coast.
        let id = frame(&h, 0).id;
        let record = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
        record.center = target;
        record.scale = 2.0e5;
        h.run_steps(2);
        let at = pos_of(&mut h, 0, target) + vec2(6.0, 6.0);
        tap_with(&mut h, at, Input::Pen);
        let point = h.state().measure.points[0];
        assert_eq!(point.pos == target, on, "{on} {point:?} {target:?}");
        assert_eq!(point.exact, on, "{on}");
    }
}

#[test]
fn measure_in_a_frame_snaps_to_the_layers_of_the_map() {
    // With no active layer, and with another layer active, the layers of
    // the map are the targets. A layer that the map hides is not one.
    for (active, shown) in [
        (None, true),
        (Some("Places"), false),
        (Some("Rivers"), true),
    ] {
        let mut h = measure_pad(1);
        let layers = h.state().doc.project.layers();
        let places = layers.iter().find(|l| l.name == "Places").unwrap();
        let (id, target) = match &places.features[0].geometry {
            Geometry::Points(points) => (places.id, points[0]),
            _ => panic!("not a point"),
        };
        let active = active.and_then(|name| layers.iter().find(|l| l.name == name));
        let active = active.map(vale_app::ui::LayerRef::of);
        let state = h.state_mut();
        state.select(active);
        state.globe.snap.on = true;
        let frame_id = frame(&h, 0).id;
        let map = frame(&h, 0).map;
        assert!(h.state_mut().doc.set_shown(map, id, shown) || shown);
        let record = h.state_mut().doc.project.atlas.frame_mut(frame_id).unwrap();
        record.center = target;
        record.scale = 2.0e5;
        h.run_steps(2);
        let at = pos_of(&mut h, 0, target) + vec2(6.0, 6.0);
        tap_with(&mut h, at, Input::Pen);
        let point = h.state().measure.points[0];
        assert_eq!(point.exact, shown, "{active:?} {shown}");
        assert_eq!(point.pos == target, shown, "{active:?} {point:?}");
    }
}

#[test]
fn the_snap_panel_of_the_atlas_has_the_switch_the_distance_and_a_hint() {
    use vale_app::ui::pad::panels_menu::SNAP_TILE;
    let mut h = measure_pad(1);
    let places = layer_id(&h, "Places");
    h.state_mut()
        .select(Some(vale_app::ui::LayerRef::Vector(places)));
    h.run_steps(2);
    open_panel(&mut h, SNAP_TILE);
    assert!(h.state().pad.is_open(Panel::Snap));
    check_atlas_snap_panel(&h, "the Snap tile of the Atlas");
    screenshot::save(&mut h, "atlas-snap-panel");
}

#[test]
fn a_moved_frame_snaps_to_the_page_center_and_shows_a_guide() {
    let mut h = inset_pad(BOARDS[0]);
    for input in INPUTS {
        let (center, _, _, ppm) = page_metrics(&h);
        let before = shape_bbox(&frame(&h, 1).shape);
        // The left edge goes to 3 points right of the page center.
        let d = (center.x - before.x0) * ppm + 3.0;
        let from = middle(&h, 1);
        let to = from + vec2(d as f32, -20.0);
        drag_steps(&mut h, from, to, input, 6);
        assert!(!h.state().atlas.guides.is_empty(), "{input:?}");
        release(&mut h, to, input);
        assert!(h.state().atlas.guides.is_empty(), "{input:?}");
        let after = shape_bbox(&frame(&h, 1).shape);
        assert!((after.x0 - center.x).abs() < 1e-9, "{input:?}: {after:?}");
        // Put the frame back for the next input.
        h.state_mut().undo();
        h.run_steps(2);
    }
}

#[test]
fn a_moved_frame_snaps_to_the_edges_and_the_center_lines_of_another_frame() {
    let mut h = inset_pad(BOARDS[0]);
    let (_, _, _, ppm) = page_metrics(&h);
    let main = shape_bbox(&frame(&h, 0).shape);
    let inset = shape_bbox(&frame(&h, 1).shape);
    // The top edge of the inset goes 2 points below the middle of the main
    // frame, and the right edge 3 points past the right edge of the main
    // frame.
    let dy = (main.center().y - inset.y0) * ppm + 2.0;
    let from = middle(&h, 1);
    drag(&mut h, from, from + vec2(3.0, dy as f32), Input::Finger);
    let after = shape_bbox(&frame(&h, 1).shape);
    assert!((after.y0 - main.center().y).abs() < 1e-9, "{after:?}");
    assert!((after.x1 - main.x1).abs() < 1e-9, "{after:?}");
}

#[test]
fn a_scaled_polygon_snaps_the_edge_of_its_handle() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    let (center, _, _, ppm) = page_metrics(&h);
    let inset = shape_bbox(&frame(&h, 1).shape);
    let left = handle(&h, Handle::Resize(7));
    let d = (center.x - inset.x0) * ppm - 4.0;
    drag(&mut h, left, left + vec2(d as f32, 0.0), Input::Pen);
    assert!(!matches!(frame(&h, 1).shape, FrameShape::Rectangle(_)));
    let after = shape_bbox(&frame(&h, 1).shape);
    assert!((after.x0 - center.x).abs() < 1e-9, "{after:?}");
    assert_eq!(
        (after.y0, after.x1, after.y1),
        (inset.y0, inset.x1, inset.y1)
    );
}

#[test]
fn a_vertex_snaps_to_a_vertex_of_another_frame_and_to_the_page_center() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    tap(&mut h, VERTEX);
    let (center, _, _, _) = page_metrics(&h);
    let main = shape_bbox(&frame(&h, 0).shape);
    // The top-right corner of the main frame.
    let from = handle(&h, Handle::Vertex((0, 0)));
    let to = screen(&h, Point::new(main.x1, main.y0)) + vec2(-4.0, 5.0);
    drag_steps(&mut h, from, to, Input::Finger, 6);
    assert!(!h.state().atlas.guides.is_empty());
    screenshot::save(&mut h, "pad-atlas-snap-vertex");
    let mut phone = pad_with(state(), (393.0, 852.0));
    add_frame(&mut phone);
    screenshot::save(&mut phone, "phone-atlas-frame-card");
    release(&mut h, to, Input::Finger);
    assert_eq!(ring(&h, 1)[0], [main.x1, main.y0]);

    let from = handle(&h, Handle::Vertex((0, 0)));
    let to = screen(&h, center) + vec2(6.0, -5.0);
    drag(&mut h, from, to, Input::Mouse);
    let [x, y] = ring(&h, 1)[0];
    assert!((x - center.x).abs() < 1e-9 && (y - center.y).abs() < 1e-9);
}

/// Zooms the page about the inset frame, so the inset stays on the screen.
fn zoom_on_inset(h: &mut Pad, zoom: f64) {
    h.state_mut().atlas.view = vale_app::ui::atlas::PageView {
        zoom,
        offset: egui::Vec2::ZERO,
    };
    h.run_steps(2);
    let screen_middle = h.state().pad.rects.unwrap().screen.center();
    let off = screen_middle - middle(h, 1);
    h.state_mut().atlas.view.offset += off;
    h.run_steps(2);
}

#[test]
fn the_snap_distance_is_the_same_on_the_screen_at_each_zoom() {
    for zoom in [1.0, 3.0] {
        for (pts, snaps) in [(10.0, true), (14.0, false)] {
            let mut h = inset_pad(BOARDS[0]);
            zoom_on_inset(&mut h, zoom);
            let main = shape_bbox(&frame(&h, 0).shape);
            // The right edge of the inset is on the right edge of the main
            // frame. A drag to the left moves it off.
            let from = middle(&h, 1);
            drag(&mut h, from, from - vec2(pts, 0.0), Input::Finger);
            let after = shape_bbox(&frame(&h, 1).shape);
            let on = (after.x1 - main.x1).abs() < 1e-9;
            assert_eq!(on, snaps, "zoom {zoom}, {pts} pt: {after:?}");
        }
    }
}

#[test]
fn the_snap_switch_turns_snapping_off_with_a_finger() {
    let mut h = inset_pad(BOARDS[0]);
    check_controls(&h, "snap switch");
    assert!(h.state().atlas.snap);
    tap(&mut h, SNAP_TO_LAYOUT);
    assert!(!h.state().atlas.snap);
    let main = shape_bbox(&frame(&h, 0).shape);
    let from = middle(&h, 1);
    drag_steps(&mut h, from, from - vec2(20.0, 0.0), Input::Finger, 6);
    assert!(h.state().atlas.guides.is_empty());
    release(&mut h, from - vec2(20.0, 0.0), Input::Finger);
    let after = shape_bbox(&frame(&h, 1).shape);
    assert!(after.x1 < main.x1 - 1.0, "{after:?}");
    tap(&mut h, SNAP_TO_LAYOUT);
    assert!(h.state().atlas.snap);

    // The switch shows with the Frame tool and the Vertex tool, also with no
    // selection.
    tap(&mut h, "Move");
    assert!(control(&h, SNAP_TO_LAYOUT).is_none());
    tap(&mut h, VERTEX);
    assert!(control(&h, SNAP_TO_LAYOUT).is_some());
    tap(&mut h, "Frame tool");
    assert!(control(&h, SNAP_TO_LAYOUT).is_some());
    h.state_mut().atlas.selection = AtlasSelection::Page;
    h.run_steps(2);
    assert!(control(&h, SNAP_TO_LAYOUT).is_some());
}

#[test]
fn snap_shows_with_no_selection_in_the_frame_and_vertex_tools() {
    for size in BOARDS.into_iter().chain([(393.0, 852.0), (852.0, 393.0)]) {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        for tool in ["Frame tool", VERTEX] {
            scroll_column_to(&mut h, tool);
            tap(&mut h, tool);
            h.state_mut().atlas.selection = AtlasSelection::None;
            h.run_steps(3);
            // The panes of the frame stay, and the strips show below a sheet.
            scroll_column_to(&mut h, SNAP_TO_LAYOUT);
            assert!(control(&h, SNAP_TO_LAYOUT).is_some(), "{what}: {tool}");
            for name in [DESELECT, DELETE_SELECTION, DELETE_VERTEX] {
                assert!(control(&h, name).is_none(), "{what}: {tool}: {name}");
            }
            check_controls(&h, &format!("{what}: {tool}"));
            let on = h.state().atlas.snap;
            tap(&mut h, SNAP_TO_LAYOUT);
            assert_eq!(h.state().atlas.snap, !on, "{what}: {tool}");
        }
    }
}

#[test]
fn frames_snap_to_the_layout_grid_of_the_page_panel() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 1).id;
    h.state_mut().atlas.selection = AtlasSelection::Page;
    h.run_steps(2);
    scroll_to(&mut h, LAYOUT_GRID);
    assert!(control(&h, GRID_SPACING).is_none());
    tap(&mut h, LAYOUT_GRID);
    scroll_to(&mut h, GRID_COLOR);
    assert!(h.state().doc.project.atlas.grid.on);
    for name in [GRID_SPACING, GRID_COLOR] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "page panel with the grid");
    h.state_mut().doc.project.atlas.grid.spacing_mm = 7.0;
    h.state_mut().atlas.selection = AtlasSelection::Frame(id);
    h.run_steps(2);

    // The left edge of the inset goes 2 points past a grid line that is far
    // from the other targets.
    let (_, _, _, ppm) = page_metrics(&h);
    let inset = shape_bbox(&frame(&h, 1).shape);
    let line = (inset.x0 / 7.0).floor() * 7.0 - 14.0;
    let d = (line - inset.x0) * ppm + 2.0;
    let from = middle(&h, 1);
    let to = from + vec2(d as f32, -60.0);
    drag_steps(&mut h, from, to, Input::Finger, 6);
    screenshot::save(&mut h, "pad-atlas-layout-grid");
    release(&mut h, to, Input::Finger);
    let after = shape_bbox(&frame(&h, 1).shape);
    assert!((after.x0 - line).abs() < 1e-9, "{line}: {after:?}");

    // With the grid off, the grid lines are no targets.
    h.state_mut().doc.project.atlas.grid.on = false;
    h.run_steps(2);
    let from = middle(&h, 1);
    drag(&mut h, from, from + vec2(-20.0, 0.0), Input::Finger);
    let moved = shape_bbox(&frame(&h, 1).shape);
    let want = line - 20.0 / ppm;
    assert!((moved.x0 - want).abs() < 0.1, "{want}: {moved:?}");
}

#[test]
fn a_vertex_lines_up_with_another_vertex_of_its_frame() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    tap(&mut h, VERTEX);
    // A tap on the middle of the top edge adds a vertex, and a drag moves
    // it below the edge.
    let edge = edge_middle(&h, 0);
    tap_with(&mut h, edge, Input::Finger);
    let new = handle(&h, Handle::Vertex((0, 1)));
    drag(&mut h, new, new + vec2(0.0, 37.0), Input::Finger);
    let [_, y] = ring(&h, 1)[1];
    // The first vertex goes to 3 points below the new vertex, far from
    // the other targets.
    let from = handle(&h, Handle::Vertex((0, 0)));
    let to = from + vec2(-30.0, 40.0);
    drag_steps(&mut h, from, to, Input::Finger, 6);
    assert!(!h.state().atlas.guides.is_empty());
    screenshot::save(&mut h, "pad-atlas-vertex-alignment");
    release(&mut h, to, Input::Finger);
    assert_eq!(ring(&h, 1)[0][1], y);
}
