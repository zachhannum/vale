//! The lines and the grids of a map: the graticule and the world outline.

use crate::*;

#[test]
fn the_projection_tab_switches_the_map_through_all_presets() {
    for size in BOARDS {
        let mut h = inset_pad(size);
        let map = frame(&h, 1).map;
        show_tab(&mut h, "Projection");
        for kind in ProjectionKind::ALL {
            scroll_up_to(&mut h, PROJECTION);
            tap(&mut h, PROJECTION);
            scroll_to(&mut h, kind.name());
            tap(&mut h, kind.name());
            assert_eq!(h.state().doc.projection(map).kind, kind, "{size:?}");
            h.run_steps(3);
            check_controls(&h, kind.name());
            let state = h.state_mut();
            let projection = state.pipeline.projection(&state.doc, map).unwrap();
            assert!(projection.bounds().width() > 0.0, "{kind:?}");
            let text = state.doc.project.atlas.map(map).unwrap().projection.clone();
            assert!(text.starts_with("+proj="), "{text}");
        }
    }
}

#[test]
fn a_change_of_a_switch_shows_in_each_frame_of_the_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).id);
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(inset)
        .unwrap()
        .map = main;
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[2]);
    let composes = h.state().atlas.composes;
    tap(&mut h, &eye_name("Land", true));
    assert!(!shows(&h, main, "Land"));
    assert_eq!(h.state().atlas.composes, composes + 2);
}

#[test]
fn the_eye_of_the_world_workspace_does_not_change_a_map() {
    let mut h = inset_pad(BOARDS[0]);
    let land = layer_id(&h, "Land");
    h.state_mut().set_layer_visible(land, false);
    h.run_steps(2);
    let maps: Vec<MapId> = h
        .state()
        .doc
        .project
        .atlas
        .maps
        .iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(maps.len(), 2);
    for map in maps {
        assert!(shows(&h, map, "Land"));
    }
    show_tab(&mut h, FRAME_TABS[2]);
    assert!(control(&h, &eye_name("Land", true)).is_some());
}

#[test]
fn a_new_layer_is_on_in_each_map() {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).map;
    show_tab(&mut h, FRAME_TABS[2]);
    tap(&mut h, &eye_name("Land", true));
    let added = h.state_mut().doc.add_layer(GeometryKind::Line);
    for map in h.state().doc.project.atlas.maps.iter() {
        assert!(map.hidden.iter().all(|l| *l != added));
    }
    assert!(h.state().doc.shown(inset, added));
    assert!(!shows(&h, inset, "Land"));
}

#[test]
fn each_change_of_a_switch_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    show_tab(&mut h, FRAME_TABS[2]);
    tap(&mut h, &eye_name("Land", true));
    tap(&mut h, &eye_name("Rivers", true));
    assert!(!shows(&h, map, "Land") && !shows(&h, map, "Rivers"));

    tap(&mut h, "Undo");
    assert!(!shows(&h, map, "Land") && shows(&h, map, "Rivers"));
    tap(&mut h, "Undo");
    assert!(shows(&h, map, "Land") && shows(&h, map, "Rivers"));
}

#[test]
fn the_switches_of_each_map_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    show_tab(&mut h, FRAME_TABS[2]);
    tap(&mut h, &eye_name("Places", true));
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let places = layer_id(&h, "Places");
    assert!(!doc.shown(inset, places) && doc.shown(main, places));
}

#[test]
fn the_interval_stepper_goes_to_the_previous_interval_and_back() {
    use vale_sphere::INTERVALS;
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 1).id;
    let (drawn, _) = vale_app::ui::atlas::graticule_intervals(h.state_mut(), id).unwrap();
    let i = INTERVALS
        .iter()
        .position(|v| *v >= drawn * (1.0 - 1e-9))
        .unwrap();
    assert!(i > 0, "{drawn}");
    open_feature(&mut h, GRATICULE);
    scroll_to(&mut h, &field(INTERVAL));
    step(&mut h, INTERVAL, false);
    assert_eq!(frame(&h, 1).graticule.interval, Some(INTERVALS[i - 1]));
    step(&mut h, INTERVAL, true);
    assert_eq!(frame(&h, 1).graticule.interval, Some(INTERVALS[i]));
    // A typed value in degrees takes the nearest interval.
    type_value(&mut h, INTERVAL, "14");
    assert_eq!(frame(&h, 1).graticule.interval, Some(15.0));
}

#[test]
fn two_frames_of_one_map_have_their_own_graticule() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).id);
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(inset)
        .unwrap()
        .map = main;
    h.run_steps(2);
    let first = frame(&h, 0).graticule;
    open_feature(&mut h, GRATICULE);
    scroll_to(&mut h, GRATICULE_COLOR);
    tap(&mut h, GRATICULE_COLOR);
    let shade = format!("{GRATICULE_COLOR} shade");
    scroll_to(&mut h, &shade);
    let square = control(&h, &shade).unwrap();
    tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
    let color = frame(&h, 1).graticule.color;
    assert_ne!(color, first.color);
    assert_eq!(frame(&h, 0).graticule, first);
    assert!(strokes(&mut h, 0, first.color, first.width) > 0);
    assert_eq!(strokes(&mut h, 0, color, first.width), 0);
    assert!(strokes(&mut h, 1, color, first.width) > 0);
    close_picker(&mut h);

    scroll_up_to(&mut h, GRATICULE);
    tap(&mut h, GRATICULE);
    assert!(!frame(&h, 1).graticule.on);
    assert_eq!(frame(&h, 0).graticule, first);
    assert_eq!(strokes(&mut h, 1, color, first.width), 0);
    assert!(strokes(&mut h, 0, first.color, first.width) > 0);
}

#[test]
fn no_color_row_opens_a_picker_between_its_rows() {
    use vale_app::ui::pad::geometry::WidthClass;
    // A compact screen shows the page in place of the rows. A wider
    // screen shows the card beside the dock, and no row moves.
    let check = |h: &mut Pad, color: &str, names: [&str; 3]| {
        let rows = names.map(|name| control(h, name));
        tap(h, color);
        assert!(control(h, &format!("{color} hue")).is_some(), "{color}");
        let compact = h.state().pad.rects.unwrap().class == WidthClass::Compact;
        for (name, rect) in names.iter().zip(rows) {
            match compact {
                true => assert!(control(h, name).is_none(), "{name}"),
                false => assert_eq!(control(h, name), rect, "{name}"),
            }
        }
        close_picker(h);
        assert!(control(h, color).is_some(), "{color}");
    };
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = feature_pad(size, GRATICULE);
        scroll_to(&mut h, GRATICULE_COLOR);
        let width = field(GRATICULE_WIDTH);
        check(
            &mut h,
            GRATICULE_COLOR,
            [GRATICULE_COLOR, &width, EDGE_LABELS],
        );

        // A color of the leader line of a label class.
        let (mut h, _) = land_pad(size);
        open_leader_page(&mut h);
        scroll_tap(&mut h, MATCH_TEXT);
        scroll_to(&mut h, COLOR);
        let width = value_of(LINE_WIDTH);
        check(&mut h, COLOR, [COLOR, MATCH_TEXT, &width]);
    }
}

#[test]
fn the_graticule_controls_work_with_a_finger() {
    let hue = format!("{GRATICULE_COLOR} hue");
    let shade = format!("{GRATICULE_COLOR} shade");
    for size in BOARDS {
        let mut h = feature_pad(size, GRATICULE);
        tap(&mut h, GRATICULE);
        assert!(!frame(&h, 1).graticule.on, "{size:?}");
        assert!(control(&h, &field(INTERVAL)).is_none(), "{size:?}");
        tap(&mut h, GRATICULE);
        assert!(frame(&h, 1).graticule.on, "{size:?}");
        check_controls(&h, "graticule");

        scroll_to(&mut h, AUTO_INTERVAL);
        tap(&mut h, AUTO_INTERVAL);
        assert!(frame(&h, 1).graticule.interval.is_some(), "{size:?}");

        scroll_to(&mut h, GRATICULE_COLOR);
        tap(&mut h, GRATICULE_COLOR);
        scroll_to(&mut h, &hue);
        nudge_up_to(&mut h, &shade);
        check_controls(&h, "graticule color");
        let before = frame(&h, 1).graticule.color;
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(frame(&h, 1).graticule.color, before, "{size:?}");
        close_picker(&mut h);
        scroll_to(&mut h, &field(GRATICULE_WIDTH));
        type_value(&mut h, GRATICULE_WIDTH, "1.73");
        let width = frame(&h, 1).graticule.width;
        assert!(width > 1.5, "{size:?}: {width}");
        assert_eq!((width * 10.0).round() / 10.0, width);
        check_controls(&h, "graticule width");

        scroll_to(&mut h, EDGE_LABELS);
        tap(&mut h, EDGE_LABELS);
        assert!(control(&h, SETS[0].0).is_some(), "{size:?}");
        check_controls(&h, "edge labels");
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-edge-labels");
        }
        tap(&mut h, LABEL_FORMATS[1]);
        assert_eq!(
            frame(&h, 1).graticule.format,
            CoordFormat::Decimal,
            "{size:?}"
        );

        tap(&mut h, SETS[1].0);
        scroll_to(&mut h, PLACES[1]);
        tap(&mut h, PLACES[1]);
        scroll_to(&mut h, ORIENTATIONS[1]);
        tap(&mut h, ORIENTATIONS[1]);
        scroll_to(&mut h, SIDES[0].0);
        tap(&mut h, SIDES[0].0);
        let g = frame(&h, 1).graticule;
        assert!(g.parallels.outside && !g.meridians.outside, "{size:?}");
        assert_eq!(
            g.parallels.orientation,
            EdgeOrientation::Horizontal,
            "{size:?}"
        );
        assert!(!g.parallels.edges.top && g.meridians.edges.top, "{size:?}");

        scroll_up_to(&mut h, EDGE_HALO);
        tap(&mut h, EDGE_HALO);
        assert!(frame(&h, 1).graticule.parallels.halo, "{size:?}");
        scroll_to(&mut h, &value_of(EDGE_HALO_WIDTH));
        check_controls(&h, "edge label halo");

        scroll_up_to(&mut h, EDGE_STYLE);
        tap(&mut h, EDGE_STYLE);
        assert!(control(&h, &value_of(EDGE_SIZE)).is_none(), "{size:?}");
        tap(&mut h, &format!("Back to {EDGE_LABELS}"));
        scroll_up_to(&mut h, &value_of(EDGE_SIZE));
        scroll_to(&mut h, &value_of(EDGE_SIZE));
        assert!(control(&h, &value_of(EDGE_SIZE)).is_some(), "{size:?}");

        scroll_up_to(&mut h, SHOW_LABELS);
        tap(&mut h, SHOW_LABELS);
        assert!(!frame(&h, 1).graticule.parallels.on, "{size:?}");
        assert!(control(&h, &value_of(EDGE_OFFSET)).is_none(), "{size:?}");
        tap(&mut h, &format!("Back to {GRATICULE}"));
        assert!(control(&h, SETS[0].0).is_none(), "{size:?}");
        scroll_to(&mut h, EDGE_LABELS);
    }
}

#[test]
fn the_graticule_settings_survive_a_close_and_an_open() {
    use vale_app::ui::atlas::{
        EdgeSet, edit_edge_labels, set_graticule, set_graticule_color, set_graticule_format,
        set_graticule_interval, set_graticule_width,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).id, frame(&h, 1).id);
    let st = h.state_mut();
    set_graticule_interval(st, main, Some(5.0 / 60.0));
    set_graticule_color(st, main, [10, 20, 30, 128]);
    set_graticule_width(st, main, 1.3);
    set_graticule_format(st, main, CoordFormat::Decimal);
    edit_edge_labels(st, main, EdgeSet::Parallels, |e| {
        e.outside = true;
        e.size = 9.5;
        e.halo = true;
        e.edges.left = false;
    });
    edit_edge_labels(st, inset, EdgeSet::Meridians, |e| e.on = false);
    set_graticule(st, inset, false);
    h.run_steps(2);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let g = &doc.project.atlas.frame(main).unwrap().graticule;
    assert!(g.on);
    assert_eq!(g.interval, Some(5.0 / 60.0));
    assert_eq!(g.color, [10, 20, 30, 128]);
    assert_eq!(g.width, 1.3);
    assert_eq!(g.format, CoordFormat::Decimal);
    assert!(g.parallels.outside && g.parallels.halo && !g.parallels.edges.left);
    assert_eq!(g.parallels.size, 9.5);
    let inset = &doc.project.atlas.frame(inset).unwrap().graticule;
    assert!(!inset.on);
    assert!(!inset.meridians.on && inset.parallels.on);
}

#[test]
fn the_world_outline_controls_turn_it_off_and_set_its_width() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let first = frame(&h, 1).world_outline;
    assert!(first.on);
    assert!(strokes(&mut h, 1, first.color, first.width) > 0);
    open_feature(&mut h, WORLD_OUTLINE);
    check_controls(&h, "world outline");
    tap(&mut h, WORLD_OUTLINE);
    assert!(!frame(&h, 1).world_outline.on);
    assert!(control(&h, WORLD_OUTLINE_COLOR).is_none());
    assert!(control(&h, &field(WORLD_OUTLINE_WIDTH)).is_none());
    assert_eq!(strokes(&mut h, 1, first.color, first.width), 0);
    assert_eq!(frame(&h, 0).world_outline, first);
    h.state_mut().save_waiting().unwrap();

    tap(&mut h, WORLD_OUTLINE);
    assert!(frame(&h, 1).world_outline.on);
    h.state_mut().save_waiting().unwrap();
    scroll_to(&mut h, &field(WORLD_OUTLINE_WIDTH));
    type_value(&mut h, WORLD_OUTLINE_WIDTH, "2.4");
    assert_eq!(frame(&h, 1).world_outline.width, 2.4);
    assert!(strokes(&mut h, 1, first.color, 2.4) > 0);
    check_controls(&h, "world outline width");
    screenshot::save(&mut h, "pad-atlas-world-outline");

    // Each edit is one undo step.
    h.state_mut().save_waiting().unwrap();
    tap(&mut h, "Undo");
    assert_eq!(frame(&h, 1).world_outline, first);
    tap(&mut h, "Undo");
    assert!(!frame(&h, 1).world_outline.on);
}

#[test]
fn the_neatline_survives_a_close_and_an_open() {
    use vale_app::ui::atlas::{set_neatline, set_neatline_color, set_neatline_width};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).id, frame(&h, 1).id);
    let st = h.state_mut();
    set_neatline_color(st, main, [10, 20, 30, 128]);
    set_neatline_width(st, main, 2.32);
    set_neatline(st, inset, false);
    h.run_steps(2);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let b = &doc.project.atlas.frame(main).unwrap().neatline;
    assert!(b.on);
    assert_eq!(b.color, [10, 20, 30, 128]);
    assert_eq!(b.width, 2.3);
    assert!(!doc.project.atlas.frame(inset).unwrap().neatline.on);
}

#[test]
fn a_typed_border_distance_is_set_and_clamped() {
    let mut h = feature_pad(BOARDS[0], BORDER);
    tap(&mut h, BORDER);
    scroll_to(&mut h, &field(BORDER_DISTANCE));
    type_value(&mut h, BORDER_DISTANCE, "12.4");
    assert_eq!(frame(&h, 1).border.distances_mm, [12.5; 4]);
    type_value(&mut h, BORDER_DISTANCE, "200");
    assert_eq!(frame(&h, 1).border.distances_mm, [30.0; 4]);
    type_value(&mut h, BORDER_DISTANCE, "-500");
    assert_eq!(frame(&h, 1).border.distances_mm, [-100.0; 4]);
}

#[test]
fn the_border_and_grid_controls_work_with_a_finger() {
    use vale_app::ui::pad::grid_labels::{GRID_LABELS, SIZE as GRID_SIZE};
    use vale_store::BorderStyle;
    for size in BOARDS {
        let mut h = feature_pad(size, BORDER);
        assert!(!frame(&h, 1).border.on, "{size:?}");
        assert!(control(&h, &field(BORDER_WIDTH)).is_none(), "{size:?}");
        tap(&mut h, BORDER);
        assert!(frame(&h, 1).border.on, "{size:?}");

        scroll_to(&mut h, BORDER_STYLES[1]);
        assert!(control(&h, SECOND_COLOR).is_none(), "{size:?}");
        tap(&mut h, BORDER_STYLES[1]);
        assert_eq!(frame(&h, 1).border.style, BorderStyle::Graduated);
        scroll_to(&mut h, SECOND_COLOR);
        tap(&mut h, SECOND_COLOR);
        let shade = format!("{SECOND_COLOR} shade");
        scroll_to(&mut h, &shade);
        check_controls(&h, "second color");
        let before = frame(&h, 1).border.color2;
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(frame(&h, 1).border.color2, before, "{size:?}");
        close_picker(&mut h);

        for (name, text) in [(BORDER_WIDTH, "5.6"), (BORDER_DISTANCE, "16.2")] {
            scroll_to(&mut h, &field(name));
            type_value(&mut h, name, text);
        }
        let b = &frame(&h, 1).border;
        let d = b.distances_mm[0];
        assert!(b.width_mm > 5.0 && d > 15.0, "{size:?}: {b:?}");
        assert_eq!(b.distances_mm, [d; 4], "{size:?}");
        assert_eq!(b.width_mm, 5.6, "{size:?}");
        assert_eq!((d * 2.0).round() / 2.0, d);
        check_controls(&h, "border");

        // One side can go inside the box.
        scroll_to(&mut h, DISTANCE_BY_SIDE);
        assert!(control(&h, &field(SIDE_DISTANCES[0])).is_none(), "{size:?}");
        tap(&mut h, DISTANCE_BY_SIDE);
        assert!(control(&h, &field(BORDER_DISTANCE)).is_none(), "{size:?}");
        scroll_to(&mut h, &field(SIDE_DISTANCES[0]));
        type_value(&mut h, SIDE_DISTANCES[0], "-60");
        let b = &frame(&h, 1).border;
        assert!(b.distances_mm[0] < -50.0, "{size:?}: {b:?}");
        assert_eq!(b.distances_mm[1..], [d; 3], "{size:?}");
        for name in &SIDE_DISTANCES[1..] {
            scroll_to(&mut h, &field(name));
            assert!(control(&h, &field(name)).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, "distance by side");
        // Off, all sides take the top distance.
        scroll_up_to(&mut h, DISTANCE_BY_SIDE);
        tap(&mut h, DISTANCE_BY_SIDE);
        let b = &frame(&h, 1).border;
        assert_eq!(b.distances_mm, [b.distances_mm[0]; 4], "{size:?}");

        scroll_to(&mut h, &field(BORDER_GAP));
        type_value(&mut h, BORDER_GAP, "5.6");
        let gap = frame(&h, 1).border.gap_mm;
        assert!(gap > 5.0, "{size:?}: {gap}");
        assert_eq!((gap * 4.0).round() / 4.0, gap);

        scroll_to(&mut h, BORDER_STROKE);
        assert!(
            control(&h, &field(BORDER_STROKE_WIDTH)).is_none(),
            "{size:?}"
        );
        tap(&mut h, BORDER_STROKE);
        assert!(frame(&h, 1).border.stroke, "{size:?}");
        scroll_to(&mut h, &field(BORDER_STROKE_WIDTH));
        type_value(&mut h, BORDER_STROKE_WIDTH, "2.6");
        let width = frame(&h, 1).border.stroke_width;
        assert_eq!(width, 2.6, "{size:?}");
        scroll_to(&mut h, STROKE_COLOR);
        tap(&mut h, STROKE_COLOR);
        let shade = format!("{STROKE_COLOR} shade");
        scroll_to(&mut h, &shade);
        let before = frame(&h, 1).border.stroke_color;
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(frame(&h, 1).border.stroke_color, before, "{size:?}");
        check_controls(&h, "border stroke");
        close_picker(&mut h);

        tap(&mut h, &format!("Back to {PROPERTIES}"));
        open_feature(&mut h, REFERENCE_GRID);
        assert!(control(&h, GRID_LABELS).is_none(), "{size:?}");
        tap(&mut h, REFERENCE_GRID);
        assert!(frame(&h, 1).border.grid, "{size:?}");
        scroll_to(&mut h, GRID_COLUMN_NAMES[1]);
        tap(&mut h, GRID_COLUMN_NAMES[1]);
        let columns = frame(&h, 1).border.grid_columns;
        assert_eq!(columns, vale_store::GridColumns::Numbers, "{size:?}");
        check_controls(&h, "reference grid");
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-frame-border");
        }

        scroll_to(&mut h, GRID_LABELS);
        tap(&mut h, GRID_LABELS);
        assert_eq!(h.state().atlas.grid, Some(frame(&h, 1).id));
        set_number(&mut h, GRID_SIZE, "24");
        assert!(frame(&h, 1).border.grid_text.size > 20.0, "{size:?}");
        check_controls(&h, "grid labels");

        // The grid turns off with the border, and the border turns on with
        // the grid.
        tap(&mut h, &format!("Back to {REFERENCE_GRID}"));
        assert_eq!(h.state().atlas.grid, None, "{size:?}");
        tap(&mut h, &format!("Back to {PROPERTIES}"));
        open_feature(&mut h, BORDER);
        tap(&mut h, BORDER);
        let b = &frame(&h, 1).border;
        assert!(!b.on && !b.grid, "{size:?}");
        tap(&mut h, &format!("Back to {PROPERTIES}"));
        open_feature(&mut h, REFERENCE_GRID);
        tap(&mut h, REFERENCE_GRID);
        let b = &frame(&h, 1).border;
        assert!(b.on && b.grid, "{size:?}");
        // The border works without the grid.
        scroll_to(&mut h, REFERENCE_GRID);
        tap(&mut h, REFERENCE_GRID);
        let b = &frame(&h, 1).border;
        assert!(b.on && !b.grid, "{size:?}");
        check_controls(&h, "border without grid");
    }
}

#[test]
fn the_paper_the_border_and_the_grid_survive_a_close_and_an_open() {
    use vale_app::ui::atlas::{
        edit_grid_text, set_border, set_border_distance, set_border_grid, set_border_stroke,
        set_border_style, set_paper,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let id = frame(&h, 0).id;
    let st = h.state_mut();
    set_paper(st, [0xf3, 0xef, 0xdf]);
    set_border(st, id, true);
    set_border_style(st, id, vale_store::BorderStyle::Graduated);
    set_border_distance(st, id, None, 4.0);
    set_border_distance(st, id, Some(0), -12.3);
    set_border_stroke(st, id, true);
    set_border_grid(st, id, true);
    vale_app::ui::atlas::set_border_gap(st, id, 2.6);
    vale_app::ui::atlas::set_grid_columns(st, id, vale_store::GridColumns::Numbers);
    edit_grid_text(st, id, true, |t| t.italic = true);
    h.run_steps(2);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    assert_eq!(doc.project.atlas.pages[0].paper, [0xf3, 0xef, 0xdf]);
    let f = doc.project.atlas.frame(id).unwrap();
    assert!(f.border.on && f.border.style == vale_store::BorderStyle::Graduated);
    assert_eq!(f.border.distances_mm, [-12.5, 4.0, 4.0, 4.0]);
    assert!(f.border.stroke && f.border.grid && f.border.grid_text.italic);
    assert_eq!(f.border.gap_mm, 2.5);
    assert_eq!(f.border.grid_columns, vale_store::GridColumns::Numbers);
}

#[test]
fn each_tap_on_a_zone_or_a_polygon_switch_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let area = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    h.state_mut().doc.set_label_classes(map, land, &[area]);
    h.state_mut().touch();
    h.state_mut().save_waiting().unwrap();
    let class = |h: &Pad| classes(h, map, "Land")[0].clone();
    show_tab(&mut h, FRAME_TABS[3]);
    open_land_placement(&mut h);
    let start = class(&h);
    scroll_to(&mut h, ZONES);
    tap(&mut h, ZONES);
    tap(&mut h, "Inside center");
    tap(&mut h, "Back to Land");
    scroll_to(&mut h, OVER_HOLES);
    tap(&mut h, OVER_HOLES);
    let c = class(&h);
    assert!(c.over_holes);
    assert_eq!(c.zones_inside[4], 2);

    tap(&mut h, "Undo");
    let c = class(&h);
    assert!(!c.over_holes);
    assert_eq!(c.zones_inside[4], 2);
    tap(&mut h, "Undo");
    assert_eq!(class(&h), start);
}
