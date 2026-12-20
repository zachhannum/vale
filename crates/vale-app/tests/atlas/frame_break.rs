//! The frame breaks.

use crate::*;

const FRAME_BREAK_RED: [u8; 3] = [220, 20, 20];

/// A pad with one frame from 40 to 200 mm across and 40 to 160 mm down, on
/// a page of 72 dpi. A red polygon layer has a box from 150 to 260 mm across
/// and 90 to 110 mm down, and the frame breaks out with it at 10 mm.
fn layer_frame_break_pad() -> Pad {
    let mut h = pad();
    add_frame(&mut h);
    let s = h.state_mut();
    atlas::edit_page(s, |p| {
        p.dpi = 72;
        let f = &mut p.frames[0];
        f.shape = FrameShape::Rectangle([40.0, 40.0, 200.0, 160.0]);
        f.scale /= 4.0;
        f.graticule.on = false;
        f.neatline.on = false;
    });
    let f = open_page_of(s).frames[0].clone();
    let target = vale_app::atlas::FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: vale_app::atlas::PT_PER_MM,
    };
    let projection = s.pipeline.projection(&s.doc, f.map).unwrap();
    let vt = frame_transform(projection, &f, target);
    let lonlat = |x: f64, y: f64| {
        let pt = vale_app::atlas::PT_PER_MM;
        projection
            .inverse(vt.from_page(Point::new(x * pt, y * pt)))
            .unwrap()
    };
    let (x0, y0, x1, y1): (f64, f64, f64, f64) = (150.0, 90.0, 260.0, 110.0);
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
    let mut ring = Vec::new();
    for w in corners.windows(2) {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        let n = ((bx - ax).abs().max((by - ay).abs()) / 0.5).ceil() as usize;
        for i in 0..n {
            let t = i as f64 / n as f64;
            let [lon, lat] = lonlat(ax + (bx - ax) * t, ay + (by - ay) * t);
            ring.push(format!("[{lon},{lat}]"));
        }
    }
    ring.push(ring[0].clone());
    let text = format!(
        r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","properties":{{}},"geometry":{{"type":"Polygon","coordinates":[[{}]]}}}}]}}"#,
        ring.join(",")
    );
    let imported = vale_import::geojson::read_str("Areas", &text).unwrap();
    let layer = s.doc.add_imported(imported)[0];
    let [r, g, b] = FRAME_BREAK_RED;
    s.doc.entry_mut(layer).unwrap().style.style = vale_style::Style {
        mask: None,
        rules: vec![vale_style::Rule::new(
            "Default",
            vec![vale_style::Symbolizer::Fill {
                color: vale_style::expr::Property::constant(vale_style::Color::rgb(r, g, b)),
                apply_mask: true,
            }],
        )],
    };
    atlas::edit_page(s, |p| {
        let b = &mut p.frames[0].frame_break;
        b.on = true;
        b.distance_mm = 10.0;
        b.area = vale_store::FrameBreakArea::Layer;
        b.layer = Some(layer);
    });
    h.run_steps(3);
    h
}

fn open_page_of(s: &AppState) -> vale_store::PageRecord {
    vale_app::ui::atlas::open_page(s).clone()
}

#[test]
fn the_screen_and_the_export_draw_the_same_frame_break() {
    let mut h = layer_frame_break_pad();
    let page = open_page(&h);
    let pt = vale_app::atlas::PT_PER_MM;
    let mut list = h.state().composed.as_ref().unwrap().list.clone();
    (list.width, list.height) = (page.width_mm * pt, page.height_mm * pt);
    let screen = vale_render::render_rgba(&list, 1.0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frame-break.png");
    let s = h.state_mut();
    s.run_action(Action::Export(path.clone()));
    assert!(s.status.starts_with("Exported"), "{}", s.status);
    let export = image::open(&path).unwrap().to_rgb8();
    let red = |x_mm: f64, y_mm: f64| {
        let (x, y) = ((x_mm * pt) as usize, (y_mm * pt) as usize);
        let i = (y * screen.width + x) * 4;
        let on_screen = screen.data[i..i + 3] == FRAME_BREAK_RED && screen.data[i + 3] == 255;
        let exported = export.get_pixel(x as u32, y as u32).0 == FRAME_BREAK_RED;
        (on_screen, exported)
    };
    assert_eq!(red(170.0, 100.0), (true, true), "inside the shape");
    assert_eq!(red(205.0, 100.0), (true, true), "inside the distance");
    assert_eq!(red(215.0, 100.0), (false, false), "past the distance");
}

#[test]
fn the_frame_break_row_is_between_the_shape_and_edit_on_globe() {
    use vale_app::ui::pad::atlas::EDIT_ON_GLOBE;
    use vale_app::ui::pad::frame_break::{DISTANCE, FRAME_BREAK};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        scroll_to(&mut h, EDIT_ON_GLOBE);
        let top = |h: &Pad, name: &str| {
            control(h, name)
                .unwrap_or_else(|| panic!("{what}: no `{name}`"))
                .top()
        };
        let shape = top(&h, "Rectangle");
        let row = top(&h, FRAME_BREAK);
        assert!(shape < row && row < top(&h, EDIT_ON_GLOBE), "{what}");
        assert!(control(&h, &field(DISTANCE)).is_none(), "{what}");
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-frame-break-row");
        }
        open_frame_break(&mut h);
        tap(&mut h, &format!("Back to {PROPERTIES}"));
        assert!(h.state().atlas.frame_break.is_none(), "{what}");
        assert!(control(&h, EDIT_ON_GLOBE).is_some(), "{what}");
    }
}

#[test]
fn the_frame_break_controls_work_with_a_finger() {
    use vale_app::ui::pad::frame_break::{
        AREA_NAMES, DISTANCE, FEATURE_CHOICES, FRAME_BREAK, GAP, GRATICULE, LAYER, NO_HEIGHT_LAYER,
        SELECT_FEATURES, WHOLE_FEATURES, WHOLE_PARTS,
    };
    use vale_store::FrameBreakArea;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let land = layer_id(&h, "Land");
        open_frame_break(&mut h);
        assert_eq!(frame(&h, 1).frame_break, vale_store::FrameBreak::default());
        assert!(control(&h, &field(DISTANCE)).is_none(), "{what}");
        tap(&mut h, FRAME_BREAK);
        assert!(frame(&h, 1).frame_break.on, "{what}");

        // The steppers move by their steps.
        step(&mut h, DISTANCE, true);
        assert_eq!(frame(&h, 1).frame_break.distance_mm, 10.5, "{what}");
        step(&mut h, DISTANCE, false);
        step(&mut h, DISTANCE, false);
        assert_eq!(frame(&h, 1).frame_break.distance_mm, 9.5, "{what}");
        step(&mut h, GAP, true);
        assert_eq!(frame(&h, 1).frame_break.gap_mm, 0.75, "{what}");

        // A frame break of the land warns while the project has no height layer.
        scroll_to(&mut h, AREA_NAMES[0]);
        assert!(h.query_by_label(NO_HEIGHT_LAYER).is_some(), "{what}");
        h.state_mut().add_height();
        h.run_steps(2);
        assert!(h.query_by_label(NO_HEIGHT_LAYER).is_none(), "{what}");
        check_controls(&h, "frame break of the land");

        // The area of a layer takes the first polygon layer.
        assert!(control(&h, LAYER).is_none(), "{what}");
        tap_row(&mut h, AREA_NAMES[1]);
        let b = frame(&h, 1).frame_break;
        assert_eq!(
            (b.area, b.layer),
            (FrameBreakArea::Layer, Some(land)),
            "{what}"
        );
        // The layer page goes back to the Frame break page.
        tap_row(&mut h, LAYER);
        let page = h.state().atlas.open_frame_break().map(|(_, p)| p);
        assert_eq!(page, Some(atlas::FrameBreakPage::Layer), "{what}");
        check_controls(&h, "frame break layer");
        tap(&mut h, "Land");
        let page = h.state().atlas.open_frame_break().map(|(_, p)| p);
        assert_eq!(page, Some(atlas::FrameBreakPage::Main), "{what}");
        tap_row(&mut h, LAYER);
        tap(&mut h, &format!("Back to {FRAME_BREAK}"));
        let page = h.state().atlas.open_frame_break().map(|(_, p)| p);
        assert_eq!(page, Some(atlas::FrameBreakPage::Main), "{what}");

        assert!(control(&h, SELECT_FEATURES).is_none(), "{what}");
        tap_row(&mut h, FEATURE_CHOICES[1]);
        assert_eq!(frame(&h, 1).frame_break.area, FrameBreakArea::Features);
        // The features are chosen on the globe, not in a list.
        scroll_to(&mut h, SELECT_FEATURES);
        assert!(control(&h, SELECT_FEATURES).is_some(), "{what}");
        assert!(h.query_by_label("Feature 1").is_none(), "{what}");
        tap_row(&mut h, FEATURE_CHOICES[0]);
        assert_eq!(frame(&h, 1).frame_break.area, FrameBreakArea::Layer);

        tap_row(&mut h, WHOLE_FEATURES);
        assert!(frame(&h, 1).frame_break.whole_features, "{what}");
        tap_row(&mut h, WHOLE_PARTS);
        assert!(frame(&h, 1).frame_break.whole_parts, "{what}");
        tap_row(&mut h, GRATICULE);
        assert!(!frame(&h, 1).frame_break.graticule, "{what}");
        check_controls(&h, "frame break");
        if size == BOARDS[0] {
            scroll_up_to(&mut h, FRAME_BREAK);
            screenshot::save(&mut h, "pad-atlas-frame-break");
        }
        tap_row(&mut h, AREA_NAMES[0]);
        assert_eq!(
            frame(&h, 1).frame_break.area,
            FrameBreakArea::Land,
            "{what}"
        );
        tap_row(&mut h, FRAME_BREAK);
        assert!(!frame(&h, 1).frame_break.on, "{what}");
        assert!(control(&h, &field(DISTANCE)).is_none(), "{what}");
    }
}

#[test]
fn the_value_of_the_frame_break_row_names_the_area() {
    use vale_app::ui::pad::frame_break::{count_text, summary};
    use vale_store::FrameBreakArea;
    assert_eq!(count_text(0), "None");
    assert_eq!(count_text(1), "1 feature");
    assert_eq!(count_text(3), "3 features");
    let h = pad();
    let s = h.state();
    let land = layer_id(&h, "Land");
    let mut b = vale_store::FrameBreak::default();
    assert_eq!(summary(s, &b), "Off");
    b.on = true;
    assert_eq!(summary(s, &b), "Land");
    (b.area, b.layer) = (FrameBreakArea::Layer, Some(land));
    assert_eq!(summary(s, &b), "Land");
    b.area = FrameBreakArea::Features;
    let layer = s.doc.project.layer(land).unwrap();
    b.features = layer.features.iter().take(3).map(|f| f.uuid()).collect();
    assert_eq!(summary(s, &b), "3 features");
}

#[test]
fn each_change_of_the_frame_break_is_one_undo_step() {
    use vale_app::ui::pad::frame_break::{AREA_NAMES, DISTANCE, FRAME_BREAK, GAP};
    use vale_store::FrameBreakArea;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    open_frame_break(&mut h);
    tap_row(&mut h, FRAME_BREAK);
    h.state_mut().save_waiting().unwrap();
    step(&mut h, DISTANCE, true);
    h.state_mut().save_waiting().unwrap();
    step(&mut h, GAP, false);
    h.state_mut().save_waiting().unwrap();
    tap_row(&mut h, AREA_NAMES[1]);
    h.state_mut().save_waiting().unwrap();
    let b = frame(&h, 0).frame_break;
    assert!(b.on && b.distance_mm == 10.5 && b.area == FrameBreakArea::Layer);
    assert_eq!(b.gap_mm, 0.25);

    tap(&mut h, "Undo");
    assert_eq!(frame(&h, 0).frame_break.area, FrameBreakArea::Land);
    assert_eq!(frame(&h, 0).frame_break.gap_mm, 0.25);
    tap(&mut h, "Undo");
    let b = frame(&h, 0).frame_break;
    assert!(b.on && b.distance_mm == 10.5 && b.gap_mm == 0.5);
    tap(&mut h, "Undo");
    let b = frame(&h, 0).frame_break;
    assert!(b.on && b.distance_mm == 10.0);
    tap(&mut h, "Undo");
    assert_eq!(frame(&h, 0).frame_break, vale_store::FrameBreak::default());
}

/// Adds a feature to a layer in the middle of the globe, `dx` points right
/// of the middle: a point, or else a square 20 points wide.
fn add_at_middle(h: &mut Pad, layer: LayerId, dx: f32, point: bool) -> FeatureRef {
    let center = h.state().globe.rect.center() + vec2(dx, 0.0);
    let lonlat = |p: Pos2| {
        let dir = h.state().globe.unproject(p).expect("off the globe");
        let (lon, lat) = vale_app::globe::math::dir_to_lonlat(dir);
        [lon, lat]
    };
    let geometry = if point {
        Geometry::Points(vec![lonlat(center)])
    } else {
        let ring: Vec<[f64; 2]> = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)]
            .iter()
            .map(|&(x, y)| lonlat(center + vec2(x, y)))
            .collect();
        let mut ring = ring;
        ring.push(ring[0]);
        Geometry::Polygons(vec![vec![ring]])
    };
    let feature = vale_store::Feature::new(geometry, Default::default());
    let found = FeatureRef {
        layer,
        uuid: feature.uuid(),
    };
    assert!(h.state_mut().doc.project.add_feature(layer, feature));
    h.run_steps(2);
    found
}

/// A tap of a finger at `pos`.
fn finger_tap_at(h: &mut Pad, pos: Pos2) {
    touch(h, 1, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, 1, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

#[test]
fn select_features_chooses_the_features_of_the_frame_break_on_the_globe() {
    use vale_app::globe::Tool;
    use vale_app::ui::frame_break_pick::{CANCEL, DONE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, id, land) = pick_pad(size, dir.path());
        let before = frame(&h, 0).frame_break.features.clone();
        start_pick(&mut h);
        let s = h.state();
        assert_eq!(s.workspace, Workspace::Globe, "{what}");
        assert_eq!(s.globe_map, Some(frame(&h, 0).map), "{what}");
        assert!(s.globe.extent.is_some(), "{what}");
        assert_eq!(s.globe.tool, Tool::Select, "{what}");
        assert_eq!(s.selectable_layers(), vec![land], "{what}");
        let first = *before.first().unwrap();
        assert_eq!(
            s.feature_selection,
            vec![FeatureRef {
                layer: land,
                uuid: first
            }],
            "{what}"
        );
        for name in [CANCEL, DONE] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(rect.width() >= 44.0 && rect.height() >= 44.0, "{what}");
        }
        h.get_by_label("Land: 1 feature");

        // A tap on a feature of another layer selects nothing, and a tap
        // on a feature of the layer adds it.
        let other = h.state_mut().doc.add_layer(GeometryKind::Point);
        let point = add_at_middle(&mut h, other, 80.0, true);
        let square = add_at_middle(&mut h, land, -80.0, false);
        let at = |h: &Pad, f: FeatureRef| {
            let layer = h.state().doc.project.layer(f.layer).unwrap();
            let x = layer.features.iter().find(|x| x.uuid() == f.uuid).unwrap();
            let c = match &x.geometry {
                Geometry::Points(p) => p[0],
                Geometry::Polygons(p) => {
                    let r = &p[0][0];
                    [(r[0][0] + r[2][0]) / 2.0, (r[0][1] + r[2][1]) / 2.0]
                }
                _ => unreachable!(),
            };
            let dir = vale_app::globe::math::lonlat_to_dir(c[0], c[1]);
            h.state().globe.project(dir).unwrap()
        };
        let p = at(&h, point);
        finger_tap_at(&mut h, p);
        let layers = h.state().feature_selection.iter().map(|f| f.layer);
        assert!(layers.into_iter().all(|l| l == land), "{what}");
        let p = at(&h, square);
        finger_tap_at(&mut h, p);
        assert!(h.state().feature_selection.contains(&square), "{what}");
        assert!(!h.state().feature_selection.contains(&point), "{what}");

        // Done stores the features and opens the Frame break page.
        let chosen: std::collections::BTreeSet<_> =
            h.state().feature_selection.iter().map(|f| f.uuid).collect();
        tap(&mut h, DONE);
        let s = h.state();
        assert!(s.frame_break_pick.is_none(), "{what}");
        assert_eq!(s.workspace, Workspace::Atlas, "{what}");
        assert_eq!(s.globe_map, None, "{what}");
        assert_eq!(s.globe.tool, Tool::Pan, "{what}");
        assert!(s.feature_selection.is_empty(), "{what}");
        assert_eq!(s.selectable, vale_app::ui::select::Selectable::Active);
        assert_eq!(
            s.atlas.open_frame_break(),
            Some((id, atlas::FrameBreakPage::Main)),
            "{what}"
        );
        assert_eq!(frame(&h, 0).frame_break.features, chosen, "{what}");
        h.state_mut().save_waiting().unwrap();
        tap(&mut h, "Undo");
        assert_eq!(frame(&h, 0).frame_break.features, before, "{what}");
    }
}

/// The globe while it chooses the features of a frame break, with the card
/// of the map.
#[test]
#[ignore = "gpu"]
fn manual_the_choice_of_the_features_of_a_frame_break() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, _) = pick_pad_on(BOARDS[0], dir.path(), true);
    start_pick(&mut h);
    h.run_steps(10);
    screenshot::save(&mut h, "pad-frame-break-pick");
}

#[test]
fn another_tool_or_the_atlas_ends_the_choice_of_the_features() {
    use vale_app::globe::Tool;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, land) = pick_pad(BOARDS[0], dir.path());
    let before = frame(&h, 0).frame_break.features.clone();
    start_pick(&mut h);
    assert!(h.state().frame_break_pick.is_some());
    h.state_mut().globe.tool = Tool::Measure;
    h.run_steps(2);
    assert!(h.state().frame_break_pick.is_none());
    assert_eq!(h.state().globe.tool, Tool::Measure);
    assert_eq!(h.state().workspace, Workspace::Globe);

    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(2);
    start_pick(&mut h);
    let feature = h.state().doc.project.layer(land).unwrap().features[1].uuid();
    h.state_mut().feature_selection.push(FeatureRef {
        layer: land,
        uuid: feature,
    });
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(2);
    assert!(h.state().frame_break_pick.is_none());
    assert_eq!(h.state().globe.tool, Tool::Measure);
    assert_eq!(frame(&h, 0).frame_break.features, before);
}

#[test]
fn the_frame_break_survives_a_close_and_an_open() {
    use vale_app::ui::atlas::{
        set_frame_break, set_frame_break_area, set_frame_break_distance, set_frame_break_features,
        set_frame_break_gap, set_frame_break_graticule, set_frame_break_whole_features,
    };
    use vale_store::FrameBreakArea;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let id = frame(&h, 0).id;
    let land = layer_id(&h, "Land");
    let feature = h.state().doc.project.layer(land).unwrap().features[2].uuid();
    let st = h.state_mut();
    set_frame_break(st, id, true);
    set_frame_break_distance(st, id, 7.3);
    set_frame_break_area(st, id, FrameBreakArea::Features);
    set_frame_break_features(st, id, [feature].into());
    set_frame_break_whole_features(st, id, true);
    set_frame_break_graticule(st, id, false);
    set_frame_break_gap(st, id, 1.3);
    h.run_steps(2);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let b = &doc.project.atlas.frame(id).unwrap().frame_break;
    assert!(b.on && b.whole_features && !b.graticule);
    assert_eq!(b.distance_mm, 7.5);
    assert_eq!(b.gap_mm, 1.25);
    assert_eq!((b.area, b.layer), (FrameBreakArea::Features, Some(land)));
    assert_eq!(b.features, [feature].into());
}
