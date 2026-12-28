//! The export forms of the world and of a raster layer.

use crate::*;

#[test]
fn the_height_panel_opens_the_layer_export_form() {
    use raster_export_form::{
        CANCEL, EXPORT, FORMAT, HEIGHT_FIELD, KEEP_PROPORTIONS, NAME, PRESETS, REGION, SCALE,
        VALUES, WIDTH_FIELD, choice_name,
    };
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = height_pad(size);
        check_controls(&h, &what);
        // The row is below the import row, and the two rows are in the panel.
        let import = control(&h, IMPORT_HEIGHTMAP).unwrap();
        let export = control(&h, EXPORT_LAYER).unwrap();
        assert!(export.top() >= import.bottom(), "{what}");
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(export), "{what}: {export:?}");
        tap(&mut h, EXPORT_LAYER);
        assert!(h.state().actions.is_empty());
        let form = h.state().raster_export_form.as_ref().map(|f| f.id);
        assert_eq!(form, h.state().selected_raster(), "{what}");
        h.run_steps(2);
        let card = layer_export_card(&h);
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(card), "{what}: {card:?}");
        // The form covers each other control.
        assert!(control(&h, EXPORT_LAYER).is_none(), "{what}");
        let names = [
            CANCEL.to_string(),
            EXPORT.to_string(),
            choice_name(FORMAT, "PNG"),
            choice_name(REGION, "Custom"),
            WIDTH_FIELD.to_string(),
            HEIGHT_FIELD.to_string(),
            KEEP_PROPORTIONS.to_string(),
            SCALE.to_string(),
            PRESETS[7].to_string(),
            choice_name(VALUES, "Data range"),
            NAME.to_string(),
        ];
        for name in &names {
            scroll_form_to(&mut h, name);
            let rect = control(&h, name).unwrap();
            let card = layer_export_card(&h);
            assert!(card.contains_rect(rect), "{what}: {name} {rect:?} {card:?}");
            assert!(rect.height() >= 44.0, "{what}: {name} {rect:?}");
            check_controls(&h, &format!("{what} at {name}"));
        }
        tap_form(&mut h, CANCEL);
        assert!(h.state().raster_export_form.is_none(), "{what}");
        assert!(h.state().actions.is_empty(), "{what}");
    }
}

#[test]
fn a_world_with_no_raster_layer_has_no_export_row() {
    for size in BOARDS {
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        assert!(control(&h, IMPORT_HEIGHTMAP).is_none(), "{size:?}");
        assert!(control(&h, EXPORT_LAYER).is_none(), "{size:?}");
        assert!(h.query_by_label(EXPORT_LAYER).is_none(), "{size:?}");
    }
}

#[test]
fn the_layer_export_form_asks_for_the_file_with_the_format_of_the_form() {
    use raster_export_form::{DEPTH, EXPORT, FORMAT, choice_name};
    use vale_app::globe::export::RasterFormat;
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = layer_export_pad(size);
        tap_form(&mut h, &choice_name(FORMAT, "PNG"));
        tap_form(&mut h, &choice_name(DEPTH, "8-bit"));
        tap_form(&mut h, EXPORT);
        let spec = match h.state().actions.as_slice() {
            [Action::ExportRasterDialog(spec)] => spec.clone(),
            actions => panic!("{size:?}: {actions:?}"),
        };
        assert_eq!(spec.name, "Terra Height.png", "{size:?}");
        assert_eq!(spec.export.format, RasterFormat::Png8, "{size:?}");
        assert_eq!(Some(spec.id), h.state().selected_raster());
    }
}

#[test]
fn the_layer_export_form_has_the_colors_and_the_projection() {
    use raster_export_form::{
        CANCEL, DEPTH, EXPORT, FORMAT, IMAGE, KEEP_PROPORTIONS, NO_PLACE, VALUES, choice_name,
    };
    use vale_app::globe::export::Content;
    use vale_app::ui::pad::atlas::{OBLIQUE, PROJECTION, RESOLUTION};
    use vale_sphere::ProjectionKind;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = layer_export_pad(size);
        tap_form(&mut h, &choice_name(IMAGE, "Colors"));
        for name in [
            choice_name(FORMAT, "RAW"),
            choice_name(DEPTH, "16-bit"),
            choice_name(VALUES, "Custom"),
            KEEP_PROPORTIONS.to_string(),
        ] {
            assert!(h.query_by_label(&name).is_none(), "{what}: {name}");
        }
        scroll_form_to(&mut h, RESOLUTION);
        type_text(&mut h, RESOLUTION, "300");

        // The list has each projection of the map frames.
        tap_form(&mut h, PROJECTION);
        for kind in ProjectionKind::ALL {
            scroll_form_to(&mut h, kind.name());
            let row = control(&h, kind.name()).unwrap();
            assert!(row.height() >= 44.0, "{what}: {row:?}");
        }
        tap_form(&mut h, ProjectionKind::EqualEarth.name());
        assert!(h.query_by_label(NO_PLACE).is_none(), "{what}");
        tap_form(&mut h, OBLIQUE);
        assert!(h.query_by_label(NO_PLACE).is_some(), "{what}");
        assert!(!disabled(&h, EXPORT), "{what}");

        tap_form(&mut h, EXPORT);
        let export = match h.state().actions.as_slice() {
            [Action::ExportRasterDialog(spec)] => spec.export.clone(),
            actions => panic!("{what}: {actions:?}"),
        };
        assert_eq!((export.content, export.dpi), (Content::Colors, 300));
        assert_eq!(export.projection.kind, ProjectionKind::EqualEarth);
        assert!(export.projection.azimuth.is_some(), "{what}");

        // The next form of the layer has the same choices.
        h.state_mut().actions.clear();
        tap_form(&mut h, CANCEL);
        let id = h.state().selected_raster().unwrap();
        h.state_mut().open_raster_export(id);
        let form = h.state().raster_export_form.as_ref().unwrap();
        assert_eq!(form.export(), export, "{what}");
    }
}

#[test]
fn a_custom_region_shows_four_fields_and_an_error_turns_the_export_off() {
    use raster_export_form::{EAST, EXPORT, NORTH, REGION, SOUTH, WEST, choice_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = layer_export_pad(size);
        assert!(control(&h, WEST).is_none());
        tap_form(&mut h, &choice_name(REGION, "Custom"));
        for name in [WEST, EAST, SOUTH, NORTH] {
            scroll_form_to(&mut h, name);
            assert!(control(&h, name).unwrap().height() >= 44.0, "{size:?}");
        }
        assert!(!disabled(&h, EXPORT), "{size:?}");
        scroll_form_to(&mut h, SOUTH);
        type_text(&mut h, SOUTH, "95");
        let error = "Latitudes must be from \u{2212}90 to 90.";
        assert!(h.query_by_label(error).is_some(), "{size:?}");
        assert!(disabled(&h, EXPORT), "{size:?}");
        scroll_form_to(&mut h, SOUTH);
        type_text(&mut h, SOUTH, "10");
        assert!(h.query_by_label(error).is_none(), "{size:?}");
        assert!(!disabled(&h, EXPORT), "{size:?}");
        let form = h.state().raster_export_form.as_ref().unwrap();
        assert_eq!(form.export().bounds.south, 10.0);
        assert_eq!(form.height, "57", "{size:?}");
    }
}

#[test]
fn the_layer_export_form_shows_the_preview_and_the_details() {
    use raster_export_form::{NONE, PREVIEW, VALUES, choice_name};
    let mut h = layer_export_pad(BOARDS[0]);
    let state = h.state_mut();
    let form = state.raster_export_form.as_ref().unwrap();
    let (id, bounds) = (form.id, form.settings.bounds());
    let stats = state
        .export_stats
        .get_now(id, bounds, &state.globe)
        .unwrap();
    h.run_steps(2);
    assert!(h.query_by_label(PREVIEW).is_some());
    let world = h.state().doc.project.world.clone();
    let form = h.state().raster_export_form.as_ref().unwrap();
    let details = form.details(&world, Some(&stats));
    assert_eq!(details.image_size, "256 × 128 px");
    assert_eq!(details.clipped.as_deref(), Some(NONE));
    assert_eq!(form.details(&world, None).clipped.as_deref(), Some("–"));

    tap_form(&mut h, &choice_name(VALUES, "Custom"));
    let form = h.state_mut().raster_export_form.as_mut().unwrap();
    form.set_lowest("0");
    form.set_highest("50");
    let details = form.details(&world, Some(&stats));
    let clipped = details.clipped.unwrap();
    assert!(clipped.contains("below"), "{clipped}");
    h.run_steps(2);
    assert!(h.query_by_label(PREVIEW).is_some());
}

#[test]
fn the_layer_export_form_remembers_the_settings_of_each_layer() {
    use raster_export_form::{CANCEL, EXPORT, FORMAT, RasterExportForm, choice_name};
    use vale_app::globe::export::RasterFormat;
    let mut h = layer_export_pad(BOARDS[0]);
    tap_form(&mut h, &choice_name(FORMAT, "RAW"));
    tap_form(&mut h, EXPORT);
    h.state_mut().actions.clear();
    tap_form(&mut h, CANCEL);
    assert!(h.state().raster_export_form.is_none());
    let height = h.state().selected_raster().unwrap();
    tap(&mut h, EXPORT_LAYER);
    let form = h.state().raster_export_form.as_ref().unwrap();
    assert_eq!(form.settings.format, RasterFormat::Raw16);
    assert_eq!(h.state().raster_export(height).format, RasterFormat::Raw16);

    // Another layer has its own settings.
    let spec = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(spec).unwrap();
    let form = RasterExportForm::open(h.state(), rain).unwrap();
    assert_eq!(form.settings.format, RasterFormat::GeoTiff16);
    assert_eq!(form.name, "Terra Rain");
}

#[test]
fn the_height_panel_shows_no_text_of_an_export() {
    let dir = tempfile::tempdir().unwrap();
    for size in BOARDS {
        let mut h = height_pad(size);
        let path = dir.path().join("Terra.tif");
        h.state_mut().run_action(Action::ExportHeightmap(path));
        h.run_steps(3);
        assert_eq!(h.state().status, "Exported Terra.tif (256 × 128)");
        assert!(h.query_by_label_contains("Exported").is_none(), "{size:?}");
        check_controls(&h, &format!("{size:?} after an export"));

        // A folder is in the place of the file.
        let path = dir.path().to_path_buf();
        h.state_mut().run_action(Action::ExportHeightmap(path));
        h.run_steps(3);
        assert!(h.state().status.contains("cannot write"), "{size:?}");
        assert!(h.query_by_label_contains("cannot write").is_none());
    }
}

/// A named pipe holds the worker until the test opens the pipe.
#[cfg(unix)]
#[test]
fn the_export_row_is_off_while_an_export_runs() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("Terra.tif");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());

    let mut h = height_pad(BOARDS[0]);
    h.state_mut().headless = false;
    h.state_mut()
        .run_action(Action::ExportHeightmap(pipe.clone()));
    h.run_steps(2);
    assert!(h.state().globe.exporting());
    assert!(control(&h, EXPORT_LAYER).is_none());
    // The brush and the import stay on.
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    // The form shows the progress, and the panel does not.
    assert!(h.query_by_label_contains("Exporting").is_none());

    // The worker cannot write a GeoTIFF to a pipe, so the export fails.
    drop(std::fs::File::open(&pipe).unwrap());
    let start = std::time::Instant::now();
    while h.state().globe.exporting() {
        assert!(start.elapsed().as_secs() < 30, "the export did not end");
        h.step();
    }
    h.run_steps(2);
    assert!(control(&h, EXPORT_LAYER).is_some());
    assert!(h.state().export_note.is_some());
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_show_the_export_row() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (name, size) in [("landscape", (1194.0, 834.0)), ("third", (375.0, 834.0))] {
        let mut state = state();
        state.globe.set_face_size(64);
        state.pad.open(Panel::Layers);
        let height = state.add_height();
        state.pad.layer = Some(LayerRef::Raster(height));
        state
            .globe
            .map
            .set(0, 0, 0, Elevation::default().level(100.0));
        state.run_action(Action::ExportHeightmap(dir.path().join("Terra.tif")));
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = headless::ui_harness(state, size, 1.0, setup);
        h.run_steps(4);
        scroll_to_control(&mut h, EXPORT_LAYER);
        // The heightmap goes to the GPU in parts. Each render sends one part.
        for _ in 0..8 {
            h.render().unwrap();
        }
        h.render()
            .unwrap()
            .save(format!("../../target/app/test-pad-export-{name}.png"))
            .unwrap();
        let note = h.state().export_note.as_ref().unwrap();
        assert!(note.text.starts_with("Exported Terra.tif"), "{}", note.text);
        assert!(control(&h, EXPORT_LAYER).is_some(), "{name}");
    }
}

#[test]
fn the_world_menu_ends_with_export_and_about_in_both_workspaces() {
    for size in BOARDS {
        for workspace in [Workspace::Globe, Workspace::Atlas] {
            let mut h = pad(size);
            h.state_mut().workspace = workspace;
            h.run_steps(3);
            let compact = h.state().pad.rects.unwrap().class == WidthClass::Compact;
            if compact {
                // The workspace menu holds the row, after the Worlds row.
                tap(&mut h, "Workspace");
                let menu = h.state().pad.menu_rect.unwrap();
                let rows = ["World", "Atlas", WORLDS_ROW, EXPORT];
                let tops = rows.map(|name| {
                    let row = control(&h, name)
                        .unwrap_or_else(|| panic!("{size:?} {workspace:?}: no {name}"));
                    assert!(menu.contains_rect(row) && row.height() >= 44.0, "{name}");
                    row.top()
                });
                assert!(tops.is_sorted(), "{size:?} {workspace:?}: {tops:?}");
                tap(&mut h, WORLDS_ROW);
                assert!(control(&h, EXPORT).is_none(), "{size:?} {workspace:?}");
                continue;
            }
            open_worlds(&mut h);
            let menu = h.state().pad.worlds_rect.unwrap();
            let export =
                control(&h, EXPORT).unwrap_or_else(|| panic!("{size:?} {workspace:?}: no Export"));
            assert!(menu.contains_rect(export), "{size:?} {workspace:?}");
            // "About Vale" is the last row, after Export. The menu covers
            // the tools, so only the rows of the menu count.
            let about = control(&h, vale_app::ui::about::TITLE).unwrap();
            let rows = [
                NEW_WORLD,
                WORLD_PROPERTIES,
                vale_app::ui::settings_page::SETTINGS,
                EXPORT,
            ];
            for name in rows {
                let row = control(&h, name).unwrap_or_else(|| panic!("{size:?}: no {name}"));
                assert!(row.bottom() <= about.top(), "{size:?} {workspace:?} {name}");
            }
            assert!(menu.contains_rect(about), "{size:?} {workspace:?}");
            assert!(export.top() > control(&h, WORLD_PROPERTIES).unwrap().bottom());
            tap(&mut h, EXPORT);
            assert!(h.state().export_form.is_some(), "{size:?} {workspace:?}");
        }
    }
}

#[test]
fn the_export_row_opens_the_export_form() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(3);
        let rects = h.state().pad.rects.unwrap();
        if rects.class == WidthClass::Compact {
            tap(&mut h, "Workspace");
        } else {
            tap(&mut h, WORLDS);
        }
        tap(&mut h, EXPORT);
        assert!(h.state().export_form.is_some(), "{size:?}");
        assert!(h.state().pad.worlds.is_none() && !h.state().pad.menu);
        h.run_steps(2);
        let id = egui::Id::new("export-form");
        let form = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        if rects.class == WidthClass::Compact {
            assert_eq!(form.width(), size.0, "{size:?}");
            assert_eq!(form.bottom(), size.1, "{size:?}");
            assert!(form.top() <= rects.bands.top + 1.0, "{size:?}");
        } else {
            assert_eq!(form.width(), export_form::WIDTH, "{size:?}");
            assert_eq!(form.center().x, size.0 / 2.0, "{size:?}");
        }
        // The form covers each other control.
        let names: Vec<&str> = h
            .state()
            .pad
            .controls
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(names.contains(&export_form::CANCEL), "{size:?}");
        assert!(
            !names.contains(&WORLDS) && !names.contains(&"Workspace"),
            "{size:?}"
        );
        tap(&mut h, export_form::CANCEL);
        assert!(h.state().export_form.is_none(), "{size:?}");
    }
}

#[test]
fn the_export_form_shows_the_details_in_its_card() {
    let mut h = pad((1194.0, 834.0));
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(2);
    let form = ExportForm::new(h.state());
    h.state_mut().export_form = Some(form);
    h.run_steps(3);
    let card = (h.ctx)
        .memory(|m| m.area_rect(egui::Id::new("export-form")))
        .unwrap();
    assert!(card.bottom() <= 834.0, "{card:?}");
    for label in [export_form::PAGE_SIZE, export_form::RESOLUTION] {
        let row = h.get_by_label(label).rect();
        assert!(card.contains_rect(row), "{label}: {row:?} {card:?}");
    }
}

#[test]
fn the_export_forms_on_the_outer_screen_of_iphone_duo_keep_out_of_the_camera() {
    use vale_app::ui::export_form::ExportForm;
    for (pose, size, safe, camera) in DUO_OUTER {
        let mut h = duo_outer(size, safe, camera, false);
        let id = h.state_mut().add_height();
        h.state_mut().open_raster_export(id);
        h.run_steps(3);
        assert!(h.state().raster_export_form.is_some(), "{pose}");
        check_duo_controls(&h, safe, Some(camera), &format!("{pose} layer export"));

        let mut h = duo_outer(size, safe, camera, true);
        let form = ExportForm::new(h.state());
        h.state_mut().export_form = Some(form);
        h.run_steps(3);
        check_duo_controls(&h, safe, Some(camera), &format!("{pose} export"));
    }
}
