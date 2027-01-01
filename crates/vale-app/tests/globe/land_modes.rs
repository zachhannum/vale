//! The land modes of the brush and their settings.

use crate::*;

#[test]
#[ignore = "gpu"]
fn a_press_on_the_globe_picks_the_flatten_level() {
    use vale_terrain::Mode;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let base = h.state().globe.map.base();
    let c = mouse_stroke(&mut h);
    settle(&mut h);

    // A mouse press picks the level, and it does not paint.
    h.state_mut().globe.brush.mode = Mode::Flatten;
    h.state_mut().globe.pick_level = true;
    settle_canvas(&mut h);
    let under = place(&h, c);
    let raised = h.state().globe.map.sample(under);
    assert!(raised > base);
    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    button(&mut h, egui::PointerButton::Primary, c, false);
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.brush.flatten_level, Some(raised));
    assert!(!globe.pick_level && !globe.busy());
    assert_eq!(globe.stats.last().unwrap().id, 1);
    assert_eq!(globe.map.sample(under), raised);

    // A pen picks the level of the ground beside the stroke.
    let beside = c + Vec2::new(0.0, 90.0);
    h.state_mut().globe.pick_level = true;
    first_touch(&mut h, egui::TouchPhase::Start, beside, Some(0.3));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, beside, Some(0.3));
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.brush.flatten_level, Some(base));
    assert!(!globe.pick_level);
    assert_eq!(globe.stats.last().unwrap().id, 1);

    // The next stroke moves the ground to that level.
    mouse_stroke(&mut h);
    settle(&mut h);
    let flat = h.state().globe.map.sample(under);
    assert!(flat < raised && flat >= base, "{flat}");
    assert_eq!(h.state().globe.stats.last().unwrap().id, 2);
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame.save("../../target/app/test-brush-panel.png").unwrap();
}

#[test]
fn the_brush_panel_has_the_rate_of_flatten_and_the_opacity_and_value_of_paint() {
    // Other panels also have a Rate or an Opacity, so the test counts them.
    let count = |h: &Harness<'static, AppState>, label: &str| h.query_all_by_label(label).count();
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let label = |h: &Harness<'static, AppState>| {
        let names = ["Rate", "Opacity", "Strength", "Value"];
        names.map(|name| count(h, name))
    };
    let [rate, opacity, strength, value] = label(&h);
    assert!(strength > 0);
    h.get_by_label("Flatten").click();
    h.run_steps(2);
    let [flat_rate, flat_opacity, flat_strength, flat_value] = label(&h);
    assert!(flat_rate > rate && flat_strength < strength);
    assert_eq!((flat_opacity, flat_value), (opacity, value));
    assert!(h.query_by_label("Flatten level").is_some());

    h.get_by_label("Paint").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, vale_terrain::Mode::Paint);
    // The Opacity slider and the Value slider take the place of the Rate
    // slider, and the paint mode has no level at the stroke start.
    let [paint_rate, paint_opacity, paint_strength, paint_value] = label(&h);
    assert_eq!(paint_rate, rate);
    assert_eq!(paint_opacity, flat_opacity + flat_rate - rate);
    assert_eq!(paint_strength, flat_strength);
    assert!(paint_value > value);
    assert!(h.query_by_label("Flatten level").is_none());
    assert!(h.query_by_label("Pick from globe").is_none());
    assert!(h.query_by_label("Level at stroke start").is_none());
}

#[test]
fn the_brush_panel_has_the_ridge_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Ridge").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Ridge);
}

#[test]
fn the_brush_panel_has_the_deposit_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Deposit").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Deposit);
}

#[test]
fn the_brush_panel_has_the_terrace_mode_with_a_step() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_by_label("Step").is_none());
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Terrace").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Terrace);
    assert!(h.query_all_by_label("Step").next().is_some());
    assert!(h.query_all_by_label("Strength").next().is_none());
}

#[test]
fn the_brush_panel_has_the_shape_mode_with_a_shape() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // The mode button has the name of the mode, and so does the slider.
    assert_eq!(h.query_all_by_label("Shape").count(), 1);
    h.get_by_label("Shape").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Shape);
    assert!(h.query_all_by_label("Shape").count() >= 2);
    assert!(h.query_all_by_label("Strength").next().is_none());
}

#[test]
#[ignore = "gpu"]
fn deposit_raises_low_ground_to_the_fill_level_and_leaves_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Deposit;
    globe.brush.size_points = 80.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "deposit-before");

    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = || (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(face, x, y)| map.get(face, x as i64, y as i64))
            .collect()
    };
    let before = levels(map);
    let channels = channel_map(&CoarseHeights::new(map), 6371.0);
    assert!(channels.fills() == h.state().globe.channels().unwrap().fills());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "deposit-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    let mut raised = 0;
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        assert!(new >= old, "{new} under {old}");
        if old < sea {
            assert_eq!(new, old, "the sea floor");
        }
        if new == old {
            continue;
        }
        raised += 1;
        // The GPU stamp can differ from the CPU stamp by 1 level.
        let fill = channels.fill_level(face, at(x), at(y));
        assert!(f64::from(new) <= fill + 1.0, "{new} over {fill}");
    }
    assert!(raised > 100, "{raised}");
}

#[test]
fn the_brush_panel_has_the_weather_mode_and_its_angle_slider() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    assert!(h.query_all_by_label("Angle").next().is_none());
    h.get_by_label("Weather").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Weather);
    assert!(h.query_all_by_label("Angle").next().is_some());
    assert_eq!(h.state().globe.brush.talus_deg, 0.5);
}

#[test]
fn the_brush_panel_has_the_warp_mode_and_its_two_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Scale").next().is_none());
    h.get_by_label("Warp").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Warp);
    assert_eq!((brush.warp_km, brush.scale_km), (50.0, 200.0));
    assert!(h.query_all_by_label("Strength").next().is_some());
    assert!(h.query_all_by_label("Scale").next().is_some());
    assert!(h.query_all_by_label("Seed").next().is_some());
}

#[test]
fn the_brush_panel_has_the_push_mode_with_no_strength() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Push").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
    assert!(h.query_all_by_label("Strength").next().is_none());
    assert!(h.query_all_by_label("Flow").next().is_some());
    assert!(h.query_all_by_label("Floor").next().is_some());
}

#[test]
fn the_brush_panel_has_the_noise_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Ridged").next().is_none());
    let count = |h: &Harness<'static, AppState>, label| h.query_all_by_label(label).count();
    let before = [count(&h, "Raise"), count(&h, "Lower")];
    h.get_by_label("Noise").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Noise);
    for label in ["Scale", "Grain", "Relief", "Seed"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    // The Raise and Lower sliders take the place of the Strength slider.
    assert!(h.query_all_by_label("Strength").next().is_none());
    let after = [count(&h, "Raise"), count(&h, "Lower")];
    assert!(after[0] > before[0] && after[1] > before[1]);
    assert!(!h.state().globe.brush.noise_ridged);
    // The Invert switch shows with the ridged noise only.
    assert!(h.query_all_by_label("Invert").next().is_none());
    h.get_by_label("Ridged").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.noise_ridged);
    h.get_by_label("Invert").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.noise_inverted);
}

#[test]
fn the_brush_panel_has_the_floor_and_the_ceiling() {
    use egui::accesskit::Role;
    for mode in ["Raise", "Erode", "Warp", "Push"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        // The elevations that take no input.
        let off = |h: &Harness<'static, AppState>| {
            let values = h.query_all_by_role(Role::SpinButton);
            values.filter(|v| v.accesskit_node().is_disabled()).count()
        };
        // Both limits are off at the start.
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && !brush.ceiling_on, "{mode}");
        assert_eq!((brush.floor_m, brush.ceiling_m), (0.0, 1000.0), "{mode}");
        assert_eq!(brush.limits(), Limits::default(), "{mode}");
        assert_eq!(off(&h), 2, "{mode}");

        h.get_by_role_and_label(Role::CheckBox, "Floor").click();
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && !brush.ceiling_on, "{mode}");
        assert_eq!(off(&h), 1, "{mode}");
        h.get_by_role_and_label(Role::CheckBox, "Ceiling").click();
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && brush.ceiling_on, "{mode}");
        assert_eq!(off(&h), 0, "{mode}");
        let (floor, ceiling) = (
            Elevation::default().level(0.0),
            Elevation::default().level(1000.0),
        );
        assert_eq!(brush.limits(), Limits { floor, ceiling }, "{mode}");

        // A drag on the elevation of the ceiling changes it.
        let pos = {
            let values = h.query_all_by_role(Role::SpinButton);
            let mut value = values.filter(|v| v.accesskit_node().numeric_value() == Some(1000.0));
            value.next_back().unwrap().rect().center()
        };
        button(&mut h, egui::PointerButton::Primary, pos, true);
        h.step();
        for i in 1..=5 {
            let moved = pos + Vec2::new(8.0 * i as f32, 0.0);
            h.event(egui::Event::PointerMoved(moved));
            h.step();
        }
        let to = pos + Vec2::new(40.0, 0.0);
        button(&mut h, egui::PointerButton::Primary, to, false);
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.ceiling_m > 1000.0, "{mode}: {}", brush.ceiling_m);
        assert_eq!(brush.floor_m, 0.0, "{mode}");
    }
}

#[test]
fn the_plus_button_of_the_ceiling_raises_it_by_one_step() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Raise").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Ceiling")
        .click();
    h.run_steps(2);
    let (min, max) = h.state().globe.brush.value_range;
    let step = 10f64.powf(((max - min) / 100.0).log10().floor());
    let before = h.state().globe.brush.ceiling_m;
    h.get_by_label("Increase Ceiling").click();
    h.run_steps(2);
    let after = h.state().globe.brush.ceiling_m;
    assert!(
        (after - (before + step)).abs() < 1e-9,
        "{before} {after} {step}"
    );
    h.get_by_label("Decrease Ceiling").click();
    h.run_steps(2);
    assert!((h.state().globe.brush.ceiling_m - before).abs() < 1e-9);
}

/// The level of each texel of the heightmap.
fn map_levels(map: &vale_terrain::Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn weather_lowers_a_steep_hill_and_one_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    // A texel of this world is 614 m wide, so the limit of 10 degrees is
    // 108 m for each texel.
    h.state_mut().doc.set_radius_km(100.0);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Weather;
    globe.brush.talus_deg = 10.0;
    globe.brush.size_points = 40.0;
    // A cone of 3,000 m with a side of 375 m for each texel.
    let top = lonlat_to_dir(0.0, 0.0);
    let n = globe.map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let part = 1.0 - angle(globe.map.texel_dir(face, x, y), top) / 0.05;
                if part > 0.0 {
                    globe
                        .map
                        .set(face, x, y, Elevation::default().level(3000.0 * part));
                }
            }
        }
    }
    h.run_steps(2);
    let before = map_levels(&h.state().globe.map);
    let peak = h.state().globe.map.sample(top);
    let sum = |levels: &[u16]| levels.iter().map(|&l| i64::from(l)).sum::<i64>();

    mouse_stroke(&mut h);
    settle(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.world_km, 100.0);
    let after = map_levels(&globe.map);
    let lowered = globe.map.sample(top);
    assert!(lowered + 200 < peak, "{lowered} from {peak}");
    let (down, up) = before
        .iter()
        .zip(&after)
        .fold((0, 0), |(down, up), (b, a)| {
            (down + usize::from(a < b), up + usize::from(a > b))
        });
    assert!(down > 50 && up > 50, "{down} down, {up} up");
    // The ground moves, and its amount stays.
    assert_eq!(sum(&after), sum(&before));
    assert_eq!(globe.stats.last().unwrap().id, 1);
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame
        .save("../../target/app/test-weather-panel.png")
        .unwrap();

    assert!(h.state_mut().globe.undo());
    assert!(map_levels(&h.state().globe.map) == before);
    assert!(!h.state().globe.can_undo());
}

/// A harness with a ridge from a raise stroke, in the warp mode.
fn warp_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    h.state_mut().globe.brush.mode = Mode::Raise;
    uplift_stroke(&mut h);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Warp;
    state.globe.brush.warp_km = 300.0;
    state.globe.brush.scale_km = 300.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn a_warp_adds_no_height_and_follows_the_seed() {
    let _gpu = one_gpu_test();
    let mut h = warp_harness(7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    let (lo, hi) = (before.iter().min(), before.iter().max());
    assert!(first.iter().min() >= lo && first.iter().max() <= hi);
    drop(h);
    let mut h = warp_harness(8);
    let other = uplift_stroke(&mut h);
    assert!(first != before && other != before && other != first);
}

#[test]
fn the_brush_panel_has_the_levels_mode_and_its_settings() {
    use vale_app::ui::taper::LEVELS_GRAPH;
    use vale_terrain::{LevelsPreset, LevelsSettings};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Feather").next().is_none());
    h.get_by_label("Levels").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Levels);
    for name in [
        "Radius",
        "Highest",
        "Lowest",
        "Curve",
        "Lock sea level",
        "Feather",
        "Add",
        "Subtract",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The pressure sets the radius of the band, so the mode has no flow.
    for name in [
        "Hardness",
        "Flow",
        "Strength",
        "Seed",
        "Erosion",
        "Deposition",
        "Apply",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    set_slider(&mut h, "Feather", 120.0);
    assert_eq!(h.state().globe.brush.levels.feather_km, 120.0);
    set_slider(&mut h, "Highest", -2500.0);
    set_slider(&mut h, "Lowest", -3000.0);
    let brush = |h: &Harness<'static, AppState>| h.state().globe.brush;
    assert_eq!(brush(&h).levels_high(None), Some(-2500.0));
    assert_eq!(brush(&h).levels_low(None), Some(-3000.0));
    // The menu of the curve has the graph, the presets, and the reset.
    h.get_by_label("Curve").click();
    h.run_steps(2);
    assert!(h.query_by_label(LEVELS_GRAPH).is_some());
    h.get_by_label("Expand").click();
    h.run_steps(2);
    assert!(brush(&h).has_levels_preset(LevelsPreset::Expand));
    h.get_by_label("Reset curve").click();
    h.run_steps(2);
    assert_eq!(
        brush(&h).levels,
        LevelsSettings {
            feather_km: 120.0,
            ..LevelsSettings::default()
        }
    );
}

#[test]
fn the_brush_panel_has_the_land_mode_and_its_settings() {
    use vale_app::ui::panels::{LAND, ROUGHNESS, SHELF_NOISE};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label(ROUGHNESS).next().is_none());
    h.get_by_label(LAND).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Land);
    for name in ["Radius", "Seed", "Add", "Subtract", "Floor", "Ceiling"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Flow", "Strength", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    assert_eq!(h.state().globe.brush.land_roughness, 0.0);
    set_slider(&mut h, ROUGHNESS, 40.0);
    let roughness = h.state().globe.brush.land_roughness;
    assert!((roughness - 0.4).abs() < 1e-6, "{roughness}");
    set_slider(&mut h, SHELF_NOISE, 80.0);
    let noise = h.state().globe.brush.land_shelf_noise;
    assert!((noise - 0.8).abs() < 1e-6, "{noise}");
}

#[test]
fn the_brush_panel_has_the_tilt_mode_and_its_settings() {
    use vale_app::ui::panels::{TILT, TILT_DIRECTION};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label(TILT_DIRECTION).next().is_none());
    h.get_by_label(TILT).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Tilt);
    for name in [
        "Radius",
        "Height",
        "Angle",
        TILT_DIRECTION,
        "Erosion",
        "Seed",
        "Add",
        "Subtract",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Flow", "Strength", "Wind", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    set_slider(&mut h, "Angle", 0.5);
    set_slider(&mut h, TILT_DIRECTION, 45.0);
    set_slider(&mut h, "Height", 300.0);
    let brush = h.state().globe.brush;
    assert_eq!((brush.tilt_angle, brush.tilt_direction), (0.5, 45.0));
    assert!((brush.tilt_height_m - 300.0).abs() < 1.0);
}

/// Writes an image of a ridge after warp strokes, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_warp() {
    let _gpu = one_gpu_test();
    let mut h = warp_harness(7);
    save(&canvas_image(&mut h), "warp-before");
    for _ in 0..3 {
        uplift_stroke(&mut h);
    }
    save(&canvas_image(&mut h), "warp-after");
}

#[test]
fn the_brush_panel_has_the_island_mode_and_its_settings() {
    use vale_app::ui::panels::{ISLAND, ISLAND_FIDELITY};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for name in [ISLAND_FIDELITY, "Subtract", "Erosion"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label(ISLAND).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Island);
    assert!(!brush.size_is_fixed() && !brush.area_subtract());
    assert_eq!(
        (brush.island_height_m, brush.island_follow),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLAND_FOLLOW)
    );
    for name in [
        "Radius",
        "Height",
        "Add",
        "Subtract",
        ISLAND_FIDELITY,
        "Erosion",
        "Branching",
        "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Flow", "Strength", "Sea", "Wind"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    set_slider(&mut h, "Height", 4500.0);
    set_slider(&mut h, ISLAND_FIDELITY, 70.0);
    set_slider(&mut h, "Seed", 42.0);
    h.get_by_label("Subtract").click();
    h.run_steps(2);
    let s = h.state();
    assert!((s.globe.brush.island_height_m - 4500.0).abs() < 1.0);
    assert!((s.globe.brush.island_follow - 0.7).abs() < 1e-9);
    assert!(s.globe.brush.area_subtract());
    assert_eq!(s.doc.project.world.seed, 42);
}
