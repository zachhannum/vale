//! The toolbox, polygonize, and the flow lines.

use crate::*;

/// A world with a height layer of 128 texels along a face, with a valley,
/// and a line layer "Streams" with `lines`. The valley rises to the north.
fn valley_pad(lines: &[&[[f64; 2]]]) -> (Pad, vale_store::LayerId, RasterId) {
    use vale_app::ui::RasterSpec;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", 128)).unwrap();
    common::paint_valley(state.globe.raster_map_mut(height).unwrap(), 0.0);
    let features: Vec<String> = (lines.iter())
        .map(|line| {
            let coords: Vec<String> = line.iter().map(|[x, y]| format!("[{x},{y}]")).collect();
            format!(
                r#"{{"type":"Feature","properties":{{}},"geometry":{{"type":"LineString","coordinates":[{}]}}}}"#,
                coords.join(",")
            )
        })
        .collect();
    let text = format!(
        r#"{{"type":"FeatureCollection","features":[{}]}}"#,
        features.join(",")
    );
    let imported = vale_import::geojson::read_str("Streams", &text).unwrap();
    let streams = state.doc.add_imported(imported)[0];
    h.run_steps(2);
    (h, streams, height)
}

/// Opens the Toolbox panel and the page of "Orient lines downhill".
fn open_orient(h: &mut Pad) {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    tap(h, ORIENT_DOWNHILL);
}

#[test]
fn orient_lines_downhill_runs_from_the_toolbox_in_one_undo_step() {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_store::Geometry;
    let up: &[[f64; 2]] = &[[0.5, -38.0], [0.5, -20.0], [0.5, -5.0]];
    let down: &[[f64; 2]] = &[[0.3, -5.0], [0.3, -30.0]];
    let also_up: &[[f64; 2]] = &[[0.2, -30.0], [0.2, -10.0]];
    let (mut h, streams, _) = valley_pad(&[up, down, also_up]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    let pad = &mut h.state_mut().pad;
    pad.layer = Some(LayerRef::Vector(streams));
    pad.open(Panel::Layers);
    h.run_steps(2);
    // The operation belongs to the toolbox, so the panel of the layer has
    // no row for it.
    assert!(h.query_by_label(ORIENT_DOWNHILL).is_none());
    h.state_mut().pad.close(Panel::Layers);
    h.state_mut().select(Some(LayerRef::Vector(streams)));
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    check_controls(&h, "the Toolbox panel");
    tap(&mut h, ORIENT_DOWNHILL);
    check_controls(&h, "the page of Orient lines downhill");
    let lines = |h: &Pad| -> Vec<Geometry> {
        let layer = h.state().doc.layer(streams).unwrap();
        layer.features.iter().map(|f| f.geometry.clone()).collect()
    };
    let line = |pts: &[[f64; 2]]| Geometry::Lines(vec![pts.to_vec()]);
    let reversed = |pts: &[[f64; 2]]| Geometry::Lines(vec![pts.iter().rev().copied().collect()]);
    let before = lines(&h);
    assert_eq!(before, [line(up), line(down), line(also_up)]);

    tap(&mut h, RUN);
    assert_eq!(lines(&h), [reversed(up), line(down), reversed(also_up)]);
    assert!(h.query_by_label("Reversed 2 lines.").is_some());
    // One undo puts back each line.
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(lines(&h), before);
    // The back button opens the grid again.
    tap(&mut h, "Back to Toolbox");
    assert!(control(&h, ORIENT_DOWNHILL).is_some());
}

#[test]
fn orient_lines_downhill_changes_only_the_selected_lines() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::orient::features_text;
    use vale_store::Geometry;
    let up: &[[f64; 2]] = &[[0.5, -38.0], [0.5, -5.0]];
    let also_up: &[[f64; 2]] = &[[0.2, -30.0], [0.2, -10.0]];
    let (mut h, streams, _) = valley_pad(&[up, also_up]);
    let state = h.state_mut();
    state.select(Some(LayerRef::Vector(streams)));
    assert_eq!(features_text(state.selected_in(streams)), "All");
    let uuid = state.doc.layer(streams).unwrap().features[1].uuid();
    state.feature_selection = vec![FeatureRef {
        layer: streams,
        uuid,
    }];
    assert_eq!(features_text(state.selected_in(streams)), "1 selected");
    state.run_orient_downhill();
    let lines: Vec<Geometry> = (state.doc.layer(streams).unwrap().features.iter())
        .map(|f| f.geometry.clone())
        .collect();
    let reversed = also_up.iter().rev().copied().collect();
    assert_eq!(
        lines,
        [
            Geometry::Lines(vec![up.to_vec()]),
            Geometry::Lines(vec![reversed])
        ]
    );
}

#[test]
fn orient_lines_downhill_needs_a_line_layer_and_a_height_layer() {
    use vale_app::ui::orient::{NEEDS_HEIGHT, NEEDS_LINES};
    use vale_app::ui::pad::toolbox::RUN;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    for (id, _) in state.line_layers() {
        assert!(state.remove_layer(id));
    }
    open_orient(&mut h);
    assert!(h.query_by_label(NEEDS_LINES).is_some());
    assert!(control(&h, RUN).is_none());
    assert!(h.query_by_label(RUN).is_some());

    h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.run_steps(2);
    assert!(h.query_by_label(NEEDS_LINES).is_none());
    assert!(h.query_by_label(NEEDS_HEIGHT).is_some());
    assert!(control(&h, RUN).is_none());

    let (mut h, _, _) = valley_pad(&[&[[0.5, -38.0], [0.5, -5.0]]]);
    open_orient(&mut h);
    assert_eq!(h.state().orient_hint(), None);
    assert!(control(&h, RUN).is_some());
}

#[test]
fn the_toolbox_shows_the_operations_that_do_not_exist_yet_as_faded_tiles() {
    use vale_app::ui::pad::toolbox::{GROUPS, exists};
    let mut h = empty_pad(BOARDS[1]);
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    let names: Vec<&str> = (GROUPS.iter())
        .flat_map(|(_, ops)| ops.iter().map(|(name, _)| *name))
        .filter(|name| !exists(name))
        .collect();
    assert_eq!(names.len(), 5);
    for name in names {
        assert!(control(&h, name).is_none(), "{name}");
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
}

#[test]
fn the_lines_page_of_orient_lines_downhill_picks_the_line_layer() {
    use vale_app::ui::pad::toolbox::{LINES, ToolPage};
    let (mut h, streams, _) = valley_pad(&[&[[0.5, -38.0], [0.5, -5.0]]]);
    let state = h.state_mut();
    let other = state.doc.add_layer(vale_store::GeometryKind::Line);
    assert!(state.doc.rename_layer(other, "Roads"));
    state.select(Some(LayerRef::Vector(streams)));
    open_orient(&mut h);
    assert_eq!(h.state().orient_lines(), Some(streams));
    tap(&mut h, LINES);
    assert_eq!(h.state().pad.toolbox.page, Some(ToolPage::OrientLines));
    check_controls(&h, "the Lines page");
    tap(&mut h, "Roads");
    assert_eq!(h.state().orient_lines(), Some(other));
    tap(&mut h, "Back to Orient lines downhill");
    assert_eq!(h.state().pad.toolbox.page, Some(ToolPage::Orient));
    // A chosen layer that is gone gives the default layer again.
    h.state_mut().select(Some(LayerRef::Vector(streams)));
    assert!(h.state_mut().remove_layer(other));
    h.run_steps(2);
    assert_eq!(h.state().orient_lines(), Some(streams));
}

#[test]
fn the_flow_works_on_a_height_layer_with_its_rivers_off() {
    use vale_style::expr::Property;
    use vale_style::{Color, Rule, StrokeKind, StrokeSymbolizer, Style, Symbolizer};
    let (mut h, streams, height) = valley_pad(&[&[[0.5, -5.0], [0.5, -20.0], [0.5, -38.0]]]);
    let state = h.state_mut();
    assert!(state.set_raster_rivers(height, false));
    assert!(!state.doc.project.raster(height).unwrap().rivers);
    state.doc.entry_mut(streams).unwrap().style.style = Style {
        mask: None,
        rules: vec![Rule::new(
            "River",
            vec![Symbolizer::Stroke(StrokeSymbolizer {
                color: Property::constant(Color::rgb(0, 0, 200)),
                width: Property::expression("clamp(0.5, sqrt(flow('Height')) / 20, 6)", 1.0),
                kind: StrokeKind::taper(),
                apply_mask: true,
            })],
        )],
    };
    let flow = |h: &Pad| h.state().pipeline.rasters().flow_of(streams, 0, "Height");
    for _ in 0..20 {
        h.run_steps(1);
        let _ = flow(&h);
        if flow(&h).is_some() {
            break;
        }
    }
    let radius = h.state().doc.project.world.radius_km;
    let sr = flow(&h).expect("no flow");
    assert!(
        sr > vale_terrain::RIVER_MIN_AREA,
        "{} km²",
        sr * radius * radius
    );
}

#[test]
fn a_flow_line_picks_its_height_layer() {
    use vale_app::ui::pad::rules::{FLOW, HEIGHT_LAYER, height_layers};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    // With one height layer, the row names it, and its page has one row.
    let heights = height_layers(&h.state().doc);
    assert_eq!(heights.len(), 1, "{heights:?}");
    scroll_to_control(&mut h, HEIGHT_LAYER);
    assert!(control(&h, HEIGHT_LAYER).is_some());
    tap(&mut h, HEIGHT_LAYER);
    assert_eq!(h.state().pad.page, Some(Page::FlowHeight(Some(0))));
    assert!(h.query_by_label(&heights[0]).is_some());
    let entry = h.state().doc.entry(rivers).unwrap();
    assert_eq!(entry.style.flow_height, None);
    let mut h = pad(BOARDS[1]);
    h.state_mut().add_height();
    h.run_steps(2);
    let heights = height_layers(&h.state().doc);
    assert_eq!(heights.len(), 2, "{heights:?}");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    scroll_to_control(&mut h, HEIGHT_LAYER);
    check_controls(&h, "the rule page with two height layers");
    tap(&mut h, HEIGHT_LAYER);
    assert_eq!(h.state().pad.page, Some(Page::FlowHeight(Some(0))));
    check_controls(&h, "the height layer page");
    screenshot::save(&mut h, "pad-flow-height");
    tap(&mut h, &heights[1]);
    let entry = h.state().doc.entry(rivers).unwrap();
    assert_eq!(entry.style.flow_height.as_ref(), Some(&heights[1]));
    // Back goes to the page of the rule.
    tap(&mut h, "Back to Default");
    assert_eq!(h.state().pad.page, Some(Page::Rule(0)));
}

#[test]
fn polygonize_splits_a_heightmap_into_topography_and_bathymetry() {
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::{ABOVE, BATHYMETRY, BELOW, INPUT, SMOOTH, SPLIT, TOPOGRAPHY};
    let (mut h, _) = islands_pad();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.gpkg");
    let state = h.state_mut();
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    open_polygonize(&mut h);
    check_controls(&h, "the page of Polygonize");
    screenshot::save(&mut h, "pad-polygonize");
    for name in [INPUT, SMOOTH, SPLIT, ABOVE, BELOW, RUN] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    let before = h.state().doc.project.layers().len();
    tap(&mut h, RUN);
    screenshot::save(&mut h, "pad-polygonize-run");
    let state = h.state();
    let names: Vec<&str> = (state.doc.project.layers().iter())
        .map(|l| l.name.as_str())
        .collect();
    assert_eq!(names.len(), before + 2);
    assert!(names.contains(&TOPOGRAPHY) && names.contains(&BATHYMETRY));
    let note = h.query_by_label_contains("Made Bathymetry and Topography in");
    assert!(note.is_some());
    // Each polygon of a heightmap has an elev_min attribute, and the style
    // has a rule for each band with the color of the band.
    let topo = (state.doc.project.layers().iter())
        .find(|l| l.name == TOPOGRAPHY)
        .unwrap();
    assert!(topo.fields.iter().any(|f| f.name == "elev_min"));
    let mins: Vec<f64> = (topo.features.iter())
        .map(|f| match f.attributes["elev_min"] {
            vale_store::Value::Number(n) => n,
            _ => panic!("a number"),
        })
        .collect();
    assert!(mins.iter().all(|m| *m >= 0.0));
    let rules = &state.doc.entry(topo.id).unwrap().style.style.rules;
    assert_eq!(rules.len(), topo.features.len());
    // The project file holds both layers as feature tables, so QGIS opens
    // them.
    drop(h);
    let conn = rusqlite::Connection::open(&path).unwrap();
    for name in [TOPOGRAPHY, BATHYMETRY] {
        let (table, kind): (String, String) = conn
            .query_row(
                "SELECT c.table_name, g.geometry_type_name FROM gpkg_contents c
                   JOIN gpkg_geometry_columns g ON g.table_name = c.table_name
                   WHERE c.identifier = ?1 AND c.data_type = 'features'",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kind, "MULTIPOLYGON");
        let blob: Vec<u8> = conn
            .query_row(&format!("SELECT geom FROM \"{table}\" LIMIT 1"), [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(&blob[..2], b"GP");
    }
}

#[test]
fn polygonize_runs_on_a_raster_layer_that_is_not_a_heightmap() {
    use vale_app::ui::RasterSpec;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::SPLIT;
    use vale_terrain::math::{angle, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let spec = RasterSpec {
        name: "Rain".into(),
        unit: "mm".into(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: vale_terrain::ROCK_CELL,
    };
    let rain = state.add_raster(spec).unwrap();
    let map = state.globe.raster_map_mut(rain).unwrap();
    let wet = lonlat_to_dir(30.0, 0.0);
    paint_world(map, |d| (65535.0 * (1.0 - angle(d, wet) / 3.2)) as u16);
    h.run_steps(2);
    open_polygonize(&mut h);
    assert!(h.query_by_label(SPLIT).is_none());
    tap(&mut h, RUN);
    let bands = h.state_mut().globe.bands_mut(rain).unwrap().clone();
    let layer = (h.state().doc.project.layers().iter())
        .find(|l| l.name == "Rain polygons")
        .unwrap();
    assert!(layer.fields.iter().any(|f| f.name == "value_min"));
    assert_eq!(layer.features.len(), bands.colors().len());
}

#[test]
fn polygonize_marks_its_layers_out_of_date_and_a_new_run_replaces_them() {
    use vale_app::ui::pad::toolbox::RUN;
    use vale_terrain::math::lonlat_to_dir;
    let (mut h, height) = islands_pad();
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    open_polygonize(&mut h);
    tap(&mut h, RUN);
    let first = h.state().polygonize_outputs();
    assert_eq!(first.len(), 2);
    assert!(h.state_mut().polygonize_stale().is_none());
    let count = h.state().doc.project.layers().len();
    // Paint a new island.
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let (face, x, y) = map.texel_of(lonlat_to_dir(-60.0, -20.0));
    map.set(face, x, y, Elevation::default().level(800.0));
    h.run_steps(2);
    let stale = "Bathymetry and Topography are out of date. This run replaces them.";
    assert!(h.query_by_label(stale).is_some());
    screenshot::save(&mut h, "pad-polygonize-stale");
    tap(&mut h, RUN);
    let second = h.state().polygonize_outputs();
    assert_eq!(second.len(), 2);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_none()));
    assert_eq!(h.state().doc.project.layers().len(), count);
    assert!(h.query_by_label(stale).is_none());
    // One undo puts back the layers of the first run.
    h.state_mut().undo();
    h.run_steps(2);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_some()));
    assert!(second.iter().all(|id| h.state().doc.layer(*id).is_none()));
}

#[test]
fn an_out_of_date_polygonize_layer_runs_again_from_its_panel() {
    use vale_app::ui::polygonize::{RUN_AGAIN, STALE_LAYER, TOPOGRAPHY};
    use vale_terrain::math::lonlat_to_dir;
    let (mut h, height) = islands_pad();
    h.state_mut().polygonize().unwrap();
    let first = h.state().polygonize_outputs();
    let topo = |h: &Pad| {
        (h.state().doc.project.layers().iter())
            .find(|l| l.name == TOPOGRAPHY)
            .map(|l| l.id)
            .unwrap()
    };
    let old = topo(&h);
    let pad = &mut h.state_mut().pad;
    pad.layer = Some(LayerRef::Vector(old));
    pad.open(Panel::Layers);
    h.run_steps(2);
    assert!(h.query_by_label(STALE_LAYER).is_none());
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let (face, x, y) = map.texel_of(lonlat_to_dir(-60.0, -20.0));
    map.set(face, x, y, Elevation::default().level(800.0));
    h.run_steps(2);
    assert!(h.query_by_label(STALE_LAYER).is_some());
    check_controls(&h, "the panel of an out-of-date layer");
    tap(&mut h, RUN_AGAIN);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_none()));
    let new = topo(&h);
    assert_ne!(new, old);
    assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(new)));
    assert!(h.query_by_label(STALE_LAYER).is_none());
}

#[test]
fn polygonize_reads_the_whole_heightmap_of_a_large_layer() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::polygonize::TOPOGRAPHY;
    use vale_terrain::math::{dir_to_lonlat, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    // An island of 2 by 2 texels. The reduced copy takes the mean of 2 by 2
    // texels at most, so the island is in a lower band there.
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    let (face, x, y) = map.texel_of(lonlat_to_dir(10.0, 5.0));
    let (x, y) = (x | 1, y | 1);
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        map.set(face, x + dx, y + dy, Elevation::default().level(900.0));
    }
    let middle = dir_to_lonlat(map.texel_dir(face, x, y));
    h.run_steps(2);
    let state = h.state_mut();
    state.polygonize.smooth = 0.0;
    let layers = state.polygonize().unwrap();
    let topo = (layers.iter())
        .find(|id| state.doc.layer(**id).unwrap().name == TOPOGRAPHY)
        .unwrap();
    let found = bands_at(state, &[*topo], [middle.0, middle.1]);
    assert_eq!(found, [500.0]);
}

/// A level of value noise with coasts at each scale, from the face and the
/// texel, with no trigonometry, so a large map paints fast.
fn noise_level(face: usize, x: usize, y: usize, n: usize) -> u16 {
    let hash = |a: u64, b: u64, c: u64| {
        let mut h = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
        h ^= c.wrapping_mul(0x1656_67b1_9e37_79f9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        ((h >> 40) as f64) / (1u64 << 24) as f64 - 0.5
    };
    let mut s = 0.0;
    let mut cell = n / 4;
    let mut amp = 1.0;
    while cell >= 4 {
        let (gx, gy) = (x / cell, y / cell);
        let (fx, fy) = (
            (x % cell) as f64 / cell as f64,
            (y % cell) as f64 / cell as f64,
        );
        let at = |i: usize, j: usize| {
            hash(
                face as u64 * 7 + cell as u64,
                (gx + i) as u64,
                (gy + j) as u64,
            )
        };
        let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
        let bottom = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
        s += amp * (top * (1.0 - fy) + bottom * fy);
        cell /= 2;
        amp *= 0.6;
    }
    Elevation::default().level(s * 9000.0)
}

#[test]
#[ignore]
fn manual_polygonize_a_painted_world_of_8192_pixel_faces() {
    use vale_app::ui::RasterSpec;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 8192;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    let start = std::time::Instant::now();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    eprintln!(
        "paint {:?}, heap {} MB",
        start.elapsed(),
        vale_app::log_file::heap_bytes() >> 20
    );
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = {
        let (peak, done) = (peak.clone(), done.clone());
        std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                peak.fetch_max(
                    vale_app::log_file::heap_bytes(),
                    std::sync::atomic::Ordering::Relaxed,
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    let status = || std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = |key: &str| {
        status()
            .lines()
            .find(|l| l.starts_with(key))
            .unwrap_or("")
            .to_owned()
    };
    // The painting above leaves its peak, so the peak of the run starts here.
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    eprintln!("before: {} {}", line("VmRSS"), line("VmHWM"));
    let start = std::time::Instant::now();
    let layers = h.state_mut().polygonize().unwrap();
    eprintln!("polygonize {:?}", start.elapsed());
    eprintln!("after: {} {}", line("VmRSS"), line("VmHWM"));
    let start = std::time::Instant::now();
    h.run_steps(2);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    watch.join().unwrap();
    eprintln!("two frames {:?}", start.elapsed());
    let points: usize = (layers.iter())
        .flat_map(|id| &h.state().doc.layer(*id).unwrap().features)
        .map(|f| match &f.geometry {
            vale_store::Geometry::Polygons(p) => p.iter().flatten().map(Vec::len).sum::<usize>(),
            _ => 0,
        })
        .sum();
    eprintln!(
        "{points} points, peak heap {} MB",
        peak.load(std::sync::atomic::Ordering::Relaxed) >> 20
    );
}

/// Times the draws of the Polygonize output of a painted world: the build
/// of its levels, the draws of the globe at each zoom, and a style change.
/// `VALE_FACE` sets the face size.
#[test]
#[ignore = "manual"]
fn manual_draw_the_polygonize_output_of_a_painted_world() {
    use std::time::Instant;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::budget;
    use vale_app::ui::globe::vector_layer;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    let start = Instant::now();
    let layers = state.polygonize().unwrap();
    eprintln!("polygonize {:?}", start.elapsed());
    let id = layers[0];
    for other in state
        .doc
        .project
        .layers()
        .iter()
        .map(|l| l.id)
        .collect::<Vec<_>>()
    {
        if other != id && state.doc.layer(other).is_some() {
            state.doc.set_visible(other, false);
        }
    }
    let state = h.state_mut();
    let (doc, pipeline) = (&state.doc, &mut state.pipeline);
    let layer = doc.layer(id).unwrap();
    let points: usize = layer
        .features
        .iter()
        .map(|f| vale_app::lod::points(&f.geometry))
        .sum();
    let rings: usize = (layer.features.iter())
        .map(|f| match &f.geometry {
            vale_store::Geometry::Polygons(p) => p.iter().map(Vec::len).sum::<usize>(),
            _ => 0,
        })
        .sum();
    eprintln!(
        "{} features, {rings} rings, {points} points",
        layer.features.len()
    );
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(1194.0, 834.0));
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.0);
    let draw = |pipeline: &mut vale_app::pipeline::Pipeline, doc: &Document, view: &GlobeView| {
        let start = Instant::now();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::background());
            vector_layer(&painter, None, rect, doc, view, id, pipeline);
        });
        let time = start.elapsed();
        out.textures_delta.clear();
        let cost = (out.shapes.iter())
            .map(|s| budget::cost(&s.shape))
            .fold((0, 0), budget::add);
        (time, cost, budget::too_large(&ctx, id))
    };
    let start = Instant::now();
    draw(pipeline, doc, &GlobeView::centered(10.0, 20.0));
    pipeline.poll_lod(true);
    eprintln!("levels {:?}", start.elapsed());
    let mut view = GlobeView::centered(10.0, 20.0);
    for zoom in [1.0, 2.0, 4.0, 8.0, 16.0, 64.0] {
        view.zoom = zoom;
        let first = draw(pipeline, doc, &view);
        let again = draw(pipeline, doc, &view);
        view.rot = view.rot.mul(&vale_app::globe::math::Mat3::axis_angle(
            [0.0, 1.0, 0.0],
            0.002,
        ));
        let turned = draw(pipeline, doc, &view);
        eprintln!(
            "zoom {zoom}: first {:?} {:?} large {}, same {:?}, turned {:?} {:?} large {}",
            first.0, first.1, first.2, again.0, turned.0, turned.1, turned.2
        );
    }
    // The style loses its strokes.
    view.zoom = 1.0;
    draw(pipeline, doc, &view);
    let state = h.state_mut();
    let style = &mut state.doc.entry_mut(id).unwrap().style.style;
    for rule in &mut style.rules {
        rule.symbolizers
            .retain(|s| !matches!(s, vale_style::Symbolizer::Stroke(_)));
    }
    let (doc, pipeline) = (&state.doc, &mut state.pipeline);
    let restyled = draw(pipeline, doc, &view);
    eprintln!(
        "no strokes: {:?} {:?} large {}",
        restyled.0, restyled.1, restyled.2
    );
    // The frames of the app after a style change, with no globe.
    let step = |h: &mut Pad, what: &str| {
        let start = Instant::now();
        h.step();
        eprintln!("{what} {:?}", start.elapsed());
    };
    step(&mut h, "step");
    step(&mut h, "step");
    let style = &mut h.state_mut().doc.entry_mut(id).unwrap().style.style;
    style.rules[0].symbolizers.clear();
    step(&mut h, "restyled step");
    step(&mut h, "step");
    step(&mut h, "step");
}

/// The peak heap of each step with a large Polygonize output: the run, the
/// tiles of the globe, the simplified copies, and the Atlas workspace.
/// `VALE_FACE` sets the face size, and `VALE_SIMPLIFY` the Simplify in
/// texels.
#[test]
#[ignore = "manual"]
fn manual_memory_of_a_large_polygonize_output() {
    use vale_app::ui::RasterSpec;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let simplify: f64 = std::env::var("VALE_SIMPLIFY").map_or(0.5, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    state.polygonize.simplify = simplify;
    // The resident memory and its peak since the last reset, in MB.
    let status = |key: &str| -> usize {
        let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = text.lines().find(|l| l.starts_with(key)).unwrap_or("");
        let kb: usize = (line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        kb >> 10
    };
    let step = |what: &str, run: &mut dyn FnMut()| {
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let base = status("VmRSS");
        let start = std::time::Instant::now();
        run();
        eprintln!(
            "{what}: {:?}, resident {base} MB before, peak {} MB, after {} MB",
            start.elapsed(),
            status("VmHWM"),
            status("VmRSS")
        );
    };
    let mut id = None;
    step("polygonize", &mut || {
        id = h.state_mut().polygonize().unwrap().first().copied()
    });
    let id = id.unwrap();
    let points: usize = (h.state().doc.layer(id).unwrap().features.iter())
        .map(|f| vale_app::lod::points(&f.geometry))
        .sum();
    eprintln!("{points} points");
    step("frames", &mut || h.run_steps(3));
    step("tiles", &mut || {
        let state = h.state_mut();
        state.pipeline.vtiles_mut().begin();
        state.pipeline.show_tiles(&state.doc, id, 2.0);
        state
            .globe
            .set_vector_tiles(state.pipeline.vtiles().shown());
        state
            .globe
            .plan_vector_tiles(state.pipeline.vtiles_mut(), 2.0, true);
    });
    step("simplified copies", &mut || {
        let state = h.state_mut();
        let layer = state.doc.layer(id).unwrap().clone();
        state.pipeline.lod_mut().level(&layer, 1e-3);
        state.pipeline.poll_lod(true);
    });
    step("atlas", &mut || {
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(5);
    });
}

/// Times the tiles of the Polygonize output of a painted world: the tiles
/// of the whole globe, of closer views, and of a style change.
/// `VALE_FACE` sets the face size.
#[test]
#[ignore = "manual"]
fn manual_tile_the_polygonize_output_of_a_painted_world() {
    use std::time::Instant;
    use vale_app::ui::RasterSpec;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    let id = state.polygonize().unwrap()[0];
    h.run_steps(2);
    let state = h.state_mut();
    state.globe.view = GlobeView::centered(10.0, 20.0);
    let ppp = 2.0;
    let plan = |state: &mut AppState, what: &str| {
        let start = Instant::now();
        state.pipeline.vtiles_mut().begin();
        let shown = Instant::now();
        assert!(state.pipeline.show_tiles(&state.doc, id, ppp));
        let shown = shown.elapsed();
        state
            .globe
            .set_vector_tiles(state.pipeline.vtiles().shown());
        state
            .globe
            .plan_vector_tiles(state.pipeline.vtiles_mut(), ppp, true);
        let tiles = state.pipeline.vtiles().tiles(id);
        let finest = tiles.iter().map(|k| k.level).max().unwrap_or(0);
        eprintln!(
            "{what}: {:?} ({shown:?} on the UI thread), {} tiles, finest level {finest}",
            start.elapsed(),
            tiles.len()
        );
    };
    plan(state, "globe");
    plan(state, "globe again");
    for zoom in [4.0, 16.0, 64.0, 256.0] {
        state.globe.view.zoom = zoom;
        plan(state, &format!("zoom {zoom}"));
    }
    // An edit moves one point of the ring nearest the middle of the view.
    state.pipeline.vtiles_mut().quiet = std::time::Duration::ZERO;
    let middle = vale_app::globe::math::lonlat_to_dir(10.0, 20.0);
    let layer = state.doc.layer(id).unwrap();
    let (mut best, mut at) = (f64::MAX, (0, 0, 0, 0));
    for (f, feature) in layer.features.iter().enumerate() {
        let vale_store::Geometry::Polygons(polygons) = &feature.geometry else {
            continue;
        };
        for (p, rings) in polygons.iter().enumerate() {
            for (r, ring) in rings.iter().enumerate() {
                for (i, q) in ring.iter().enumerate().step_by(16) {
                    let d = vale_app::globe::math::angle(
                        vale_app::globe::math::lonlat_to_dir(q[0], q[1]),
                        middle,
                    );
                    if d < best {
                        (best, at) = (d, (f, p, r, i));
                    }
                }
            }
        }
    }
    let feature = &layer.features[at.0];
    let uuid = feature.uuid();
    let vale_store::Geometry::Polygons(mut polygons) = feature.geometry.clone() else {
        panic!("a polygon");
    };
    polygons[at.1][at.2][at.3][0] += 0.001;
    let arrived = state.pipeline.vtiles().arrived();
    let start = Instant::now();
    assert!(
        state
            .doc
            .project
            .set_geometry(id, uuid, vale_store::Geometry::Polygons(polygons))
    );
    state.pipeline.forget(id);
    plan(state, "edit");
    eprintln!(
        "edit: {:?}, {} tiles again",
        start.elapsed(),
        state.pipeline.vtiles().arrived() - arrived
    );
    let style = &mut state.doc.entry_mut(id).unwrap().style.style;
    for rule in &mut style.rules {
        rule.symbolizers
            .retain(|s| !matches!(s, vale_style::Symbolizer::Stroke(_)));
    }
    plan(state, "no strokes");
}

#[test]
fn polygonize_reads_a_layer_that_is_not_active_from_the_project_file() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::polygonize::TOPOGRAPHY;
    use vale_terrain::math::{dir_to_lonlat, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    let (face, x, y) = map.texel_of(lonlat_to_dir(10.0, 5.0));
    for dy in 0..8 {
        for dx in 0..8 {
            map.set(face, x + dx, y + dy, Elevation::default().level(900.0));
        }
    }
    let middle = dir_to_lonlat(map.texel_dir(face, x + 4, y + 4));
    h.run_steps(2);
    h.state_mut().save_waiting().unwrap();
    let other = h
        .state_mut()
        .add_raster(RasterSpec::height("Other", 64))
        .unwrap();
    let state = h.state_mut();
    state.select(Some(LayerRef::Raster(other)));
    state.polygonize.raster = Some(height);
    h.run_steps(4);
    assert!(
        h.state().globe.raster_map(height).is_none(),
        "the globe holds the layer"
    );
    let state = h.state_mut();
    let layers = state.polygonize().unwrap();
    let topo = (layers.iter())
        .find(|id| state.doc.layer(**id).unwrap().name == TOPOGRAPHY)
        .unwrap();
    assert_eq!(bands_at(state, &[*topo], [middle.0, middle.1]), [500.0]);
}
