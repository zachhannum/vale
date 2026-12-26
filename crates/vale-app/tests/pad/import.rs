//! The import of heightmaps, GeoJSON files, and images.

use crate::*;

#[test]
fn the_height_panel_asks_for_a_heightmap_file() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        // iOS has no file dialog of the desktop.
        h.state_mut().file_buttons = false;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        check_controls(&h, &format!("{size:?}"));
        assert!(h.state().actions.is_empty());
        scroll_to(&mut h, IMPORT_HEIGHTMAP);
        tap(&mut h, IMPORT_HEIGHTMAP);
        let actions = &h.state().actions;
        assert_eq!(actions, &[Action::ImportHeightmapDialog], "{size:?}");
    }
}

#[test]
fn the_height_panel_shows_the_warning_of_a_wrong_aspect_ratio() {
    let path = heightmap_file("pad-ratio.png", 300, 200);
    for size in BOARDS {
        // In a world with no height layer, the import makes the Height
        // layer, and the card of the fit shows the warning.
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        assert!(control(&h, "Open Height").is_none());
        assert!(h.query_by_label_contains("not 2:1").is_none());
        h.state_mut()
            .run_action(Action::ImportHeightmap(path.clone()));
        h.run_steps(3);
        assert!(h.state().import_note.as_ref().unwrap().warning);
        assert!(h.query_by_label_contains("not 2:1").is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} with the warning"));
    }
}

#[test]
fn the_import_row_is_off_while_an_import_runs() {
    let path = heightmap_file("pad-busy.png", 512, 256);
    let mut h = painted_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Height");
    scroll_to(&mut h, IMPORT_HEIGHTMAP);
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    // The worker gives one face in each frame.
    h.state_mut().globe.start_import(path);
    h.run_steps(2);
    assert!(h.state().globe.importing());
    assert!(control(&h, IMPORT_HEIGHTMAP).is_none());
    assert!(
        h.query_by_label_contains("Importing pad-busy.png")
            .is_some()
    );
    let start = std::time::Instant::now();
    while h.state().globe.busy() {
        assert!(start.elapsed().as_secs() < 30, "the import did not end");
        h.step();
    }
    h.run_steps(2);
    scroll_to(&mut h, IMPORT_HEIGHTMAP);
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    assert!(h.query_by_label_contains("Imported pad-busy.png").is_some());
    assert!(!h.state().import_note.as_ref().unwrap().warning);
}

#[test]
fn the_note_of_an_import_shows_only_in_the_panel_of_its_layer_and_goes_away() {
    use vale_app::ui::pad::NOTE_TIME;
    let path = heightmap_file("pad-note.png", 512, 256);
    let mut h = painted_pad(BOARDS[0]);
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: vale_terrain::ROCK_CELL,
    };
    h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Height");
    h.state_mut()
        .run_action(Action::ImportHeightmap(path.clone()));
    let start = std::time::Instant::now();
    while h.state().height_fit.is_none() {
        assert!(start.elapsed().as_secs() < 30, "the import did not end");
        h.step();
    }
    h.state_mut().finish_height_fit().unwrap();
    h.run_steps(2);
    let note = |h: &Pad| h.query_by_label_contains("Imported pad-note.png").is_some();
    assert!(note(&h));
    // The panel of another raster layer does not show the note.
    tap(&mut h, "Back to Layers");
    tap(&mut h, "Open Rain");
    assert!(!note(&h));
    // The note went away when its panel closed.
    assert_eq!(h.state().import_note, None);
    tap(&mut h, "Back to Layers");
    tap(&mut h, "Open Height");
    assert!(!note(&h));

    // A note with no warning goes away after a few seconds, and a warning
    // stays while its panel is open.
    for warning in [false, true] {
        let text = format!("note {warning}");
        let height = h.state().doc.project.rasters()[0].id;
        let mut made = vale_app::ui::Note::new(text.clone(), warning, Some(height));
        h.state_mut().import_note = Some(made.clone());
        h.run_steps(2);
        assert!(h.query_by_label(&text).is_some(), "{warning}");
        let (time, pass) = h.state().import_note.as_ref().unwrap().shown.unwrap();
        made.shown = Some((time - NOTE_TIME, pass));
        made.last_pass = h.state().import_note.as_ref().unwrap().last_pass;
        h.state_mut().import_note = Some(made);
        h.run_steps(2);
        assert_eq!(h.query_by_label(&text).is_some(), warning);
    }
}

#[test]
fn the_mapped_values_scale_the_levels_of_the_image() {
    let mut h = empty_pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    form_with_image(
        &mut h,
        "Precipitation",
        band_image("scale.png", 1000, 61000, true),
    );
    let form = h.state_mut().raster_form.as_mut().unwrap();
    form.darkest = "0".into();
    form.brightest = "3,000".into();
    h.run_steps(1);
    form_tap(&mut h, raster_form::ADD);
    h.run_steps(2);
    let raster = h.state().doc.project.rasters()[0].clone();
    assert_eq!((raster.value_min, raster.value_max), (0.0, 4000.0));
    let texels = raster_texels(&h, raster.id);
    // 0 mm, 1,500 mm, and 3,000 mm in a range of 0 to 4,000 mm.
    let level = |mm: f64| (mm / 4000.0 * 65535.0).round() as u16;
    assert_eq!(texels.iter().min(), Some(&level(0.0)));
    assert_eq!(texels.iter().max(), Some(&level(3000.0)));
    assert!(texels.contains(&level(1500.0)));

    // A value past the range gets the end of the range.
    form_with_image(
        &mut h,
        "Precipitation",
        band_image("scale.png", 1000, 61000, true),
    );
    h.state_mut().raster_form.as_mut().unwrap().brightest = "5000".into();
    h.run_steps(1);
    form_tap(&mut h, raster_form::ADD);
    h.run_steps(2);
    let raster = h.state().doc.project.rasters()[1].clone();
    let texels = raster_texels(&h, raster.id);
    assert_eq!(texels.iter().max(), Some(&65535));
    assert!(texels.contains(&level(2500.0)));
}

#[test]
fn a_file_that_is_not_an_image_makes_no_layer() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/app/test-raster-file");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.png");
        std::fs::write(&path, "these bytes are not an image").unwrap();
        form_with_image(&mut h, "Custom", path);
        let note = h.state().raster_form.as_ref().unwrap().note().unwrap();
        assert_eq!(note, "notes is not a PNG or TIFF image", "{what}");
        assert!(control(&h, raster_form::DARKEST_VALUE).is_none(), "{what}");
        // The add button is off, and the form stays open.
        assert!(
            h.get_by_label(raster_form::ADD)
                .accesskit_node()
                .is_disabled(),
            "{what}"
        );
        assert!(h.state().raster_form.is_some(), "{what}");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");

        // The empty source makes a layer again.
        tap(&mut h, raster_form::SOURCES[0]);
        assert!(h.state().actions.is_empty(), "{what}");
        form_tap(&mut h, raster_form::ADD);
        assert_eq!(h.state().doc.project.rasters().len(), 1, "{what}");
    }
}

#[test]
fn the_menu_of_the_new_layers_asks_for_the_file_of_an_image_layer() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        scroll_menu_to(&mut h, NEW_IMAGE);
        let row = control(&h, NEW_IMAGE).unwrap_or_else(|| panic!("{what}: no row"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.contains_rect(row), "{what}: {row:?}");
        assert!(h.state().actions.is_empty());
        tap(&mut h, NEW_IMAGE);
        assert_eq!(h.state().actions, [Action::ImageLayerDialog], "{what}");
        assert!(!h.state().pad.add, "{what}");
    }
}

#[test]
fn the_heightmap_row_opens_the_form_of_a_height_layer_with_the_image() {
    let path = heightmap_file("pad-new-height.png", 512, 256);
    for (size, painted) in [(BOARDS[0], true), (BOARDS[0], false), (BOARDS[3], true)] {
        let what = format!("{size:?} {painted}");
        let mut h = if painted {
            painted_pad(size)
        } else {
            empty_pad(size)
        };
        h.state_mut().form_face_size = Some(64);
        let rasters = h.state().doc.project.rasters().len();
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        scroll_menu_to(&mut h, NEW_HEIGHTMAP);
        assert!(control(&h, NEW_IMAGE).is_some(), "{what}");
        tap(&mut h, NEW_HEIGHTMAP);
        let action = h.state_mut().actions.pop();
        assert_eq!(action, Some(Action::ImportHeightmapDialog), "{what}");
        h.state_mut()
            .run_action(Action::ImportHeightmap(path.clone()));
        h.run_steps(2);
        // The form has the name of the file, and the face size, the
        // collection, and the range of a new layer.
        let form = h.state().raster_form.clone().expect("the form");
        assert!(form.fits(), "{what}");
        assert_eq!((form.name.as_str(), form.face_size), ("pad-new-height", 64));
        assert_eq!(h.state().doc.project.rasters().len(), rasters, "{what}");
        form_tap(&mut h, raster_form::ADJUST);
        let state = h.state();
        let project = &state.doc.project;
        assert_eq!(project.rasters().len(), rasters + 1, "{what}");
        let new = project.rasters().last().unwrap().clone();
        assert_eq!((new.unit.as_str(), new.face_size), ("m", 64), "{what}");
        assert_eq!(state.selected_raster(), Some(new.id), "{what}");
        let fit = state.height_fit.as_ref().expect("the fit");
        assert_eq!((fit.raster, fit.new_layer), (new.id, true), "{what}");
    }
}

#[test]
fn the_menu_of_the_new_layers_imports_a_geojson_file() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        scroll_menu_to(&mut h, NEW_GEOJSON);
        let row = control(&h, NEW_GEOJSON).unwrap_or_else(|| panic!("{what}: no row"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.contains_rect(row), "{what}: {row:?}");
        tap(&mut h, NEW_GEOJSON);
        assert_eq!(h.state().actions, [Action::GeoJsonDialog], "{what}");
        assert!(!h.state().pad.add, "{what}");
    }
}

#[test]
fn the_menu_of_the_new_layers_puts_the_rows_that_read_a_file_under_import() {
    let mut h = empty_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    let top = |name: &str| control(&h, name).unwrap_or_else(|| panic!("{name}")).top();
    let heading = |name: &str| h.get_by_label(name).rect().top();
    let new = heading(vale_app::ui::pad::NEW_SECTION);
    let import = heading(vale_app::ui::pad::IMPORT_SECTION);
    for name in ["Lines", "Points", "Polygons", NEW_RASTER] {
        assert!(new < top(name) && top(name) < import, "{name}");
    }
    for name in [NEW_IMAGE, NEW_GEOJSON, NEW_HEIGHTMAP] {
        assert!(import < top(name), "{name}");
    }
    screenshot::save(&mut h, "pad-add-layer");
}

#[test]
fn a_geojson_file_adds_a_vector_layer_for_each_kind_at_its_longitude_and_latitude() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("coast.geojson");
    let json = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"name":"Port"},"geometry":{"type":"Point","coordinates":[-120.5,45.25]}},
      {"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[10,5]]}}
    ]}"#;
    std::fs::write(&file, json).unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let before = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    let project = &h.state().doc.project;
    assert_eq!(project.layers().len(), before + 2);
    // The panel of the top new layer opens.
    let top = h.state().pad.layer;
    assert_eq!(h.state().selected_layer, top);
    let Some(LayerRef::Vector(id)) = top else {
        panic!("{top:?}");
    };
    let points = project.layer(id).unwrap();
    assert_eq!(points.kind, LayerKind::Vector(GeometryKind::Point));
    let geometry = &points.features[0].geometry;
    assert_eq!(
        *geometry,
        vale_store::Geometry::Points(vec![[-120.5, 45.25]])
    );
}

#[test]
fn the_layers_panel_tells_of_a_geojson_file_that_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("broken.geojson");
    std::fs::write(&file, "{ not json").unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let before = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    assert_eq!(h.state().doc.project.layers().len(), before);
    assert!(
        h.query_by_label_contains("Cannot import broken.geojson")
            .is_some()
    );
}

/// The straight RGBA8 pixel of level 0 of an image of a project with no
/// file, at a pixel of the image.
fn image_pixel(h: &Pad, id: vale_store::ImageId, x: u32, y: u32) -> [u8; 4] {
    let tile = vale_store::IMAGE_TILE_SIZE;
    let key = (id, 0, x / tile, y / tile);
    let png = &h.state().image_tiles[&key];
    let (w, _, rgba) = vale_store::decode_tile(png).unwrap();
    let at = (((y % tile) * w + x % tile) * 4) as usize;
    rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn an_image_layer_comes_from_a_png_a_tiff_or_a_psd_with_alpha() {
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(512, 256);
    let files = [
        images::write_png(&dir.path().join("plates.png"), &picture),
        images::write_tiff(&dir.path().join("plates.tif"), &picture),
        images::write_psd(&dir.path().join("plates.psd"), &picture),
    ];
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    for (at, file) in files.into_iter().enumerate() {
        let what = file.display().to_string();
        h.state_mut().run_action(Action::ImportImageLayer(file));
        h.run_steps(2);
        let images = h.state().doc.project.images();
        assert_eq!(images.len(), at + 1, "{what}");
        let image = &images[at];
        let id = image.id;
        assert_eq!((image.width, image.height), (512, 256), "{what}");
        let layer = h.state().doc.project.image_layer(id).unwrap();
        assert_eq!(layer.name, "plates", "{what}");
        let style = vale_style::LayerStyle::from_json(layer.style.as_deref().unwrap()).unwrap();
        assert!(style.image_symbolizer().is_some(), "{what}");
        assert_eq!(image_pixel(&h, id, 100, 50)[3], 0, "{what}");
        assert_eq!(image_pixel(&h, id, 400, 50), [255, 0, 0, 255], "{what}");
        // The panel of the new layer opens with the result.
        assert_eq!(h.state().pad.layer, Some(LayerRef::Image(id)), "{what}");
        let note = h.query_by_label_contains("Imported plates.");
        assert!(note.is_some(), "{what}");
    }
}

#[test]
fn the_panel_of_an_image_layer_works_with_a_finger() {
    use vale_store::BlendMode;
    let dir = tempfile::tempdir().unwrap();
    let file = images::write_png(&dir.path().join("plates.png"), &images::half_red(512, 256));
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        h.state_mut()
            .run_action(Action::ImportImageLayer(file.clone()));
        let id = h.state().doc.project.images()[0].id;
        h.state_mut().pad.layer = None;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open plates");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Image(id)), "{what}");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Image(id)));
        check_controls(&h, &format!("{what} with the panel of an image layer"));
        let card = panel(&h, Panel::Layers).unwrap();
        for name in [LAYER_NAME, OPACITY, raster::BLEND] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
        assert!(
            texts.iter().any(|t| t == "512 × 256 px"),
            "{what}: {texts:?}"
        );
        // An image layer has no color stops and no values.
        assert!(control(&h, raster::COLOR_STOPS).is_none(), "{what}");
        assert!(!texts.iter().any(|t| t == "Values"), "{what}: {texts:?}");
        // The brush paints no image.
        assert!(!h.state().globe.paintable, "{what}");

        // A drag to the left lowers the opacity in whole percents.
        let slider = control(&h, OPACITY).unwrap();
        drag(
            &mut h,
            slider.center(),
            slider.center() - vec2(40.0, 0.0),
            None,
        );
        let opacity = h.state().doc.project.image(id).unwrap().opacity;
        assert!(opacity > 0.0 && opacity < 1.0, "{what}: {opacity}");
        assert_eq!((opacity * 100.0).round() / 100.0, opacity, "{what}");

        tap(&mut h, raster::BLEND);
        assert_eq!(h.state().pad.page, Some(Page::Blend), "{what}");
        check_controls(&h, &format!("{what} with the blend page of an image layer"));
        tap(&mut h, "Blend mode Multiply");
        let image = h.state().doc.project.image(id).unwrap();
        assert_eq!(image.blend, BlendMode::Multiply, "{what}");
        let layer = h.state().doc.project.image_layer(id).unwrap();
        let style = vale_style::LayerStyle::from_json(layer.style.as_deref().unwrap()).unwrap();
        let look = style.image_symbolizer().unwrap();
        assert_eq!((look.opacity, look.blend), (opacity, BlendMode::Multiply));
        tap(&mut h, "Back to plates");
        assert_eq!(h.state().pad.page, None, "{what}");
    }
}

#[test]
fn the_layers_panel_shows_why_an_image_layer_did_not_import() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.png");
    std::fs::write(&file, b"not an image").unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    h.state_mut().run_action(Action::ImportImageLayer(file));
    h.run_steps(2);
    assert!(h.state().doc.project.images().is_empty());
    assert!(h.query_by_label_contains("notes").is_some());
}
