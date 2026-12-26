//! The form that adds a raster layer.

use crate::*;

#[test]
fn a_new_raster_layer_has_the_picked_face_size() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        // The face size of `--face-size` is in the list, and it is on.
        h.state_mut().form_face_size = Some(64);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(
            (form.sizes.as_slice(), form.face_size),
            (&[64, 1024, 2048, 4096, 8192][..], 64)
        );
        // The form opens on the height preset.
        assert_eq!((form.name.as_str(), form.height()), ("Height", true));
        check_controls(&h, &format!("{what} with the form of a raster layer"));
        for size in [64, 1024, 2048, 4096, 8192] {
            assert!(
                control(&h, &face_size_name(size)).is_some(),
                "{what}: {size}"
            );
        }

        tap(&mut h, &face_size_name(1024));
        assert_eq!(h.state().raster_form.as_ref().unwrap().face_size, 1024);
        form_tap(&mut h, raster_form::ADD);
        assert!(h.state().raster_form.is_none(), "{what}");
        let state = h.state();
        let rasters = state.doc.project.rasters();
        assert_eq!(rasters.len(), 1, "{what}");
        let first = rasters[0].id;
        assert_eq!(rasters[0].face_size, 1024, "{what}");
        assert_eq!(state.globe.raster_map(first).unwrap().face_size(), 1024);
        assert_eq!(state.pad.layer, Some(LayerRef::Raster(first)));
        assert_eq!(state.selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(state.globe.raster(), Some(first));

        // The next layer has the size that is on at first.
        open_raster_form(&mut h);
        assert_eq!(h.state().raster_form.as_ref().unwrap().name, "Height 2");
        form_tap(&mut h, raster_form::ADD);
        let second = h.state().doc.project.rasters()[1].clone();
        assert_eq!(raster_name(&h, second.id), "Height 2");
        assert_eq!(second.face_size, 64);
        let state = h.state();
        assert_eq!(state.globe.raster_map(second.id).unwrap().face_size(), 64);
        assert_eq!(state.globe.raster_map(first).unwrap().face_size(), 1024);

        // The close button adds no layer.
        open_raster_form(&mut h);
        tap(&mut h, &format!("Close {}", raster_form::TITLE));
        assert!(h.state().raster_form.is_none());
        assert_eq!(h.state().doc.project.rasters().len(), 2, "{what}");
    }
}

#[test]
fn the_form_offers_four_face_sizes_and_the_preset_gives_the_default() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        // The form opens on the height preset.
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(form.sizes, [1024, 2048, 4096, 8192], "{what}");
        assert_eq!(PRESETS[form.preset].name, "Height");
        assert_eq!(form.face_size, 8192, "{what}");
        check_controls(&h, &format!("{what} with the four face sizes"));
        let screen = h.state().pad.rects.unwrap().screen;
        for preset in PRESETS {
            let chip = control(&h, preset.name).unwrap();
            assert!(screen.contains_rect(chip), "{what}: {}", preset.name);
        }
        let top = |size: &usize| control(&h, &face_size_name(*size)).unwrap().top();
        let tops: Vec<f32> = form.sizes.iter().map(top).collect();
        assert!(tops.is_sorted(), "{what}: {tops:?}");

        // The face size follows the preset.
        for preset in PRESETS {
            tap(&mut h, preset.name);
            let form = h.state().raster_form.as_ref().unwrap();
            assert_eq!(form.face_size, preset.face_size, "{}", preset.name);
        }
        let sizes: Vec<usize> = PRESETS.iter().map(|preset| preset.face_size).collect();
        assert_eq!(sizes, [8192, 2048, 2048, 2048, 2048]);

        // A face size that the user picks is the size of the layer.
        tap(&mut h, "Precipitation");
        tap(&mut h, &face_size_name(1024));
        form_tap(&mut h, raster_form::ADD);
        let rain = h.state().doc.project.rasters()[0].clone();
        assert_eq!((rain.face_size, rain.unit.as_str()), (1024, "mm"), "{what}");
    }

    // With `--face-size`, that size is on for each preset.
    let mut state = state();
    state.form_face_size = Some(256);
    let mut form = RasterForm::open(&state);
    for index in 0..PRESETS.len() {
        form.set_preset(index, &state);
        assert_eq!(form.face_size, 256);
    }
    // A device with a small limit has no larger face size.
    let sizes = raster_form::face_sizes(None, 4096);
    assert_eq!(sizes, [1024, 2048, 4096]);
    assert_eq!(raster_form::first_face_size(&sizes, 8192), 4096);
}

#[test]
fn each_preset_adds_a_layer_with_its_unit_and_its_range() {
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().form_face_size = Some(64);
    open_panel(&mut h, "Layers");
    let wanted = [
        ("Height", "m", (-6000.0, 6000.0)),
        ("Precipitation", "mm", (0.0, 4000.0)),
        ("Temperature", "°C", (-60.0, 60.0)),
        ("Pressure", "hPa", (950.0, 1050.0)),
        ("Custom", "", (0.0, 100.0)),
    ];
    for (index, (preset, unit, range)) in wanted.into_iter().enumerate() {
        open_raster_form(&mut h);
        tap(&mut h, preset);
        // The name follows the preset. The unit and the range of each
        // preset but Height are fields.
        let name = if preset == "Custom" { "Raster" } else { preset };
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!((form.name.as_str(), form.unit.as_str()), (name, unit));
        let fields = control(&h, raster_form::UNIT).is_some()
            && control(&h, raster_form::MINIMUM).is_some()
            && control(&h, raster_form::MAXIMUM).is_some();
        assert_eq!(fields, preset != "Height", "{preset}");
        check_controls(&h, &format!("the form of the preset {preset}"));
        form_tap(&mut h, raster_form::ADD);
        let state = h.state();
        let rasters = state.doc.project.rasters();
        assert_eq!(rasters.len(), index + 1, "{preset}");
        let raster = &rasters[index];
        assert_eq!(raster.unit, unit, "{preset}");
        assert_eq!((raster.value_min, raster.value_max), range, "{preset}");
        assert_eq!(raster.face_size, 64, "{preset}");
        assert_eq!(raster_name(&h, raster.id), name);
        // The bands of the layer have stops in the range.
        let bands = &state.globe.raster_map(raster.id).unwrap().bands;
        assert_eq!((bands.min(), bands.max()), range, "{preset}");
        let stops = bands.stops();
        let inner: Vec<f64> = stops[1..stops.len() - 1].iter().map(|s| s.value).collect();
        assert!(inner.len() >= 4, "{preset}: {inner:?}");
        let inside = |value: &f64| *value > range.0 && *value < range.1;
        assert!(inner.iter().all(inside), "{preset}: {inner:?}");
        // Only the height preset gives a height layer. It has a sea split,
        // and it starts as a sea. Each other layer has one ramp, and it
        // starts at the minimum of its range.
        let height = preset == "Height";
        assert_eq!(state.globe.is_height(), height, "{preset}");
        assert_eq!(bands.sea().is_some(), height, "{preset}");
        let map = state.globe.raster_map(raster.id).unwrap();
        let start = if height { -2500.0 } else { range.0 };
        assert_eq!(map.base(), bands.level(start), "{preset}");
        assert_eq!(map.allocated_tiles(), 0, "{preset}");
    }

    // A name that the user typed stays when the preset changes.
    open_raster_form(&mut h);
    type_text(&mut h, raster_form::NAME, "Rain");
    tap(&mut h, "Precipitation");
    let form = h.state().raster_form.clone().unwrap();
    assert_eq!((form.name.as_str(), form.unit.as_str()), ("Rain", "mm"));
    // A preset is a start only: the unit and the range are free.
    type_text(&mut h, raster_form::UNIT, "cm");
    type_text(&mut h, raster_form::MAXIMUM, "400");
    form_tap(&mut h, raster_form::ADD);
    let rain = h.state().doc.project.rasters()[5].clone();
    assert_eq!((rain.unit.as_str(), rain.value_max), ("cm", 400.0));
}

#[test]
fn the_height_preset_sets_the_elevation_range() {
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().form_face_size = Some(64);
    open_panel(&mut h, "Layers");
    open_raster_form(&mut h);
    tap(&mut h, "Height");
    for name in [raster_form::LOWEST, raster_form::HIGHEST] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "0.18 m"), "{texts:?}");
    check_controls(&h, "the form of a height layer");

    // A range with no sea is valid. An end under 1 m from 0 m is refused.
    type_text(&mut h, raster_form::LOWEST, "0");
    assert!(h.query_by_label(vale_app::ui::LOWEST_NEAR_ZERO).is_none());
    type_text(&mut h, raster_form::LOWEST, "0.5");
    assert!(control(&h, raster_form::ADD).is_none());
    assert!(h.query_by_label(vale_app::ui::LOWEST_NEAR_ZERO).is_some());
    type_text(&mut h, raster_form::LOWEST, "-31000");
    assert!(control(&h, raster_form::ADD).is_none());
    assert!(h.query_by_label(vale_app::ui::LOWEST_TOO_LOW).is_some());

    // The meters of one level follow the range.
    type_text(&mut h, raster_form::LOWEST, "-11000");
    type_text(&mut h, raster_form::HIGHEST, "9000");
    let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "0.31 m"), "{texts:?}");
    form_tap(&mut h, raster_form::ADD);
    let raster = h.state().doc.project.rasters()[0].clone();
    assert_eq!((raster.value_min, raster.value_max), (-11000.0, 9000.0));
    let map = h.state().globe.raster_map(raster.id).unwrap();
    let range = map.elevation();
    assert_eq!((range.min, range.max), (-11000.0, 9000.0));
    assert_eq!(map.base(), range.level(-2500.0));
    assert!(h.state().globe.is_height());
}

#[test]
fn the_form_shows_the_values_next_to_each_face_size() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        let card = |h: &Pad, name: &str| control(h, name).unwrap();
        let shows = |h: &Pad, text: &str, row: Rect| {
            let label = h.get_by_label(text).rect();
            assert!(
                row.expand(1.0).contains_rect(label),
                "{what}: {text} at {label:?}"
            );
        };
        let (small, large) = (face_size_name(4096), face_size_name(8192));
        shows(&h, "2.4 km per pixel", card(&h, &small));
        shows(&h, "16,384 × 8,192", card(&h, &small));
        shows(&h, "1.2 km per pixel", card(&h, &large));
        shows(&h, "32,768 × 16,384", card(&h, &large));

        // The ground of a pixel follows the radius and the units of the
        // world.
        h.state_mut().doc.set_radius_km(6371.0 / 2.0);
        h.run_steps(2);
        shows(&h, "1.2 km per pixel", card(&h, &small));
        shows(&h, "610 m per pixel", card(&h, &large));
        shows(&h, "32,768 × 16,384", card(&h, &large));
        h.state_mut().doc.set_radius_km(6371.0);
        h.state_mut().doc.project.world.units = Units::Imperial;
        h.run_steps(2);
        shows(&h, "1.5 mi per pixel", card(&h, &small));
    }
}

#[test]
fn the_form_adds_a_raster_layer_of_another_unit() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        h.state_mut().form_face_size = Some(64);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        // The form opens on the height preset. The height layer of the
        // world has the name Height. A height has a fixed unit.
        assert_eq!(h.state().raster_form.as_ref().unwrap().name, "Height 2");
        for name in [
            raster_form::UNIT,
            raster_form::MINIMUM,
            raster_form::MAXIMUM,
        ] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        // The custom preset has a plain value.
        tap(&mut h, "Custom");
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!((form.name.as_str(), form.height()), ("Raster", false));
        assert_eq!(
            (form.unit.as_str(), form.min.as_str(), form.max.as_str()),
            ("", "0", "100")
        );
        tap(&mut h, "Precipitation");
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(
            (form.name.as_str(), form.height()),
            ("Precipitation", false)
        );
        assert_eq!(
            (form.unit.as_str(), form.min.as_str(), form.max.as_str()),
            ("mm", "0", "4000")
        );
        check_controls(&h, &format!("{what} with the form of another raster layer"));
        let screen = h.state().pad.rects.unwrap().screen;
        form_scroll_to(&mut h, raster_form::ADD);
        for name in [raster_form::UNIT, raster_form::MAXIMUM, raster_form::ADD] {
            assert!(
                screen.contains_rect(control(&h, name).unwrap()),
                "{what}: {name}"
            );
        }

        // The form does not add a layer with an empty range.
        type_text(&mut h, raster_form::MAXIMUM, "0");
        assert!(control(&h, raster_form::ADD).is_none(), "{what}");
        // The error is below the field.
        let error = text_rect(&h, "Maximum must be greater than minimum.");
        let field = control(&h, raster_form::MAXIMUM).unwrap();
        assert!(error.top() >= field.bottom() - 0.5, "{what}");
        assert!(error.top() <= field.bottom() + 24.0, "{what}");
        type_text(&mut h, raster_form::MAXIMUM, "2500");
        // A plain value has no unit.
        type_text(&mut h, raster_form::UNIT, " ");
        form_scroll_to(&mut h, raster_form::ADD);
        assert!(control(&h, raster_form::ADD).is_some(), "{what}");
        assert_eq!(h.state().doc.project.rasters().len(), 1);

        type_text(&mut h, raster_form::UNIT, "°C");
        type_text(&mut h, raster_form::MINIMUM, "-50");
        type_text(&mut h, raster_form::MAXIMUM, "50");
        type_text(&mut h, raster_form::NAME, "Heat");
        form_tap(&mut h, raster_form::ADD);
        let heat = h.state().doc.project.rasters()[1].clone();
        assert_eq!(raster_name(&h, heat.id), "Heat");
        assert_eq!(heat.unit, "°C");
        assert_eq!(
            (heat.value_min, heat.value_max, heat.face_size),
            (-50.0, 50.0, 64)
        );
        let state = h.state();
        assert_eq!(state.selected_layer, Some(LayerRef::Raster(heat.id)));
        assert!(!state.globe.is_height());
        check_controls(
            &h,
            &format!("{what} with the panel of another raster layer"),
        );
    }
}

/// The rectangle of the text `text`.
fn text_rect(h: &Pad, text: &str) -> Rect {
    let node = h.get_by_label(text);
    let bounds = node.accesskit_node().raw_bounds().unwrap();
    Rect::from_min_max(
        pos2(bounds.x0 as f32, bounds.y0 as f32),
        pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}

#[test]
fn a_custom_layer_with_the_unit_m_is_a_height_layer() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        h.state_mut().form_face_size = Some(64);
        // A vector tool is on before the add.
        h.state_mut().globe.tool = vale_app::globe::Tool::Polygon;
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        tap(&mut h, "Custom");
        type_text(&mut h, raster_form::UNIT, "m");
        assert!(h.state().raster_form.as_ref().unwrap().height(), "{what}");
        // A height range that the form rejects has an error below the field.
        type_text(&mut h, raster_form::MAXIMUM, "40000");
        assert!(control(&h, raster_form::ADD).is_none(), "{what}");
        let error = text_rect(&h, vale_app::ui::HIGHEST_TOO_HIGH);
        let field = control(&h, raster_form::MAXIMUM).unwrap();
        assert!(error.top() >= field.bottom() - 0.5, "{what}");
        assert!(error.top() <= field.bottom() + 24.0, "{what}");

        type_text(&mut h, raster_form::MINIMUM, "-6000");
        type_text(&mut h, raster_form::MAXIMUM, "6000");
        form_tap(&mut h, raster_form::ADD);
        assert!(h.state().raster_form.is_none(), "{what}");
        let raster = h.state().doc.project.rasters()[0].clone();
        assert!(vale_app::ui::is_height(&raster), "{what}");
        assert_eq!((raster.value_min, raster.value_max), (-6000.0, 6000.0));
        let state = h.state();
        assert_eq!(state.selected_layer, Some(LayerRef::Raster(raster.id)));
        assert_eq!(state.globe.raster(), Some(raster.id));
        assert!(state.globe.is_height(), "{what}");
        // The brush edits the new layer.
        assert_eq!(state.globe.tool, vale_app::globe::Tool::Brush);
        assert!(state.globe.brushing(), "{what}");
        for name in [SCULPT, TERRAIN] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
    }
}

#[test]
fn keep_proportions_and_the_presets_change_the_size_fields() {
    use raster_export_form::{HEIGHT_FIELD, KEEP_PROPORTIONS, PRESETS, SCALE, WIDTH_FIELD};
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = layer_export_pad(size);
        let fields = |h: &Pad| {
            let form = h.state().raster_export_form.as_ref().unwrap();
            (form.width.clone(), form.height.clone(), form.scale.clone())
        };
        assert_eq!(fields(&h), ("256".into(), "128".into(), "100".into()));
        tap_form(&mut h, PRESETS[3]);
        assert_eq!(fields(&h), ("1024".into(), "512".into(), "400".into()));
        tap_form(&mut h, PRESETS[1]);
        assert_eq!(fields(&h), ("128".into(), "64".into(), "50".into()));
        scroll_form_to(&mut h, WIDTH_FIELD);
        type_text(&mut h, WIDTH_FIELD, "300");
        assert_eq!(fields(&h).1, "150", "{size:?}");
        tap_form(&mut h, KEEP_PROPORTIONS);
        scroll_form_to(&mut h, HEIGHT_FIELD);
        type_text(&mut h, HEIGHT_FIELD, "40");
        assert_eq!(fields(&h).0, "300", "{size:?}");
        scroll_form_to(&mut h, SCALE);
        type_text(&mut h, SCALE, "25");
        assert_eq!(fields(&h), ("64".into(), "32".into(), "25".into()));
    }
}

#[test]
fn custom_values_show_the_lowest_and_the_highest_and_a_float_hides_the_values() {
    use raster_export_form::{DEPTH, HIGHEST, LOWEST, VALUES, choice_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = layer_export_pad(size);
        assert!(control(&h, LOWEST).is_none());
        tap_form(&mut h, &choice_name(VALUES, "Custom"));
        for name in [LOWEST, HIGHEST] {
            scroll_form_to(&mut h, name);
            assert!(control(&h, name).unwrap().height() >= 44.0, "{size:?}");
        }
        tap_form(&mut h, &choice_name(DEPTH, "32-bit float"));
        h.run_steps(2);
        for name in [LOWEST, HIGHEST, &choice_name(VALUES, "Custom")] {
            assert!(control(&h, name).is_none(), "{size:?}: {name}");
        }
        // The form keeps the choice of the values.
        let form = h.state().raster_export_form.as_ref().unwrap();
        assert!(matches!(
            form.settings.range,
            vale_app::globe::export::ValueRange::Custom(..)
        ));
    }
}

#[test]
fn the_rock_layers_show_only_for_a_height_layer_with_the_experiment_on() {
    use vale_app::settings::Feature;
    use vale_app::ui::pad::rock::DETAILS;
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = empty_pad(size);
        h.state_mut().form_face_size = Some(64);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        assert!(control(&h, DETAILS[1]).is_none(), "{size:?}");
        h.state_mut()
            .settings
            .set_feature(Feature::RockLayers, true)
            .unwrap();
        h.run();
        check_controls(&h, &format!("{size:?} with the rock layers"));
        form_scroll_to(&mut h, DETAILS[1]);
        for name in DETAILS {
            assert!(control(&h, name).unwrap().height() >= 44.0, "{size:?}");
        }
        screenshot::save(&mut h, &format!("pad-rock-form-{}", size.0));
        // A new layer starts at Off.
        assert_eq!(h.state().raster_form.as_ref().unwrap().rock_cell, None);
        form_tap(&mut h, DETAILS[1]);
        form_tap(&mut h, raster_form::ADD);
        let state = h.state();
        let raster = &state.doc.project.rasters()[0];
        assert_eq!(raster.rock.as_ref().unwrap().cell, 4, "{size:?}");
        let map = state.globe.raster_map(raster.id).unwrap();
        assert_eq!(map.rock().unwrap().cell_size(), 4);

        // A layer of another unit has no rock.
        open_raster_form(&mut h);
        let mut form = h.state().raster_form.clone().unwrap();
        form.set_preset(raster_form::HEIGHT + 1, h.state());
        assert!(!form.height());
        h.state_mut().raster_form = Some(form);
        h.run();
        assert!(control(&h, DETAILS[1]).is_none(), "{size:?}");
    }
}
