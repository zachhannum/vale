//! The vertex tool of the frames.

use crate::*;

#[test]
fn the_frame_tool_shows_no_vertex_handles() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    let handles = &h.state().atlas.handles;
    assert_eq!(handles.len(), 8);
    assert!(handles.iter().all(|(h, _)| matches!(h, Handle::Resize(_))));

    // A double tap on a corner does not remove a vertex.
    for input in INPUTS {
        let at = handle(&h, Handle::Resize(0));
        double_tap(&mut h, at, input);
        assert_eq!(ring_len(&h, 0), 4, "{input:?}");
        assert!(h.state().atlas.vertices.is_empty(), "{input:?}");
    }

    // The Delete key deletes the frame, not a vertex.
    let id = frame(&h, 1).id;
    h.state_mut().atlas.vertices = vec![(0, 0)];
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert!(h.state().doc.project.atlas.frame(id).is_none());
}

#[test]
fn the_neatline_the_border_and_the_crop_stay_in_place_while_the_map_moves() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 0).id;
    let f = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
    f.neatline.on = true;
    f.border.on = true;
    h.run_steps(4);
    tap(&mut h, "Move");
    let at = middle(&h, 0) - vec2(60.0, 0.0);
    tap_with(&mut h, at, Input::Finger);
    h.run_steps(4);
    let [_, spill, decor] = h.state().atlas.painted_rects(id);
    // At rest, the spill does not show.
    assert_eq!(spill, None);
    let decor = decor.unwrap();
    let place = h.state().atlas.place.unwrap();
    let shape = place.rect_to_screen(shape_bbox(&frame(&h, 0).shape));

    // During the drag, the map moves with the finger inside the shape, the
    // spill fills the rest of the shape, and the decorations stay.
    let from = middle(&h, 0) - vec2(60.0, 20.0);
    let to = from + vec2(50.0, 30.0);
    drag_steps(&mut h, from, to, Input::Finger, 6);
    let [map, spill, held] = h.state().atlas.painted_rects(id);
    let (map, spill) = (map.unwrap(), spill.unwrap());
    let near = |a: Pos2, b: Pos2| a.distance(b) < 1.0;
    assert!(shape.expand(0.5).contains_rect(map), "{map:?} {shape:?}");
    assert!(near(map.max, shape.max), "{map:?} {shape:?}");
    let texture = h.state().atlas.texture_rect(id).unwrap();
    let start = (texture.min + vec2(50.0, 30.0)).max(shape.min);
    assert!(near(map.min, start), "{map:?} {start:?}");
    assert!(near(spill.min, shape.min) && near(spill.max, shape.max));
    assert_eq!(held, Some(decor));
    release(&mut h, to, Input::Finger);
    h.run_steps(8);
    assert_eq!(h.state().atlas.painted_rects(id)[2], Some(decor));
}

#[test]
fn shift_locks_the_edge_of_a_vertex_to_horizontal() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    tap(&mut h, VERTEX);
    h.state_mut().atlas.snap = false;
    let start = ring(&h, 1);
    let from = handle(&h, Handle::Vertex((0, 0)));
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    drag(&mut h, from, from + vec2(-60.0, 7.0), Input::Mouse);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    // The edge to the next vertex is horizontal.
    let after = ring(&h, 1);
    assert_eq!(after[0][1], start[1][1]);
    assert!(after[0][0] < start[0][0] - 5.0);

    // With no Shift, the same drag does not lock.
    let from = handle(&h, Handle::Vertex((0, 0)));
    drag(&mut h, from, from + vec2(0.0, 7.0), Input::Mouse);
    assert!(ring(&h, 1)[0][1] > start[1][1] + 1.0);
}

#[test]
fn a_second_finger_locks_the_edge_of_a_vertex_to_vertical() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    tap(&mut h, VERTEX);
    h.state_mut().atlas.snap = false;
    let start = ring(&h, 1);
    let view = h.state().atlas.view;
    let from = handle(&h, Handle::Vertex((0, 0)));
    let other = middle(&h, 0) - vec2(200.0, 0.0);
    touch(&mut h, 1, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=3 {
        let at = from + vec2(-2.0, -10.0) * i as f32;
        touch(&mut h, 1, egui::TouchPhase::Move, at, None);
        h.step();
    }
    // The second finger holds on the canvas while the first finger drags.
    // The pinch does not start, and the fingers are no tap that undoes.
    touch(&mut h, 2, egui::TouchPhase::Start, other, None);
    h.step();
    let end = from + vec2(-5.0, -60.0);
    for i in 1..=4 {
        let at = (from + vec2(-6.0, -30.0)).lerp(end, i as f32 / 4.0);
        touch(&mut h, 1, egui::TouchPhase::Move, at, None);
        h.step();
    }
    touch(&mut h, 1, egui::TouchPhase::End, end, None);
    h.step();
    touch(&mut h, 2, egui::TouchPhase::End, other, None);
    h.run_steps(4);
    // The edge to the vertex before is vertical, the page did not move, and
    // nothing was undone.
    let after = ring(&h, 1);
    assert_eq!(after[0][0], start[3][0]);
    assert!(after[0][1] < start[0][1] - 5.0);
    assert_eq!(h.state().atlas.view, view);
}

#[test]
fn a_vertex_edit_turns_a_rectangle_into_a_polygon() {
    for edit in ["move", "add", "delete"] {
        let mut h = inset_pad(BOARDS[0]);
        tap(&mut h, VERTEX);
        h.state_mut().atlas.snap = false;
        h.run_steps(2);
        let handles = &h.state().atlas.handles;
        assert_eq!(handles.len(), 4, "{edit}");
        assert!(handles.iter().all(|(h, _)| matches!(h, Handle::Vertex(_))));
        // A tap on a corner selects it, and the frame stays a rectangle.
        let corner = handle(&h, Handle::Vertex((0, 2)));
        tap_with(&mut h, corner, Input::Pen);
        assert_eq!(selected_vertices(&h), [(0, 2)], "{edit}");
        let before = frame(&h, 1).shape.rings()[0].clone();
        assert!(matches!(frame(&h, 1).shape, FrameShape::Rectangle(_)));
        match edit {
            "move" => drag(&mut h, corner, corner + vec2(-30.0, -20.0), Input::Pen),
            "add" => {
                let at = edge_middle(&h, 0);
                tap_with(&mut h, at, Input::Pen)
            }
            _ => tap(&mut h, DELETE_VERTEX),
        }
        assert!(
            matches!(frame(&h, 1).shape, FrameShape::Polygon(_)),
            "{edit}"
        );
        let after = ring(&h, 1);
        match edit {
            "move" => {
                assert_eq!(after.len(), 4);
                assert!(after[2][0] < before[2][0] - 1.0 && after[2][1] < before[2][1] - 1.0);
                assert_eq!(after[0], before[0]);
            }
            "add" => assert_eq!(after.len(), 5),
            _ => assert_eq!(after, [before[0], before[1], before[3]]),
        }
    }
}

#[test]
fn taps_select_a_vertex_and_clear_the_vertices_and_then_the_frame() {
    let mut h = vertex_pad();
    let inset = frame(&h, 1).id;
    let main = shape_bbox(&frame(&h, 0).shape);
    let empty = screen(&h, Point::new(main.x0 / 2.0, main.y0 / 2.0));
    for input in INPUTS {
        let at = handle(&h, Handle::Vertex((0, 1)));
        tap_with(&mut h, at, input);
        assert_eq!(selected_vertices(&h), [(0, 1)], "{input:?}");
        let at = handle(&h, Handle::Vertex((0, 3)));
        tap_with(&mut h, at, input);
        assert_eq!(selected_vertices(&h), [(0, 3)], "{input:?}");
        tap_with(&mut h, empty, input);
        assert!(selected_vertices(&h).is_empty(), "{input:?}");
        assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
        tap_with(&mut h, empty, input);
        assert_eq!(h.state().atlas.selection, AtlasSelection::None, "{input:?}");
        let at = middle(&h, 1);
        tap_with(&mut h, at, input);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    }
    // A tap on another frame selects it.
    let other = screen(&h, Point::new(main.x0 + 2.0, main.y0 + 2.0));
    tap_with(&mut h, other, Input::Finger);
    let id = frame(&h, 0).id;
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(id));

    // Deselect clears the vertices, and then the frame.
    let at = middle(&h, 1);
    tap_with(&mut h, at, Input::Finger);
    let at = handle(&h, Handle::Vertex((0, 0)));
    tap_with(&mut h, at, Input::Finger);
    tap(&mut h, DESELECT);
    assert!(selected_vertices(&h).is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);

    // Another tool clears the vertices and keeps the frame.
    let at = middle(&h, 1);
    tap_with(&mut h, at, Input::Finger);
    let at = handle(&h, Handle::Vertex((0, 0)));
    tap_with(&mut h, at, Input::Finger);
    tap(&mut h, "Frame tool");
    assert!(selected_vertices(&h).is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
}

#[test]
fn a_pen_box_selects_frame_vertices() {
    let mut h = vertex_pad();
    let before = frame(&h, 1).shape;
    for input in [Input::Pen, Input::Mouse] {
        h.state_mut().atlas.vertices.clear();
        // From the body of the frame past its top-left corner.
        let corner = handle(&h, Handle::Vertex((0, 0)));
        let at = middle(&h, 1);
        drag(&mut h, at, corner - vec2(30.0, 30.0), input);
        assert_eq!(selected_vertices(&h), [(0, 0)], "{input:?}");
        // From above the left of the top edge to below the right.
        let right = handle(&h, Handle::Vertex((0, 1)));
        drag(
            &mut h,
            corner - vec2(30.0, 30.0),
            right + vec2(30.0, 30.0),
            input,
        );
        assert_eq!(selected_vertices(&h), [(0, 0), (0, 1)], "{input:?}");
        assert_eq!(frame(&h, 1).shape, before, "{input:?}");
    }
    screenshot::save(&mut h, "pad-atlas-vertex");
}

#[test]
fn a_drag_of_a_selected_vertex_moves_all_selected() {
    let mut h = vertex_pad();
    let ppm = h.state().atlas.place.unwrap().pts_per_mm;
    let corner = handle(&h, Handle::Vertex((0, 0)));
    let right = handle(&h, Handle::Vertex((0, 1)));
    drag(
        &mut h,
        corner - vec2(30.0, 30.0),
        right + vec2(30.0, 30.0),
        Input::Pen,
    );
    assert_eq!(selected_vertices(&h), [(0, 0), (0, 1)]);
    let before = ring(&h, 1);
    drag(&mut h, right, right + vec2(-20.0, 15.0), Input::Finger);
    let after = ring(&h, 1);
    let d = |k: usize| [after[k][0] - before[k][0], after[k][1] - before[k][1]];
    let want = [-20.0 / ppm, 15.0 / ppm];
    for k in [0, 1] {
        let (dx, dy) = (d(k)[0] - want[0], d(k)[1] - want[1]);
        assert!(
            dx.abs() < 1e-3 && dy.abs() < 1e-3,
            "{k}: {:?} {want:?}",
            d(k)
        );
    }
    assert_eq!((after[2], after[3]), (before[2], before[3]));
    assert_eq!(selected_vertices(&h), [(0, 0), (0, 1)]);

    // A drag of a vertex that is not selected moves it alone.
    let before = after;
    let other = handle(&h, Handle::Vertex((0, 2)));
    drag(&mut h, other, other + vec2(10.0, 10.0), Input::Mouse);
    let after = ring(&h, 1);
    assert_ne!(after[2], before[2]);
    assert_eq!(
        (after[0], after[1], after[3]),
        (before[0], before[1], before[3])
    );
    assert_eq!(selected_vertices(&h), [(0, 2)]);
}

#[test]
fn a_tap_on_an_edge_adds_a_vertex() {
    for input in INPUTS {
        let mut h = vertex_pad();
        let ppm = h.state().atlas.place.unwrap().pts_per_mm;
        let start = ring(&h, 1);
        let ([ax, ay], [bx, _]) = (start[0], start[1]);
        // A third of the way along the top edge, a little off the edge.
        let x = ax + (bx - ax) / 3.0;
        let at = screen(&h, Point::new(x, ay)) + vec2(0.0, 6.0);
        tap_with(&mut h, at, input);
        let after = ring(&h, 1);
        assert_eq!(after.len(), 5, "{input:?}");
        let [nx, ny] = after[1];
        assert!(
            (nx - x).abs() < 0.5 / ppm && ny == ay,
            "{input:?}: {nx} {ny}"
        );
        assert_eq!(selected_vertices(&h), [(0, 1)], "{input:?}");
    }
}

#[test]
fn each_vertex_edit_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    tap(&mut h, VERTEX);
    h.state_mut().atlas.snap = false;
    h.state_mut().save_waiting().unwrap();
    let later = || Instant::now() + std::time::Duration::from_secs(5);
    let mut shapes = vec![frame(&h, 1).shape];

    // A move of two vertices. The app does not save while the pointer is
    // down.
    let corner = handle(&h, Handle::Vertex((0, 0)));
    let right = handle(&h, Handle::Vertex((0, 1)));
    drag(
        &mut h,
        corner - vec2(30.0, 30.0),
        right + vec2(30.0, 30.0),
        Input::Pen,
    );
    drag_steps(&mut h, right, right + vec2(-20.0, 15.0), Input::Finger, 3);
    h.state_mut().save_tick(true, later());
    let end = right + vec2(-30.0, 25.0);
    touch(&mut h, 1, egui::TouchPhase::Move, end, None);
    h.step();
    release(&mut h, end, Input::Finger);
    h.state_mut().save_waiting().unwrap();
    shapes.push(frame(&h, 1).shape);
    // An add.
    let at = edge_middle(&h, 2);
    tap_with(&mut h, at, Input::Finger);
    h.state_mut().save_waiting().unwrap();
    shapes.push(frame(&h, 1).shape);
    // A delete.
    tap(&mut h, DELETE_VERTEX);
    h.state_mut().save_waiting().unwrap();
    shapes.push(frame(&h, 1).shape);
    assert_eq!(ring(&h, 1).len(), 4);

    for want in shapes.iter().rev().skip(1) {
        tap(&mut h, "Undo");
        assert_eq!(&frame(&h, 1).shape, want);
    }
    assert!(matches!(frame(&h, 1).shape, FrameShape::Rectangle(_)));
}

#[test]
fn delete_vertex_keeps_three_and_removes_a_small_hole() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    scroll_to(&mut h, ADD_HOLE);
    tap(&mut h, ADD_HOLE);
    tap(&mut h, VERTEX);
    assert_eq!(ring_len(&h, 1), 4);
    assert!(is_disabled(&h, DELETE_VERTEX));
    // A box selects two vertices of the hole, and the hole goes away.
    let a = handle(&h, Handle::Vertex((1, 0)));
    let b = handle(&h, Handle::Vertex((1, 1)));
    drag(&mut h, a - vec2(30.0, 30.0), b + vec2(8.0, 8.0), Input::Pen);
    assert_eq!(selected_vertices(&h), [(1, 0), (1, 1)]);
    tap(&mut h, DELETE_VERTEX);
    assert_eq!(rings(&h).len(), 1);
    assert!(selected_vertices(&h).is_empty());

    // The outer ring keeps 3 vertices.
    let at = handle(&h, Handle::Vertex((0, 0)));
    tap_with(&mut h, at, Input::Finger);
    tap(&mut h, DELETE_VERTEX);
    assert_eq!(ring_len(&h, 0), 3);
    let at = handle(&h, Handle::Vertex((0, 0)));
    tap_with(&mut h, at, Input::Finger);
    assert!(is_disabled(&h, DELETE_VERTEX));
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(ring_len(&h, 0), 3);
    assert_eq!(selected_vertices(&h), [(0, 0)]);
}

#[test]
fn delete_backspace_and_esc_in_the_vertex_tool() {
    let mut h = vertex_pad();
    let inset = frame(&h, 1).id;
    let at = edge_middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(ring_len(&h, 0), 5);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert_eq!(ring_len(&h, 0), 4);
    assert!(selected_vertices(&h).is_empty());
    let at = handle(&h, Handle::Vertex((0, 0)));
    tap_with(&mut h, at, Input::Mouse);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(ring_len(&h, 0), 3);
    // With no vertex selected, Delete does not delete the frame.
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(frame(&h, 1).id, inset);

    let at = handle(&h, Handle::Vertex((0, 0)));

    tap_with(&mut h, at, Input::Mouse);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(selected_vertices(&h).is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}
