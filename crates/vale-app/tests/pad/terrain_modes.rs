//! The terrain modes and their settings.

use crate::*;

#[test]
fn the_values_of_a_raster_layer_have_the_unit_and_the_range_of_the_layer() {
    let mut h = pad(BOARDS[0]);
    let height = h.state().doc.project.rasters()[0].id;
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);

    // The readout, the limits, the flatten level, and the strength of the
    // brush are values of the layer that the globe shows.
    let state = h.state_mut();
    assert_eq!(state.globe.raster(), Some(rain));
    assert_eq!(state.shown_unit(), "mm");
    let value = state.value_text(1234.4);
    assert_eq!(
        readout_text(Some([24.6, 31.2]), Some(&value)),
        "24.6°E 31.2°N   1234 mm"
    );
    let bands = state.globe.map.bands.clone();
    let brush = &mut state.globe.brush;
    assert_eq!(brush.value_range, (0.0, 4000.0));
    (brush.floor_on, brush.floor_m) = (true, 1000.0);
    (brush.ceiling_on, brush.ceiling_m) = (true, 3000.0);
    let limits = brush.limits();
    assert_eq!(
        (limits.floor, limits.ceiling),
        (bands.level(1000.0), bands.level(3000.0))
    );
    assert_eq!(limits.floor, 16384);
    brush.flatten_level = Some(brush.level(2000.0));
    assert_eq!(brush.flatten_level, Some(bands.level(2000.0)));
    assert!((brush.value(bands.level(2000.0)) - 2000.0).abs() < 0.1);
    brush.strength_m = 1500.0;
    assert_eq!(brush.strength_value(), 500.0);

    // The levels of the Brush panel go over the range of the layer, with
    // the precision of their text.
    tap(&mut h, "Brush settings");
    type_value(&mut h, "Brush floor level", "9000");
    assert_eq!(h.state().globe.brush.floor_m, 4000.0);
    type_value(&mut h, "Brush floor level", "1234");
    assert_eq!(h.state().globe.brush.floor_m, 1234.0);

    // A height layer has meters, as before.
    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.run_steps(2);
    let state = h.state_mut();
    assert_eq!(state.shown_unit(), "m");
    let value = state.value_text(-120.4);
    assert_eq!(
        readout_text(Some([-70.04, -8.0]), Some(&value)),
        "70.0°W 8.0°S   -120 m"
    );
    let brush = &mut state.globe.brush;
    assert_eq!(brush.value_range, (-6000.0, 6000.0));
    brush.floor_m = 0.0;
    assert_eq!(brush.limits().floor, Elevation::default().level(0.0));
    assert_eq!(brush.level(1500.0), Elevation::default().level(1500.0));
    assert_eq!(brush.strength_value(), 1500.0);
}

#[test]
fn scarp_is_a_sea_floor_mode_and_each_section_has_at_most_10_modes() {
    let sections = ModeGroup::Terrain.sections();
    let modes = ModeGroup::Terrain.modes();
    let section = |mode: Mode| {
        let i = modes.iter().position(|m| m.2 == mode).unwrap();
        sections.iter().find(|s| s.3.contains(&i)).unwrap().0
    };
    assert_eq!(section(Mode::Scarp), "Sea floor");
    for (name, _, _, range) in sections {
        assert!(range.len() <= 10, "{name}: {}", range.len());
    }
}

#[test]
fn the_terrace_mode_is_in_the_terrain_cell_and_has_a_step() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush step").is_none());
    choose_mode(&mut h, "Terrace");
    assert_eq!(h.state().globe.brush.mode, Mode::Terrace);
    assert!(control(&h, "Brush step").is_some());
    assert!(control(&h, "Brush strength").is_none());
}

#[test]
fn the_shape_mode_is_in_the_terrain_cell_and_has_a_shape() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush shape").is_none());
    open_group(&mut h, group_of("Shape"));
    show_section(&mut h, "Shape");
    screenshot::save(&mut h, "pad-terrain-modes");
    tap(&mut h, "Shape");
    assert_eq!(h.state().globe.brush.mode, Mode::Shape);
    assert!(control(&h, "Brush shape").is_some());
    assert!(control(&h, "Brush strength").is_none());
    check_controls(&h, "the Shape mode");
    screenshot::save(&mut h, "pad-shape");
}

#[test]
fn the_seamounts_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush density").is_none());
    choose_mode(&mut h, "Seamounts");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Seamounts)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (
            brush.seamount_density,
            brush.seamount_height_m,
            brush.seamount_age_myr
        ),
        (50.0, 400.0, 60.0)
    );
    // The strip has Size and Density.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip density").is_some());
    assert!(control(&h, "Strip height").is_none());
    // The panel has the size, the hardness, the flow, the height, the
    // density, the age, and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush density",
        "Brush age",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    let label = vale_app::ui::pad::slider_label(Mode::Seamounts, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    let note = vale_app::ui::pad::SEAMOUNT_DENSITY_NOTE;
    assert!(h.query_by_label(note).is_some());
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush density", "0", 1.0),
        ("Brush density", "9000", 500.0),
        ("Brush strength", "10", 50.0),
        ("Brush strength", "9000", 3000.0),
        ("Brush age", "-5", 0.0),
        ("Brush age", "120", 120.0),
        ("Brush age", "900", 200.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush density" => brush.seamount_density,
            "Brush age" => brush.seamount_age_myr,
            _ => brush.seamount_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height and the age do not change the other modes.
    assert_eq!(h.state().globe.brush.strength_m, 1500.0);
    assert_eq!(
        h.state().globe.brush.basin_age,
        BrushSettings::default().basin_age
    );
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Seamounts mode");
    screenshot::save(&mut h, "pad-seamounts");
}

#[test]
fn the_seamounts_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    show_section(&mut h, "Seamounts");
    let row = control(&h, "Seamounts").unwrap();
    assert!(menu_of(&h).contains_rect(row), "{row:?}");
    screenshot::save(&mut h, "pad-seamounts-modes-744");
    tap(&mut h, "Seamounts");
    assert_eq!(h.state().globe.brush.mode, Mode::Seamounts);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    check_controls(&h, "744 high with the Seamounts panel");
    screenshot::save(&mut h, "pad-seamounts-744");
}

#[test]
fn the_margin_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush shelf depth value").is_none());
    choose_mode(&mut h, "Margin");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Margin)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(brush.margin_shelf_m, -130.0);
    // The strip has Size and Flow.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip flow").is_some());
    // The panel has the size, the hardness, the flow, the shelf depth, the
    // seed, the erosion, and the branching, and no shelf width, no
    // strength, no side, no wind, and no Apply.
    assert!(
        h.query_by_label(vale_app::ui::panels::MARGIN_HINT)
            .is_some()
    );
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush shelf depth value",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush shelf width value",
        "Brush strength",
        "Brush side left",
        "Brush side right",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (text, value) in [("-9000", -1000.0), ("0", -20.0), ("-200", -200.0)] {
        type_value(&mut h, "Brush shelf depth", text);
        let got = h.state().globe.brush.margin_shelf_m;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    step(&mut h, "Brush shelf depth", true);
    assert_eq!(h.state().globe.brush.margin_shelf_m, -190.0);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Margin mode");
    screenshot::save(&mut h, "pad-margin");
}

#[test]
fn the_margin_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    show_section(&mut h, "Margin");
    let row = control(&h, "Margin").unwrap();
    assert!(menu_of(&h).contains_rect(row), "{row:?}");
    tap(&mut h, "Margin");
    assert_eq!(h.state().globe.brush.mode, Mode::Margin);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in [
        "Brush hardness",
        "Brush shelf depth value",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Margin panel");
    screenshot::save(&mut h, "pad-margin-744");
}

#[test]
fn the_terrain_cell_has_the_hotspot_track_mode_and_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush plate speed value").is_none());
    choose_mode(&mut h, "Hotspot track");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Hotspot)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (
            brush.hotspot_speed_mm,
            brush.hotspot_height_m,
            brush.hotspot_reefs,
            brush.hotspot_age_progression
        ),
        (90.0, 4000.0, false, true)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Hotspot, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the flow, the height, the spacing, the age
    // progression, the plate speed, the reefs, the seed, the erosion, and
    // the branching, and no age, no hardness, no lock, no wind, and no
    // Apply before the stroke.
    let hint = vale_app::ui::panels::HOTSPOT_HINT;
    assert!(h.query_by_label(hint).is_some());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_some());
    for row in [
        "Brush size",
        "Brush flow",
        "Brush strength",
        "Brush spacing",
        "Brush age progression",
        "Brush plate speed value",
        "Brush reefs",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush age",
        "Brush hardness",
        "Lock size",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end. The height can be below sea
    // level.
    for (row, text, value) in [
        ("Brush plate speed", "1", 10.0),
        ("Brush plate speed", "900", 200.0),
        ("Brush plate speed", "50", 50.0),
        ("Brush strength", "-90000", -4000.0),
        ("Brush strength", "-1500", -1500.0),
        ("Brush strength", "90000", 9000.0),
        ("Brush spacing", "9", 3.0),
        ("Brush spacing", "0.1", 0.5),
        ("Brush spacing", "1.5", 1.5),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush plate speed" => brush.hotspot_speed_mm,
            "Brush spacing" => brush.hotspot_spacing,
            _ => brush.hotspot_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    step(&mut h, "Brush plate speed", true);
    assert_eq!(h.state().globe.brush.hotspot_speed_mm, 51.0);
    // The height does not change the strength of the other modes.
    let strength = vale_app::globe::brush::BrushSettings::default().strength_m;
    assert_eq!(h.state().globe.brush.strength_m, strength);
    // The age follows the plate speed.
    h.run_steps(2);
    assert!(h.query_by_label("20 Myr for each 1,000 km").is_some());
    tap(&mut h, "Brush reefs");
    assert!(h.state().globe.brush.hotspot_reefs);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Hotspot track mode");
    screenshot::save(&mut h, "pad-hotspot");
}

#[test]
fn age_progression_switches_the_plate_speed_and_the_age_of_the_hotspot_track_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Hotspot track");
    let progression = "Brush age progression";
    assert_eq!(toggled(&h, progression), Some(true));
    assert!(control(&h, "Brush plate speed value").is_some());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_some());
    assert!(control(&h, "Brush chain age value").is_none());
    screenshot::save(&mut h, "pad-hotspot-age-progression-on");
    tap(&mut h, progression);
    h.run_steps(2);
    assert!(!h.state().globe.brush.hotspot_age_progression);
    assert_eq!(toggled(&h, progression), Some(false));
    assert!(control(&h, "Brush plate speed value").is_none());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_none());
    assert!(control(&h, "Brush chain age value").is_some());
    assert!(control(&h, "Brush spacing").is_some());
    assert!(control(&h, "Brush reefs").is_some());
    // The age stepper takes a typed age in its limits.
    for (text, value) in [("900", 50.0), ("-5", 0.0), ("12", 12.0)] {
        type_value(&mut h, "Brush chain age", text);
        let age = h.state().globe.brush.hotspot_chain_age_myr;
        assert!((age - value).abs() < 1e-6, "{text}: {age}");
    }
    screenshot::save(&mut h, "pad-hotspot-age-progression-off");
    tap(&mut h, progression);
    h.run_steps(2);
    assert!(h.state().globe.brush.hotspot_age_progression);
    assert!(control(&h, "Brush plate speed value").is_some());
    assert!(control(&h, "Brush chain age value").is_none());
}

#[test]
fn the_hotspot_track_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        show_section(&mut h, "Hotspot track");
        let row = control(&h, "Hotspot track").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{row:?}");
        tap(&mut h, "Hotspot track");
        assert_eq!(h.state().globe.brush.mode, Mode::Hotspot);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush plate speed value",
            "Brush reefs",
            "Brush seed value",
            "Brush erosion",
            "Brush branching",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Hotspot track panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-hotspot-{}", board.1));
    }
}

#[test]
fn the_terrain_cell_has_the_island_chain_mode_and_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush land").is_none());
    choose_mode(&mut h, "Island chain");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::IslandChain)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (brush.islands_height_m, brush.islands_land),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLANDS_LAND)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label =
        vale_app::ui::pad::slider_label(Mode::IslandChain, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the flow, the height, the land, the seed, the
    // erosion, and the branching, and no hardness, no lock, no wind, and no
    // Apply.
    let hint = vale_app::ui::panels::ISLAND_CHAIN_HINT;
    assert!(h.query_by_label(hint).is_some());
    for row in [
        "Brush size",
        "Brush flow",
        "Brush strength",
        "Brush land",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Lock size",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 200.0),
        ("Brush strength", "90000", 6000.0),
        ("Brush strength", "1800", 1800.0),
        ("Brush land", "150", 1.0),
        ("Brush land", "30", 0.3),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush land" => brush.islands_land,
            _ => brush.islands_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height does not change the other modes.
    let defaults = vale_app::globe::brush::BrushSettings::default();
    assert_eq!(h.state().globe.brush.strength_m, defaults.strength_m);
    assert_eq!(
        h.state().globe.brush.hotspot_height_m,
        defaults.hotspot_height_m
    );
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Island chain mode");
    screenshot::save(&mut h, "pad-island-chain");
}

#[test]
fn the_island_chain_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        show_section(&mut h, "Island chain");
        let row = control(&h, "Island chain").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{row:?}");
        tap(&mut h, "Island chain");
        assert_eq!(h.state().globe.brush.mode, Mode::IslandChain);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush land",
            "Brush seed value",
            "Brush erosion",
            "Brush branching",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Island chain panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-island-chain-{}", board.1));
    }
}

#[test]
fn the_plateau_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Plateau");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Plateau)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (brush.plateau_height_m, brush.plateau_age_myr),
        (4000.0, 120.0)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Plateau, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the hardness, the flow, the height, the age,
    // and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush age",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush density", "Brush erosion", "Apply"] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 500.0),
        ("Brush strength", "90000", 8000.0),
        ("Brush strength", "2500", 2500.0),
        ("Brush age", "-5", 0.0),
        ("Brush age", "900", 200.0),
        ("Brush age", "40", 40.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush age" => brush.plateau_age_myr,
            _ => brush.plateau_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height and the age do not change the other modes.
    let defaults = BrushSettings::default();
    let brush = h.state().globe.brush;
    assert_eq!(brush.strength_m, defaults.strength_m);
    assert_eq!(brush.seamount_height_m, defaults.seamount_height_m);
    assert_eq!(brush.seamount_age_myr, defaults.seamount_age_myr);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Plateau mode");
    screenshot::save(&mut h, "pad-plateau");
}

#[test]
fn the_plateau_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        show_section(&mut h, "Plateau");
        let row = control(&h, "Plateau").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{row:?}");
        screenshot::save(&mut h, &format!("pad-plateau-modes-{}", board.1));
        tap(&mut h, "Plateau");
        assert_eq!(h.state().globe.brush.mode, Mode::Plateau);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in ["Brush strength", "Brush age", "Brush seed value"] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Plateau panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-plateau-{}", board.1));
    }
}

#[test]
fn the_trench_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush margin eroding").is_none());
    choose_mode(&mut h, "Trench");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Trench)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(brush.trench_depth_m, 2000.0);
    assert_eq!(brush.trench_age_myr, 100.0);
    assert_eq!(brush.trench_side, TrenchSide::Left);
    assert_eq!(brush.trench_margin, TrenchMargin::Accretionary);
    assert!(!brush.trench_arc);
    assert_eq!(brush.trench_dip_deg, 30.0);
    assert!(!brush.trench_back_arc);
    assert_eq!(brush.trench_far_side, FarSide::RemnantArc);
    assert_eq!(brush.trench_bend, 1.0);
    // The strip has Depth and Age, and the trench has no Size.
    assert!(control(&h, "Strip size").is_none());
    assert!(control(&h, "Strip depth").is_some());
    assert!(control(&h, "Strip age").is_some());
    assert!(
        h.query_by_label(vale_app::ui::panels::TRENCH_HINT)
            .is_some()
    );
    for row in [
        "Brush flow",
        "Brush strength",
        "Flip side",
        "Brush margin accretionary",
        "Brush margin eroding",
        "Brush age",
        "Brush bend",
        "Brush arc",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    assert!(h.query_by_label("Outer rise 118 km").is_some());
    // A typed bend past an end gives the end.
    for (text, value) in [("-10", 0.0), ("500", 2.0), ("150", 1.5)] {
        type_value(&mut h, "Brush bend", text);
        let got = h.state().globe.brush.trench_bend;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush shelf depth value",
        "Brush erosion",
        "Brush dip value",
        "Brush back-arc",
        "Brush far side continent",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed depth past an end gives the end.
    for (text, value) in [("10", 500.0), ("9000", 4000.0), ("3000", 3000.0)] {
        type_value(&mut h, "Brush strength", text);
        let got = h.state().globe.brush.trench_depth_m;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    // A typed age past an end gives the end, and a smaller age gives a
    // narrower bend.
    for (text, value) in [("-5", 0.0), ("900", 200.0), ("50", 50.0)] {
        type_value(&mut h, "Brush age", text);
        let got = h.state().globe.brush.trench_age_myr;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    assert!(h.query_by_label("Outer rise 118 km").is_none());
    tap(&mut h, "Flip side");
    assert_eq!(h.state().globe.brush.trench_side, TrenchSide::Right);
    tap(&mut h, "Brush margin eroding");
    assert_eq!(h.state().globe.brush.trench_margin, TrenchMargin::Eroding);
    // The arc shows the dip and the back-arc.
    tap(&mut h, "Brush arc");
    assert!(h.state().globe.brush.trench_arc);
    assert!(control(&h, "Brush dip value").is_some());
    // A typed dip past an end gives the end.
    for (text, value) in [("5", 15.0), ("80", 60.0), ("40", 40.0)] {
        type_value(&mut h, "Brush dip", text);
        let got = h.state().globe.brush.trench_dip_deg;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    step(&mut h, "Brush dip", true);
    assert_eq!(h.state().globe.brush.trench_dip_deg, 45.0);
    assert!(control(&h, "Brush far side continent").is_none());
    tap(&mut h, "Brush back-arc");
    assert!(h.state().globe.brush.trench_back_arc);
    // The back-arc shows the far side and the gap.
    assert!(control(&h, "Brush far side remnant arc").is_some());
    tap(&mut h, "Brush far side continent");
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::Continent);
    assert_eq!(h.state().globe.brush.trench_gap_km, 60.0);
    // A typed gap past an end gives the end.
    for (text, value) in [("0", 10.0), ("900", 150.0), ("80", 80.0)] {
        type_value(&mut h, "Brush gap", text);
        let got = h.state().globe.brush.trench_gap_km;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    check_controls(&h, "the Trench mode");
    screenshot::save(&mut h, "pad-trench");
}

#[test]
fn the_trench_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    show_section(&mut h, "Trench");
    let row = control(&h, "Trench").unwrap();
    assert!(menu_of(&h).contains_rect(row), "{row:?}");
    tap(&mut h, "Trench");
    assert_eq!(h.state().globe.brush.mode, Mode::Trench);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush arc");
    assert!(h.state().globe.brush.trench_arc);
    tap(&mut h, "Brush back-arc");
    assert!(h.state().globe.brush.trench_back_arc);
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in [
        "Brush strength",
        "Flip side",
        "Brush margin eroding",
        "Brush age",
        "Brush arc",
        "Brush dip value",
        "Brush back-arc",
        "Brush far side remnant arc",
        "Brush far side continent",
    ] {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Trench panel");
    screenshot::save(&mut h, "pad-trench-744");
    // The panel scrolls to the bend and the seed.
    for row in ["Brush bend", "Brush seed value"] {
        scroll_brush_to(&mut h, row);
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
}

#[test]
fn the_abyssal_hills_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Abyssal hills");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::AbyssalHills)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!((brush.abyssal_rate_mm, brush.abyssal_hills), (60.0, 1.0));
    // The strip has Size and Hills.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip hills").is_some());
    assert!(control(&h, "Strip rate").is_none());
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush rate",
        "Brush hills",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    assert!(control(&h, "Brush strength").is_none());
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush rate", "1", 10.0),
        ("Brush rate", "900", 200.0),
        ("Brush hills", "0", 0.0),
        ("Brush hills", "900", 2.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush rate" => brush.abyssal_rate_mm,
            _ => brush.abyssal_hills,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The settings of the other modes stay.
    let brush = h.state().globe.brush;
    assert_eq!((brush.flatten_rate, brush.ridge_hills), (0.3, 1.0));
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Abyssal hills mode");
}

#[test]
fn the_hill_modes_have_the_length_and_the_bend_with_settings_of_their_own() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, length, bend) in [("Ocean ridge", 0.5, 1.5), ("Abyssal hills", 0.25, 2.0)] {
        choose_mode(&mut h, mode);
        let brush = h.state().globe.brush;
        assert_eq!((brush.ridge_length, brush.ridge_bend), (1.0, 0.0));
        assert_eq!((brush.abyssal_length, brush.abyssal_bend), (1.0, 0.0));
        // The Abyssal hills values are past the ends, so they give the ends.
        let (typed_length, typed_bend) = if mode == "Ocean ridge" {
            ("50", "150")
        } else {
            ("1", "900")
        };
        type_value(&mut h, "Brush length", typed_length);
        type_value(&mut h, "Brush bend", typed_bend);
        let brush = h.state().globe.brush;
        let got = if mode == "Ocean ridge" {
            (brush.ridge_length, brush.ridge_bend)
        } else {
            (brush.abyssal_length, brush.abyssal_bend)
        };
        assert!((got.0 - length).abs() < 1e-6, "{mode} length {}", got.0);
        assert!((got.1 - bend).abs() < 1e-6, "{mode} bend {}", got.1);
        check_controls(&h, mode);
        // Put back the start values, so the next mode starts from them.
        let brush = &mut h.state_mut().globe.brush;
        (brush.ridge_length, brush.ridge_bend) = (1.0, 0.0);
    }
}

#[test]
fn the_abyssal_hills_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    show_section(&mut h, "Abyssal hills");
    let row = control(&h, "Abyssal hills").unwrap();
    assert!(menu_of(&h).contains_rect(row), "{row:?}");
    screenshot::save(&mut h, "pad-abyssal-modes-744");
    tap(&mut h, "Abyssal hills");
    assert_eq!(h.state().globe.brush.mode, Mode::AbyssalHills);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let rows = [
        "Brush rate value",
        "Brush hills value",
        "Brush scale value",
        "Brush length value",
        "Brush bend value",
    ];
    for row in rows
        .into_iter()
        .chain([vale_app::ui::pad::FIT_TO_MAP, "Brush seed value"])
    {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Abyssal hills panel");
    screenshot::save(&mut h, "pad-abyssal-744");
}

#[test]
fn the_brush_panel_of_the_push_mode_has_no_strength() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush strength").is_some());
    choose_mode(&mut h, "Push");
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush flow").is_some());
    assert!(control(&h, "Brush hardness").is_some());
    check_controls(&h, "the Push mode");
}

#[test]
fn the_brush_panel_of_the_noise_mode_has_its_settings() {
    // The portrait iPad has the height for all the rows of the mode.
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush ridged").is_none());
    choose_mode(&mut h, "Noise");
    assert_eq!(
        (h.state().globe.tool, h.state().globe.brush.mode),
        (Tool::Brush, Mode::Noise)
    );
    assert_eq!(toggled(&h, SCULPT), Some(true));
    // The Raise and Lower sliders take the place of the Strength slider.
    assert!(control(&h, "Brush strength").is_none());
    check_controls(&h, "the Noise mode");
    screenshot::save(&mut h, "pad-noise");
    slide_to_end(&mut h, "Brush scale", false);
    assert!((h.state().globe.brush.scale_km - 5.0).abs() < 1e-9);
    // The Invert switch shows with the ridged noise only.
    assert!(!switch_is_on(&h, "Brush ridged"));
    assert!(control(&h, "Brush invert").is_none());
    tap(&mut h, "Brush ridged");
    assert!(h.state().globe.brush.noise_ridged);
    assert!(switch_is_on(&h, "Brush ridged"));
    tap(&mut h, "Brush invert");
    assert!(h.state().globe.brush.noise_inverted);
    assert!(switch_is_on(&h, "Brush invert"));
    check_controls(&h, "the inverted ridged noise");
    assert_eq!(h.state().globe.brush.noise_relief, 0.5);
    slide_to_end(&mut h, "Brush relief", true);
    assert_eq!(h.state().globe.brush.noise_relief, 1.0);
    // The Grain slider goes from no grain to features 10 times longer along
    // the stroke.
    assert_eq!(h.state().globe.brush.noise_grain, 0.0);
    slide_to_end(&mut h, "Brush grain", true);
    assert_eq!(h.state().globe.brush.noise_grain, 9.0);
    slide_to_end(&mut h, "Brush grain", false);
    assert_eq!(h.state().globe.brush.noise_grain, 0.0);
    // Each of the two sliders goes to 0 apart from the other.
    slide_to_end(&mut h, "Brush lower", false);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.noise_raise_m, brush.noise_lower_m), (1500.0, 0.0));
    slide_to_end(&mut h, "Brush raise", false);
    assert_eq!(h.state().globe.brush.noise_raise_m, 0.0);
    slide_to_end(&mut h, "Brush raise", true);
    // The rise goes up to the span of the range of the layer.
    assert_eq!(h.state().globe.brush.noise_raise_m, 12000.0);
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    step(&mut h, "Brush seed", false);
    assert_eq!(h.state().doc.project.world.seed, 998);
}

#[test]
fn the_brush_panel_has_the_two_sliders_of_the_uplift_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush erosion").is_none());
    choose_mode(&mut h, "Uplift");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Uplift)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    // The strength slider sets the rate of the uplift.
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.strength_m - 12000.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush erosion", false);
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    slide_to_end(&mut h, "Brush erosion", true);
    assert_eq!(h.state().globe.brush.erosion, 1.0);
    scroll_brush_to(&mut h, "Brush angle");
    assert!(control(&h, "Brush angle value").is_some());
    check_controls(&h, "the Uplift mode");
}

#[test]
fn the_brush_panel_has_the_wind_and_the_rain_shadow_of_the_erode_and_uplift_modes() {
    const ROWS: [&str; 2] = ["Brush wind", "Brush rain shadow"];
    for mode in [None, Some("Erode"), Some("Uplift"), Some("Warp")] {
        let mut h = pad(BOARDS[0]);
        tap(&mut h, "Brush settings");
        if let Some(mode) = mode {
            choose_mode(&mut h, mode);
        }
        let shown = matches!(mode, Some("Erode" | "Uplift"));
        if shown {
            scroll_brush_to(&mut h, ROWS[1]);
        }
        for name in ROWS {
            assert_eq!(control(&h, name).is_some(), shown, "{mode:?} {name}");
        }
        if !shown {
            continue;
        }
        // The rows set the wind and the rain shadow of the world.
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (270.0, 0.0));
        let r = control(&h, ROWS[0]).unwrap();
        finger_tap(&mut h, pos2(r.right() - 4.0, r.center().y));
        slide_to_end(&mut h, ROWS[1], true);
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (90.0, 1.0), "{mode:?}");
        let rain = Rain {
            wind: 90.0,
            shadow: 1.0,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode:?}");
        check_controls(&h, "the wind and the rain shadow");
    }
}

#[test]
fn the_brush_panel_has_the_floor_and_the_ceiling() {
    const SWITCHES: [&str; 2] = ["Brush floor", "Brush ceiling"];
    const LEVELS: [&str; 2] = ["Brush floor level", "Brush ceiling level"];
    const FIELDS: [&str; 2] = ["Brush floor level value", "Brush ceiling level value"];
    for mode in [
        None,
        Some("Erode"),
        Some("Uplift"),
        Some("Warp"),
        Some("Push"),
    ] {
        // The portrait iPad has the height for all the rows of each mode.
        let mut h = pad(BOARDS[1]);
        tap(&mut h, "Brush settings");
        if let Some(mode) = mode {
            choose_mode(&mut h, mode);
        }
        let what = format!("{mode:?}");
        // Both switches are off at the start, and no level shows.
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && !brush.ceiling_on, "{what}");
        assert_eq!((brush.floor_m, brush.ceiling_m), (0.0, 1000.0), "{what}");
        for (switch, level) in SWITCHES.iter().zip(FIELDS) {
            assert!(!switch_is_on(&h, switch), "{what}: {switch}");
            assert!(control(&h, level).is_none(), "{what}: {level}");
        }
        check_controls(&h, &format!("{what} with the limits off"));

        // The floor goes on alone, and its level shows.
        tap(&mut h, SWITCHES[0]);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && !brush.ceiling_on, "{what}");
        assert!(switch_is_on(&h, SWITCHES[0]) && !switch_is_on(&h, SWITCHES[1]));
        assert!(control(&h, FIELDS[0]).is_some() && control(&h, FIELDS[1]).is_none());
        // The switch and its level are two rows of the panel, and the
        // value field of the level ends at the right of the row.
        let switch = control(&h, SWITCHES[0]).unwrap();
        let field = control(&h, FIELDS[0]).unwrap();
        let size = control(&h, "Brush size pin").unwrap();
        let below = field.center().y - switch.center().y;
        assert_eq!(below, switch.height(), "{what}");
        assert_eq!(switch.left(), size.left(), "{what}");
        assert_eq!(field.right(), switch.right(), "{what}");

        tap(&mut h, SWITCHES[1]);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && brush.ceiling_on, "{what}");
        check_controls(&h, &format!("{what} with the limits on"));

        // A level has the meters of the layer, in the range of the layer.
        type_value(&mut h, LEVELS[0], "-9000");
        assert_eq!(h.state().globe.brush.floor_m, -6000.0, "{what}");
        type_value(&mut h, LEVELS[0], "-1234");
        let floor = h.state().globe.brush.floor_m;
        assert_eq!(floor, -1234.0, "{what}");
        type_value(&mut h, LEVELS[1], "6000");
        assert_eq!(h.state().globe.brush.ceiling_m, 6000.0, "{what}");
        // The floor can be above the ceiling.
        type_value(&mut h, LEVELS[1], "-6000");
        let brush = h.state().globe.brush;
        assert_eq!(brush.ceiling_m, -6000.0, "{what}");
        assert!(brush.floor_m > brush.ceiling_m, "{what}");
        let limits = brush.limits();
        assert_eq!(limits.floor, Elevation::default().level(floor), "{what}");
        assert_eq!(limits.ceiling, 0, "{what}");

        // A tap turns a limit off, and its level keeps its meters.
        tap(&mut h, SWITCHES[0]);
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && brush.ceiling_on, "{what}");
        assert_eq!(brush.floor_m, floor, "{what}");
        assert!(control(&h, FIELDS[0]).is_none() && control(&h, FIELDS[1]).is_some());
        assert_eq!(brush.limits().floor, 0, "{what}");
    }

    // The mode with the most rows, with both levels, on each board.
    for size in BOARDS {
        let mut h = pad(size);
        let brush = &mut h.state_mut().globe.brush;
        (brush.mode, brush.floor_on, brush.ceiling_on) = (Mode::Uplift, true, true);
        tap(&mut h, "Brush settings");
        h.run_steps(2);
        check_controls(&h, &format!("{size:?} with the limits on"));
        let shown = |h: &Pad| {
            let names = SWITCHES.iter().chain(&FIELDS);
            names.filter(|name| control(h, name).is_some()).count()
        };
        // A sheet goes up to its full height.
        sheet_up(&mut h);
        // The sheet above the rows of a phone is too short for the rows of
        // the limits. The taller sheet beside the rail shows some of them.
        let r = h.state().pad.rects.unwrap();
        if r.sheet.is_some() && r.row {
            assert_eq!(shown(&h), 0, "{size:?}");
        } else if r.rail {
            assert!(shown(&h) < 4, "{size:?}: {}", shown(&h));
        }
        // The card is too short for the rows. A finger that moves up on a
        // slider scrolls the rows and does not move the slider.
        const SLIDERS: [&str; 3] = ["Brush rain shadow", "Brush erosion", "Brush strength"];
        for _ in 0..3 {
            if shown(&h) == 4 {
                break;
            }
            let brush = h.state().globe.brush;
            let slider = SLIDERS.iter().find_map(|name| control(&h, name));
            // The thumbs are near the left end, far from this place.
            let from = slider.unwrap().right_center() - vec2(8.0, 0.0);
            drag(&mut h, from, from - vec2(4.0, 260.0), None);
            assert_eq!(h.state().globe.brush, brush, "{size:?}");
            check_controls(&h, &format!("{size:?} after the scroll"));
        }
        assert_eq!(shown(&h), 4, "{size:?}");
        tap(&mut h, SWITCHES[1]);
        assert!(!h.state().globe.brush.ceiling_on, "{size:?}");
    }
}

#[test]
fn the_brush_panel_locks_the_size_and_sets_the_flatten_level() {
    use vale_app::ui::pad::{FLATTEN_LEVEL, LOCK_SIZE, PICK_LEVEL, STROKE_START};
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(h.state().globe.brush.lock.is_none());
    tap(&mut h, LOCK_SIZE);
    assert!(h.state().globe.brush.lock.is_some());
    assert!(control(&h, PICK_LEVEL).is_none());

    choose_mode(&mut h, "Flatten");
    assert_eq!(h.state().globe.brush.flatten_level, None);
    assert!(h.query_by_label("Level at stroke start").is_some());
    tap(&mut h, PICK_LEVEL);
    assert!(h.state().globe.pick_level);
    let brush = &mut h.state_mut().globe.brush;
    brush.flatten_level = Some(brush.level(1000.0));
    h.run_steps(2);
    type_value(&mut h, FLATTEN_LEVEL, "1200");
    let brush = h.state().globe.brush;
    let level = brush.value(brush.flatten_level.unwrap());
    assert!((level - 1200.0).abs() < 0.2, "{level}");
    tap(&mut h, STROKE_START);
    assert_eq!(h.state().globe.brush.flatten_level, None);
    check_controls(&h, "the Flatten mode");
}

#[test]
fn the_brush_panel_sets_the_paint_value_its_opacity_and_the_flatten_rate() {
    use vale_app::ui::pad::{FLATTEN_LEVEL, PAINT_VALUE, PICK_LEVEL, STROKE_START};
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Flatten");
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush opacity").is_none());
    assert!(control(&h, PAINT_VALUE).is_none());
    type_value(&mut h, "Brush rate", "60");
    assert!((h.state().globe.brush.flatten_rate - 0.6).abs() < 1e-9);
    h.state_mut().globe.brush.flatten_level = Some(100);

    open_group(&mut h, group_of("Paint"));
    screenshot::save(&mut h, "pad-sculpt-modes");
    tap(&mut h, "Paint");
    assert_eq!(h.state().globe.brush.mode, Mode::Paint);
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush rate").is_none());
    assert_eq!(h.state().globe.brush.opacity, 1.0);
    type_value(&mut h, "Brush opacity", "40");
    assert!((h.state().globe.brush.opacity - 0.4).abs() < 1e-9);

    // The paint mode has a Value slider and no level controls.
    for name in [FLATTEN_LEVEL, STROKE_START, PICK_LEVEL] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    assert!(h.query_by_label("Level at stroke start").is_none());
    type_value(&mut h, PAINT_VALUE, "1200");
    let brush = h.state().globe.brush;
    let level = brush.value(brush.paint_level);
    assert!((level - 1200.0).abs() < 0.2, "{level}");
    assert_eq!(brush.flatten_level, Some(100));
    check_controls(&h, "the Paint mode");
    screenshot::save(&mut h, "pad-paint");
}

#[test]
fn the_brush_panel_has_the_two_sliders_of_the_warp_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush scale").is_none());
    choose_mode(&mut h, "Warp");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Warp)
    );
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert_eq!(
        (s.globe.brush.warp_km, s.globe.brush.scale_km),
        (50.0, 200.0)
    );
    // The strength slider sets the offset in kilometers.
    let meters = s.globe.brush.strength_m;
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.warp_km - 500.0).abs() < 1e-6);
    assert_eq!(h.state().globe.brush.strength_m, meters);
    slide_to_end(&mut h, "Brush scale", false);
    assert!((h.state().globe.brush.scale_km - 5.0).abs() < 1e-9);
    slide_to_end(&mut h, "Brush scale", true);
    assert!((h.state().globe.brush.scale_km - 2000.0).abs() < 1e-6);
    // The seed stepper sets the seed of the world.
    assert_eq!(h.state().doc.project.world.seed, 0);
    // The minus button is off at the lowest seed.
    assert!(control(&h, "Decrease Brush seed").is_none());
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, 1);
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    assert!(control(&h, "Brush angle value").is_none());
    check_controls(&h, "the Warp mode");
}

/// The rows of the ocean ridge mode in the brush panel.
const RIDGE_ROWS: [&str; 5] = [
    "Brush crest",
    "Brush spreading",
    "Brush magma",
    "Brush segment",
    "Brush offset",
];

/// The values of the ocean ridge sliders, in the order of `RIDGE_ROWS`.
fn ridge_values(h: &Pad) -> [f64; 5] {
    let b = h.state().globe.brush;
    [
        b.ridge_crest_m,
        b.ridge_spread_mm,
        b.ridge_magma,
        b.ridge_segment_km,
        b.ridge_offset_km,
    ]
}

/// The line with the age of the crust at the edge of the brush.
fn edge_age_line(h: &Pad) -> String {
    let s = h.state();
    let km = s
        .globe
        .brush
        .radius_km(s.globe.radius(), s.doc.project.world.radius_km);
    let age = km / (0.5 * s.globe.brush.ridge_spread_mm);
    assert!(age >= 10.0, "{age}");
    format!("Edge age {age:.0} Myr")
}

#[test]
fn the_brush_panel_has_the_five_sliders_of_the_ocean_ridge_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    let field = |h: &Pad, row: &str| control(h, &format!("{row} value"));
    for row in RIDGE_ROWS {
        assert!(field(&h, row).is_none(), "{row}");
    }
    assert!(control(&h, "Brush hardness").is_some());
    choose_mode(&mut h, "Ocean ridge");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::OceanRidge)
    );
    assert_eq!(ridge_values(&h), [-1500.0, 25.0, 0.0, 400.0, 100.0]);
    for row in RIDGE_ROWS {
        assert!(field(&h, row).is_some(), "{row}");
    }
    assert!(h.query_by_label(&edge_age_line(&h)).is_some());
    // The size and the flow stay. The mode has no hardness and no strength.
    for row in ["Brush size", "Brush flow"] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush hardness", "Brush strength", "Brush seed"] {
        assert!(field(&h, row).is_none(), "{row}");
    }
    // Each row takes the values from one end of its range to the other, and
    // a typed value past an end gives the end.
    let ends = [
        (("-9000", -6000.0), ("9000", 6000.0)),
        (("0", 10.0), ("900", 150.0)),
        (("-90", -0.25), ("90", 0.15)),
        (("0", 100.0), ("9000", 1500.0)),
        (("-5", 0.0), ("900", 500.0)),
    ];
    for (i, (row, ends)) in RIDGE_ROWS.into_iter().zip(ends).enumerate() {
        for (text, value) in [ends.0, ends.1] {
            type_value(&mut h, row, text);
            assert!((ridge_values(&h)[i] - value).abs() < 1e-6, "{row} {text}");
        }
    }
    // The edge age follows the spreading, in steps of 1 mm/yr.
    type_value(&mut h, "Brush spreading", "60");
    step(&mut h, "Brush spreading", false);
    assert_eq!(h.state().globe.brush.ridge_spread_mm, 59.0);
    assert!(h.query_by_label(&edge_age_line(&h)).is_some());
    // The crest moves in steps of 50 m.
    step(&mut h, "Brush crest", false);
    assert_eq!(h.state().globe.brush.ridge_crest_m, 5950.0);
    type_value(&mut h, "Brush crest", "1234");
    assert_eq!(h.state().globe.brush.ridge_crest_m, 1250.0);
    check_controls(&h, "the Ocean ridge mode");
}

#[test]
fn the_ocean_ridge_panel_has_a_hills_slider() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush hills").is_none());
    choose_mode(&mut h, "Ocean ridge");
    assert!(control(&h, "Brush hills").is_some());
    assert_eq!(h.state().globe.brush.ridge_hills, 1.0);
    // The strip keeps Size and Magma.
    assert!(control(&h, "Strip magma").is_some());
    assert!(control(&h, "Strip hills").is_none());
    for (text, value) in [("0", 0.0), ("900", 2.0), ("150", 1.5)] {
        type_value(&mut h, "Brush hills", text);
        let hills = h.state().globe.brush.ridge_hills;
        assert!((hills - value).abs() < 1e-6, "{text}: {hills}");
    }
    check_controls(&h, "the Hills slider");
}

#[test]
fn the_ocean_ridge_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    show_section(&mut h, "Ocean ridge");
    let row = control(&h, "Ocean ridge").unwrap();
    assert!(menu_of(&h).contains_rect(row), "{row:?}");
    check_controls(&h, "744 high with the brush modes");
    tap(&mut h, "Ocean ridge");
    tap(&mut h, "Brush settings");
    // The rows of the settings of the ridge show down to the Fit to map
    // switch. The panel scrolls to the other rows, the edge age line, and
    // the limits.
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let shown = |h: &Pad, row: &str| {
        let rect = control(h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    };
    let top = [
        "Brush size",
        "Brush flow",
        "Brush crest",
        "Brush spreading",
        "Brush magma",
        "Brush hills",
        "Brush scale",
    ];
    for row in top.map(|row| format!("{row} value")) {
        shown(&h, &row);
    }
    check_controls(&h, "744 high with the Ocean ridge panel");
    screenshot::save(&mut h, "pad-ocean-ridge-744");
    let from = control(&h, "Brush magma value").unwrap().center();
    drag(&mut h, from, from - vec2(4.0, 200.0), None);
    let lower = [
        "Brush length",
        "Brush bend",
        "Brush segment",
        "Brush offset",
    ];
    for row in lower.map(|row| format!("{row} value")) {
        shown(&h, &row);
    }
    shown(&h, vale_app::ui::pad::FIT_TO_MAP);
    let line = h.get_by_label(&edge_age_line(&h)).rect();
    assert!(panel.contains_rect(line), "{line:?} in {panel:?}");
    // With the two limits on, the panel stays on the screen, and the rows
    // scroll to the level of the ceiling. The ceiling goes first, because
    // the level of the floor pushes it below the panel.
    shown(&h, "Brush ceiling");
    tap(&mut h, "Brush ceiling");
    shown(&h, "Brush floor");
    tap(&mut h, "Brush floor");
    let brush = h.state().globe.brush;
    assert!(brush.floor_on && brush.ceiling_on);
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let from = control(&h, "Brush offset value").unwrap().center();
    drag(&mut h, from, from - vec2(4.0, 300.0), None);
    assert_eq!(h.state().globe.brush, brush);
    for row in ["Brush floor level value", "Brush ceiling level value"] {
        shown(&h, row);
    }
    screenshot::save(&mut h, "pad-ocean-ridge-744-limits");
    check_controls(&h, "744 high with the Ocean ridge limits");
}

#[test]
fn the_tool_strip_has_the_range_mode() {
    use vale_app::ui::pad::icons::Icon;
    let range = (panels::RANGE, Icon::Range, Mode::Range);
    assert!(ModeGroup::Terrain.modes().contains(&range));
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        show_section(&mut h, "Range");
        let row = control(&h, "Range").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Range");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Range)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Range", Icon::Range)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Range mode"));
    }
}

#[test]
fn the_terrain_cell_has_the_tilt_mode_and_its_settings() {
    use vale_app::strip::Slider;
    use vale_app::ui::pad::{AREA_PAINT, TILT_DIRECTION, slider_label};
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        choose_mode(&mut h, panels::TILT);
        assert_eq!(h.state().globe.brush.mode, Mode::Tilt);
        assert!(control(&h, "Strip size").is_some());
        assert!(control(&h, "Strip angle").is_some());
        assert!(control(&h, AREA_PAINT).is_some());
        tap(&mut h, "Brush settings");
        screenshot::save(&mut h, &format!("pad-tilt-{}", board.1));
        check_controls(&h, "the Tilt mode");
        for row in ["Brush hardness", "Brush flow"] {
            assert!(row_of(&h, row).is_none(), "{row}");
        }
        assert_eq!(slider_label(Mode::Tilt, Slider::Strength), "Height");
        for (row, text, value) in [
            ("Brush strength", "0", 0.0),
            ("Brush strength", "9000", 1000.0),
            ("Brush angle", "0.5", 0.5),
            ("Brush angle", "90", 1.0),
            ("Brush erosion", "80", 0.8),
        ] {
            scroll_brush_to(&mut h, &format!("{row} value"));
            type_value(&mut h, row, text);
            let brush = h.state().globe.brush;
            let got = match row {
                "Brush strength" => brush.tilt_height_m,
                "Brush angle" => brush.tilt_angle,
                _ => brush.tilt_erosion,
            };
            assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
        }
        for row in [TILT_DIRECTION, "Brush seed value"] {
            scroll_brush_to(&mut h, row);
            assert!(control(&h, row).is_some(), "{row}");
        }
        // A tap at the right end of the dial is east.
        scroll_brush_to(&mut h, TILT_DIRECTION);
        let dial = control(&h, TILT_DIRECTION).unwrap();
        crate::pad::dock::tap_at(&mut h, dial.right_center() - egui::vec2(24.0, 0.0));
        assert_eq!(h.state().globe.brush.tilt_direction, 90.0);
        screenshot::save(&mut h, &format!("pad-tilt-direction-{}", board.1));
    }
}

#[test]
fn the_particles_switch_of_the_tilt_mode_shows_the_rivers() {
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        choose_mode(&mut h, panels::TILT);
        tap(&mut h, "Brush settings");
        assert!(row_of(&h, "Brush river size").is_none());
        scroll_brush_to(&mut h, "Brush particles");
        tap(&mut h, "Brush particles");
        h.run_steps(3);
        let brush = h.state().globe.brush;
        assert!(brush.tilt_particles && !brush.erode_particles);
        for name in ["Brush river size value", "Brush bends value"] {
            scroll_brush_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{name}");
        }
        check_controls(&h, "the Tilt mode with particles");
        screenshot::save(&mut h, &format!("pad-tilt-particles-{}", board.1));
    }
}

#[test]
fn the_particles_switch_of_the_mountains_mode_shows_the_rivers() {
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        choose_mode(&mut h, "Mountains");
        tap(&mut h, "Brush settings");
        scroll_brush_to(&mut h, "Brush particles");
        assert!(control(&h, "Brush bends value").is_none());
        tap(&mut h, "Brush particles");
        h.run_steps(3);
        let brush = h.state().globe.brush;
        assert!(brush.mountains_particles && !brush.erode_particles);
        for name in ["Brush river size value", "Brush bends value"] {
            scroll_brush_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{name}");
        }
        check_controls(&h, "the Mountains mode with particles");
        screenshot::save(&mut h, &format!("pad-mountains-particles-{}", board.1));
    }
}

#[test]
fn the_particles_switch_of_the_basin_mode_hides_the_settings_of_the_stream_power() {
    let old = [
        "Brush deposition",
        "Brush erosion",
        "Brush branching",
        "Brush wind",
        "Brush rain shadow",
    ];
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        choose_mode(&mut h, panels::BASIN);
        tap(&mut h, "Brush settings");
        for row in old {
            scroll_brush_to(&mut h, row);
            assert!(row_of(&h, row).is_some(), "{row}");
        }
        scroll_brush_to(&mut h, "Brush particles");
        tap(&mut h, "Brush particles");
        h.run_steps(3);
        let brush = h.state().globe.brush;
        assert!(brush.basin_particles && !brush.erode_particles && !brush.tilt_particles);
        for name in ["Brush river size value", "Brush bends value"] {
            scroll_brush_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{name}");
        }
        for row in old {
            assert!(row_of(&h, row).is_none(), "{row}");
        }
        check_controls(&h, "the Basin mode with particles");
        screenshot::save(&mut h, &format!("pad-basin-particles-{}", board.1));
    }
}

#[test]
fn the_particles_switch_of_the_uplift_and_range_modes_changes_their_settings() {
    let rain = ["Brush wind", "Brush rain shadow"];
    for board in [(1133.0, 744.0), BOARDS[0]] {
        for (mode, name, kept) in [
            (
                Mode::Uplift,
                "Uplift",
                &[
                    "Brush irregularity",
                    "Brush erosion",
                    "Brush branching",
                    "Brush angle",
                ][..],
            ),
            (Mode::Range, panels::RANGE, &["Brush erosion"][..]),
        ] {
            let mut h = pad(board);
            choose_mode(&mut h, name);
            tap(&mut h, "Brush settings");
            for row in kept.iter().chain(&rain) {
                scroll_brush_to(&mut h, row);
                assert!(row_of(&h, row).is_some(), "{name}: {row}");
            }
            scroll_brush_to(&mut h, "Brush particles");
            tap(&mut h, "Brush particles");
            h.run_steps(3);
            let brush = h.state().globe.brush;
            assert_eq!(brush.uplift_particles, mode == Mode::Uplift);
            assert_eq!(brush.range_particles, mode == Mode::Range);
            for row in ["Brush river size value", "Brush bends value"] {
                scroll_brush_to(&mut h, row);
                assert!(control(&h, row).is_some(), "{name}: {row}");
            }
            for row in kept {
                scroll_brush_to(&mut h, row);
                assert!(row_of(&h, row).is_some(), "{name}: {row}");
            }
            for row in rain {
                assert!(row_of(&h, row).is_none(), "{name}: {row}");
            }
            check_controls(&h, "an uplift or a range with particles");
            screenshot::save(&mut h, &format!("pad-{mode:?}-particles-{}", board.1));
        }
    }
}

#[test]
fn the_uplift_and_range_modes_have_the_rock_setting_on_rock_layers() {
    use vale_app::rock_sets::{AUTOMATIC_ROCK, KEEP_ROCK, RockChoice, RockSetRef};
    use vale_app::ui::pad::rock_set::{DELETE_SET, NEW_SET};
    use vale_terrain::StrataRock;
    for board in [(1133.0, 744.0), BOARDS[0]] {
        for mode in ["Uplift", panels::RANGE] {
            let mut h = pad(board);
            choose_mode(&mut h, mode);
            tap(&mut h, "Brush settings");
            assert!(row_of(&h, panels::ROCK).is_none());
            let id = h.state().selected_raster().unwrap();
            assert_eq!(h.state_mut().set_rock_detail(id, Some(4)), Ok(true));
            h.run_steps(3);
            let choice = |h: &Pad| h.state().globe.brush.strata_rock;
            assert_eq!(choice(&h), RockChoice::Automatic);
            scroll_brush_to(&mut h, panels::ROCK);
            tap(&mut h, panels::ROCK);
            tap(&mut h, KEEP_ROCK);
            assert_eq!(choice(&h), RockChoice::Keep);
            assert_eq!(h.state().globe.strata_rock, StrataRock::Keep);
            for ready in &vale_terrain::READY_ROCK_SETS {
                tap(&mut h, ready.name);
                assert_eq!(h.state().globe.strata_rock, StrataRock::Set(ready.set));
            }
            // The Folds mode keeps its own choice.
            assert_eq!(h.state().globe.brush.folds_rock, RockSetRef::default());
            screenshot::save(&mut h, &format!("pad-rock-choices-{mode}-{}", board.1));

            // A set that is gone gives the default of the mode.
            tap(&mut h, NEW_SET);
            assert!(matches!(choice(&h), RockChoice::Set(RockSetRef::User(_))));
            scroll_brush_to(&mut h, DELETE_SET);
            tap(&mut h, DELETE_SET);
            assert_eq!(h.state().globe.strata_rock, StrataRock::Automatic);
            tap(&mut h, AUTOMATIC_ROCK);
            assert_eq!(choice(&h), RockChoice::Automatic);
            tap(&mut h, "Back to Brush");
            check_controls(&h, "the rock choice");
            screenshot::save(&mut h, &format!("pad-rock-choice-{mode}-{}", board.1));
        }
    }
}

#[test]
fn the_terrain_cell_has_the_folds_mode_and_its_settings() {
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        show_section(&mut h, "Folds");
        // Each of the 10 modes of the section fits on the screen.
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu_of(&h)), "{:?}", menu_of(&h));
        for (name, ..) in &ModeGroup::Terrain.modes()[..10] {
            let row = control(&h, name).unwrap();
            assert!(menu_of(&h).contains_rect(row), "{name}: {row:?}");
        }
        screenshot::save(&mut h, &format!("pad-folds-modes-{}", board.1));
        tap(&mut h, "Folds");
        assert_eq!(h.state().globe.brush.mode, Mode::Folds);
        // The strip has Size and Intensity.
        assert!(control(&h, "Strip size").is_some());
        assert!(control(&h, "Strip intensity").is_some());
        tap(&mut h, "Brush settings");
        screenshot::save(&mut h, &format!("pad-folds-{}", board.1));
        for row in [
            "Brush size",
            "Brush strength",
            "Brush fold height",
            "Brush intensity",
            "Brush length",
            "Brush skew",
            "Brush asymmetry",
            "Taper",
            "Brush erosion",
        ] {
            assert!(row_of(&h, row).is_some(), "{row}");
        }
        for row in ["Brush hardness", "Brush flow"] {
            assert!(row_of(&h, row).is_none(), "{row}");
        }
        check_controls(&h, "the Folds mode");
        let label = vale_app::ui::pad::slider_label(Mode::Folds, vale_app::strip::Slider::Strength);
        assert_eq!(label, "Uplift");
        for (row, text, value) in [
            ("Brush strength", "0", 0.0),
            ("Brush fold height", "0", 0.0),
            ("Brush fold height", "9000", 2000.0),
            ("Brush erosion", "80", 0.8),
            ("Brush strength", "9000", 3000.0),
            ("Brush intensity", "25", 0.25),
            ("Brush length", "40", 0.4),
            ("Brush skew", "-50", -0.5),
            ("Brush skew", "300", 1.0),
            ("Brush asymmetry", "-30", -0.3),
            ("Brush asymmetry", "-300", -1.0),
        ] {
            type_value(&mut h, row, text);
            let brush = h.state().globe.brush;
            let got = match row {
                "Brush strength" => brush.folds_height_m,
                "Brush fold height" => brush.folds_fold_m,
                "Brush erosion" => brush.folds_erosion,
                "Brush intensity" => brush.folds_intensity,
                "Brush length" => brush.folds_length,
                "Brush asymmetry" => brush.folds_asymmetry,
                _ => brush.folds_skew,
            };
            assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
        }
        for row in ["Brush seed value", "Brush wind", "Brush rain shadow"] {
            scroll_brush_to(&mut h, row);
            assert!(control(&h, row).is_some(), "{row}");
        }
    }
}

/// Holds a row until it lifts, and moves it to another place.
fn hold_drag(h: &mut Pad, from: Pos2, to: Pos2) {
    let lifted = |h: &Pad| vale_app::ui::pad::list::lifted(&h.ctx);
    touch(h, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if lifted(h) {
            break;
        }
    }
    assert!(lifted(h), "no lift");
    for i in 1..=6 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn the_rock_setting_of_the_folds_mode_chooses_and_edits_a_set() {
    use vale_app::rock_sets::RockSetRef;
    use vale_app::ui::pad::rock_set::{
        ADD_LAYER, DELETE_LAYER, DELETE_SET, HARDNESS, NEW_SET, SET_NAME, THICKNESS,
    };
    for board in [(1133.0, 744.0), BOARDS[0]] {
        let mut h = pad(board);
        choose_mode(&mut h, "Folds");
        tap(&mut h, "Brush settings");
        scroll_brush_to(&mut h, panels::ROCK);
        tap(&mut h, panels::ROCK);
        for ready in &vale_terrain::READY_ROCK_SETS {
            tap(&mut h, ready.name);
            let set = h.state().globe.brush.folds_rock;
            assert_eq!(set, RockSetRef::Ready(ready.id));
            assert!(h.state().globe.folds_rock == ready.set);
        }
        tap(&mut h, "Hard cap");
        check_controls(&h, "the rock sets");
        screenshot::save(&mut h, &format!("pad-rock-sets-{}", board.1));

        // A new set is a copy of the chosen one.
        tap(&mut h, NEW_SET);
        let own = |h: &Pad| h.state().doc.project.rock_sets()[0].clone();
        let layers = |h: &Pad| -> Vec<(f64, f64)> {
            let set = own(h);
            let layers = set.layers.iter();
            layers.map(|l| (l.thickness_m, l.hardness)).collect()
        };
        assert_eq!(
            h.state().globe.brush.folds_rock,
            RockSetRef::User(own(&h).id)
        );
        assert_eq!(own(&h).name, "Hard cap 2");
        assert_eq!(layers(&h), [(400.0, 1.0), (1000.0, 0.0)]);
        type_value(&mut h, THICKNESS, "650");
        type_value(&mut h, HARDNESS, "85");
        assert_eq!(layers(&h), [(650.0, 0.85), (1000.0, 0.0)]);
        scroll_brush_to(&mut h, ADD_LAYER);
        tap(&mut h, ADD_LAYER);
        assert_eq!(layers(&h), [(650.0, 0.85), (400.0, 0.1), (1000.0, 0.0)]);
        check_controls(&h, "the form of a rock set");
        screenshot::save(&mut h, &format!("pad-rock-set-{}", board.1));

        // A hold lifts a layer to another place.
        let [from, to] =
            ["Rock layer 1", "Rock layer 2"].map(|name| control(&h, name).unwrap().center());
        hold_drag(&mut h, from, to);
        assert_eq!(layers(&h), [(400.0, 0.1), (650.0, 0.85), (1000.0, 0.0)]);
        quick_tap(&mut h, "Rock layer 1");
        type_value(&mut h, HARDNESS, "15");
        assert_eq!(layers(&h)[0], (400.0, 0.15));
        scroll_brush_to(&mut h, DELETE_LAYER);
        tap(&mut h, DELETE_LAYER);
        assert_eq!(layers(&h), [(650.0, 0.85), (1000.0, 0.0)]);
        // The strokes get the layers of the form.
        assert_eq!(h.state().globe.folds_rock.layers()[0].hardness, 0.85);

        // The back button goes to the list, and then to the settings.
        tap(&mut h, "Back to Rock");
        assert!(control(&h, NEW_SET).is_some());
        tap(&mut h, "Open Hard cap 2");
        assert!(control(&h, SET_NAME).is_some());
        scroll_brush_to(&mut h, DELETE_SET);
        tap(&mut h, DELETE_SET);
        assert!(h.state().doc.project.rock_sets().is_empty());
        assert!(control(&h, NEW_SET).is_some());
        assert!(h.state().globe.folds_rock == vale_terrain::RockSet::default());
        tap(&mut h, "Back to Brush");
        assert!(row_of(&h, "Brush skew").is_some());
    }
}

/// Swipes a row of a list in the Brush panel.
fn swipe_row(h: &mut Pad, name: &str, dx: f32) {
    let row = control(h, name).unwrap_or_else(|| panic!("no row {name}"));
    let from = row.center() - vec2(dx / 2.0, 0.0);
    drag(h, from, from + vec2(dx, 0.0), None);
}

#[test]
fn the_rock_lists_have_the_options_of_the_other_lists() {
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    use vale_app::ui::pad::raster::DUPLICATE;
    use vale_app::ui::pad::rock_set::{DELETE_LAYERS, DELETE_SETS};
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, "Folds");
    tap(&mut h, "Brush settings");
    scroll_brush_to(&mut h, panels::ROCK);
    tap(&mut h, panels::ROCK);
    let names = |h: &Pad| -> Vec<String> {
        let sets = h.state().doc.project.rock_sets().iter();
        sets.map(|set| set.name.clone()).collect()
    };

    // A ready set has only Duplicate, and the chosen set stays.
    swipe_row(&mut h, "Hard cap", -120.0);
    assert!(control(&h, &format!("{RENAME} Hard cap")).is_none());
    assert!(control(&h, "Delete Hard cap").is_none());
    tap(&mut h, &format!("{DUPLICATE} Hard cap"));
    swipe_row(&mut h, "Soft rock", -120.0);
    tap(&mut h, &format!("{DUPLICATE} Soft rock"));
    assert_eq!(names(&h), ["Hard cap 2", "Soft rock 2"]);
    assert_eq!(h.state().globe.folds_rock, vale_terrain::RockSet::default());

    // A name that another set has changes nothing.
    for (text, name) in [("Mesa", "Mesa"), ("Ridges", "Mesa")] {
        let row = names(&h)[0].clone();
        swipe_row(&mut h, &row, -120.0);
        screenshot::save(&mut h, "pad-rock-sets-swipe");
        tap(&mut h, &format!("{RENAME} {row}"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text(text.to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(names(&h)[0], name);
    }

    // A hold moves a set of the user, and not above the ready sets.
    let [first, second, top] =
        ["Mesa", "Soft rock 2", "Ridges"].map(|name| control(&h, name).unwrap().center());
    hold_drag(&mut h, first, second);
    assert_eq!(names(&h), ["Soft rock 2", "Mesa"]);
    hold_drag(&mut h, second, top);
    assert_eq!(names(&h), ["Mesa", "Soft rock 2"]);

    // A ready set takes no selection.
    swipe_row(&mut h, "Hard core", 120.0);
    assert!(control(&h, DELETE_SETS).is_none());
    swipe_row(&mut h, "Mesa", 120.0);
    for name in [SELECT_ALL, DELETE_SETS, DESELECT_ALL] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "the selected rock sets");
    screenshot::save(&mut h, "pad-rock-sets-selected");
    tap(&mut h, DELETE_SETS);
    assert_eq!(names(&h), ["Soft rock 2"]);

    // The layers of a set have the same options. A set keeps one layer.
    tap(&mut h, "Open Soft rock 2");
    let count = |h: &Pad| h.state().doc.project.rock_sets()[0].layers.len();
    for _ in 0..2 {
        swipe_row(&mut h, "Rock layer 1", -120.0);
        tap(&mut h, &format!("{DUPLICATE} Rock layer 1"));
    }
    assert_eq!(count(&h), 3);
    swipe_row(&mut h, "Rock layer 1", 120.0);
    tap(&mut h, SELECT_ALL);
    assert!(control(&h, DELETE_LAYERS).is_none());
    tap(&mut h, DESELECT_ALL);
    for name in ["Rock layer 1", "Rock layer 3"] {
        swipe_row(&mut h, name, 120.0);
    }
    tap(&mut h, DELETE_LAYERS);
    assert_eq!(count(&h), 1);
}

#[test]
fn the_taper_graph_of_the_folds_mode_edits_its_curves() {
    use vale_app::ui::pad::{TAPER, TAPER_LENGTH, TAPER_PAGE};
    use vale_app::ui::taper::{CURVES, GRAPH, RESETS, place, plot};
    let mut h = pad(BOARDS[0]);
    open_group(&mut h, ModeGroup::Terrain);
    show_section(&mut h, "Folds");
    tap(&mut h, "Folds");
    tap(&mut h, "Brush settings");
    scroll_brush_to(&mut h, TAPER_PAGE);
    screenshot::save(&mut h, "pad-folds-taper-row");
    tap(&mut h, TAPER_PAGE);
    assert!(control(&h, "Brush skew").is_none());
    assert!(control(&h, GRAPH).is_none());
    tap(&mut h, TAPER);
    assert!(h.state().globe.brush.folds_taper);
    type_value(&mut h, TAPER_LENGTH, "2.5");
    assert_eq!(h.state().globe.brush.folds_taper_length, 2.5);
    screenshot::save(&mut h, "pad-folds-taper");
    check_controls(&h, "the taper graph");

    let at = |h: &Pad, point: [f64; 2]| place(plot(control(h, GRAPH).unwrap()), point);
    let width = |h: &Pad| h.state().globe.brush.folds_taper_width;
    let height = |h: &Pad| h.state().globe.brush.folds_taper_height;
    let before = height(&h);
    let default = width(&h);
    // A drag moves the point in the middle.
    let (from, to) = (at(&h, [0.5, 0.5]), at(&h, [0.3, 0.8]));
    drag(&mut h, from, to, None);
    let moved = width(&h).points()[1];
    assert!(
        (moved[0] - 0.3).abs() < 0.03 && (moved[1] - 0.8).abs() < 0.03,
        "{moved:?}"
    );
    assert_eq!(height(&h), before);
    // A tap on the curve adds a point, and a tap beside it does not.
    let on = at(&h, [0.7, width(&h).at(0.7)]);
    finger_tap_at(&mut h, on);
    assert_eq!(width(&h).points().len(), 3);
    let beside = at(&h, [0.7, 0.2]);
    finger_tap_at(&mut h, beside);
    assert_eq!(width(&h).points().len(), 3);
    // A drag off the graph removes a point.
    let from = at(&h, width(&h).points()[1]);
    let to = Pos2::new(from.x, control(&h, GRAPH).unwrap().bottom() + 40.0);
    drag(&mut h, from, to, None);
    assert_eq!(width(&h).points().len(), 2);
    // The other choice edits the height.
    tap(&mut h, CURVES[1]);
    let width_before = width(&h);
    let (from, to) = (at(&h, [0.0, 0.0]), at(&h, [0.0, 0.4]));
    drag(&mut h, from, to, None);
    let tip = height(&h).points()[0];
    assert!(tip[0] == 0.0 && (tip[1] - 0.4).abs() < 0.03, "{tip:?}");
    assert_eq!(width(&h), width_before);
    screenshot::save(&mut h, "pad-folds-taper-height");
    // The reset changes only the curve that the graph edits.
    tap(&mut h, RESETS[1]);
    assert_eq!(height(&h), before);
    assert_eq!(width(&h), width_before);
    tap(&mut h, CURVES[0]);
    tap(&mut h, RESETS[0]);
    assert_eq!(width(&h), default);
    // The back button shows the settings of the mode.
    tap(&mut h, "Back to Brush");
    assert!(control(&h, GRAPH).is_none());
    assert!(row_of(&h, "Brush skew").is_some());
    // Another mode closes the page.
    scroll_brush_to(&mut h, TAPER_PAGE);
    tap(&mut h, TAPER_PAGE);
    assert!(control(&h, GRAPH).is_some());
    h.state_mut().globe.brush.mode = Mode::Range;
    h.run_steps(2);
    h.state_mut().globe.brush.mode = Mode::Folds;
    h.run_steps(2);
    assert!(control(&h, GRAPH).is_none());
}

#[test]
fn the_profile_page_of_the_coastline_mode_edits_both_sides_of_the_shore() {
    use vale_app::globe::brush::CoastSides;
    use vale_app::ui::pad::{COAST_SIDE_NAMES, COAST_SIZES, PROFILE};
    use vale_app::ui::taper::{COAST_GRAPH, coast_frames, plot};
    use vale_terrain::CoastPreset;
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Coastline");
    scroll_brush_to(&mut h, panels::PROFILE);
    tap(&mut h, panels::PROFILE);
    assert!(control(&h, COAST_GRAPH).is_none());
    tap(&mut h, PROFILE);
    assert!(h.state().globe.brush.coast_profile);
    screenshot::save(&mut h, "pad-coastline-profile");
    check_controls(&h, "the profile graph");

    let brush = |h: &Pad| h.state().globe.brush;
    let at = |h: &Pad, side: usize, point: [f64; 2]| {
        let plot = plot(control(h, COAST_GRAPH).unwrap());
        coast_frames(plot, brush(h).coast_sides)[side].place(point)
    };
    let near =
        |[x, y]: [f64; 2], to: [f64; 2]| (x - to[0]).abs() < 0.06 && (y - to[1]).abs() < 0.06;
    // A preset sets both sides, and an edit leaves the preset.
    tap(&mut h, "Beach");
    assert!(brush(&h).has_coast_preset(CoastPreset::Beach));
    let sea = brush(&h).coast_sea;
    let (from, to) = (
        at(&h, 0, brush(&h).coast_land.curve.points()[1]),
        at(&h, 0, [0.4, 0.4]),
    );
    drag(&mut h, from, to, None);
    let moved = brush(&h).coast_land.curve.points()[1];
    assert!(near(moved, [0.4, 0.4]), "{moved:?}");
    assert_eq!(brush(&h).coast_sea, sea);
    assert!(!brush(&h).has_coast_preset(CoastPreset::Beach));
    // The points of the two sides are at the same place at the shore. A drag
    // down moves the sea floor, and a drag up moves the land.
    let (from, to) = (at(&h, 1, [0.0, 0.0]), at(&h, 1, [0.0, 0.5]));
    drag(&mut h, from, to, None);
    let [land, sea] = [brush(&h).coast_land, brush(&h).coast_sea].map(|g| g.curve.points()[0]);
    assert!(
        land == [0.0, 0.0] && near(sea, [0.0, 0.5]),
        "{land:?} {sea:?}"
    );
    let (from, to) = (at(&h, 0, [0.0, 0.0]), at(&h, 0, [0.0, 0.5]));
    drag(&mut h, from, to, None);
    let land = brush(&h).coast_land.curve.points()[0];
    assert!(near(land, [0.0, 0.5]), "{land:?}");
    // One side alone has only its own sizes.
    tap(&mut h, COAST_SIDE_NAMES[2]);
    assert_eq!(brush(&h).coast_sides, CoastSides::Sea);
    let shown = COAST_SIZES.map(|name| row_of(&h, name).is_some());
    assert_eq!(shown, [false, false, true, true]);
    type_value(&mut h, COAST_SIZES[3], "900");
    assert_eq!(brush(&h).coast_sea.height_m, 900.0);
    screenshot::save(&mut h, "pad-coastline-profile-sea");
    tap(&mut h, "Back to Brush");
    assert!(control(&h, COAST_GRAPH).is_none());
}

/// The rows of the range mode in the brush panel.
const RANGE_ROWS: [&str; 7] = [
    "Brush strength",
    "Brush spacing",
    "Brush uniformity",
    "Brush seed",
    "Brush erosion",
    "Brush wind",
    "Brush rain shadow",
];

#[test]
fn the_brush_panel_has_the_branching_of_the_erode_and_uplift_modes() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, shown) in [
        ("Raise", false),
        ("Range", false),
        ("Erode", true),
        ("Uplift", true),
    ] {
        choose_mode(&mut h, mode);
        assert_eq!(row_of(&h, "Brush branching").is_some(), shown, "{mode}");
    }
    // The setting goes from 0 to 100 percent, and the two modes share it.
    assert_eq!(h.state().globe.brush.branching, 0.5);
    slide_to_end(&mut h, "Brush branching", false);
    assert_eq!(h.state().globe.brush.branching, 0.0);
    choose_mode(&mut h, "Erode");
    assert_eq!(h.state().globe.brush.branching, 0.0);
    slide_to_end(&mut h, "Brush branching", true);
    assert_eq!(h.state().globe.brush.branching, 1.0);
    check_controls(&h, "the Erode mode");
}

#[test]
fn the_brush_panel_has_the_irregularity_of_the_uplift_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Range");
    assert!(row_of(&h, "Brush irregularity").is_none());
    choose_mode(&mut h, "Uplift");
    assert_eq!(h.state().globe.brush.uplift_irregularity, 0.5);
    for (right, value) in [(false, 0.0), (true, 1.0)] {
        slide_to_end(&mut h, "Brush irregularity", right);
        assert_eq!(h.state().globe.brush.uplift_irregularity, value);
    }
    check_controls(&h, "the Uplift mode");
}

#[test]
fn the_brush_panel_has_the_rivers_of_the_erode_mode_with_particles() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Erode");
    assert!(row_of(&h, "Brush bends").is_none());
    h.state_mut().globe.brush.erode_particles = true;
    h.run_steps(3);
    for name in ["Brush particles", "Brush river size", "Brush bends"] {
        assert!(row_of(&h, name).is_some(), "{name}");
    }
    for name in ["Brush deposition", "Brush rain shadow"] {
        assert!(row_of(&h, name).is_none(), "{name}");
    }
    assert_eq!(h.state().globe.brush.river_bends, 0.5);
    check_controls(&h, "the Erode mode with particles");
}

#[test]
fn the_brush_panel_has_the_deposition_of_the_erode_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, shown) in [
        ("Raise", false),
        ("Range", false),
        ("Uplift", false),
        ("Erode", true),
    ] {
        choose_mode(&mut h, mode);
        let found = row_of(&h, "Brush deposition").is_some();
        assert_eq!(found, shown, "{mode}");
    }
    // The setting goes from 0 to 1, and the Basin mode keeps its own.
    assert_eq!(h.state().globe.brush.deposition, 0.0);
    slide_to_end(&mut h, "Brush deposition", true);
    assert_eq!(h.state().globe.brush.deposition, 1.0);
    slide_to_end(&mut h, "Brush deposition", false);
    assert_eq!(h.state().globe.brush.deposition, 0.0);
    slide_to_end(&mut h, "Brush deposition", true);
    assert_eq!(h.state().globe.brush.deposition, 1.0);
    assert_eq!(h.state().globe.brush.basin_deposition, 1.0);
    check_controls(&h, "the Erode mode");
}

#[test]
fn the_brush_panel_has_the_sliders_of_the_range_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for row in ["Brush spacing", "Brush seed", "Brush erosion"] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    choose_mode(&mut h, "Range");
    assert_eq!(h.state().globe.brush.mode, Mode::Range);
    for row in ["Brush size", "Brush flow"].into_iter().chain(RANGE_ROWS) {
        scroll_brush_to(&mut h, row);
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush angle",
        "Brush crest",
        "Brush scale",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The spacing goes from one end of its range to the other. On a small
    // world, the lowest spacing is three pixels of the layer.
    assert_eq!(h.state().globe.brush.range_spacing_km, 30.0);
    h.state_mut().doc.project.world.radius_km = 400.0;
    h.run_steps(2);
    scroll_brush_to(&mut h, "Brush spacing");
    slide_to_end(&mut h, "Brush spacing", false);
    let face = h.state().globe.map.face_size() as f64;
    let lowest = 3.0 * std::f64::consts::FRAC_PI_2 / face * 400.0;
    assert!(lowest < 5.0, "{lowest}");
    assert!((h.state().globe.brush.range_spacing_km - lowest).abs() < 1e-9);
    slide_to_end(&mut h, "Brush spacing", true);
    assert!((h.state().globe.brush.range_spacing_km - 300.0).abs() < 1e-6);
    assert_eq!(h.state().globe.brush.range_uniformity, 0.0);
    scroll_brush_to(&mut h, "Brush uniformity");
    slide_to_end(&mut h, "Brush uniformity", true);
    assert_eq!(h.state().globe.brush.range_uniformity, 1.0);
    // The seed stepper sets the seed of the world, as in the Warp mode.
    scroll_brush_to(&mut h, "Brush seed");
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    // The erosion is the erosion of the Uplift mode.
    scroll_brush_to(&mut h, "Brush erosion");
    slide_to_end(&mut h, "Brush erosion", false);
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    choose_mode(&mut h, "Uplift");
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    check_controls(&h, "the Range mode");
}

#[test]
fn the_tool_strip_has_the_basin_mode() {
    use vale_app::ui::pad::icons::Icon;
    let basin = (panels::BASIN, Icon::Basin, Mode::Basin);
    assert!(ModeGroup::Terrain.modes().contains(&basin));
    assert_eq!(ModeGroup::of(Mode::Basin), ModeGroup::Terrain);
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        show_section(&mut h, "Basin");
        let row = control(&h, "Basin").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Basin");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Basin)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Basin", Icon::Basin)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Basin mode"));
    }
}

/// The rows of the basin mode in the brush panel.
const BASIN_ROWS: [&str; 12] = [
    "Brush strength",
    "Brush density",
    "Brush age",
    "Brush lakes",
    "Brush river cut",
    "Brush deposition",
    "Brush uplift",
    "Brush erosion",
    "Brush branching",
    "Brush seed",
    "Brush wind",
    "Brush rain shadow",
];

#[test]
fn the_brush_panel_has_the_sliders_of_the_basin_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush density").is_none());
    assert!(control(&h, "Brush deposition").is_none());
    choose_mode(&mut h, "Basin");
    assert_eq!(h.state().globe.brush.mode, Mode::Basin);
    // The rows show as the panel scrolls down.
    let rows: Vec<&str> = BASIN_ROWS.iter().copied().chain(["Brush size"]).collect();
    let mut seen = vec![false; rows.len()];
    for _ in 0..8 {
        for (row, seen) in rows.iter().zip(&mut seen) {
            *seen |= row_of(&h, row).is_some();
        }
        scroll_brush_to(&mut h, "Brush rain shadow");
    }
    for (row, seen) in rows.iter().zip(&seen) {
        assert!(seen, "{row}");
    }
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Basin");
    // The pressure sets the radius of the band, so the mode has no flow.
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush spacing",
        "Brush channel width",
        "Brush floodplain",
        "Brush angle",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The density goes from one end of its range to the other.
    assert_eq!(h.state().globe.brush.basin_density_km, 20.0);
    slide_to_end(&mut h, "Brush density", false);
    assert!((h.state().globe.brush.basin_density_km - 2.0).abs() < 1e-9);
    slide_to_end(&mut h, "Brush density", true);
    assert!((h.state().globe.brush.basin_density_km - 200.0).abs() < 1e-6);
    // The river cut goes from 0 to 1, and the switch turns off the uplift.
    assert_eq!(h.state().globe.brush.basin_river_cut, 0.8);
    scroll_brush_to(&mut h, "Brush uplift");
    slide_to_end(&mut h, "Brush river cut", false);
    assert_eq!(h.state().globe.brush.basin_river_cut, 0.0);
    slide_to_end(&mut h, "Brush river cut", true);
    assert_eq!(h.state().globe.brush.basin_river_cut, 1.0);
    // The deposition goes from 0 to 1.
    assert_eq!(h.state().globe.brush.basin_deposition, 1.0);
    slide_to_end(&mut h, "Brush deposition", false);
    assert_eq!(h.state().globe.brush.basin_deposition, 0.0);
    slide_to_end(&mut h, "Brush deposition", true);
    assert_eq!(h.state().globe.brush.basin_deposition, 1.0);
    assert!(h.state().globe.brush.basin_uplift);
    tap(&mut h, "Brush uplift");
    assert!(!h.state().globe.brush.basin_uplift);
    // The seed stepper sets the seed of the world.
    scroll_brush_to(&mut h, "Brush seed value");
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().globe.world_seed, 999);
    // The branching of the mode is its own, from 0 to 1.
    scroll_brush_to(&mut h, "Brush branching");
    assert_eq!(h.state().globe.brush.basin_branching, 0.0);
    slide_to_end(&mut h, "Brush branching", true);
    assert_eq!(h.state().globe.brush.basin_branching, 1.0);
    assert_eq!(h.state().globe.brush.branching, 0.5);
    check_controls(&h, "the Basin mode");
}

#[test]
fn the_ocean_ridge_panel_has_no_buttons_before_a_stroke() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Ocean ridge");
    // The hint and the buttons show only while a ridge is held.
    assert!(h.query_by_label(panels::HELD_HINT).is_none());
    assert!(control(&h, panels::APPLY).is_none());
    assert!(control(&h, panels::DISCARD).is_none());
    check_controls(&h, "the Ocean ridge mode");
}

#[test]
fn the_basin_panel_has_no_held_buttons_before_a_stroke() {
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        tap(&mut h, "Brush settings");
        choose_mode(&mut h, "Basin");
        // The card of a held basin shows only after the first stroke.
        for name in [panels::DISCARD, panels::APPLY] {
            assert!(control(&h, name).is_none(), "{size:?}: {name}");
        }
        // The size sets the radius of the band of the area.
        assert!(control(&h, STRIP_SIZE).is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} before a stroke"));
    }
}

#[test]
fn the_range_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    let screen = h.state().pad.rects.unwrap().screen;
    open_group(&mut h, ModeGroup::Terrain);
    show_section(&mut h, "Range");
    tap(&mut h, "Range");
    tap(&mut h, "Brush settings");
    // Each row of the panel shows, and the rows below the first ones scroll
    // up. A scroll changes no value.
    let brush = h.state().globe.brush;
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let rows = ["Brush size", "Brush flow"].into_iter().chain(RANGE_ROWS);
    for row in rows.chain(["Brush floor", "Brush ceiling"]) {
        scroll_brush_to(&mut h, row);
        let rect = row_of(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        check_controls(&h, &format!("744 high with the Range panel at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

#[test]
fn the_brush_panel_has_the_channel_rows_of_the_carve_and_erode_modes() {
    let (width, plain) = ("Brush channel width", "Brush floodplain");
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, rows) in [
        ("Lower", [false, false]),
        ("Carve", [true, true]),
        ("Erode", [true, false]),
        ("Range", [false, false]),
        ("Basin", [false, false]),
        ("Noise", [false, false]),
        ("Push", [false, false]),
    ] {
        choose_mode(&mut h, mode);
        let shown = [row_of(&h, width).is_some(), row_of(&h, plain).is_some()];
        assert_eq!(shown, rows, "{mode}");
    }
    choose_mode(&mut h, "Carve");
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);
    check_controls(&h, "the Carve mode");
    // The channel width goes from one end of its range to the other, and
    // its buttons go through 1, 2, 5, 10.
    let brush = h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (0.6, 10.0));
    step(&mut h, width, true);
    assert!((h.state().globe.brush.channel_km - 1.0).abs() < 1e-9);
    type_value(&mut h, width, "0");
    assert!((h.state().globe.brush.channel_km - 0.05).abs() < 1e-9);
    type_value(&mut h, width, "99");
    assert!((h.state().globe.brush.channel_km - 10.0).abs() < 1e-6);
    // The floodplain has steps of 1 km.
    type_value(&mut h, plain, "999");
    assert_eq!(h.state().globe.brush.floodplain_km, 100.0);
    step(&mut h, plain, false);
    assert_eq!(h.state().globe.brush.floodplain_km, 99.0);
    type_value(&mut h, plain, "12.4");
    assert_eq!(h.state().globe.brush.floodplain_km, 12.0);
    // The Erode mode has the same channel width.
    choose_mode(&mut h, "Erode");
    assert!((h.state().globe.brush.channel_km - 10.0).abs() < 1e-6);
    check_controls(&h, "the Erode mode");
}

#[test]
fn value_preview_shows_range() {
    use vale_app::ui::expr_help::{range_text, value_range};
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max / 1000");
    let layer = h.state().doc.layer(places).unwrap();
    let range = value_range(
        layer,
        h.state().doc.project.world.radius_km,
        None,
        "pop_max / 1000",
    )
    .unwrap();
    assert_eq!(range.count, layer.features.len());
    assert!(range.min < range.max);
    let line = range_text(&range);
    assert!(h.query_by_label(&line).is_some(), "{line}");
    // The cache computes the range once for the text.
    let computed = h.state().help_cache.computed();
    h.run_steps(3);
    assert_eq!(h.state().help_cache.computed(), computed);
}

#[test]
fn an_image_makes_a_layer_of_each_kind_with_its_levels_at_the_ends_of_the_range() {
    let mut h = empty_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let path = band_image("kinds.png", 1000, 60000, true);
    // The image of a height layer goes through the fit.
    let kinds = PRESETS
        .iter()
        .filter(|p| p.unit != vale_app::ui::HEIGHT_UNIT);
    for (index, preset) in kinds.enumerate() {
        form_with_image(&mut h, preset.name, path.clone());
        let form = h.state().raster_form.clone().unwrap();
        let (min, max) = preset.range;
        assert_eq!(
            (form.darkest.as_str(), form.brightest.as_str()),
            (&*min.to_string(), &*max.to_string())
        );
        form_tap(&mut h, raster_form::ADD);
        h.run_steps(2);
        assert!(h.state().raster_form.is_none(), "{}", preset.name);
        let raster = h.state().doc.project.rasters()[index].clone();
        assert_eq!(
            (raster.unit.as_str(), raster.value_min, raster.value_max),
            (preset.unit, min, max)
        );
        let texels = raster_texels(&h, raster.id);
        // The darkest level is the minimum, and the brightest level is the
        // maximum.
        assert_eq!(texels.iter().min(), Some(&0), "{}", preset.name);
        assert_eq!(texels.iter().max(), Some(&65535), "{}", preset.name);
        assert!(texels.contains(&32768), "{}", preset.name);
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(raster.id)));
    }
}

#[test]
fn a_held_finger_adds_a_second_tap_makes_the_key_and_subtract_cuts_in_one_undo_step() {
    use vale_app::ui::select::{ADD_TO_SELECTION, SUBTRACT, Selectable};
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
    state.save_waiting().unwrap();
    step_and_save(&mut h, false);
    let on_lake = screen_at(&h, 0.0, -18.0);
    let pos = screen_at(&h, -8.0, -14.0);
    finger_tap_at(&mut h, pos);
    assert_eq!(selection(&h), [country]);
    assert!(disabled(&h, SUBTRACT));
    // A finger holds still, and a tap of the pen adds the lake.
    let held = screen_at(&h, 40.0, 30.0);
    finger(&mut h, 7, egui::TouchPhase::Start, held);
    h.run_steps(40);
    pen_tap_at(&mut h, on_lake);
    finger(&mut h, 7, egui::TouchPhase::End, held);
    h.run_steps(3);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), None);
    // A second tap on the lake makes it the key.
    pen_tap_at(&mut h, on_lake);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), Some(lake));
    assert!(!disabled(&h, SUBTRACT));
    screenshot::save(&mut h, "pad-select-key");
    let before = geometry_of(&h, country);
    let lake_before = geometry_of(&h, lake);
    let saved = saves(&h);
    tap(&mut h, SUBTRACT);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let after = geometry_of(&h, country);
    assert!(!inside_polygon(&after, 0.0, -18.0));
    assert!(inside_polygon(&after, -8.0, -18.0));
    assert_eq!(geometry_of(&h, lake), lake_before);
    tap(&mut h, "Undo");
    assert_eq!(geometry_of(&h, country), before);
    tap(&mut h, "Redo");
    assert_eq!(geometry_of(&h, country), after);
    // With Add, a tap takes a selected feature out.
    tap(&mut h, ADD_TO_SELECTION);
    assert!(h.state().select_add);
    finger_tap_at(&mut h, on_lake);
    assert_eq!(selection(&h), [country]);
    assert_eq!(h.state().key_feature(), None);
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_has_its_buttons_on_the_canvas() {
    use vale_app::globe::math::lonlat_to_dir;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state(), (1194.0, 834.0), 2.0, setup);
    // The GPU does the work of the ridge when a frame renders.
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.state_mut()
        .globe
        .map
        .fill(Elevation::default().level(-4000.0));
    h.run_steps(4);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Ocean ridge");
    h.state_mut().globe.brush.ridge_crest_m = -2500.0;
    h.state_mut().globe.pen_down();
    for i in 0..=30 {
        let t = f64::from(i);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-25.0 + 1.6 * t, (t - 15.0).abs() * 0.8 - 6.0)),
            flow: 0.5,
            radius: 0.08,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
    assert!(h.state().globe.holding().is_some());
    assert!(h.query_by_label(panels::HELD_HINT).is_some());
    // A stroke across the line draws a fracture zone, and the ridge stays
    // held.
    h.state_mut().globe.pen_down();
    for i in 0..=20 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-1.0, -11.0 + 0.5 * f64::from(i))),
            flow: 0.5,
            radius: 0.08,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
    assert!(h.state().globe.holding().is_some());
    assert_eq!(h.state().globe.fracture_preview().len(), 1);
    screenshot::save(&mut h, "pad-held-ridge");
    // The buttons are on the canvas, beside the open panel.
    let (_, panel) = h.state().pad.panels[0];
    for name in [panels::APPLY, panels::DISCARD] {
        let rect = control(&h, name).unwrap();
        assert!(!panel.intersects(rect), "{name}: {rect:?}");
    }
    check_controls(&h, "a held ocean ridge");
    tap(&mut h, panels::APPLY);
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// Draws a line through these places with the pen API, one sample in each
/// frame.
fn pen_places(h: &mut Pad, places: impl IntoIterator<Item = (f64, f64)>) {
    use vale_app::globe::math::lonlat_to_dir;
    h.state_mut().globe.pen_down();
    for (lon, lat) in places {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 0.05,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() || h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
}

#[test]
#[ignore = "gpu"]
fn a_held_basin_has_its_buttons_and_they_fit() {
    let _gpu = one_gpu_test();
    let ((width, height), safe) = IPHONES[0];
    let sizes = BOARDS.map(|size| (size, [0.0; 4]));
    for (size, [top, right, bottom, left]) in sizes
        .into_iter()
        .chain([((width as f32, height as f32), safe)])
    {
        let mut h = gpu_pad(size);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        let globe = &mut h.state_mut().globe;
        globe.map.fill(Elevation::default().level(300.0));
        globe.tool = Tool::Brush;
        globe.brush.mode = Mode::Basin;
        h.run_steps(3);
        // The area alone makes a held basin with no rivers.
        pen_places(&mut h, (0..=20).map(|i| (-15.0 + 1.5 * f64::from(i), 0.0)));
        assert_eq!(h.state().globe.holding(), Some(Mode::Basin), "{size:?}");
        assert_eq!(h.state().globe.basin_rivers(), 0, "{size:?}");
        h.state_mut().globe.brush.area_paint = AreaPaint::River;
        pen_places(&mut h, (0..=16).map(|i| (-12.0 + 1.5 * f64::from(i), 0.0)));
        let globe = &h.state().globe;
        assert_eq!(globe.holding(), Some(Mode::Basin), "{size:?}");
        assert_eq!(globe.basin_rivers(), 1, "{size:?}");
        for name in [panels::DISCARD, panels::APPLY] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{size:?}: {name}"));
            assert!(rect.height() >= 44.0, "{size:?}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{size:?} with a held basin"));
        screenshot::save(&mut h, &format!("pad-held-basin-{}", size.0));
        // An undo takes the river back, and the basin of the area stays
        // held.
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert_eq!(h.state().globe.basin_rivers(), 0, "{size:?}");
        assert_eq!(h.state().globe.holding(), Some(Mode::Basin), "{size:?}");
    }
}

#[test]
fn the_basin_mode_has_the_size_and_the_height_in_the_strip() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.brush.mode = Mode::Basin;
    h.run_steps(3);
    let size = control(&h, STRIP_SIZE).unwrap();
    let height = control(&h, "Strip height").unwrap();
    assert!(size.top() < height.top());
    assert!(control(&h, "Strip density").is_none());
}

#[test]
fn the_range_page_of_a_height_layer_applies_keep_and_stretch() {
    use vale_app::ui::pad::height_range::{APPLY, HIGHEST_FIELD, LOWEST_FIELD, MODES, RANGE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let map = &mut h.state_mut().globe.map;
        map.set(0, 1, 0, Elevation::default().level(5000.0));
        h.run_steps(2);
        scroll_to(&mut h, RANGE);
        tap(&mut h, RANGE);
        assert_eq!(h.state().pad.page, Some(Page::Range), "{what}");
        for name in [LOWEST_FIELD, HIGHEST_FIELD, MODES[0], MODES[1]] {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            assert!(rect.height() >= 44.0, "{what}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{what} with the range page"));
        screenshot::save(&mut h, &format!("pad-range-{}", size.0));
        // Keep elevations is first and on. The range of the layer changes
        // nothing.
        assert!(disabled(&h, APPLY), "{what}");
        type_text(&mut h, LOWEST_FIELD, "0.5");
        assert!(disabled(&h, APPLY), "{what}");

        // Keep elevations: the peak stops at the new highest elevation.
        type_text(&mut h, LOWEST_FIELD, "-3000");
        type_text(&mut h, HIGHEST_FIELD, "3000");
        scroll_to(&mut h, APPLY);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, APPLY).unwrap_or_else(|| panic!("{what}: no {APPLY}"));
        assert!(card.contains_rect(rect), "{what}: {APPLY} is {rect:?}");
        check_controls(&h, &format!("{what} with a new range"));
        tap(&mut h, APPLY);
        let raster = h.state().doc.project.raster(height).unwrap().clone();
        assert_eq!((raster.value_min, raster.value_max), (-3000.0, 3000.0));
        let map = h.state().globe.raster_map(height).unwrap();
        assert_eq!(map.get(0, 1, 0), u16::MAX, "{what}");
        let range = map.elevation();
        let kept = range.meters(map.get(0, 0, 0));
        assert!(
            (kept - 100.0).abs() <= range.meters_per_level(),
            "{what}: {kept}"
        );
        let before = (map.get(0, 0, 0), map.get(0, 1, 0), map.base());

        // Stretch terrain: depths and heights that scale by the same amount
        // keep each level.
        scroll_to(&mut h, MODES[1]);
        tap(&mut h, MODES[1]);
        type_text(&mut h, LOWEST_FIELD, "-6000");
        type_text(&mut h, HIGHEST_FIELD, "6000");
        scroll_to(&mut h, APPLY);
        tap(&mut h, APPLY);
        let raster = h.state().doc.project.raster(height).unwrap();
        assert_eq!((raster.value_min, raster.value_max), (-6000.0, 6000.0));
        let map = h.state().globe.raster_map(height).unwrap();
        assert_eq!((map.get(0, 0, 0), map.get(0, 1, 0), map.base()), before);
        assert!(disabled(&h, APPLY), "{what}");
    }
}

#[test]
fn the_scarp_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Scarp");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Scarp)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!((brush.scarp_drop_m, brush.scarp_width_km), (2000.0, 20.0));
    assert_eq!((brush.scarp_steps, brush.scarp_scars), (1, false));
    // The strip has Size and Drop.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip drop").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Scarp, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Drop");
    assert!(h.query_by_label(vale_app::ui::panels::SCARP_HINT).is_some());
    // The panel has the size, the hardness, the flow, the drop, the width,
    // the steps, the slide scars, and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush width",
        "Brush steps value",
        "Brush slide scars",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush age", "Brush density", "Brush erosion", "Apply"] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 50.0),
        ("Brush strength", "90000", 6000.0),
        ("Brush strength", "800", 800.0),
        ("Brush width", "0", 1.0),
        ("Brush width", "900", 300.0),
        ("Brush width", "45", 45.0),
        ("Brush steps", "0", 1.0),
        ("Brush steps", "9", 5.0),
        ("Brush steps", "3", 3.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush width" => brush.scarp_width_km,
            "Brush steps" => f64::from(brush.scarp_steps),
            _ => brush.scarp_drop_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    step(&mut h, "Brush steps", true);
    assert_eq!(h.state().globe.brush.scarp_steps, 4);
    tap(&mut h, "Brush slide scars");
    assert!(h.state().globe.brush.scarp_scars);
    // The drop and the width do not change the other modes.
    let defaults = BrushSettings::default();
    let brush = h.state().globe.brush;
    assert_eq!(brush.strength_m, defaults.strength_m);
    assert_eq!(brush.plateau_height_m, defaults.plateau_height_m);
    assert_eq!(brush.range_spacing_km, defaults.range_spacing_km);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Scarp mode");
    screenshot::save(&mut h, "pad-scarp");
}

#[test]
fn the_scarp_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        show_section(&mut h, "Scarp");
        let row = control(&h, "Scarp").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{row:?}");
        screenshot::save(&mut h, &format!("pad-scarp-modes-{}", board.1));
        tap(&mut h, "Scarp");
        assert_eq!(h.state().globe.brush.mode, Mode::Scarp);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush width",
            "Brush steps value",
            "Brush slide scars",
            "Brush seed value",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Scarp panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-scarp-{}", board.1));
    }
}

#[test]
#[ignore = "gpu"]
fn the_work_of_a_hotspot_stroke_after_pen_up_shows_on_the_canvas() {
    use vale_app::globe::Finish;
    let _gpu = one_gpu_test();
    let mut h = hotspot_pad();
    hotspot_pen_line(&mut h);
    let (mut eroding, mut card) = (false, false);
    for _ in 0..4000 {
        h.step();
        // The card shows the state of this frame or of the frame before.
        if h.query_by_label(panels::ERODING).is_some() {
            if !card {
                screenshot::save(&mut h, "pad-finish-eroding");
            }
            card = true;
        }
        let globe = &h.state().globe;
        match globe.finishing() {
            None => break,
            Some(Finish::Drawing(share)) => assert!((0.0..=1.0).contains(&share), "{share}"),
            Some(Finish::Eroding) => {
                assert!(globe.erode_pending());
                eroding = true;
            }
            Some(Finish::Finishing) => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(eroding && card, "{eroding} {card}");
    assert!(!h.state().globe.busy());
    h.run_steps(4);
    for text in [panels::DRAWING, panels::ERODING, panels::FINISHING] {
        assert!(h.query_by_label(text).is_none(), "{text}");
    }
    assert!(h.state().globe.can_undo());
}

#[test]
fn the_tool_strip_has_the_mountains_mode() {
    use vale_app::ui::pad::icons::Icon;
    let mountains = (panels::MOUNTAINS, Icon::Mountains, Mode::Mountains);
    assert!(ModeGroup::Terrain.modes().contains(&mountains));
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        show_section(&mut h, "Mountains");
        let row = control(&h, "Mountains").unwrap();
        assert!(menu_of(&h).contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Mountains");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Mountains)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Mountains", Icon::Mountains)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Mountains mode"));
    }
}

/// The rows of the mountains mode in the brush panel.
const MOUNTAINS_ROWS: [&str; 9] = [
    "Brush size",
    "Brush strength",
    MOUNTAINS_PLATEAU,
    MOUNTAINS_BASINS,
    MOUNTAINS_DIVIDE,
    MOUNTAINS_VALLEYS,
    MOUNTAINS_VARIANCE,
    MOUNTAINS_ROCK,
    "Brush seed",
];

#[test]
fn the_brush_panel_has_the_settings_of_the_mountains_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for row in [MOUNTAINS_PLATEAU, "Brush seed"] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    choose_mode(&mut h, "Mountains");
    assert_eq!(h.state().globe.brush.mode, Mode::Mountains);
    for row in MOUNTAINS_ROWS {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush erosion",
        "Brush branching",
        "Brush wind",
        "Brush rain shadow",
        "Brush angle",
        "Brush scale",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The height goes from 200 to 7,000 m, and the strength of the other
    // modes does not change.
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.mountains_height_m, 3000.0);
    slide_to_end(&mut h, "Brush strength", false);
    assert!((h.state().globe.brush.mountains_height_m - 200.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.mountains_height_m - 7000.0).abs() < 1e-6);
    assert_eq!(h.state().globe.brush.strength_m, defaults.strength_m);
    // The plateau goes from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_plateau, 0.0);
    slide_to_end(&mut h, MOUNTAINS_PLATEAU, true);
    assert_eq!(h.state().globe.brush.mountains_plateau, 1.0);
    // The basins go from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_basins, 0.0);
    slide_to_end(&mut h, MOUNTAINS_BASINS, true);
    assert_eq!(h.state().globe.brush.mountains_basins, 1.0);
    // The divide goes from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_divide, 0.5);
    slide_to_end(&mut h, MOUNTAINS_DIVIDE, true);
    assert_eq!(h.state().globe.brush.mountains_divide, 1.0);
    // The valleys and the variance go from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_valleys, 0.3);
    slide_to_end(&mut h, MOUNTAINS_VALLEYS, true);
    assert_eq!(h.state().globe.brush.mountains_valleys, 1.0);
    assert_eq!(h.state().globe.brush.mountains_variance, 0.5);
    slide_to_end(&mut h, MOUNTAINS_VARIANCE, false);
    assert_eq!(h.state().globe.brush.mountains_variance, 0.0);
    // The rock influence goes from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_rock, 0.3);
    slide_to_end(&mut h, MOUNTAINS_ROCK, true);
    assert_eq!(h.state().globe.brush.mountains_rock, 1.0);
    // The brush panel has no area paint: the area cell of the strip has it.
    for name in ["Add", "Subtract"] {
        assert!(row_of(&h, name).is_none(), "{name}");
    }
    // The seed stepper sets the seed of the world, as in the Warp mode.
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    // The strip has the size and the height.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip relief").is_some());
    check_controls(&h, "the Range mode");
    screenshot::save(&mut h, "pad-mountains");
}

#[test]
fn the_mountains_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    let screen = h.state().pad.rects.unwrap().screen;
    open_group(&mut h, ModeGroup::Terrain);
    show_section(&mut h, "Mountains");
    tap(&mut h, "Mountains");
    let cell = control(&h, vale_app::ui::pad::AREA_PAINT).expect("the area cell");
    assert!(screen.contains_rect(cell), "{cell:?}");
    check_controls(&h, "744 high with the area cell");
    tap(&mut h, "Brush settings");
    // Each row of the panel shows, and the rows below the first ones scroll
    // up. A scroll changes no value.
    let brush = h.state().globe.brush;
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in MOUNTAINS_ROWS
        .into_iter()
        .chain(["Brush floor", "Brush ceiling"])
    {
        for _ in 0..4 {
            if row_of(&h, row).is_some_and(|rect| panel.contains_rect(rect)) {
                break;
            }
            let from = control(&h, "Brush size")
                .or_else(|| control(&h, MOUNTAINS_PLATEAU))
                .unwrap()
                .center();
            drag(&mut h, from, from - vec2(4.0, 120.0), None);
        }
        let rect = row_of(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        check_controls(&h, &format!("744 high with the Range panel at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

#[test]
fn the_terrain_cell_has_the_coastline_mode_and_its_settings() {
    use vale_app::ui::pad::icons::Icon;
    use vale_app::ui::pad::{INLET_DEPTH, INLET_KIND_NAMES, INLET_REACH, INLET_WIDTH};
    let coastline = (panels::COASTLINE, Icon::Coastline, Mode::Coastline);
    assert!(ModeGroup::Terrain.modes().contains(&coastline));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Coastline");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Coastline)
    );
    assert_eq!(s.pad.brush_faces[1], Some(("Coastline", Icon::Coastline)));
    let rows = [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush raise",
        "Brush lower",
        "Brush scale",
        "Lock scale",
        "Brush grain",
        "Brush detail",
        "Brush seed",
    ];
    for row in rows.into_iter().chain(INLET_KIND_NAMES) {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    // The inlet settings show while the inlets are on.
    let inlet_rows = [INLET_WIDTH, INLET_DEPTH, INLET_REACH];
    for row in inlet_rows
        .into_iter()
        .chain(["Brush strength", "Brush ridged"])
    {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    let label = |slider| vale_app::ui::pad::slider_label(Mode::Coastline, slider);
    use vale_app::strip::Slider;
    assert_eq!(
        (label(Slider::Raise), label(Slider::Lower)),
        ("Land", "Sea")
    );
    // The land goes to 100 km, and the noise of the Noise mode does not
    // change.
    slide_to_end(&mut h, "Brush raise", true);
    assert!((h.state().globe.brush.coast_land_km - 100.0).abs() < 1e-6);
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.noise_raise_m, defaults.noise_raise_m);
    // A new scale locks the scale, and the switch opens the lock.
    assert!(!h.state().globe.brush.coast_scale_lock);
    slide_to_end(&mut h, "Brush scale", true);
    let brush = h.state().globe.brush;
    assert!(brush.coast_scale_lock);
    assert!((brush.coast_scale(1.0) - 2000.0).abs() < 1e-6);
    tap(&mut h, panels::LOCK_SCALE);
    assert!(!h.state().globe.brush.coast_scale_lock);
    // Fjords give the inlets the defaults of fjords.
    tap(&mut h, INLET_KIND_NAMES[2]);
    let brush = h.state().globe.brush;
    assert_eq!(brush.inlet_kind, vale_terrain::InletKind::Fjord);
    assert_eq!(brush.inlet_depth_m, vale_terrain::FJORD_DEPTH_M);
    scroll_brush_to(&mut h, INLET_REACH);
    for row in inlet_rows {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    check_controls(&h, "the Coastline mode with fjords");
    screenshot::save(&mut h, "pad-coastline-fjords");
    tap(&mut h, INLET_KIND_NAMES[0]);
    assert_eq!(
        h.state().globe.brush.inlet_kind,
        vale_terrain::InletKind::None
    );
    for row in inlet_rows {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The strip has the size and the scale.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip scale").is_some());
    check_controls(&h, "the Coastline mode");
    screenshot::save(&mut h, "pad-coastline");
}

#[test]
#[ignore = "gpu"]
fn a_held_mountains_area_has_its_buttons_on_the_canvas() {
    use vale_app::globe::math::lonlat_to_dir;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state(), (1194.0, 834.0), 2.0, setup);
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.run_steps(4);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Mountains");
    for _ in 0..2 {
        h.state_mut().globe.pen_down();
        for i in 0..=30 {
            let sample = vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(-15.0 + f64::from(i), 0.0)),
                flow: 0.5,
                radius: 0.05,
            };
            h.state_mut()
                .globe
                .pen_sample(sample, std::time::Instant::now());
            h.step();
        }
        h.state_mut().globe.pen_up();
        for _ in 0..400 {
            h.step();
            if h.state().globe.held_idle() {
                break;
            }
        }
        h.run_steps(4);
        assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    }
    screenshot::save(&mut h, "pad-held-mountains");
    // The buttons are on the canvas, beside the open panel.
    let (_, panel) = h.state().pad.panels[0];
    for name in [panels::APPLY, panels::DISCARD] {
        let rect = control(&h, name).unwrap();
        assert!(!panel.intersects(rect), "{name}: {rect:?}");
    }
    // The pill above the buttons shows the peak of the held area.
    let peak = panels::peak_text(h.state().globe.held_peak_m().unwrap());
    let pill = h.get_by_label(&peak).rect();
    let apply = control(&h, panels::APPLY).unwrap();
    assert!(
        !panel.intersects(pill) && pill.bottom() < apply.top(),
        "{pill:?}"
    );
    check_controls(&h, "a held range area");
    // Undo takes back the last stroke, and Redo paints it again. The area
    // stays held.
    let wait = |h: &mut Pad| {
        for _ in 0..400 {
            h.step();
            if h.state().globe.held_idle() {
                break;
            }
        }
        h.run_steps(2);
    };
    assert!(!disabled(&h, "Undo") && disabled(&h, "Redo"));
    tap(&mut h, "Undo");
    wait(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(!disabled(&h, "Undo") && !disabled(&h, "Redo"));
    tap(&mut h, "Redo");
    wait(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(disabled(&h, "Redo"));
    tap(&mut h, panels::APPLY);
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// The steps of a crash: a layer of flat land at 0 m gets sea below it
/// again, and the Lower brush makes a hole of sea that the whole world
/// drains to.
#[test]
#[ignore = "gpu"]
fn a_plain_at_sea_level_that_drains_to_one_hole_paints() {
    let mut state = state();
    state.globe.set_face_size(2048);
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let id = h.state().doc.project.rasters()[0].id;
    let keep = vale_terrain::RangeMode::Keep;
    for (min, max) in [(0.0, 3000.0), (-1000.0, 3000.0)] {
        let range = vale_terrain::Elevation::new(min, max).unwrap();
        h.state_mut().set_raster_range(id, range, keep).unwrap();
        settle(&mut h);
    }
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Lower;
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 0.0), Some(1.0));
    settle(&mut h);
    h.state_mut().select(None);
    settle(&mut h);
    h.state_mut().select(Some(LayerRef::Raster(id)));
    settle(&mut h);
    assert!(h.state().globe.map.bands.sea().is_some());
}

#[test]
fn the_range_steppers_set_the_range_and_show_an_error() {
    use vale_app::ui::pad::height_fit::{DONE, HIGHEST_FIELD, LOWEST_FIELD};
    let (mut h, _) = fit_pad(BOARDS[0]);
    let range = h.state().height_fit.as_ref().unwrap().fit.range;
    fit_tap(&mut h, "Increase Highest layer elevation");
    let now = h.state().height_fit.as_ref().unwrap().fit.range;
    assert_eq!((now.min, now.max), (range.min, range.max + 100.0));
    fit_scroll_to(&mut h, LOWEST_FIELD);
    type_value(&mut h, LOWEST_FIELD, "9000");
    let text = vale_app::ui::HIGHEST_NOT_ABOVE;
    assert!(h.query_by_label_contains(text).is_some());
    let kept = h.state().height_fit.as_ref().unwrap().fit.range;
    assert_eq!(kept, now);
    assert!(disabled(&h, DONE));
    fit_scroll_to(&mut h, HIGHEST_FIELD);
    type_value(&mut h, HIGHEST_FIELD, "9500");
    let now = h.state().height_fit.as_ref().unwrap().fit.range;
    assert_eq!((now.min, now.max), (9000.0, 9500.0));
    assert!(h.query_by_label_contains(text).is_none());
}
