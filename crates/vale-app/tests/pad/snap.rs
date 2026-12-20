//! The snap settings of the brushes.

use crate::*;

/// A `quick_tap` of the pen.
fn quick_pen_tap(h: &mut Pad, name: &str) {
    quick_touch(h, name, Some(0.5));
}

#[test]
fn a_short_swipe_snaps_shut() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        swipe(&mut h, "Land", -30.0);
        assert_eq!(layer_list(&h).open, None, "{what}");
        assert!(control(&h, "Delete Land").is_none(), "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        assert_eq!(layer_names(&h).len(), 4, "{what}");

        // A tap on the body of an open row shuts it, and a press elsewhere
        // shuts it.
        swipe(&mut h, "Land", -120.0);
        assert!(layer_list(&h).open.is_some(), "{what}");
        tap(&mut h, "Layer Land");
        assert_eq!(layer_list(&h).open, None, "{what}");
        swipe(&mut h, "Land", -120.0);
        tap(&mut h, "Layer Places");
        assert_eq!(layer_list(&h).open, None, "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        // Only one row is open.
        swipe(&mut h, "Land", -120.0);
        swipe(&mut h, "Places", -120.0);
        let open = layer_list(&h).open.map(|s| s.row);
        assert_eq!(open, Some(vector(&h, "Places")), "{what}");
        assert!(control(&h, "Delete Land").is_none(), "{what}");
        assert_eq!(layer_names(&h).len(), 4, "{what}");
    }
}

#[test]
fn the_radius_slider_snaps_to_the_known_radii() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().world_form = Some(WorldForm::new_world());
        h.run_steps(2);
        check_form(&h, &format!("{size:?} slider"));
        let slider = control(&h, RADIUS_SLIDER).unwrap();
        let (left, width) = (
            slider.left() + TRACK_INSET,
            slider.width() - 2.0 * TRACK_INSET,
        );
        let at = |km: f64| pos2(left + radius_fraction(km) as f32 * width, slider.center().y);
        let radius = |h: &Pad| h.state().world_form.as_ref().unwrap().radius_km().unwrap();

        // A drag to a place near Mars gives the radius of Mars.
        drag(&mut h, at(6371.0), at(3389.5) + vec2(3.0, 0.0), None);
        assert_eq!(radius(&h), 3389.5, "{size:?}");
        let form = h.state().world_form.as_ref().unwrap();
        assert_eq!((form.radius.as_str(), form.preset()), ("3389.5", Some(1)));
        // A place off the presets gives a round value.
        drag(&mut h, at(3389.5), at(12_000.0), None);
        let km = radius(&h);
        assert!(10_000.0 < km && km < 14_000.0, "{size:?}: {km}");
        assert_eq!(three_significant(km).parse::<f64>().unwrap(), km);
        assert_eq!(h.state().world_form.as_ref().unwrap().preset(), None);
        // The end of the slider is its upper limit.
        drag(
            &mut h,
            at(km),
            pos2(slider.right(), slider.center().y),
            None,
        );
        assert_eq!(radius(&h), 20_000.0);
        // A touch with no drag does not move the radius.
        let (pos, phase) = (at(3389.5), egui::TouchPhase::Start);
        touch(&mut h, phase, pos, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, pos, None);
        h.run_steps(3);
        assert_eq!(radius(&h), 20_000.0);
        drag_radius(&mut h, 1737.4);
        assert_eq!(radius(&h), 1737.4);
        // A typed value can be outside the limits of the slider.
        type_text(&mut h, "Radius (km)", "250");
        assert_eq!(radius(&h), 250.0, "{size:?}");
    }
}

/// Pulls an open sheet up to its full height.
fn raise_sheet(h: &mut Pad) {
    if let Some(sheet) = h.state().pad.rects.unwrap().sheet {
        let bar = pos2(sheet.center().x, sheet.top() + 26.0);
        drag(h, bar, pos2(bar.x, 0.0), None);
    }
}

#[test]
fn the_snap_controls_work_with_a_pen_a_finger_and_a_mouse() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, _) = line_pad(size);
        if matches!(h.state().pad.rects.unwrap().brush_card, BrushCard::Full(_)) {
            assert!(h.state().globe.snap.on, "{what}");
            quick_tap(&mut h, SNAP);
            assert!(!h.state().globe.snap.on, "{what}");
            quick_pen_tap(&mut h, SNAP);
            assert!(h.state().globe.snap.on, "{what}");
            click(&mut h, SNAP);
            assert!(!h.state().globe.snap.on, "{what}");
            quick_tap(&mut h, SNAP);
        }
        open_snap(&mut h);
        check_controls(&h, &format!("{what} with the snap controls"));
        screenshot::save(&mut h, &format!("pad-snap-{}", size.0));
        let on = |h: &Pad| h.state().globe.snap.on;
        assert!(on(&h), "{what}");
        tap(&mut h, SNAPPING);
        assert!(!on(&h), "{what}: after a finger");
        pen_tap(&mut h, SNAPPING);
        assert!(on(&h), "{what}: after a pen");
        click(&mut h, SNAPPING);
        assert!(!on(&h), "{what}: after a mouse");
        tap(&mut h, SNAPPING);
        slide_to_end(&mut h, SNAP_DISTANCE, false);
        assert_eq!(h.state().globe.snap.distance, 4.0, "{what}");
        slide_to_end(&mut h, SNAP_DISTANCE, true);
        assert_eq!(h.state().globe.snap.distance, 32.0, "{what}");
    }
}

#[test]
fn a_long_press_on_snap_opens_the_snap_panel() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let check = |h: &mut Pad, what: &str| {
        h.state_mut().pad.close(Panel::Snap);
        h.run_steps(2);
        let on = h.state().globe.snap.on;
        long_press(h, SNAP);
        assert!(h.state().pad.is_open(Panel::Snap), "{what}");
        assert_eq!(
            h.state().globe.snap.on,
            on,
            "{what}: the hold changed Snapping"
        );
        assert!(h.state().pad.flyouts.tip.is_none(), "{what}");
        // A tap still changes Snapping.
        quick_tap(h, SNAP);
        assert_eq!(h.state().globe.snap.on, !on, "{what}: a tap");
        quick_tap(h, SNAP);
        assert!(h.state().pad.is_open(Panel::Snap), "{what}");
    };
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.lining());
    check(&mut h, "the line tool");
    select_layer(&mut h, picks.polygon.layer);
    assert!(h.state().globe.filling());
    check(&mut h, "the polygon tool");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&mut h, "the point tool");
    select_layer(&mut h, picks.polygon.layer);
    choose_split(&mut h);
    check(&mut h, "Split");
    choose_vertex(&mut h);
    check(&mut h, "Vertex");
    scroll_strip_to(&mut h, MEASURE);
    quick_tap(&mut h, MEASURE);
    assert!(h.state().globe.measuring());
    check(&mut h, "Measure");
}

#[test]
fn the_snap_panel_lists_its_rows_in_the_drawn_order() {
    use vale_app::ui::pad::{SNAP_POINTS, SNAP_VERTICES, snap_target_name};
    let size = BOARDS[0];
    let (mut h, lines) = line_pad(size);
    let world = h.state().doc.project.world_collection();
    let rivers = vector(&h, "Rivers");
    let places = vector(&h, "Places");
    let ids: Vec<_> = (h.state().doc.project.layers().iter())
        .map(|l| l.id)
        .collect();
    for id in ids {
        let shown = [lines, rivers, places].contains(&id);
        h.state_mut().doc.project.set_layer_visible(id, shown);
    }
    // Rivers goes into a collection on top of World, below Places there.
    let x = h.state_mut().add_collection_with("Top", places).unwrap();
    assert!(h.state_mut().set_in_collection(x, rivers, true));
    assert!(h.state_mut().move_in_collection(x, rivers, 0));
    // Places goes below Rivers in World, so the records disagree.
    assert!(h.state_mut().move_in_collection(world, places, 0));
    h.state_mut().pad.close(Panel::Layers);
    h.state_mut().pad.layer = None;
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.run_steps(2);
    if !h.state().globe.lining() {
        quick_tap(&mut h, VECTOR);
    }
    open_snap(&mut h);
    raise_sheet(&mut h);
    let name = |h: &Pad, id| h.state().doc.project.layer(id).unwrap().name.clone();
    let top = |h: &Pad, id| {
        let label = match id == places {
            true => SNAP_POINTS,
            false => SNAP_VERTICES,
        };
        let row = snap_target_name(label, &name(h, id));
        control(h, &row).map(|r| r.top())
    };
    let (active, below, above) = (top(&h, lines), top(&h, rivers), top(&h, places));
    assert!(
        active < below && below < above,
        "{active:?} {below:?} {above:?}"
    );

    // A layer only in a collection that is not checked has no row.
    assert!(h.state_mut().set_in_collection(world, places, false));
    assert!(h.state_mut().check_collection(x, false));
    h.run_steps(2);
    assert!(top(&h, places).is_none());
    assert!(top(&h, rivers).is_some());
}

#[test]
fn the_snap_panel_lists_the_active_layer_first_then_the_visible_layers_with_their_toggles() {
    use vale_app::ui::pad::{SNAP_EDGES, SNAP_STOPS, SNAP_VERTICES, snap_target_name};
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(64, 32);
    let png = images::write_png(&dir.path().join("plates.png"), &picture);
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, lines) = line_pad(size);
        show_as(h.state_mut(), RasterDisplay::Bands);
        let rivers = vector(&h, "Rivers");
        let height = h.state().doc.project.rasters()[0].id;
        let height = h.state().doc.project.raster_layer(height).unwrap().id;
        // The other layers are hidden, and an image layer has no rows.
        let ids: Vec<_> = h
            .state()
            .doc
            .project
            .layers()
            .iter()
            .map(|l| l.id)
            .collect();
        for id in ids {
            let shown = [lines, rivers, height].contains(&id);
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.state_mut()
            .run_action(Action::ImportImageLayer(png.clone()));
        h.run_steps(2);
        h.state_mut().pad.close(Panel::Layers);
        h.state_mut().pad.layer = None;
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        if !h.state().globe.lining() {
            quick_tap(&mut h, VECTOR);
        }
        open_snap(&mut h);
        raise_sheet(&mut h);
        check_controls(&h, &format!("{what} with the Snap panel"));
        screenshot::save(&mut h, &format!("pad-snap-panel-{}", size.0));
        let project = &h.state().doc.project;
        let name = |id| project.layer(id).unwrap().name.clone();
        let image = project.layers().iter().find(|l| l.image().is_some());
        let image = image.unwrap().name.clone();
        // The active layer is first, then the other visible layers in the
        // order of the layer list. Each row has the toggles of its layer.
        let mut layers: Vec<_> = (project.layers().iter())
            .filter(|l| l.visible && l.image().is_none())
            .collect();
        let at = layers.iter().position(|l| l.id == lines).unwrap();
        let active = layers.remove(at);
        layers.insert(0, active);
        let rows: Vec<Vec<String>> = (layers.iter())
            .map(|layer| {
                let toggles: &[&str] = match layer.raster() {
                    Some(_) => &[SNAP_STOPS],
                    None => &[SNAP_VERTICES, SNAP_EDGES],
                };
                (toggles.iter())
                    .map(|label| snap_target_name(label, &layer.name))
                    .collect()
            })
            .collect();
        assert_eq!(rows.len(), 3, "{what}");
        for label in [SNAP_VERTICES, SNAP_STOPS] {
            assert!(
                control(&h, &snap_target_name(label, &image)).is_none(),
                "{what}"
            );
        }
        let rect = |row: &String| control(&h, row).unwrap_or_else(|| panic!("{what}: {row}"));
        let tops: Vec<f32> = (rows.iter())
            .map(|row| {
                let rects: Vec<Rect> = row.iter().map(rect).collect();
                // The toggles of a layer are on one line, from the left.
                assert!(rects.windows(2).all(|r| r[0].top() == r[1].top()), "{what}");
                assert!(
                    rects.windows(2).all(|r| r[0].right() < r[1].left()),
                    "{what}"
                );
                rects[0].top()
            })
            .collect();
        assert!(tops.windows(2).all(|t| t[0] < t[1]), "{what}: {rows:?}");
        // A layer snaps to itself, and a switch changes a target of the
        // active layer.
        assert_eq!(snap_types(&h, lines, lines), [true, true, false], "{what}");
        assert_eq!(snap_types(&h, lines, rivers), [false; 3], "{what}");
        let vertices = snap_target_name(SNAP_VERTICES, &name(rivers));
        let edges = snap_target_name(SNAP_EDGES, &name(rivers));
        let stops = snap_target_name(SNAP_STOPS, &name(height));
        assert_eq!(toggled(&h, &vertices), Some(false), "{what}");
        tap(&mut h, &vertices);
        assert_eq!(
            snap_types(&h, lines, rivers),
            [true, false, false],
            "{what}"
        );
        pen_tap(&mut h, &edges);
        assert_eq!(snap_types(&h, lines, rivers), [true, true, false], "{what}");
        click(&mut h, &vertices);
        assert_eq!(
            snap_types(&h, lines, rivers),
            [false, true, false],
            "{what}"
        );
        tap(&mut h, &stops);
        assert_eq!(
            snap_types(&h, lines, height),
            [false, false, true],
            "{what}"
        );
        assert!(
            h.state().globe.snap.targets.edges.contains(&rivers),
            "{what}"
        );
        // Another layer has its own targets.
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.run_steps(2);
        assert_eq!(toggled(&h, &edges), Some(true), "{what}");
        assert_eq!(snap_types(&h, rivers, lines), [false; 3], "{what}");
        // The switch of a raster layer that does not show bands is off.
        let other = RasterDisplay::ALL
            .into_iter()
            .find(|d| *d != RasterDisplay::Bands);
        show_as(h.state_mut(), other.unwrap());
        h.run_steps(2);
        assert!(control(&h, &stops).is_none(), "{what}");
        assert!(disabled(&h, &stops), "{what}");
    }
}

#[test]
fn the_snap_panel_shows_a_hint_with_no_active_layer_or_an_image_layer() {
    use vale_app::ui::pad::{NO_SNAP_LAYER, SNAP_VERTICES, snap_target_name};
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(64, 32);
    let png = images::write_png(&dir.path().join("plates.png"), &picture);
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let name = h.state().doc.project.layer(rivers).unwrap().name.clone();
    let row = snap_target_name(SNAP_VERTICES, &name);
    h.state_mut().select(None);
    h.run_steps(2);
    open_panel(&mut h, panels_menu::SNAP_TILE);
    assert!(h.state().pad.is_open(Panel::Snap));
    assert!(h.query_by_label(NO_SNAP_LAYER).is_some());
    assert!(control(&h, &row).is_none());
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(h.query_by_label(NO_SNAP_LAYER).is_none());
    assert!(control(&h, &row).is_some());
    h.state_mut().run_action(Action::ImportImageLayer(png));
    h.run_steps(2);
    let image = h.state().doc.project.images()[0].id;
    h.state_mut().select(Some(LayerRef::Image(image)));
    h.state_mut().pad.open(Panel::Snap);
    h.run_steps(2);
    assert!(h.state().pad.shows(Panel::Snap));
    assert!(h.query_by_label(NO_SNAP_LAYER).is_some());
    assert!(control(&h, &row).is_none());
}

/// Draws along the longest river, a few points to one side. Returns the
/// river vertices that the stroke goes along, and the new line.
fn stroke_along_a_river(snap: bool) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let (mut h, lines) = line_pad(BOARDS[0]);
    h.state_mut().globe.snap.on = snap;
    let rivers = vector(&h, "Rivers");
    let types = vale_store::SnapTypes {
        vertices: true,
        edges: true,
        stops: false,
    };
    h.state_mut().set_snap_target(lines, rivers, types);
    let longest = line_features(&h, rivers)
        .into_iter()
        .filter_map(|f| match f.geometry {
            vale_store::Geometry::Lines(parts) => parts.into_iter().next(),
            _ => None,
        })
        .max_by_key(|part| part.len())
        .unwrap();
    let mid = longest.len() / 2;
    let way = longest[mid - 3..=mid + 3].to_vec();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(way[3][0], way[3][1]);
    let dir = |p: [f64; 2]| vale_app::globe::math::lonlat_to_dir(p[0], p[1]);
    let span = |g: &vale_app::globe::Globe| {
        let a = g.view.project(g.rect, dir(way[0])).unwrap();
        let b = g.view.project(g.rect, dir(way[6])).unwrap();
        a.distance(b)
    };
    globe.view.zoom = (300.0 / f64::from(span(globe))).min(40.0);
    h.run_steps(2);
    let globe = &h.state().globe;
    let points: Vec<Pos2> = way
        .iter()
        .map(|&p| globe.view.project(globe.rect, dir(p)).unwrap() + vec2(0.0, 3.0))
        .collect();
    let before = line_features(&h, lines).len();
    pen_path(&mut h, &points);
    let after = line_features(&h, lines);
    assert_eq!(after.len(), before + 1);
    let vale_store::Geometry::Lines(parts) = &after[before].geometry else {
        panic!("not a line");
    };
    (way, parts.concat())
}

#[test]
fn a_pen_stroke_along_a_river_traces_it() {
    let (way, line) = stroke_along_a_river(true);
    for p in &way[1..way.len() - 1] {
        assert!(line.contains(p), "{p:?} is not in {line:?}");
    }
}

#[test]
fn with_snapping_off_a_stroke_along_a_river_does_not_trace_it() {
    let (way, line) = stroke_along_a_river(false);
    for p in &way {
        assert!(!line.contains(p), "{p:?} is in the line");
    }
}

#[test]
fn a_new_point_snaps_to_a_vertex() {
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let target = match &line_features(&h, places)[0].geometry {
        vale_store::Geometry::Points(points) => points[0],
        _ => panic!("not a point"),
    };
    // The towns near the target are far apart at this zoom.
    let view = GlobeView::centered(target[0], target[1]);
    h.state_mut().globe.view = GlobeView { zoom: 20.0, ..view };
    h.run_steps(2);
    let dir = vale_app::globe::math::lonlat_to_dir(target[0], target[1]);
    let at = h.state().globe.project(dir).unwrap();
    pen_tap_at(&mut h, at + vec2(1.0, 1.0));
    let features = line_features(&h, places);
    let vale_store::Geometry::Points(points) = &features.last().unwrap().geometry else {
        panic!("not a point");
    };
    assert_eq!(points[0], target);
}

#[test]
fn the_brush_button_of_the_measure_card_opens_the_snap_hint() {
    use vale_app::ui::pad::SNAP_HINT;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let points = h.state_mut().doc.add_layer(vale_store::GeometryKind::Point);
        h.state_mut().select(Some(LayerRef::Vector(points)));
        h.run_steps(2);
        scroll_strip_to(&mut h, MEASURE);
        quick_tap(&mut h, MEASURE);
        tap(&mut h, "Brush settings");
        assert!(h.state().pad.is_open(Panel::Brush), "{what}");
        assert!(h.query_by_label(SNAP_HINT).is_some(), "{what}");
        for name in [SNAPPING, SNAP_DISTANCE, "Brush size"] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what} with the Brush panel"));
    }
}

#[test]
fn the_brush_panel_has_no_snap_settings() {
    use vale_app::ui::pad::SNAP_HINT;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let check = |h: &mut Pad, hint: bool, what: &str| {
        h.state_mut().pad.open(Panel::Brush);
        h.run_steps(2);
        for name in [SNAPPING, SNAP_DISTANCE] {
            assert!(control(h, name).is_none(), "{what}: {name}");
        }
        assert_eq!(h.query_by_label(SNAP_HINT).is_some(), hint, "{what}");
    };
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    check(&mut h, false, "the line tool");
    select_layer(&mut h, picks.polygon.layer);
    check(&mut h, false, "the polygon tool");
    choose_split(&mut h);
    check(&mut h, false, "Split");
    choose_vertex(&mut h);
    check(&mut h, false, "Vertex");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&mut h, true, "the point tool");
    h.state_mut().pad.close(Panel::Brush);
    h.run_steps(2);
    scroll_strip_to(&mut h, MEASURE);
    quick_tap(&mut h, MEASURE);
    check(&mut h, true, "Measure");
}

#[test]
fn a_vertex_snaps_to_a_vertex_and_an_edge_and_the_targets_apply() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    h.state_mut().globe.vertex.shared = false;
    let east = vec![[14.0, -25.0], [30.0, -25.0], [30.0, -12.0], [14.0, -12.0]];
    add_feature(
        &mut h,
        picks.polygon.layer,
        vale_store::Geometry::Polygons(vec![vec![east]]),
    );
    h.state_mut().globe.snap.on = true;
    let corner = [10.0, -12.0];
    let cases = [
        // To the corner of the other square.
        ([14.0, -12.0], true, true, Some([14.0, -12.0])),
        ([14.0, -12.0], false, false, None),
        // To its west edge.
        ([14.0, -18.0], false, true, Some([14.0, -18.0])),
        ([14.0, -18.0], false, false, None),
    ];
    for (target, vertices, edges, want) in cases {
        let layer = picks.polygon.layer;
        let types = vale_store::SnapTypes {
            vertices,
            edges,
            stops: false,
        };
        h.state_mut().set_snap_target(layer, layer, types);
        let before = geometry_of(&h, picks.polygon);
        let from = screen_at(&h, corner[0], corner[1]);
        let to = screen_at(&h, target[0], target[1]) + vec2(-4.0, 3.0);
        drag(&mut h, from, to, Some(0.5));
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        let moved = ring
            .iter()
            .copied()
            .find(|v| !outer_ring(&before).contains(v))
            .unwrap();
        match want {
            Some(w) if vertices => assert_eq!(moved, w),
            Some(w) => {
                assert!((moved[0] - w[0]).abs() < 1e-6, "{moved:?} is on the edge");
                assert!(near(moved, w, 1.0), "{moved:?}");
            }
            None => assert!(
                (moved[0] - target[0]).abs() > 0.05,
                "{moved:?} did not snap"
            ),
        }
        h.state_mut().undo();
        h.run_steps(2);
    }
}
