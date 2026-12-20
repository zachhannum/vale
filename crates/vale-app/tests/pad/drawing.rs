//! The line and the polygon brushes.

use crate::*;

#[test]
fn the_vector_cell_is_the_line_cell_for_a_line_layer() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(LINE));
    for name in [SCULPT, TERRAIN, STRIP_SIZE, STRIP_STRENGTH] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The context strip shows the controls of the line tool only while it
    // is the tool.
    assert!(control(&h, SMOOTHING).is_none());
    assert!(!h.state().globe.lining());
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
    assert!(h.state().globe.lining());
    assert!(control(&h, SMOOTHING).is_some());
    // A finger turns the globe and draws no line.
    let center = h.state().globe.rect.center();
    let before = line_features(&h, rivers);
    drag(&mut h, center, center + vec2(120.0, 0.0), None);
    assert_eq!(line_features(&h, rivers), before);
    // A layer of points has no line tool.
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    assert_eq!(h.state().pad.vector_face, Some(vale_app::ui::pad::POINT));
    assert!(!h.state().globe.lining());
}

#[test]
fn a_line_stroke_is_one_feature_that_undo_removes_and_a_stroke_from_its_end_extends_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let before = line_features(&h, rivers);
    let saved = saves(&h);

    let center = h.state().globe.rect.center();
    let (from, to) = (center + vec2(-150.0, 40.0), center + vec2(150.0, -40.0));
    line_stroke(&mut h, from, to);
    let after = line_features(&h, rivers);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after[..before.len()], before[..]);
    let line = after.last().unwrap().clone();
    assert!(before.iter().all(|f| f.uuid() != line.uuid()));
    let vale_store::Geometry::Lines(parts) = &line.geometry else {
        panic!("not a line");
    };
    assert_eq!(parts.len(), 1);
    // The line runs from the start of the stroke to its end.
    let globe = &h.state().globe;
    let ends = [parts[0][0], parts[0][parts[0].len() - 1]];
    let [start, end] = ends.map(|p| {
        let dir = vale_app::globe::math::lonlat_to_dir(p[0], p[1]);
        globe.view.project(globe.rect, dir).unwrap()
    });
    assert!(start.distance(from) < 0.5 && end.distance(to) < 0.5);
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, rivers), after);

    // A stroke that starts near the end of the line extends it.
    line_stroke(&mut h, end + vec2(4.0, 3.0), end + vec2(60.0, 80.0));
    let extended = line_features(&h, rivers);
    assert_eq!(extended.len(), after.len());
    let joined = extended.last().unwrap();
    assert_eq!(joined.uuid(), line.uuid());
    let vale_store::Geometry::Lines(joined_parts) = &joined.geometry else {
        panic!("not a line");
    };
    assert_eq!(joined_parts[0][..parts[0].len()], parts[0][..]);
    assert!(joined_parts[0].len() > parts[0].len());
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), after);
}

#[test]
fn a_fitted_line_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().globe.set_face_size(256);
    h.state_mut().add_height();
    h.run_steps(2);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.fit_layer.is_some());
    tap(&mut h, TERRAIN_FIT);
    assert!(h.state().globe.line.fit);
    let before = line_features(&h, rivers);
    let saved = saves(&h);

    let center = h.state().globe.rect.center();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let after = line_features(&h, rivers);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, rivers), after);
}

#[test]
fn the_draw_cell_is_the_polygon_cell_for_a_polygon_layer() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let areas = h
        .state_mut()
        .doc
        .add_layer(vale_store::GeometryKind::Polygon);
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(POLYGON));
    assert!(control(&h, SMOOTHING).is_none());
    assert!(control(&h, vale_app::ui::pad::POLYGON_MODE).is_none());
    assert!(!h.state().globe.filling());
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Polygon);
    assert!(h.state().globe.filling());
    assert!(control(&h, SMOOTHING).is_some());
    assert!(control(&h, vale_app::ui::pad::POLYGON_MODE).is_some());
    // In a line layer, the tool draws lines.
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(h.state().globe.lining());
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.run_steps(2);
    assert!(h.state().globe.filling());
}

#[test]
fn a_polygon_stroke_is_one_feature_that_undo_removes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let areas = h
        .state_mut()
        .doc
        .add_layer(vale_store::GeometryKind::Polygon);
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.step();
    let now = std::time::Instant::now();
    h.state_mut().save_tick(false, now);
    h.state_mut()
        .save_tick(false, now + std::time::Duration::from_secs(5));
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.snap.on = false;
    let saved = saves(&h);

    // Three sides of a square. The polygon closes the fourth side.
    let c = h.state().globe.rect.center();
    let corners = [
        vec2(-80.0, -80.0),
        vec2(-80.0, 80.0),
        vec2(80.0, 80.0),
        vec2(80.0, -80.0),
    ];
    pen_path(&mut h, &corners.map(|v| c + v));
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let after = line_features(&h, areas);
    assert_eq!(after.len(), 1);
    let vale_store::Geometry::Polygons(polygons) = &after[0].geometry else {
        panic!("not a polygon");
    };
    assert_eq!(polygons.len(), 1);
    // The fourth side is the short arc between the ends of the stroke, and
    // the middle of the square is inside.
    use vale_app::globe::math::{cross, dot, lonlat_to_dir, normalize};
    let globe = &h.state().globe;
    let dirs: Vec<[f64; 3]> = polygons[0][0]
        .iter()
        .map(|p| lonlat_to_dir(p[0], p[1]))
        .collect();
    let ring: Vec<Pos2> = dirs
        .iter()
        .map(|&d| globe.view.project(globe.rect, d).unwrap())
        .collect();
    let at = |v: egui::Vec2| ring.iter().position(|p| p.distance(c + v) < 0.5);
    let (start, end) = (at(corners[0]).unwrap(), at(corners[3]).unwrap());
    let normal = normalize(cross(dirs[end], dirs[start]));
    let n = ring.len() - 1;
    let mut k = end;
    while k != start {
        assert!(dot(dirs[k], normal).abs() < 1e-9, "{ring:?}");
        k = (k + 1) % n;
    }
    let middle = globe.view.unproject(globe.rect, c).unwrap();
    let rings = [vale_app::globe::vector::ring(&polygons[0][0], false)];
    assert!(vale_app::globe::vector::contains(&rings, middle));
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert!(line_features(&h, areas).is_empty());
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, areas), after);
}

#[test]
fn a_line_layer_offers_length_not_area() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, SEARCH_FIELDS};
    for (word, shown) in [("Area", false), ("Perimeter", false), ("Length", true)] {
        let mut h = pad(BOARDS[0]);
        let rivers = vector(&h, "Rivers");
        open_rule(&mut h, "Rivers", "Default");
        scroll_to_control(&mut h, ADD_CONDITION);
        tap(&mut h, ADD_CONDITION);
        scroll_to_control(&mut h, "Field 1");
        tap(&mut h, "Field 1");
        type_text(&mut h, SEARCH_FIELDS, word);
        assert_eq!(control(&h, word).is_some(), shown, "{word}");
        if shown {
            tap(&mut h, word);
            let text = filter_text(&h, rivers);
            assert_eq!(text.as_deref(), Some("line_length('km') = 0"));
        }
    }
}

#[test]
fn add_grows_only_the_polygon_that_the_stroke_reaches_first() {
    use vale_app::globe::combine::PolygonMode;
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    // A second polygon east of the square.
    let east = vec![[20.0, -25.0], [30.0, -25.0], [30.0, -12.0], [20.0, -12.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![east]]), Default::default());
    let east = FeatureRef {
        layer: id,
        uuid: feature.uuid(),
    };
    assert!(h.state_mut().doc.project.add_feature(id, feature));
    select_layer(&mut h, id);
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    h.state_mut().globe.snap.on = false;
    let before = geometry_of(&h, east);
    // From the gap, west into the square, and then east into the other
    // polygon.
    pen_way(
        &mut h,
        &[
            [15.0, -20.0],
            [5.0, -20.0],
            [5.0, -17.0],
            [25.0, -17.0],
            [25.0, -20.0],
        ],
    );
    h.run_steps(3);
    assert!(inside_polygon(&geometry_of(&h, picks.polygon), 15.0, -18.5));
    assert_eq!(geometry_of(&h, east), before);
    assert_eq!(line_features(&h, id).len(), 2);
}

#[test]
fn add_and_subtract_change_polygons_in_one_undo_step_each() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let stroke = |h: &mut Pad, way: &[[f64; 2]]| {
        let saved = saves(h);
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        assert_eq!(saves(h), saved + 1);
        assert_eq!(line_features(h, picks.polygon.layer).len(), 1);
        geometry_of(h, picks.polygon)
    };
    let undo_redo = |h: &mut Pad, before: &vale_store::Geometry, after: &vale_store::Geometry| {
        tap(h, "Undo");
        assert_eq!(&geometry_of(h, picks.polygon), before);
        tap(h, "Redo");
        assert_eq!(&geometry_of(h, picks.polygon), after);
    };

    // Add, from the east into the square and back out. The stroke starts
    // away from the polygon.
    let added = stroke(
        &mut h,
        &[[16.0, -18.0], [5.0, -18.0], [5.0, -14.0], [16.0, -14.0]],
    );
    assert!(inside_polygon(&added, 13.0, -16.0));
    assert!(inside_polygon(&added, -5.0, -20.0));
    undo_redo(&mut h, &before, &added);

    // Subtract, through the polygon.
    h.state_mut().globe.line.polygon_mode = PolygonMode::Subtract;
    let cut = stroke(
        &mut h,
        &[[-2.0, -28.0], [2.0, -28.0], [2.0, -9.0], [-2.0, -9.0]],
    );
    let vale_store::Geometry::Polygons(parts) = &cut else {
        panic!("not a polygon");
    };
    assert_eq!(parts.len(), 2);
    assert!(!inside_polygon(&cut, 0.0, -18.0));
    assert!(inside_polygon(&cut, -6.0, -18.0));
    undo_redo(&mut h, &added, &cut);

    // Subtract inside the polygon cuts a hole.
    let holed = stroke(
        &mut h,
        &[[-8.0, -22.0], [-4.0, -22.0], [-4.0, -16.0], [-8.0, -16.0]],
    );
    let vale_store::Geometry::Polygons(parts) = &holed else {
        panic!("not a polygon");
    };
    assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), 3);
    assert!(!inside_polygon(&holed, -6.0, -19.0));
    assert!(inside_polygon(&holed, -9.0, -19.0));
    undo_redo(&mut h, &cut, &holed);
}

#[test]
fn undo_of_subtract_selects_the_key_and_the_cut_polygon_again() {
    use vale_app::ui::select::{SUBTRACT, Selectable};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let country = picks.polygon;
    let state = h.state_mut();
    let water = state.doc.add_layer(GeometryKind::Polygon);
    let lake = vec![vec![
        [-4.0, -21.0],
        [4.0, -21.0],
        [4.0, -16.0],
        [-4.0, -16.0],
    ]];
    let lake = Feature::new(Geometry::Polygons(vec![lake]), Default::default());
    let uuid = lake.uuid();
    assert!(state.doc.project.add_feature(water, lake));
    let lake = FeatureRef { layer: water, uuid };
    state.selectable = Selectable::Layers([country.layer, water].into());
    state.set_feature_selection(vec![country, lake]);
    state.key = Some(lake);
    step_and_save(&mut h, false);
    // The styles of the new layer wait for their save.
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, country);
    tap(&mut h, SUBTRACT);
    step_and_save(&mut h, false);
    assert_ne!(geometry_of(&h, country), before);
    h.state_mut().set_feature_selection(Vec::new());
    step_and_save(&mut h, false);
    tap(&mut h, "Undo");
    step_and_save(&mut h, false);
    assert_eq!(geometry_of(&h, country), before);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), Some(lake));
}

#[test]
fn a_stroke_of_the_polygon_brush_is_one_feature_that_undo_removes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let saved = saves(&h);
    let layer = picks.polygon.layer;

    // A band from west to east, north of the square.
    pen_way(&mut h, &[[-8.0, -5.0], [8.0, -5.0]]);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, layer);
    assert_eq!(features.len(), 2);
    let band = &features[1].geometry;
    assert!(inside_polygon(band, 0.0, -5.0));
    assert!(inside_polygon(band, 0.0, -5.8));
    assert!(inside_polygon(band, -8.8, -5.0));
    assert!(!inside_polygon(band, 0.0, -6.3));
    assert!(!inside_polygon(band, -9.3, -5.0));

    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, layer).len(), 1);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, layer).len(), 2);
}

#[test]
fn add_and_subtract_with_the_polygon_brush_take_one_undo_step_each() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let stroke = |h: &mut Pad, way: &[[f64; 2]]| {
        let saved = saves(h);
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        assert_eq!(saves(h), saved + 1);
        assert_eq!(line_features(h, picks.polygon.layer).len(), 1);
        geometry_of(h, picks.polygon)
    };
    let undo_redo = |h: &mut Pad, before: &vale_store::Geometry, after: &vale_store::Geometry| {
        tap(h, "Undo");
        assert_eq!(&geometry_of(h, picks.polygon), before);
        tap(h, "Redo");
        assert_eq!(&geometry_of(h, picks.polygon), after);
    };

    // Add, from the square out to the east. The band joins the square.
    let added = stroke(&mut h, &[[5.0, -18.0], [16.0, -18.0]]);
    assert!(inside_polygon(&added, 14.0, -18.0));
    assert!(inside_polygon(&added, 16.8, -18.0));
    assert!(!inside_polygon(&added, 14.0, -19.5));
    undo_redo(&mut h, &before, &added);

    // Subtract, a channel through the square.
    h.state_mut().globe.line.polygon_mode = PolygonMode::Subtract;
    let cut = stroke(&mut h, &[[0.0, -28.0], [0.0, -9.0]]);
    let vale_store::Geometry::Polygons(parts) = &cut else {
        panic!("not a polygon");
    };
    assert_eq!(parts.len(), 2);
    assert!(!inside_polygon(&cut, 0.0, -18.0));
    assert!(!inside_polygon(&cut, 0.8, -18.0));
    assert!(inside_polygon(&cut, 1.3, -18.0));
    screenshot::save(&mut h, "pad-polygon-brush-subtract");
    undo_redo(&mut h, &added, &cut);
}

#[test]
fn in_add_the_polygon_brush_paints_a_new_feature_and_then_joins_it() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    assert_eq!(h.state().globe.line.polygon_mode, PolygonMode::Add);
    set_brush_degrees(&mut h, 1.0);
    let layer = picks.polygon.layer;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let paint = |h: &mut Pad, way: &[[f64; 2]]| {
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        line_features(h, layer)
    };

    // A stroke that touches no polygon is a new feature.
    let features = paint(&mut h, &[[-8.0, -5.0], [8.0, -5.0]]);
    assert_eq!(features.len(), 2);
    let band = features[1].uuid();
    // A stroke from the band joins it.
    let features = paint(&mut h, &[[0.0, -5.0], [0.0, -1.0]]);
    assert_eq!(features.len(), 2);
    let joined = &features.iter().find(|f| f.uuid() == band).unwrap().geometry;
    assert!(inside_polygon(joined, 0.0, -2.0));
    assert!(inside_polygon(joined, -7.0, -5.0));
    // A stroke inside the square changes nothing.
    let square = geometry_of(&h, picks.polygon);
    let features = paint(&mut h, &[[-3.0, -18.0], [3.0, -18.0]]);
    assert_eq!(features.len(), 2);
    assert_eq!(geometry_of(&h, picks.polygon), square);
    tap(&mut h, "Undo");
    let features = line_features(&h, layer);
    let band_geometry = &features.iter().find(|f| f.uuid() == band).unwrap().geometry;
    assert!(!inside_polygon(band_geometry, 0.0, -2.0));

    // A switch back to the brush chooses Add again.
    h.state_mut().globe.line.polygon_mode = PolygonMode::New;
    choose_polygon_brush(&mut h);
    assert_eq!(h.state().globe.line.polygon_mode, PolygonMode::Add);
}
