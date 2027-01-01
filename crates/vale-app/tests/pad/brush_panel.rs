//! The number controls of the brush panel: the size, the keypad, and the sliders.

use crate::*;

#[test]
fn the_opacity_slider_changes_the_layer_and_is_one_undo_step() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let height = h.state().doc.project.rasters()[0].id;
        let opacity = |h: &Pad| h.state().doc.project.raster(height).unwrap().opacity;
        assert_eq!(opacity(&h), 1.0);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        // A sheet goes up to its full height, so it shows the rows.
        sheet_up(&mut h);
        check_controls(&h, &format!("{what} with the opacity slider"));
        let slider = control(&h, OPACITY).unwrap();
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(slider), "{what}: {slider:?}");
        // The row is below the rows of the values, of the face size, and
        // of the collections.
        let name = control(&h, LAYER_NAME).unwrap();
        assert_eq!(slider.top(), name.bottom() + 144.0, "{what}");
        let saved = saves(&h);

        // One drag has many values and one save.
        let y = slider.center().y;
        let (from, to) = (pos2(slider.right() - 70.0, y), pos2(slider.left(), y));
        touch(&mut h, egui::TouchPhase::Start, from, None);
        step_and_save(&mut h, true);
        let mut values = vec![opacity(&h)];
        for i in 1..=6 {
            touch(
                &mut h,
                egui::TouchPhase::Move,
                from.lerp(to, i as f32 / 6.0),
                None,
            );
            step_and_save(&mut h, true);
            values.push(opacity(&h));
        }
        assert_eq!(saves(&h), saved, "{what}");
        touch(&mut h, egui::TouchPhase::End, to, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        values.dedup();
        assert!(values.len() >= 4, "{what}: {values:?}");
        assert!(values.is_sorted_by(|a, b| a > b), "{what}: {values:?}");
        assert_eq!(opacity(&h), 0.0, "{what}");
        assert_eq!(saves(&h), saved + 1, "{what}");

        // A tap on the track changes nothing, and a typed value sets a whole
        // percent.
        let middle = pos2(slider.center().x + 3.3, y);
        touch(&mut h, egui::TouchPhase::Start, middle, None);
        step_and_save(&mut h, true);
        touch(&mut h, egui::TouchPhase::End, middle, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(opacity(&h), 0.0, "{what}");
        type_value(&mut h, OPACITY, "42.4");
        step_and_save(&mut h, false);
        // The change saves after a short wait.
        let later = std::time::Instant::now() + std::time::Duration::from_secs(10);
        h.state_mut().save_tick(false, later);
        assert_eq!(opacity(&h), 0.42, "{what}");
        assert_eq!(saves(&h), saved + 2, "{what}");

        // One undo puts back the opacity from before the typed value, and the
        // next one puts back the opacity from before the drag.
        tap(&mut h, "Undo");
        assert_eq!(opacity(&h), 0.0, "{what}");
        tap(&mut h, "Undo");
        assert_eq!(opacity(&h), 1.0, "{what}");
        tap(&mut h, "Redo");
        assert_eq!(opacity(&h), 0.0, "{what}");
    }
}

/// The brush size of the brush that follows the zoom, in points, after a
/// touch on `path`, at each place of the path.
fn sizes_along(h: &mut Pad, path: &[Pos2]) -> Vec<f32> {
    let mut sizes = Vec::new();
    for (i, at) in path.iter().enumerate() {
        let phase = if i == 0 {
            egui::TouchPhase::Start
        } else {
            egui::TouchPhase::Move
        };
        touch(h, phase, *at, None);
        h.step();
        sizes.push(h.state().globe.brush.size_points);
    }
    touch(h, egui::TouchPhase::End, *path.last().unwrap(), None);
    h.run_steps(3);
    sizes
}

/// The distance on the track that moves the size of the Brush panel from
/// `from` to `to`, in points.
fn size_distance(h: &Pad, from: f32, to: f32) -> f32 {
    // The track has a log scale. It starts 4 points right of the control
    // of the slider, which starts at the end of the label and its pin, and
    // it ends 8 points from the value field. The handle stays TRACK_INSET
    // from each end.
    let globe = &h.state().globe;
    let world_km = h.state().doc.project.world.radius_km;
    let range = globe.brush.radius_km_range(globe.radius(), world_km);
    let span = (range.end() / range.start()).ln() as f32;
    let body = control(h, "Brush size").unwrap();
    let length = body.width() - 4.0 - 8.0 - 2.0 * TRACK_INSET;
    (to / from).ln() / span * length
}

#[test]
fn a_drag_on_the_size_moves_it_by_the_distance_of_the_drag() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    h.state_mut().globe.brush.size_points = 20.0;
    h.run_steps(2);
    let c = control(&h, "Brush size").unwrap().center();

    // A touch with no drag changes nothing.
    let sizes = sizes_along(&mut h, &[c]);
    assert_eq!(sizes, [20.0]);
    assert_eq!(h.state().globe.brush.size_points, 20.0);

    // A drag of 30 points moves the thumb by 30 points, from where it was.
    let to = c + vec2(30.0, 0.0);
    let path: Vec<_> = (0..=6).map(|i| c.lerp(to, i as f32 / 6.0)).collect();
    sizes_along(&mut h, &path);
    let size = h.state().globe.brush.size_points;
    let moved = size_distance(&h, 20.0, size);
    assert!((moved - 30.0).abs() < 1.0, "{size} {moved}");
}

#[test]
fn a_drag_far_from_the_track_moves_the_size_8_times_less() {
    // The change of a 24 point move, on the track or 200 points below it.
    let moved = |below: f32| {
        let mut h = pad(BOARDS[0]);
        tap(&mut h, "Brush settings");
        // Far from the default size, where the thumb stops.
        h.state_mut().globe.brush.size_points = 8.0;
        h.run_steps(2);
        let c = control(&h, "Brush size").unwrap().center();
        let start = c + vec2(10.0, 0.0);
        let down = start + vec2(0.0, below);
        let path = [
            c,
            start,
            down,
            down + vec2(12.0, 0.0),
            down + vec2(24.0, 0.0),
        ];
        let sizes = sizes_along(&mut h, &path);
        size_distance(&h, sizes[2], sizes[4])
    };
    let (near, far) = (moved(0.0), moved(200.0));
    assert!((near - 24.0).abs() < 1.0, "{near}");
    assert!((far - 3.0).abs() < 0.5, "{far}");
}

#[test]
fn a_drag_that_starts_down_on_the_thumb_moves_it_slower() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    h.run_steps(2);
    // A drag to the left puts the thumb at the left end of the track.
    let body = control(&h, "Brush size").unwrap();
    let c = body.center();
    sizes_along(&mut h, &[c, c - vec2(20.0, 0.0), body.left_center()]);
    let thumb = body.left_center() + vec2(4.0 + TRACK_INSET, 0.0);
    // The finger goes straight down from the thumb, then to the right.
    let down = thumb + vec2(0.0, 200.0);
    let path = [
        thumb,
        thumb + vec2(0.0, 10.0),
        down,
        down + vec2(12.0, 0.0),
        down + vec2(24.0, 0.0),
    ];
    let sizes = sizes_along(&mut h, &path);
    assert_eq!(sizes[0], sizes[2]);
    let moved = size_distance(&h, sizes[2], sizes[4]);
    assert!((moved - 3.0).abs() < 0.5, "{moved}");
}

#[test]
fn a_tap_on_the_size_value_opens_the_keypad_and_a_typed_size_sets_it() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    let km = |h: &Pad| {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let range = {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km_range(globe.radius(), world_km)
    };
    assert!(range.contains(&1000.0), "{range:?}");
    assert!(control(&h, "Brush size value 1").is_none());
    tap(&mut h, "Brush size value");
    assert!(control(&h, "Brush size value 1").is_some());
    for c in ["1", "0", "0", "0", "Done"] {
        tap(&mut h, &format!("Brush size value {c}"));
    }
    assert!(control(&h, "Brush size value 1").is_none());
    assert!((km(&h) - 1000.0).abs() < 0.01, "{}", km(&h));
}

/// Types `text` on a physical keyboard and presses `keys`.
fn keyboard(h: &mut Pad, text: &str, keys: &[egui::Key]) {
    h.event(egui::Event::Text(text.into()));
    for &key in keys {
        h.key_press(key);
    }
    h.run_steps(3);
}

#[test]
fn a_physical_keyboard_types_in_the_keypad() {
    use egui::Key::{Backspace, Enter, Escape};
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    let km = |h: &Pad| {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let name = "Brush size value";
    let key = format!("{name} 1");
    tap(&mut h, name);
    keyboard(&mut h, "10005", &[Backspace]);
    assert!(control(&h, &key).is_some());
    keyboard(&mut h, "", &[Enter]);
    assert!(control(&h, &key).is_none());
    assert!((km(&h) - 1000.0).abs() < 0.01, "{}", km(&h));

    // Escape closes the keypad with no change, and only the keypad.
    tap(&mut h, name);
    keyboard(&mut h, "7", &[]);
    keyboard(&mut h, "", &[Escape]);
    assert!(control(&h, &key).is_none());
    assert!((km(&h) - 1000.0).abs() < 0.01, "{}", km(&h));
    assert!(control(&h, name).is_some());
}

#[test]
fn a_tap_outside_the_keypad_closes_it_and_keeps_the_typed_value() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush ceiling");
    let name = "Brush ceiling level value";
    tap(&mut h, name);
    for c in ["1", "2", "0", "0"] {
        tap(&mut h, &format!("{name} {c}"));
    }
    // A tap on the keypad keeps it open, and a drag on the globe does too.
    assert!(control(&h, &format!("{name} 1")).is_some());
    let at = h.state().pad.rects.unwrap().screen.center() + vec2(250.0, 150.0);
    drag(&mut h, at, at + vec2(60.0, 0.0), None);
    assert!(control(&h, &format!("{name} 1")).is_some());
    // A tap on the globe closes it.
    let at = h.state().pad.rects.unwrap().screen.center() + vec2(250.0, 150.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    assert!(control(&h, &format!("{name} 1")).is_none());
    assert_eq!(h.state().globe.brush.ceiling_m, 1200.0);
}

#[test]
fn a_circle_size_step_is_one_undo_step() {
    use vale_app::ui::pad::rules::{CIRCLE_SIZES, SIZE};
    use vale_style::Symbolizer;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    let places = vector(&h, "Places");
    let radius = |h: &Pad| {
        rules(h, places)[0]
            .symbolizers
            .iter()
            .find_map(|s| match s {
                Symbolizer::Marker { radius, .. } => Some(radius.fallback),
                _ => None,
            })
    };
    let before = radius(&h).unwrap();
    open_rule(&mut h, "Places", "Default");
    save_frames(&mut h);
    let saved = saves(&h);

    scrolled_step(&mut h, SIZE, true);
    save_frames(&mut h);
    let after = radius(&h).unwrap();
    assert!(after > before, "{after}");
    assert!(2.0 * after <= CIRCLE_SIZES.1, "{after}");
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(radius(&h), Some(before));

    // The stepper goes down through 1, 2, and 5 to the smallest size.
    for _ in 0..20 {
        if 2.0 * radius(&h).unwrap() <= CIRCLE_SIZES.0 + 1e-9 {
            break;
        }
        scrolled_step(&mut h, SIZE, false);
    }
    let smallest = 2.0 * radius(&h).unwrap();
    assert!((smallest - CIRCLE_SIZES.0).abs() < 1e-9, "{smallest}");
    assert!(CIRCLE_SIZES.0 <= 0.1);
}

#[test]
#[ignore = "gpu"]
fn manual_the_number_controls_of_the_brush_panel() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Raise");
    tap(&mut h, "Brush floor");
    tap(&mut h, "Brush ceiling");
    screenshot::save(&mut h, "numbers-limits");
    // A drag that moves away from the track is slower.
    let from = control(&h, "Brush size").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for at in [vec2(20.0, 0.0), vec2(40.0, 0.0), vec2(60.0, 200.0)] {
        touch(&mut h, egui::TouchPhase::Move, from + at, None);
        h.step();
    }
    screenshot::save(&mut h, "numbers-drag");
    touch(
        &mut h,
        egui::TouchPhase::End,
        from + vec2(60.0, 200.0),
        None,
    );
    h.run_steps(3);
    tap(&mut h, "Brush size value");
    screenshot::save(&mut h, "numbers-keypad");
    tap(&mut h, "Brush size value");
    // The bubble of the card goes past the open Brush panel.
    let from = control(&h, STRIP_SIZE).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for at in [vec2(0.0, -20.0), vec2(0.0, -40.0)] {
        touch(&mut h, egui::TouchPhase::Move, from + at, None);
        h.step();
    }
    screenshot::save(&mut h, "numbers-card-drag");
    touch(&mut h, egui::TouchPhase::End, from + vec2(0.0, -40.0), None);
    h.run_steps(3);
}

#[test]
fn the_smallest_lake_slider_sets_the_size_of_the_smallest_lake() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_height(&mut h);
        open_effect(&mut h, raster::RIVERS, Page::Rivers);
        scroll_to_control(&mut h, raster::SMALLEST_LAKE);
        slide_to_end(&mut h, raster::SMALLEST_LAKE, true);
        assert_eq!(h.state().globe.preview.lake_km2, 1_000_000.0, "{size:?}");
        slide_to_end(&mut h, raster::SMALLEST_LAKE, false);
        assert_eq!(h.state().globe.preview.lake_km2, 100.0, "{size:?}");
    }
}

#[test]
fn the_river_sliders_set_a_thin_width_and_the_opacity() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_height(&mut h);
        open_effect(&mut h, raster::RIVERS, Page::Rivers);
        scroll_to_control(&mut h, raster::RIVER_OPACITY);
        slide_to_end(&mut h, raster::RIVER_WIDTH, false);
        assert_eq!(h.state().globe.preview.river_width, 0.05, "{size:?}");
        slide_to_end(&mut h, raster::RIVER_OPACITY, false);
        assert_eq!(h.state().globe.preview.river_opacity, 0.0, "{size:?}");
        slide_to_end(&mut h, raster::RIVER_OPACITY, true);
        assert_eq!(h.state().globe.preview.river_opacity, 1.0, "{size:?}");
        check_controls(&h, "the river sliders");
        screenshot::save(&mut h, &format!("pad-river-sliders-{}", size.0));
    }
}

#[test]
fn a_drag_along_a_slider_of_the_row_moves_its_value() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    // The flyout of the modes covers the row.
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    let before = h.state().globe.brush.strength_m;
    // A tap on the track does not move the value.
    let pos = pos2(flow.left() + 10.0, flow.bottom() - 10.0);
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.strength_m, before);
    drag(&mut h, pos, pos - vec2(40.0, 0.0), None);
    assert!(h.state().globe.brush.strength_m < before);
}

#[test]
fn each_slider_of_the_brush_panel_has_a_pin_in_the_order_of_the_strip() {
    use vale_app::strip::{self, Slider};
    use vale_app::ui::pad::{SCULPT_MODES, TERRAIN_MODES, slider_name, strip_name};
    // The panel shows all rows of each mode with no scroll.
    let mut h = pad((1366.0, 1100.0));
    tap(&mut h, "Brush settings");
    let modes = SCULPT_MODES.iter().chain(&TERRAIN_MODES).map(|m| m.2);
    for mode in modes {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(3);
        let all = strip::sliders(mode, true);
        let mut pins: Vec<(f32, Slider)> = all
            .iter()
            .map(|&s| {
                let name = format!("{} pin", slider_name(s));
                let rect = control(&h, &name).unwrap_or_else(|| panic!("{mode:?}: {name}"));
                (rect.top(), s)
            })
            .collect();
        pins.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order: Vec<Slider> = pins.into_iter().map(|p| p.1).collect();
        assert_eq!(order, all, "{mode:?}");
        // The strip shows the pinned sliders, in the same order.
        let strip = h.state().tools.pins.strip(mode, true);
        let mut shown: Vec<(f32, Slider)> = strip
            .iter()
            .map(|&s| {
                let name = strip_name(mode, s);
                let rect = control(&h, &name).unwrap_or_else(|| panic!("{mode:?}: {name}"));
                (rect.top(), s)
            })
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(shown.into_iter().map(|p| p.1).collect::<Vec<_>>(), strip);
    }
}

#[test]
fn reset_pins_shows_while_the_pins_change_and_gives_the_default_pins() {
    use vale_app::ui::pad::RESET_PINS;
    let mut h = pad((1366.0, 1024.0));
    tap(&mut h, "Brush settings");
    assert!(control(&h, RESET_PINS).is_none());
    tap(&mut h, "Brush hardness pin");
    assert!(control(&h, "Strip hardness").is_some());
    let reset = control(&h, RESET_PINS).unwrap();
    // The button is in the header of the Brush panel.
    assert!(reset.bottom() <= control(&h, "Brush size pin").unwrap().top());
    screenshot::save(&mut h, "reset-pins");
    tap(&mut h, RESET_PINS);
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    assert!(control(&h, "Strip hardness").is_none());
    assert!(control(&h, RESET_PINS).is_none());
    // The other modes keep their pins.
    tap(&mut h, "Brush flow pin");
    choose_mode(&mut h, "Lower");
    assert!(control(&h, RESET_PINS).is_none());
    choose_mode(&mut h, "Raise");
    assert!(control(&h, RESET_PINS).is_some());
}

#[test]
fn a_drag_of_the_thumb_of_a_segmented_control_chooses_the_segment_below_it() {
    use vale_app::ui::pad::height_range::MODES;
    let mut h = painted_pad(BOARDS[0]);
    open_range(&mut h);
    assert_eq!(toggled(&h, MODES[0]), Some(true));
    let from = control(&h, MODES[0]).unwrap().center();
    let to = control(&h, MODES[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    // The choice changes only at the end of the drag.
    assert_eq!(toggled(&h, MODES[0]), Some(true));
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert_eq!(toggled(&h, MODES[1]), Some(true));
}

#[test]
fn the_terrain_cell_has_the_land_mode_and_its_settings() {
    use vale_app::ui::pad::LAND_SHELF_NOISE;
    use vale_app::ui::pad::icons::Icon;
    let land = (panels::LAND, Icon::Continent, Mode::Land);
    assert!(ModeGroup::Terrain.modes().contains(&land));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(row_of(&h, "Brush roughness").is_none());
    choose_mode(&mut h, panels::LAND);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Land)
    );
    assert_eq!(s.pad.brush_faces[1], Some((panels::LAND, Icon::Continent)));
    for row in [
        "Brush size",
        "Brush roughness",
        LAND_SHELF_NOISE,
        "Brush seed",
    ] {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in ["Brush hardness", "Brush flow", "Brush strength"] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    assert_eq!(h.state().globe.brush.land_roughness, 0.0);
    slide_to_end(&mut h, "Brush roughness", true);
    assert_eq!(h.state().globe.brush.land_roughness, 1.0);
    slide_to_end(&mut h, LAND_SHELF_NOISE, true);
    assert_eq!(h.state().globe.brush.land_shelf_noise, 1.0);
    slide_to_end(&mut h, LAND_SHELF_NOISE, false);
    assert_eq!(h.state().globe.brush.land_shelf_noise, 0.0);
    // Add and Subtract are in the area cell of the tool column.
    assert!(control(&h, vale_app::ui::pad::AREA_PAINT).is_some());
    check_controls(&h, "the Land mode");
    screenshot::save(&mut h, "pad-land");
}

#[test]
fn the_levels_mode_has_its_graph_its_presets_and_its_sliders() {
    use vale_app::strip::Slider;
    use vale_app::ui::pad::icons::Icon;
    use vale_app::ui::pad::{LEVELS_FEATHER, LEVELS_LOCK, LEVELS_LOWEST, slider_label};
    use vale_app::ui::taper::{LEVELS_GRAPH, LevelsAxes, plot};
    use vale_terrain::{LevelsPreset, LevelsSettings};
    let levels = (panels::LEVELS, Icon::Levels, Mode::Levels);
    assert!(ModeGroup::Terrain.modes().contains(&levels));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, panels::LEVELS);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Levels)
    );
    assert_eq!(s.pad.brush_faces[1], Some(("Levels", Icon::Levels)));
    for row in [
        "Brush size",
        "Brush strength",
        LEVELS_LOWEST,
        LEVELS_FEATHER,
    ] {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush seed",
        "Brush erosion",
        ISLAND_FIDELITY,
        MOUNTAINS_PLATEAU,
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    assert_eq!(slider_label(Mode::Levels, Slider::Strength), "Highest");
    // Add and Subtract are in the area cell of the tool column.
    assert!(control(&h, vale_app::ui::pad::AREA_PAINT).is_some());
    let brush = |h: &Pad| h.state().globe.brush;
    assert_eq!(brush(&h).levels, LevelsSettings::default());

    scroll_brush_to(&mut h, LEVELS_GRAPH);
    tap(&mut h, "Compress");
    assert!(brush(&h).has_levels_preset(LevelsPreset::Compress));
    check_controls(&h, "the Levels mode");
    screenshot::save(&mut h, "pad-levels");

    // A drag moves a point, but not below the point before it.
    let at = |h: &Pad, point: [f64; 2]| {
        let change = brush(h).levels_sketch();
        let axes = LevelsAxes::new(plot(control(h, LEVELS_GRAPH).unwrap()), &change);
        axes.frames(&change).0.place(point)
    };
    let points = |h: &Pad| brush(h).levels.curve.points().to_vec();
    let (from, to) = (at(&h, points(&h)[2]), at(&h, [0.5, 0.05]));
    drag(&mut h, from, to, None);
    let moved = points(&h);
    assert!((moved[2][0] - 0.5).abs() < 0.06, "{moved:?}");
    assert_eq!(moved[2][1], moved[1][1]);
    assert!(!brush(&h).has_levels_preset(LevelsPreset::Compress));
    // A drag off the graph removes a point, and a tap on the curve adds one.
    let from = at(&h, points(&h)[2]);
    let to = Pos2::new(control(&h, LEVELS_GRAPH).unwrap().left() - 40.0, from.y);
    drag(&mut h, from, to, None);
    assert_eq!(points(&h).len(), 3);
    let x = (points(&h)[1][0] + points(&h)[2][0]) / 2.0;
    let on = at(&h, [x, brush(&h).levels.curve.at(x)]);
    finger_tap_at(&mut h, on);
    assert_eq!(points(&h).len(), 4);

    slide_to_end(&mut h, "Brush strength", true);
    slide_to_end(&mut h, LEVELS_LOWEST, false);
    slide_to_end(&mut h, LEVELS_FEATHER, true);
    scroll_brush_to(&mut h, LEVELS_LOCK);
    tap(&mut h, LEVELS_LOCK);
    let b = brush(&h);
    let ends = (b.levels_low(None).unwrap(), b.levels_high(None).unwrap());
    assert_eq!(ends, b.levels_limits().into_inner());
    assert_eq!((b.levels.feather_km, b.levels.lock_sea), (500.0, false));
    // The reset keeps the feather and the lock.
    scroll_brush_to(&mut h, panels::LEVELS_RESET);
    tap(&mut h, panels::LEVELS_RESET);
    let reset = LevelsSettings {
        feather_km: 500.0,
        lock_sea: false,
        ..LevelsSettings::default()
    };
    assert_eq!(brush(&h).levels, reset);
}

#[test]
#[ignore = "gpu"]
fn the_graph_of_a_held_levels_area_has_the_heights_of_its_ground() {
    use vale_app::ui::taper::{LEVELS_GRAPH, LevelsAxes, plot};
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    // Hills from the sea floor to high land.
    let map = &mut h.state_mut().globe.map;
    let (n, e) = (map.face_size(), map.elevation());
    for face in 0..vale_terrain::FACES {
        for y in 0..n {
            for x in 0..n {
                let p = map.texel_dir(face, x, y);
                let hills = (23.0 * p[0]).sin() + (31.0 * p[1]).sin() + (27.0 * p[2]).sin();
                map.set(face, x, y, e.level(300.0 + 1100.0 * hills));
            }
        }
    }
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, panels::LEVELS);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 0.0), Some(0.5));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while h.state().globe.levels_ground().is_none() || h.state().globe.held_updating() {
        assert!(std::time::Instant::now() < end, "no area");
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    h.run_steps(5);
    assert_eq!(h.state().globe.holding(), Some(Mode::Levels));
    let ground = h.state().globe.levels_ground().unwrap();
    assert!(ground.range[0] < 0.0 && ground.range[1] > 2000.0);
    scroll_brush_to(&mut h, LEVELS_GRAPH);
    tap(&mut h, "Compress");
    // The sea curve has its own points, and the land keeps its curve.
    let land = h.state().globe.brush.levels.curve;
    let at = |h: &Pad, point: [f64; 2]| {
        let change = h.state().globe.brush.levels_change(&ground);
        assert!(change.split);
        let plot = plot(control(h, LEVELS_GRAPH).unwrap());
        LevelsAxes::new(plot, &change)
            .frames(&change)
            .1
            .unwrap()
            .place(point)
    };
    let on = at(&h, [0.6, 0.6]);
    finger_tap_at(&mut h, on);
    let to = at(&h, [0.5, 0.9]);
    drag(&mut h, on, to, None);
    let levels = h.state().globe.brush.levels;
    assert_eq!(levels.curve, land);
    assert_eq!(levels.sea_curve.points().len(), 2);
    assert!(levels.sea_curve.points()[1][1] > 0.7);
    h.run_steps(30);
    screenshot::save(&mut h, "pad-levels-area");
}

/// A drag of a finger from `from` along `moves`, one frame for each move.
fn finger_drag(h: &mut Pad, from: Pos2, moves: &[egui::Vec2]) {
    touch(h, egui::TouchPhase::Start, from, None);
    h.step();
    let mut at = from;
    for &step in moves {
        at += step;
        touch(h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    touch(h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
}

#[test]
fn a_drag_away_from_the_track_moves_the_handle_less() {
    use vale_app::ui::pad::height_fit::SEA;
    let (mut h, _) = fit_pad(BOARDS[0]);
    let start = fit_input(&h).sea;
    let from = control(&h, SEA).unwrap().center();
    finger_drag(&mut h, from, &[vec2(40.0, 0.0), vec2(40.0, 0.0)]);
    let plain = fit_input(&h).sea - start;
    h.state_mut().set_fit_sea(start);
    h.run_steps(2);
    // Far below the track, the drag is fine.
    let steps = [
        vec2(0.0, 100.0),
        vec2(0.0, 100.0),
        vec2(40.0, 0.0),
        vec2(40.0, 0.0),
    ];
    finger_drag(&mut h, from, &steps);
    let fine = fit_input(&h).sea - start;
    assert!(fine > 0 && fine * 4 < plain, "{fine} {plain}");
}

#[test]
fn a_slider_puts_its_track_below_the_label_when_both_do_not_fit() {
    use vale_app::strip;
    use vale_app::text_size::TextSize;
    use vale_app::ui::pad::number::MIN_TRACK;
    use vale_app::ui::pad::{TERRAIN_MODES, slider_name};
    let mode = TERRAIN_MODES.iter().find(|m| m.0 == "Trench").unwrap().2;
    for (size, stacked) in [(TextSize::Large, false), (TextSize::Accessibility5, true)] {
        let mut h = phone_pad();
        h.state_mut()
            .globe
            .map
            .set(0, 0, 0, Elevation::default().level(100.0));
        h.state_mut().text_size = size;
        h.state_mut().globe.brush.mode = mode;
        h.state_mut().pad.open(Panel::Brush);
        h.run_steps(3);
        sheet_up(&mut h);
        let mut seen = 0;
        for s in strip::sliders(mode, true) {
            let name = slider_name(s);
            let (Some(body), Some(pin)) = (control(&h, name), control(&h, &format!("{name} pin")))
            else {
                continue;
            };
            seen += 1;
            assert!(!body.intersect(pin).is_positive(), "{size:?}: {name}");
            assert!(body.width() >= MIN_TRACK, "{size:?}: {name} {body:?}");
            assert_eq!(pin.bottom() <= body.top(), stacked, "{size:?}: {name}");
        }
        assert!(seen >= 2, "{size:?}");
        check_controls(&h, &format!("{size:?} Trench"));
    }
}
