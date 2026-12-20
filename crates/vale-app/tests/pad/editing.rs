//! The tools that edit features: vertex, split, reshape, and merge.

use crate::*;

#[test]
fn a_spacing_step_is_one_undo_step() {
    use vale_app::ui::pad::rules::{SCATTER, SPACING};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    add_test_symbols(&mut h);
    let land = vector(&h, "Land");
    let spacing = |h: &Pad| rules(h, land)[0].scatter().map(|s| s.spacing.fallback);
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, SCATTER);
    tap(&mut h, SCATTER);
    tap(&mut h, "tree");
    save_frames(&mut h);
    let saved = saves(&h);
    scrolled_step(&mut h, SPACING, true);
    save_frames(&mut h);
    assert_eq!(spacing(&h), Some(11.0));
    assert_eq!(saves(&h), saved + 1);

    // One undo takes back the step, and the next takes back the scatter.
    tap(&mut h, "Undo");
    assert_eq!(spacing(&h), Some(10.0));
    tap(&mut h, "Undo");
    assert_eq!(spacing(&h), None);
}

#[test]
fn a_stroke_from_an_outline_reshapes_the_polygon_in_one_undo_step() {
    use vale_app::ui::pad::RESHAPE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Polygon);
    assert!(!h.state().globe.line.reshape);
    tap(&mut h, RESHAPE);
    assert!(h.state().globe.line.reshape);
    assert_eq!(toggled(&h, RESHAPE), Some(true));
    check_controls(&h, "the polygon tool with Reshape");
    screenshot::save(&mut h, "pad-reshape-switch");
    h.state_mut().globe.snap.on = false;
    // The styles of the new layers go in the file first.
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let saved = saves(&h);

    // A bump out of the south side.
    pen_way(
        &mut h,
        &[[-4.0, -25.0], [-4.0, -29.0], [4.0, -29.0], [4.0, -25.0]],
    );
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(line_features(&h, picks.polygon.layer).len(), 1);
    let after = geometry_of(&h, picks.polygon);
    assert!(inside_polygon(&after, 0.0, -27.0));
    assert!(inside_polygon(&after, 0.0, -18.0));
    assert!(!inside_polygon(&before, 0.0, -27.0));
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(geometry_of(&h, picks.polygon), before);
    tap(&mut h, "Redo");
    assert_eq!(geometry_of(&h, picks.polygon), after);
}

#[test]
fn a_reshape_moves_a_shared_border_in_one_undo_step_while_shared_borders_is_on() {
    use vale_app::ui::pad::{RESHAPE, SHARED_BORDERS_SWITCH};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    // A neighbor south of the square shares its south side.
    let south = vec![[-10.0, -35.0], [10.0, -35.0], [10.0, -25.0], [-10.0, -25.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![south]]), Default::default());
    let neighbor = FeatureRef {
        layer: picks.polygon.layer,
        uuid: feature.uuid(),
    };
    assert!(
        h.state_mut()
            .doc
            .project
            .add_feature(neighbor.layer, feature)
    );
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    tap(&mut h, RESHAPE);
    tap(&mut h, "Brush settings");
    assert_eq!(toggled(&h, SHARED_BORDERS_SWITCH), Some(true));
    assert!(!disabled(&h, SHARED_BORDERS_SWITCH));
    tap(&mut h, "Brush settings");
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor));
    let saved = saves(&h);

    // A bump out of the south side, into the neighbor.
    let bump = [[-4.0, -25.0], [-4.0, -29.0], [4.0, -29.0], [4.0, -25.0]];
    pen_way(&mut h, &bump);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let after = (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor));
    assert!(inside_polygon(&after.0, 0.0, -27.0));
    assert!(!inside_polygon(&after.1, 0.0, -27.0));
    assert!(inside_polygon(&after.1, 0.0, -32.0));
    assert!(inside_polygon(&after.1, -7.0, -26.0));
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(
        (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor)),
        before
    );
    tap(&mut h, "Redo");
    assert_eq!(
        (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor)),
        after
    );

    // With the switch off, only one of the two polygons changes. The
    // stroke starts on the shared border, so either can change.
    tap(&mut h, "Brush settings");
    tap(&mut h, SHARED_BORDERS_SWITCH);
    assert!(!h.state().globe.line.reshape_shared);
    tap(&mut h, "Brush settings");
    let bump = [[-8.0, -25.0], [-8.0, -27.0], [-6.0, -27.0], [-6.0, -25.0]];
    pen_way(&mut h, &bump);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let changed = [
        geometry_of(&h, picks.polygon) != after.0,
        geometry_of(&h, neighbor) != after.1,
    ];
    assert_eq!(changed.iter().filter(|&&c| c).count(), 1, "{changed:?}");
}

#[test]
fn the_flyout_of_the_mode_cell_chooses_the_mode_of_the_polygon_tool_on_each_board() {
    use vale_app::globe::combine::PolygonMode;
    use vale_app::ui::pad::{POLYGON_MODE, POLYGON_MODES, RESHAPE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        h.run_steps(2);
        select_layer(&mut h, picks.polygon.layer);
        quick_tap(&mut h, VECTOR);
        assert_eq!(toggled(&h, POLYGON_MODE), Some(false), "{what}");
        let mode = |h: &Pad| h.state().globe.line.polygon_mode;
        let open = |h: &Pad| h.state().pad.flyouts.open == Some(Flyout::PolygonMode);
        let cell = |h: &Pad| control(h, POLYGON_MODE).unwrap().center();
        let row = |h: &Pad, name: &str| {
            control(h, name)
                .unwrap_or_else(|| panic!("{what}: no {name}"))
                .center()
        };

        // A finger opens the flyout and chooses a mode.
        let at = cell(&h);
        finger_tap_at(&mut h, at);
        assert!(open(&h), "{what}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        for (name, ..) in POLYGON_MODES {
            assert!(
                flyout.contains_rect(control(&h, name).unwrap()),
                "{what}: {name}"
            );
        }
        check_controls(&h, &format!("{what}: the flyout of the polygon modes"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-polygon-modes");
        }
        let at = row(&h, "Add");
        finger_tap_at(&mut h, at);
        assert_eq!(mode(&h), PolygonMode::Add, "{what}");
        assert!(!open(&h), "{what}");
        assert_eq!(toggled(&h, POLYGON_MODE), Some(true), "{what}");

        // The pen.
        let at = cell(&h);
        pen_path(&mut h, &[at]);
        assert!(open(&h), "{what}");
        let at = row(&h, "Subtract");
        pen_path(&mut h, &[at]);
        assert_eq!(mode(&h), PolygonMode::Subtract, "{what}");
        // Reshape works in the New mode only.
        assert_eq!(toggled(&h, RESHAPE), Some(false), "{what}");

        // The mouse.
        click(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        click(&mut h, "New");
        assert_eq!(mode(&h), PolygonMode::New, "{what}");

        // A second tap on the cell and a tap outside close the flyout.
        quick_tap(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        quick_tap(&mut h, POLYGON_MODE);
        assert!(!open(&h), "{what}");
        quick_tap(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        let away = h.state().globe.rect.center();
        finger_tap_at(&mut h, away);
        assert!(!open(&h), "{what}");
        assert_eq!(mode(&h), PolygonMode::New, "{what}");
    }
}

#[test]
fn the_context_strip_shows_only_the_controls_of_the_tool() {
    use vale_app::ui::pad::{POLYGON_MODE, RESHAPE};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let all = [
        SMOOTHING,
        SNAP,
        RESHAPE,
        TERRAIN_FIT,
        POLYGON_MODE,
        "Brush settings",
        STRIP_SIZE,
        STRIP_STRENGTH,
    ];
    let check = |h: &Pad, shown: &[&str], what: &str| {
        for name in all {
            let want = shown.contains(&name);
            assert_eq!(control(h, name).is_some(), want, "{what}: {name}");
        }
    };
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Select);
    check(&h, &[], "the Select tool");
    quick_tap(&mut h, VECTOR);
    let polygon = [SMOOTHING, SNAP, RESHAPE, POLYGON_MODE, "Brush settings"];
    check(&h, &polygon, "the polygon tool");
    // The list of the modes stays open.
    quick_tap(&mut h, POLYGON_MODE);
    h.run_steps(5);
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::PolygonMode));
    quick_tap(&mut h, POLYGON_MODE);
    select_layer(&mut h, picks.line.layer);
    assert!(h.state().globe.lining());
    let line = [SMOOTHING, SNAP, RESHAPE, TERRAIN_FIT, "Brush settings"];
    check(&h, &line, "the line tool");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&h, &[SNAP, "Brush settings"], "the point tool");
    quick_tap(&mut h, "Pan");
    check(&h, &[], "the Move tool");
}

#[test]
fn a_hold_on_the_mode_cell_opens_the_flyout() {
    use vale_app::ui::pad::POLYGON_MODE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    hold_cell(&mut h, POLYGON_MODE);
    // The end of the hold is not a tap, so the flyout stays open.
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::PolygonMode));
}

#[test]
fn with_reshape_a_stroke_from_a_line_reshapes_it_and_other_strokes_draw_lines() {
    use vale_app::ui::pad::RESHAPE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    tap(&mut h, RESHAPE);
    h.state_mut().globe.snap.on = false;
    pen_way(
        &mut h,
        &[[-4.0, 10.0], [-4.0, 14.0], [4.0, 14.0], [4.0, 10.0]],
    );
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 1);
    let vale_store::Geometry::Lines(parts) = geometry_of(&h, picks.line) else {
        panic!("not a line");
    };
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0][0], [-8.0, 10.0]);
    assert_eq!(parts[0][parts[0].len() - 1], [8.0, 10.0]);
    assert!(parts[0].iter().any(|p| p[1] > 13.5));
    let reshaped = geometry_of(&h, picks.line);

    // A stroke away from the line draws a new line.
    pen_way(&mut h, &[[-4.0, 20.0], [4.0, 20.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 2);

    // With Reshape off, a stroke from the line draws a new line too.
    tap(&mut h, RESHAPE);
    assert!(!h.state().globe.line.reshape);
    pen_way(&mut h, &[[0.0, 10.0], [0.0, 17.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 3);
    assert_eq!(geometry_of(&h, picks.line), reshaped);
}

#[test]
fn a_pen_drag_on_a_selected_point_moves_it_in_one_undo_step() {
    use vale_store::Geometry;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let point = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, point);
    assert_eq!(selection(&h), [picks.point]);
    let saved = saves(&h);
    let to = point + vec2(60.0, 30.0);
    drag(&mut h, point, to, Some(0.5));
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features.len(), 2);
    assert_eq!(features[0].uuid(), picks.point.uuid);
    let Geometry::Points(points) = &features[0].geometry else {
        panic!("not a point");
    };
    let p = points[0];
    let moved = screen_at(&h, p[0], p[1]);
    assert!(moved.distance(to) < 0.5, "{moved:?} {to:?}");
    // The move made no box, so the selection stays.
    assert_eq!(selection(&h), [picks.point]);
    h.state_mut().undo();
    h.run_steps(2);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features[0].geometry, Geometry::Points(vec![[0.0, 0.0]]));
}

#[test]
fn merge_joins_two_provinces_into_the_feature_that_you_choose_in_one_undo_step() {
    use std::collections::HashSet;
    use vale_store::{Feature, Field, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    let small = {
        let state = h.state_mut();
        let ring = vec![[10.0, -25.0], [16.0, -25.0], [16.0, -12.0], [10.0, -12.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        let uuid = feature.uuid();
        let project = &mut state.doc.project;
        assert!(project.add_feature(id, feature));
        assert!(project.add_field(id, Field::new("name", FieldType::Text)));
        for (u, name) in [(picks.polygon.uuid, "Big"), (uuid, "Small")] {
            let one = HashSet::from([u]);
            let value = Value::Text(name.into());
            assert_eq!(project.set_attribute_of(id, &one, "name", &value), 1);
        }
        state.doc.entry_mut(id).unwrap().style.label.text = "'Isle ' || name".into();
        state.save_waiting().unwrap();
        uuid
    };
    select_layer(&mut h, id);
    assert!(disabled(&h, select::MERGE));
    h.state_mut().set_feature_selection(vec![FeatureRef {
        layer: id,
        uuid: small,
    }]);
    h.run_steps(2);
    assert!(disabled(&h, select::MERGE));
    let (from, to) = (screen_at(&h, -14.0, -8.0), screen_at(&h, 20.0, -28.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(!disabled(&h, select::MERGE));
    tap(&mut h, select::MERGE);
    // The list names each feature by the label text, the largest first.
    let big_row = control(&h, "Isle Big").unwrap();
    let small_row = control(&h, "Isle Small").unwrap();
    assert!(big_row.top() < small_row.top());
    let card = context_card(&h);
    assert!(big_row.left() > card.right());
    check_controls(&h, "the list of Merge");
    screenshot::save(&mut h, "pad-merge");
    let saved = saves(&h);
    tap(&mut h, "Isle Small");
    assert_eq!(saves(&h), saved + 1);
    assert!(!h.state().merging);
    let features = line_features(&h, id);
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].uuid(), small);
    assert_eq!(
        features[0].attributes.get("name"),
        Some(&Value::Text("Small".into()))
    );
    let Geometry::Polygons(p) = &features[0].geometry else {
        panic!("not a polygon");
    };
    // The border between the two goes away.
    assert_eq!((p.len(), p[0].len()), (1, 1), "{p:?}");
    assert_eq!(
        selection(&h),
        [FeatureRef {
            layer: id,
            uuid: small
        }]
    );
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, id).len(), 2);
}

#[test]
fn a_touch_outside_the_list_of_merge_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    set_ranks(&mut h, &picks, [1.0, 2.0]);
    h.state_mut()
        .set_feature_selection(vec![picks.point, picks.second]);
    h.run_steps(2);
    tap(&mut h, select::MERGE);
    assert!(h.state().merging);
    assert!(control(&h, "Feature 1").is_some());
    let at = h.state().globe.rect.right_bottom() - vec2(40.0, 40.0);
    finger_tap_at(&mut h, at);
    assert!(!h.state().merging);
    assert!(control(&h, "Feature 1").is_none());
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
}

#[test]
fn split_stays_the_tool_in_a_layer_that_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    choose_split(&mut h);
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Split);
    // A point layer has no Split, so its tool that draws is the tool.
    select_layer(&mut h, picks.point.layer);
    assert_eq!(h.state().globe.tool, Tool::Point);
    select_layer(&mut h, picks.line.layer);
    assert_eq!(h.state().globe.tool, Tool::Line);
}

#[test]
fn split_cuts_each_feature_that_the_stroke_crosses_in_one_undo_step() {
    use vale_store::{Feature, Field, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    let state = h.state_mut();
    let project = &mut state.doc.project;
    assert!(project.add_field(id, Field::new("name", FieldType::Text)));
    let named = |name: &str| [("name".to_string(), Value::Text(name.into()))];
    assert!(project.set_attributes(id, picks.polygon.uuid, named("Vale")));
    let east = vec![vec![
        [12.0, -25.0],
        [20.0, -25.0],
        [20.0, -12.0],
        [12.0, -12.0],
    ]];
    let other = Feature::new(Geometry::Polygons(vec![east]), named("Ost").into());
    assert!(project.add_feature(id, other));
    // A third polygon away from the stroke stays.
    let away = vec![vec![
        [-30.0, -25.0],
        [-20.0, -25.0],
        [-20.0, -12.0],
        [-30.0, -12.0],
    ]];
    assert!(project.add_feature(
        id,
        Feature::new(Geometry::Polygons(vec![away]), named("Far").into())
    ));
    state.save_waiting().unwrap();
    select_layer(&mut h, id);
    choose_split(&mut h);
    h.state_mut().globe.snap.on = false;
    // The selection does not limit the split.
    h.state_mut().feature_selection = vec![picks.polygon];
    step_and_save(&mut h, false);
    let before = line_features(&h, id);
    assert_eq!(before.len(), 3);
    let saved = saves(&h);
    // From south to north across the two polygons in the east.
    pen_way(&mut h, &[[0.0, -28.0], [16.0, -18.0], [16.0, -9.0]]);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let after = line_features(&h, id);
    assert_eq!(after.len(), 5);
    let olds: Vec<_> = before.iter().map(|f| f.uuid()).collect();
    let new: Vec<_> = after.iter().filter(|f| !olds.contains(&f.uuid())).collect();
    assert_eq!(new.len(), 4);
    let names: Vec<_> = new.iter().map(|f| f.attributes["name"].clone()).collect();
    for name in ["Vale", "Ost"] {
        let n = names
            .iter()
            .filter(|v| **v == Value::Text(name.into()))
            .count();
        assert_eq!(n, 2, "{name}");
    }
    assert!(
        after
            .iter()
            .any(|f| f.attributes["name"] == Value::Text("Far".into()))
    );
    // The parts become the selection.
    let selected: Vec<_> = h.state().feature_selection.iter().map(|f| f.uuid).collect();
    let parts: Vec<_> = new.iter().map(|f| f.uuid()).collect();
    assert_eq!(selected, parts);
    // The two parts of the square share the cut.
    let vale: Vec<_> = (new.iter())
        .filter(|f| f.attributes["name"] == Value::Text("Vale".into()))
        .collect();
    let probes = [[-9.0, -24.0], [9.0, -13.0], [5.0, -20.0], [9.0, -24.0]];
    for p in probes {
        let n = vale
            .iter()
            .filter(|f| inside_polygon(&f.geometry, p[0], p[1]))
            .count();
        assert_eq!(n, 1, "{p:?}");
    }
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, id), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, id), after);
}

#[test]
fn split_cuts_a_line_into_two_lines_at_the_crossing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.line.layer;
    select_layer(&mut h, id);
    choose_split(&mut h);
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    // A stroke that does not reach the line changes nothing, and the
    // selection stays.
    h.state_mut().feature_selection = vec![picks.line];
    pen_way(&mut h, &[[0.0, 2.0], [0.0, 6.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, id).len(), 1);
    assert_eq!(h.state().feature_selection, vec![picks.line]);
    pen_way(&mut h, &[[0.0, 6.0], [0.0, 14.0]]);
    step_and_save(&mut h, false);
    let lines = line_features(&h, id);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|f| f.uuid() != picks.line.uuid));
    assert_eq!(h.state().feature_selection.len(), 2);
    let vale_store::Geometry::Lines(a) = &lines[0].geometry else {
        panic!("not a line");
    };
    let end = a[a.len() - 1].last().unwrap();
    // The line is an arc of a great circle, so it bends north of the
    // parallel.
    assert!(
        end[0].abs() < 0.05 && (end[1] - 10.0).abs() < 0.2,
        "{end:?}"
    );
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, id).len(), 1);
}

/// A drag of the mouse from one screen point to another.
fn mouse_drag(h: &mut Pad, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 6.0)));
        h.step();
    }
    h.event(button(to, false));
    h.run_steps(3);
}

#[test]
fn vertex_stays_the_tool_between_line_and_polygon_layers() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    choose_vertex(&mut h);
    assert!(h.state().globe.vertexing());
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Vertex);
    select_layer(&mut h, picks.point.layer);
    assert_eq!(h.state().globe.tool, Tool::Point);
}

#[test]
fn the_card_of_vertex_has_its_buttons_at_touch_size() {
    use vale_app::ui::pad::{DELETE_VERTEX, MOVE_SHARED, SMOOTH_VERTICES};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = vertex_pad(dir.path());
    // Delete vertex and Smooth vertices are off with no selected vertex.
    assert!(control(&h, DELETE_VERTEX).is_none());
    let corner = screen_at(&h, 10.0, -12.0);
    finger_tap_at(&mut h, corner);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    assert!(control(&h, SMOOTH_VERTICES).is_none());
    for name in [SNAP, MOVE_SHARED, DELETE_VERTEX] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "the Vertex tool");
    screenshot::save(&mut h, "pad-vertex");
    // The switch is on by default, and a tap turns it off.
    assert!(h.state().globe.vertex.shared);
    assert_eq!(toggled(&h, MOVE_SHARED), Some(true));
    tap(&mut h, MOVE_SHARED);
    assert!(!h.state().globe.vertex.shared);
    // The Brush panel has the smoothing, and the Snap panel has the snap
    // settings.
    tap(&mut h, "Brush settings");
    assert!(row_of(&h, "Line smoothing").is_some());
    assert!(row_of(&h, SNAPPING).is_none());
    long_press(&mut h, SNAP);
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(row_of(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "the Vertex tool with the Snap panel");
}

#[test]
fn a_finger_a_pen_and_the_mouse_move_a_vertex_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let corners: [[f64; 2]; 3] = [[10.0, -12.0], [-10.0, -12.0], [10.0, -25.0]];
    for (i, (corner, pointer)) in corners
        .into_iter()
        .zip(["finger", "pen", "mouse"])
        .enumerate()
    {
        let before = geometry_of(&h, picks.polygon);
        let to = [corner[0] + 3.0 * corner[0].signum(), corner[1] + 2.0];
        let (from, end) = (
            screen_at(&h, corner[0], corner[1]),
            screen_at(&h, to[0], to[1]),
        );
        let saved = saves(&h);
        match i {
            0 => drag(&mut h, from, end, None),
            1 => drag(&mut h, from, end, Some(0.5)),
            _ => mouse_drag(&mut h, from, end),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert!(!ring.contains(&corner), "{pointer}: {ring:?}");
        assert!(
            ring.iter().any(|&v| near(v, to, 0.3)),
            "{pointer}: {ring:?}"
        );
        assert_eq!(ring.len(), 4, "{pointer}");
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(geometry_of(&h, picks.polygon), before, "{pointer}");
    }
}

#[test]
fn a_finger_drag_away_from_a_handle_moves_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let before = geometry_of(&h, picks.polygon);
    let (from, to) = (screen_at(&h, 0.0, -18.0), screen_at(&h, 5.0, -10.0));
    drag(&mut h, from, to, None);
    assert_eq!(geometry_of(&h, picks.polygon), before);
    assert!(screen_at(&h, 0.0, -18.0).distance(from) > 20.0);
}

#[test]
fn a_tap_on_an_edge_adds_a_vertex_and_delete_vertex_deletes_it() {
    use vale_app::ui::pad::DELETE_VERTEX;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    for pointer in ["finger", "pen"] {
        let saved = saves(&h);
        let edge = screen_at(&h, 0.0, -25.0);
        match pointer {
            "finger" => finger_tap_at(&mut h, edge),
            _ => pen_tap_at(&mut h, edge),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert_eq!(ring.len(), 5, "{pointer}");
        let added = ring.iter().copied().find(|&v| near(v, [0.0, -25.0], 0.5));
        let added = added.unwrap_or_else(|| panic!("{pointer}: {ring:?}"));
        assert_eq!(h.state().vertex_selection, [added]);
        tap(&mut h, DELETE_VERTEX);
        assert_eq!(saves(&h), saved + 2, "{pointer}");
        assert_eq!(outer_ring(&geometry_of(&h, picks.polygon)).len(), 4);
        assert!(h.state().vertex_selection.is_empty());
    }
}

#[test]
fn a_handle_takes_a_touch_of_44_points() {
    use vale_app::ui::vertex::HANDLE_REACH;
    assert_eq!(2.0 * HANDLE_REACH, 44.0);
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = vertex_pad(dir.path());
    // Away from the square, on the diagonal from its corner.
    let out = vec2(1.0, -1.0).normalized();
    let corner = screen_at(&h, 10.0, -12.0);
    finger_tap_at(&mut h, corner + out * 21.0);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    finger_tap_at(&mut h, corner + out * 23.0);
    assert!(h.state().vertex_selection.is_empty());
    pen_tap_at(&mut h, corner + out * 21.0);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
}

#[test]
fn a_pen_box_selects_vertices_and_delete_vertex_deletes_them() {
    use vale_app::ui::pad::DELETE_VERTEX;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let corner = screen_at(&h, 10.0, -12.0);
    drag(
        &mut h,
        corner + vec2(40.0, -40.0),
        corner + vec2(-30.0, 30.0),
        Some(0.5),
    );
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    let saved = saves(&h);
    tap(&mut h, DELETE_VERTEX);
    assert_eq!(saves(&h), saved + 1);
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert_eq!(ring.len(), 3);
    assert!(!ring.contains(&[10.0, -12.0]));
}

#[test]
fn a_move_of_a_shared_vertex_moves_both_polygons_with_the_switch_on() {
    use vale_app::ui::pad::MOVE_SHARED;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let east = vec![[10.0, -25.0], [30.0, -25.0], [30.0, -12.0], [10.0, -12.0]];
    let east = add_feature(
        &mut h,
        picks.polygon.layer,
        vale_store::Geometry::Polygons(vec![vec![east]]),
    );
    let saved = saves(&h);
    let (from, to) = (screen_at(&h, 10.0, -12.0), screen_at(&h, 12.0, -8.0));
    drag(&mut h, from, to, None);
    assert_eq!(saves(&h), saved + 1, "one undo step");
    let (west_g, east_g) = (geometry_of(&h, picks.polygon), geometry_of(&h, east));
    let moved = outer_ring(&west_g)
        .into_iter()
        .find(|&v| near(v, [12.0, -8.0], 0.3))
        .expect("the moved vertex");
    assert!(outer_ring(&east_g).contains(&moved), "the same position");
    assert!(!outer_ring(&east_g).contains(&[10.0, -12.0]));
    // Each side of the new border is in one polygon.
    for (lon, lat, west) in [
        (10.5, -14.0, true),
        (12.0, -14.0, false),
        (11.0, -9.5, true),
    ] {
        assert_eq!(inside_polygon(&west_g, lon, lat), west, "{lon}, {lat}");
        assert_eq!(inside_polygon(&east_g, lon, lat), !west, "{lon}, {lat}");
    }
    // With the switch off, only the edited polygon changes.
    tap(&mut h, MOVE_SHARED);
    let east_before = geometry_of(&h, east);
    let (from, to) = (screen_at(&h, 10.0, -25.0), screen_at(&h, 8.0, -28.0));
    drag(&mut h, from, to, None);
    assert_eq!(geometry_of(&h, east), east_before);
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert!(!ring.contains(&[10.0, -25.0]));
}

#[test]
fn smooth_vertices_changes_only_the_selected_part_in_one_undo_step() {
    use vale_app::ui::pad::SMOOTH_VERTICES;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let zigzag: Vec<[f64; 2]> = (0..=8)
        .map(|i| [-8.0 + 2.0 * i as f64, if i % 2 == 0 { 10.0 } else { 12.0 }])
        .collect();
    let state = h.state_mut();
    let line = vale_store::Geometry::Lines(vec![zigzag.clone()]);
    assert!(
        state
            .doc
            .project
            .set_geometry(picks.line.layer, picks.line.uuid, line)
    );
    state.touch();
    h.run_steps(2);
    select_layer(&mut h, picks.line.layer);
    choose_vertex(&mut h);
    let on_line = screen_at(&h, -7.0, 11.0);
    finger_tap_at(&mut h, on_line);
    assert_eq!(selection(&h), [picks.line]);
    // A box around the vertices from (-2, 12) to (2, 12).
    let (a, b) = (screen_at(&h, -2.0, 12.0), screen_at(&h, 2.0, 12.0));
    // The box starts away from the handles.
    drag(&mut h, a + vec2(-6.0, -40.0), b + vec2(6.0, 4.0), Some(0.5));
    assert_eq!(h.state().vertex_selection.len(), 2);
    let before = geometry_of(&h, picks.line);
    tap(&mut h, SMOOTH_VERTICES);
    let vale_store::Geometry::Lines(parts) = geometry_of(&h, picks.line) else {
        panic!("not a line");
    };
    let out = &parts[0];
    assert_eq!(out[..4], zigzag[..4]);
    assert_eq!(out[out.len() - 3..], zigzag[6..]);
    assert!(!out.contains(&zigzag[4]), "the middle vertex moved");
    // One undo takes the smooth away.
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(geometry_of(&h, picks.line), before);
}

#[test]
fn a_drag_of_a_selected_vertex_moves_all_the_selected_vertices() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let (top, bottom) = ([10.0, -12.0], [10.0, -25.0]);
    for (i, pointer) in ["finger", "pen", "mouse"].into_iter().enumerate() {
        let before = geometry_of(&h, picks.polygon);
        // A box around the two corners at the east side.
        let (a, b) = (
            screen_at(&h, top[0], top[1]),
            screen_at(&h, bottom[0], bottom[1]),
        );
        drag(
            &mut h,
            a + vec2(40.0, -40.0),
            b + vec2(-30.0, 30.0),
            Some(0.5),
        );
        assert_eq!(h.state().vertex_selection.len(), 2, "{pointer}");
        let saved = saves(&h);
        let (from, to) = (a, screen_at(&h, 13.0, -10.0));
        match i {
            0 => drag(&mut h, from, to, None),
            1 => drag(&mut h, from, to, Some(0.5)),
            _ => mouse_drag(&mut h, from, to),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}: one undo step");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert_eq!(ring.len(), 4, "{pointer}: {ring:?}");
        assert!(
            !ring.contains(&top) && !ring.contains(&bottom),
            "{pointer}: {ring:?}"
        );
        assert!(ring.contains(&[-10.0, -12.0]) && ring.contains(&[-10.0, -25.0]));
        let moved: Vec<_> = ring.iter().filter(|v| v[0] > 11.0).collect();
        assert_eq!(moved.len(), 2, "{pointer}: {ring:?}");
        assert!(
            moved.iter().any(|&&v| near(v, [13.0, -10.0], 0.3)),
            "{pointer}"
        );
        assert_eq!(h.state().vertex_selection.len(), 2, "{pointer}");
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(geometry_of(&h, picks.polygon), before, "{pointer}");
    }
    // A drag of a vertex that is not selected moves it alone.
    let (a, b) = (
        screen_at(&h, top[0], top[1]),
        screen_at(&h, bottom[0], bottom[1]),
    );
    drag(
        &mut h,
        a + vec2(40.0, -40.0),
        b + vec2(-30.0, 30.0),
        Some(0.5),
    );
    assert_eq!(h.state().vertex_selection.len(), 2);
    let (from, to) = (screen_at(&h, -10.0, -12.0), screen_at(&h, -13.0, -10.0));
    drag(&mut h, from, to, Some(0.5));
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert!(ring.contains(&top) && ring.contains(&bottom), "{ring:?}");
    assert!(!ring.contains(&[-10.0, -12.0]));
    assert_eq!(h.state().vertex_selection.len(), 1);
}

#[test]
fn the_gap_stepper_sets_the_gap_and_undo_restores_it() {
    use vale_app::ui::pad::rules::MASK_GAP;
    use vale_style::Mask;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let rivers = vector(&h, "Rivers");
        let places = vector(&h, "Places");
        open_mask_page(&mut h, "Rivers");
        scroll_to_control(&mut h, "Places");
        tap(&mut h, "Places");
        save_frames(&mut h);
        scrolled_step(&mut h, MASK_GAP, true);
        save_frames(&mut h);
        let gap = Mask::DEFAULT_GAP + 0.25;
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );
        set_number(&mut h, MASK_GAP, "20");
        save_frames(&mut h);
        let gap = *Mask::GAPS.end();
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );

        tap(&mut h, "Undo");
        let gap = Mask::DEFAULT_GAP + 0.25;
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );
        tap(&mut h, "Undo");
        assert_eq!(mask_of(&h, rivers), Some(Mask::markers(places)), "{what}");
    }
}

#[test]
fn the_polygon_brush_has_the_mode_cell_and_two_sliders_on_each_board() {
    use vale_app::ui::pad::{POLYGON_BRUSH, POLYGON_BRUSH_SIZE, POLYGON_MODE, RESHAPE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        h.run_steps(2);
        select_layer(&mut h, picks.polygon.layer);
        choose_polygon_brush(&mut h);
        assert_eq!(h.state().pad.vector_face, Some(POLYGON_BRUSH), "{what}");
        for name in [POLYGON_MODE, SMOOTHING, POLYGON_BRUSH_SIZE] {
            assert!(control(&h, name).is_some(), "{what}: no {name}");
        }
        for name in [SNAP, RESHAPE] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what}: the Polygon brush"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-polygon-brush");
        }
    }
}
