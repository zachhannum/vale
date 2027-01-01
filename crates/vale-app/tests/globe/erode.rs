//! The erode and the uplift modes.

use crate::*;

#[test]
fn the_brush_panel_has_the_erode_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Erode").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Erode);
}

/// A harness with the island in the middle of a far view, and the erode
/// brush.
fn erode_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    globe.brush.size_points = 80.0;
    // The sediment raises cells, and most erode tests look for drops only.
    globe.brush.deposition = 0.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn a_held_erode_brush_repeats_the_step() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    let before = all_levels(&h);
    let pos = h.state().globe.rect.center() + Vec2::new(60.0, 20.0);

    hold(&mut h, pos, 5);
    let short = lowered(&before, &all_levels(&h));
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);

    hold(&mut h, pos, 20);
    let long = lowered(&before, &all_levels(&h));
    assert!(short > 0, "{short}");
    assert!(long > 2 * short, "{long} after {short}");
}

#[test]
#[ignore = "gpu"]
fn erode_in_a_far_view_lowers_the_land_and_the_sea_floor() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    save(&canvas_image(&mut h), "erode-before");
    let before = all_levels(&h);
    // A far view has no window, so the cells are the cells of the global map.
    assert!(h.state().globe.window().is_none());

    // The stroke goes from the land to the sea.
    let c = h.state().globe.rect.center();
    let reach = 0.88 * h.state().globe.radius() as f32;
    let (from, to) = (c, c + Vec2::new(reach, 0.0));
    assert!(h.state().globe.map.sample(place(&h, to)) < Elevation::default().level(0.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=40 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 40.0)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(&mut h);
    save(&canvas_image(&mut h), "erode-after");

    let after = all_levels(&h);
    let sea = Elevation::default().level(0.0);
    let map = &h.state().globe.map;
    let n = map.face_size();
    let radius = h.state().globe.brush.radius(h.state().globe.radius());
    let (a, b) = (place(&h, from), place(&h, to));
    let (mut cut, mut deep, mut drowned, mut sea_floor) = (0, 0, 0, 0);
    for (i, (&old, &new)) in before.iter().zip(&after).enumerate() {
        assert!(new <= old, "{new} over {old}");
        drowned += usize::from(old >= sea && new < sea);
        sea_floor += usize::from(old < sea && new < old);
        if new == old {
            continue;
        }
        // The texel is under the brush at one place of the stroke, or one
        // cell and a half from it.
        let d = map.texel_dir(i / (n * n), i % n, i / n % n);
        let near = (0..=40).any(|k| {
            let at = vale_app::globe::brush::slerp(a, b, f64::from(k) / 40.0);
            angle(d, at) < radius + 0.02
        });
        assert!(near, "far from the stroke");
        cut += 1;
        deep += usize::from(new + 100 < old);
    }
    assert!(cut > 5000, "{cut}");
    assert!(deep > 2000, "{deep}");
    // The coast moves, and the sea floor goes down.
    assert!(drowned > 20 && sea_floor > 1000, "{drowned} {sea_floor}");
    // Some land is left.
    let land = |levels: &[u16]| levels.iter().filter(|&&level| level > sea + 200).count();
    assert!(land(&after) * 10 > land(&before) * 9);
}

/// Paints an erode stroke from the land of the island to the sea.
fn erode_to_the_sea(h: &mut Harness<'static, AppState>) {
    let c = h.state().globe.rect.center();
    let reach = 0.88 * h.state().globe.radius() as f32;
    let (from, to) = (c, c + Vec2::new(reach, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=40 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 40.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
}

#[test]
#[ignore = "gpu"]
fn an_erode_stroke_with_a_floor_keeps_the_land_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    let before = all_levels(&h);
    let sea = Elevation::default().level(0.0);

    // Without the floor, the stroke moves land below the sea and lowers
    // the sea floor.
    erode_to_the_sea(&mut h);
    let free = all_levels(&h);
    let pairs = || before.iter().zip(&free);
    let drowned = pairs().filter(|&(&old, &new)| old > sea && new < sea);
    let sea_floor = pairs().filter(|&(&old, &new)| old <= sea && new < old);
    let (drowned, sea_floor) = (drowned.count(), sea_floor.count());
    assert!(drowned > 20 && sea_floor > 1000, "{drowned} {sea_floor}");
    undo_stroke(&mut h, &before);

    let brush = &mut h.state_mut().globe.brush;
    (brush.floor_on, brush.floor_m) = (true, 0.0);
    assert_eq!(brush.limits().floor, sea);
    erode_to_the_sea(&mut h);
    let after = all_levels(&h);
    let (mut cut, mut at_floor) = (0, 0);
    for (&old, &new) in before.iter().zip(&after) {
        assert!(new <= old, "{new} over {old}");
        // Land stays at the floor or above it, and the sea floor stays.
        assert!(new >= old.min(sea), "{new} from {old}");
        cut += usize::from(new < old);
        at_floor += usize::from(old > sea && new == sea);
    }
    assert!(cut > 5000, "{cut}");
    assert!(at_floor > 20, "{at_floor}");
}

#[test]
#[ignore = "gpu"]
fn erode_in_a_near_view_works_on_the_cells_of_the_window() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    globe.brush.deposition = 0.0;
    h.run_steps(2);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    // A cell of the global map is this number of texels wide.
    let cell = N / CoarseHeights::size_for(N);
    assert_eq!(cell, 4);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<i64> {
        texels()
            .map(|(x, y)| i64::from(map.get(0, x as i64, y as i64)))
            .collect()
    };
    let before = levels(&h.state().globe.map);
    let c = h.state().globe.rect.center();
    hold(&mut h, c, 20);
    let after = levels(&h.state().globe.map);

    let side = N / 2;
    let drop = |x: usize, y: usize| before[y * side + x] - after[y * side + x];
    let (mut cut, mut bends) = (0, 0);
    for (i, (x, y)) in texels().enumerate() {
        assert!(after[i] <= before[i]);
        cut += usize::from(after[i] < before[i]);
        // These 3 texels are between the centers of 2 cells of the global
        // map. The drops of the global cells give them drops on a straight
        // line.
        let (x, y) = (x - N / 4, y - N / 4);
        if x % cell == 3 && y % cell == 3 && x + 1 < side {
            let bend = drop(x - 1, y) - 2 * drop(x, y) + drop(x + 1, y);
            bends += usize::from(bend.abs() > 8);
        }
    }
    assert!(cut > 1000, "{cut}");
    assert!(bends > 20, "{bends}");
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_an_erode_step() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    h.step();
    settle_rivers(&mut h);
    let c = h.state().globe.rect.center() + Vec2::new(20.0, 0.0);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);

    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    // The frame is complete, and the step of its pen sample is not.
    assert!(h.state().globe.erode_pending());
    button(&mut h, egui::PointerButton::Primary, c, false);
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(frames > 0, "{frames}");
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.map.sample(under) < level);
    assert!(globe.can_undo());
}

/// Holds the erode brush of this size at the middle of the view for 3
/// frames. Returns the cell of the window of the brush of the stroke, in
/// texels, or `None` for a stroke on the cells of the view.
fn erode_cell(h: &mut Harness<'static, AppState>, size_points: f32) -> Option<usize> {
    h.state_mut().globe.brush.size_points = size_points;
    h.step();
    let globe = &h.state().globe;
    let c = globe.rect.center();
    let (view, n) = (globe.window().map(|w| w.window()), globe.map.face_size());
    let radius = globe.brush.radius(globe.radius());
    let rule = vale_app::globe::erode::erode_window(view, place(h, c), radius, n);
    let before = h.state().globe.map.sample(place(h, c));

    button(h, egui::PointerButton::Primary, c, true);
    h.run_steps(3);
    let window = h.state().globe.erode_window();
    button(h, egui::PointerButton::Primary, c, false);
    h.step();
    settle(h);
    assert!(h.state().globe.erode_window().is_none());
    assert!(h.state().globe.map.sample(place(h, c)) < before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);

    let cell = window.map(|window| window.cell);
    assert_eq!(cell, rule.map(|window| window.cell));
    if let Some(window) = window {
        // The pen is at the middle of the window.
        let (u, v) = window.place(place(h, c)).unwrap();
        let half = window.cells as f64 / 2.0;
        assert!((u - half).abs() < 1.0 && (v - half).abs() < 1.0, "{u} {v}");
    }
    cell
}

#[test]
#[ignore = "gpu"]
fn a_small_erode_brush_works_on_the_cells_of_the_window_of_the_brush() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    // A cell of the global map is 4 texels wide.
    assert_eq!(N / CoarseHeights::size_for(N), 4);
    for (zoom, view_cell) in [(1.0, 4), (7.0, 2)] {
        let mut h = island_harness(N, 0.35, zoom);
        let globe = &mut h.state_mut().globe;
        globe.tool = Tool::Brush;
        choose_mode(&mut h, Mode::Erode);
        h.state_mut().globe.brush.strength_m = 3000.0;
        h.run_steps(2);
        let globe = &h.state().globe;
        let view = globe.window().map(|w| w.window());
        assert_eq!(view.map_or(4, |view| view.cell), view_cell);
        // The radius of a brush of one point, in cells of the view.
        let texel = std::f64::consts::FRAC_PI_2 / N as f64;
        let cells = |size_points: f32| {
            let globe = &h.state().globe;
            let mut brush = globe.brush;
            brush.size_points = size_points;
            brush.radius(globe.radius()) / (texel * view_cell as f64)
        };
        // The window of the brush has 64 of its cells in the radius.
        let (small, large) = ((48.0 / cells(1.0)) as f32, (80.0 / cells(1.0)) as f32);
        assert!(cells(small) < 64.0);
        // The largest erode brush has fewer cells in a far view.
        let on_view = cells(large) > 64.0;
        assert_eq!(on_view, zoom > 1.0);

        let cell = erode_cell(&mut h, small).expect("the window of the brush");
        assert!(cell < view_cell, "{cell}");
        assert_eq!(erode_cell(&mut h, large).is_none(), on_view);
    }
}

#[test]
fn the_brush_panel_has_the_uplift_mode_and_its_two_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Uplift").count(), 1);
    assert!(h.query_all_by_label("Erosion").next().is_none());
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Uplift").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Uplift);
    // The mode and the slider of the rate of the uplift.
    assert!(h.query_all_by_label("Uplift").count() > 1);
    assert!(h.query_all_by_label("Strength").next().is_none());
    assert!(h.query_all_by_label("Erosion").next().is_some());
    assert_eq!(h.state().globe.brush.erosion, 0.5);
}

#[test]
fn the_brush_panel_has_the_branching_of_the_erode_and_uplift_modes() {
    for mode in ["Raise", "Erode", "Uplift", "Range", "Basin", "Margin"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = matches!(mode, "Erode" | "Uplift" | "Basin" | "Margin");
        let found = h.query_all_by_label("Branching").next().is_some();
        assert_eq!(found, shown, "{mode}");
        if mode == "Basin" {
            // The Basin mode has its own branching.
            assert_eq!(h.state().globe.brush.basin_branching, 0.0);
            set_slider(&mut h, "Branching", 20.0);
            let brush = &h.state().globe.brush;
            assert!((brush.basin_branching - 0.2).abs() < 1e-9);
            assert_eq!(brush.branching, 0.5);
        } else if shown {
            assert_eq!(h.state().globe.brush.branching, 0.5, "{mode}");
            set_slider(&mut h, "Branching", 20.0);
            assert!(
                (h.state().globe.brush.branching - 0.2).abs() < 1e-9,
                "{mode}"
            );
        }
    }
}

#[test]
fn the_brush_panel_has_the_deposition_of_the_erode_mode() {
    for mode in ["Raise", "Erode", "Uplift", "Range", "Margin"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = mode == "Erode";
        let found = h.query_all_by_label("Deposition").next().is_some();
        assert_eq!(found, shown, "{mode}");
        if shown {
            assert_eq!(h.state().globe.brush.deposition, 0.0, "{mode}");
            set_slider(&mut h, "Deposition", 0.2);
            let brush = &h.state().globe.brush;
            assert!((brush.deposition - 0.2).abs() < 1e-9, "{mode}");
            assert_eq!(brush.basin_deposition, 1.0, "{mode}");
        }
    }
}

#[test]
fn the_brush_panel_has_the_wind_and_the_rain_shadow_of_the_erode_and_uplift_modes() {
    for mode in ["Raise", "Erode", "Uplift", "Warp"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = matches!(mode, "Erode" | "Uplift");
        for label in ["Wind", "Rain shadow"] {
            let found = h.query_all_by_label(label).next().is_some();
            assert_eq!(found, shown, "{mode} {label}");
        }
        if !shown {
            continue;
        }
        // The sliders set the wind and the rain shadow of the world.
        let rain = Rain {
            wind: 270.0,
            shadow: 0.0,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode}");
        set_slider(&mut h, "Wind", 45.0);
        set_slider(&mut h, "Rain shadow", 60.0);
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (45.0, 0.6), "{mode}");
        let rain = Rain {
            wind: 45.0,
            shadow: 0.6,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode}");
    }
}

/// Takes the last stroke away.
fn undo_stroke(h: &mut Harness<'static, AppState>, before: &[u16]) {
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn uplift_raises_the_land_and_erodes_it_during_the_stroke() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);

    // Without erosion, the stroke raises the land as the raise mode does.
    h.state_mut().globe.brush.erosion = 0.0;
    uplift_part(&mut h, 12);
    let raise_part = canvas_with_pointer(&mut h);
    let raised = uplift_stroke_end(&mut h);
    undo_stroke(&mut h, &before);

    // The angle of 20 degrees is steeper than each slope of the range, so
    // the weather stamps change nothing.
    h.state_mut().globe.brush.erosion = 0.5;
    h.state_mut().globe.brush.talus_deg = 20.0;
    uplift_part(&mut h, 12);
    // The pen is down, and the ground on the screen has valleys.
    assert!(h.state().globe.busy());
    let eroded_part = canvas_with_pointer(&mut h);
    assert_eq!(eroded_part.dimensions(), raise_part.dimensions());
    assert!(eroded_part.as_raw() != raise_part.as_raw());
    let eroded = uplift_stroke_end(&mut h);
    save(&canvas_image(&mut h), "uplift-after");
    assert_eq!(h.state().globe.stats.last().unwrap().mode, Mode::Uplift);
    undo_stroke(&mut h, &before);

    let (mut up, mut cut, mut deep) = (0, 0, 0);
    for ((&old, &flat), &new) in before.iter().zip(&raised).zip(&eroded) {
        // The uplift at this erosion is 1.15 times the rise of the raise
        // mode, and its rate is up to 2 times that. The erosion takes ground
        // away from the raised land only. Each stamp rounds its rise to a
        // whole level, and a texel beside the land can round down by one.
        let most = old + (flat - old) / 10 * 23 + 60;
        assert!(old <= new + 1 && new <= most, "{old} {new} {most}");
        up += usize::from(new > old + 1000);
        cut += usize::from(new + 80 < most);
        deep += usize::from(new + 1000 < most);
    }
    assert!(up > 2000, "{up}");
    assert!(cut > 2000 && deep > 100, "{cut} {deep}");

    // With a small angle, the weather stamps move ground down the slopes.
    h.state_mut().globe.brush.talus_deg = 0.05;
    let weathered = uplift_stroke(&mut h);
    let pairs = eroded.iter().zip(&weathered);
    let (down, up) = pairs.fold((0, 0), |(down, up), (a, b)| {
        (down + usize::from(b < a), up + usize::from(b > a))
    });
    assert!(down > 500 && up > 500, "{down} down, {up} up");
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_with_a_ceiling_gives_a_plateau() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    let start = *before.iter().max().unwrap();

    // Without the ceiling, the range is much higher than the ceiling.
    let free = uplift_stroke(&mut h);
    let top = *free.iter().max().unwrap();
    assert!(top > start + 2000, "{top} from {start}");
    undo_stroke(&mut h, &before);

    let brush = &mut h.state_mut().globe.brush;
    brush.ceiling_on = true;
    brush.ceiling_m = Elevation::default()
        .meters(start + (top - start) / 3)
        .round();
    let ceiling = brush.limits().ceiling;
    assert!(start + 500 < ceiling && ceiling + 500 < top, "{ceiling}");
    assert!(free.iter().filter(|&&level| level > ceiling).count() > 1000);

    // The erosion cuts valleys into the plateau, so only the stroke with no
    // erosion has its whole top at the ceiling.
    let eroded = uplift_stroke(&mut h);
    undo_stroke(&mut h, &before);
    h.state_mut().globe.brush.erosion = 0.0;
    let flat = uplift_stroke(&mut h);
    for after in [&eroded, &flat] {
        let mut up = 0;
        for (&old, &new) in before.iter().zip(after) {
            assert!(old < ceiling);
            assert!(new <= ceiling, "{new} over the ceiling {ceiling}");
            up += usize::from(new > old);
        }
        assert!(up > 2000, "{up}");
    }
    let plateau = flat.iter().filter(|&&level| level == ceiling).count();
    assert!(plateau > 500, "{plateau}");
}

/// Writes images of ranges of three sizes on a world of the size of the
/// Earth, for a person to look at. The views are 3,500 km, 1,000 km, and
/// 350 km high.
#[test]
#[ignore]
fn manual_screenshots_of_uplift_ranges() {
    let _gpu = one_gpu_test();
    for (name, zoom, radius_km) in [
        ("continent", 4.0, 150.0),
        ("region", 14.0, 40.0),
        ("near", 40.0, 12.0),
    ] {
        for erosion in [0, 50, 100] {
            let mut state = state();
            state.globe.set_face_size(vale_app::globe::WINDOW_FACE_SIZE);
            let setup = egui_kittest::wgpu::default_wgpu_setup();
            let mut h = headless::ui_harness(state, (1100.0, 800.0), 1.0, setup);
            h.set_render_every_step(true);
            let globe = &mut h.state_mut().globe;
            globe.view = GlobeView::centered(0.0, 0.0);
            globe.view.zoom = zoom;
            globe.preview.graticule = false;
            globe.tool = Tool::Brush;
            globe.brush.mode = Mode::Uplift;
            globe.brush.erosion = f64::from(erosion) / 100.0;
            globe.brush.strength_m = 6000.0;
            h.run_steps(4);
            let globe = &mut h.state_mut().globe;
            let (radius, world) = (globe.radius(), globe.world_km);
            globe.brush.set_radius_km(radius_km, radius, world);
            h.run_steps(2);
            let rect = h.state().globe.rect;
            let (c, half) = (rect.center(), 0.36 * rect.width());
            let at =
                |t: f32| c + Vec2::new(half * t, 0.2 * half * (2.5 * t).sin() + 0.1 * half * t);
            let start = std::time::Instant::now();
            button(&mut h, egui::PointerButton::Primary, at(-1.0), true);
            h.step();
            for i in 1..=120 {
                h.event(egui::Event::PointerMoved(at(-1.0 + i as f32 / 60.0)));
                h.step();
            }
            button(&mut h, egui::PointerButton::Primary, at(1.0), false);
            h.step();
            settle(&mut h);
            let globe = &h.state().globe;
            let km = globe.brush.radius_km(globe.radius(), globe.world_km);
            let high = f64::from(rect.height()) / globe.radius() * globe.world_km;
            eprintln!(
                "{name} {erosion}: radius {km:.0} km, view {high:.0} km, {:?}",
                start.elapsed()
            );
            save(&canvas_image(&mut h), &format!("range-{name}-{erosion}"));
        }
    }
}

#[test]
#[ignore = "gpu"]
fn with_the_erosion_at_zero_uplift_gives_the_result_of_raise() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    // Raise has the strength of the uplift.
    choose_mode(&mut h, Mode::Raise);
    h.state_mut().globe.brush.strength_m = 3000.0;
    let raised = pen_stroke_on_the_equator(&mut h);
    assert!(raised != before);
    undo_stroke(&mut h, &before);

    choose_mode(&mut h, Mode::Uplift);
    let brush = &mut h.state_mut().globe.brush;
    assert_eq!(brush.strength_m, 3000.0);
    brush.erosion = 0.0;
    brush.uplift_irregularity = 0.0;
    brush.talus_deg = 0.02;
    assert!(pen_stroke_on_the_equator(&mut h) == raised);
    undo_stroke(&mut h, &before);

    h.state_mut().globe.brush.erosion = 0.5;
    assert!(pen_stroke_on_the_equator(&mut h) != raised);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_of_each_uplift_shape_is_its_own_ground_and_one_undo_step() {
    use vale_terrain::UpliftShape::{Hills, Plateau, Range, Round, Swell};
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    let mut grounds = Vec::new();
    for shape in [Round, Range, Plateau, Swell, Hills] {
        h.state_mut().globe.brush.uplift_shape = shape;
        let after = pen_stroke_on_the_equator(&mut h);
        assert!(after != before && !grounds.contains(&after), "{shape:?}");
        grounds.push(after);
        undo_stroke(&mut h, &before);
    }
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_an_uplift_erosion_step() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Uplift;
    h.step();
    settle_rivers(&mut h);
    let c = h.state().globe.rect.center() + Vec2::new(20.0, 0.0);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);

    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    // The frame is complete, and the step of its stamp is not.
    assert!(h.state().globe.erode_pending());
    button(&mut h, egui::PointerButton::Primary, c, false);
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(frames > 0, "{frames}");
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.map.sample(under) != level);
    assert!(globe.can_undo());
}

/// The plans of the stroke of `margin_stroke` on the ground of
/// `margin_harness`, and that ground.
fn margin_plans(
    h: &Harness<'static, AppState>,
) -> (Vec<vale_terrain::MarginPlan>, vale_terrain::Heightmap) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, MarginStroke};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.margin_spec(globe.world_km, globe.world_seed);
    let mut start = Heightmap::new(n, globe.map.base());
    set_coast(&mut start);
    let mut margin = MarginStroke::new(spec, n);
    let plans = stamps
        .iter()
        .map(|s| margin.stamp(&start, s.center, s.radius, s.hardness, s.flow))
        .filter(|plan| !plan.is_empty())
        .collect();
    (plans, start)
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_erodes_its_slope_after_the_last_stamp() {
    use vale_terrain::{Erosion, erode_margin, margin_window};
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = all_levels(&h);
    let app = margin_stroke(&mut h);
    assert!(h.state().globe.can_undo());

    // The same stroke on the CPU, with the settings of the erosion of the
    // app.
    let (plans, start) = margin_plans(&h);
    let globe = &h.state().globe;
    let brush = globe.brush;
    let mut margin = start.snapshot();
    margin.begin_stroke();
    for plan in &plans {
        margin.margin(plan);
    }
    margin.end_stroke();
    let window = margin_window(&plans, start.face_size());
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_margin(&mut erosion, &plans, 0.5);
    assert!(!step.is_empty());
    let mut cpu = margin.snapshot();
    cpu.begin_stroke();
    cpu.erode(&step);
    cpu.end_stroke();
    let (margin, cpu) = (levels_of_map(&margin), levels_of_map(&cpu));

    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 500, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The erosion lowers the slope of the margin and does not raise it.
    let lowered = app.iter().zip(&margin).filter(|(a, m)| a < m).count();
    let deep = app
        .iter()
        .zip(&margin)
        .map(|(a, m)| m.saturating_sub(*a))
        .max();
    assert!(lowered > 50, "{lowered}");
    assert!(deep.unwrap() > 10, "{deep:?}");
    let raised = app
        .iter()
        .zip(&margin)
        .filter(|(a, m)| **a > *m + 2)
        .count();
    assert_eq!(raised, 0);
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_erode_steps_of_a_range() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    // The steps of a large heightmap take more than one frame.
    let mut h = island_harness(N, 0.35, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = 7;
    let globe = &mut state.globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Range;
    globe.brush.erosion = 1.0;
    h.step();
    settle_rivers(&mut h);
    let before = all_levels(&h);
    // The frames in which a step was in work from start to end, and the
    // GPU still got new plans of the line.
    let (mut busy, mut painted) = (0, 0);
    let mut last = (false, 0);
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        let pending = globe.erode_pending();
        let plans = globe.stats.last().unwrap().stamps.count;
        if last.0 && pending {
            busy += 1;
            if plans > last.1 {
                painted += 1;
            }
        }
        last = (pending, plans);
    });
    assert!(busy > 0 && painted > 0, "{busy} {painted}");
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.can_undo());
    assert!(all_levels(&h) != before);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
}

/// The levels of the trench stroke of `pen_line` with the settings of the
/// brush, on the CPU: the trench, and the trench after the erosion of its
/// arc.
fn cpu_trench(h: &Harness<'static, AppState>) -> (Vec<u16>, Vec<u16>) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Erosion, Heightmap, TrenchLine, erode_trench, trench_window};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.trench_spec(globe.world_km, globe.world_seed);
    let mut line = TrenchLine::new(spec, n, brush.elevation);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    let start = Heightmap::new(n, globe.map.base());
    let mut trench = start.snapshot();
    trench.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        trench.trench(&plan);
        from = plan.end;
    }
    trench.end_stroke();
    let window = trench_window(&line, n);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_trench(&mut erosion, &line, brush.erosion);
    let mut eroded = trench.snapshot();
    eroded.begin_stroke();
    eroded.erode(&step);
    eroded.end_stroke();
    (levels_of_map(&trench), levels_of_map(&eroded))
}

#[test]
#[ignore = "gpu"]
fn a_trench_stroke_with_an_arc_erodes_the_volcanoes_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    h.state_mut().globe.brush.trench_arc = true;
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    let (raw, cpu) = cpu_trench(&h);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The volcanoes above the sea are lower than the arc of the line, and
    // the sea floor does not change.
    let elevation = h.state().globe.brush.elevation;
    let sea = (-elevation.min / elevation.meters_per_level()).ceil() as u16;
    let (mut above, mut eroded) = (0, 0);
    for (&a, &r) in app.iter().zip(&raw) {
        if r < sea {
            assert!(a.abs_diff(r) <= 2, "the sea floor changed: {r} to {a}");
        } else {
            above += 1;
            eroded += usize::from(a + 2 < r);
        }
    }
    assert!(above > 50, "{above} texels above the sea");
    assert!(eroded > 10, "{eroded} texels eroded");

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

/// Writes images of a range from uplift strokes, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_uplift() {
    let _gpu = one_gpu_test();
    for (name, erosion) in [("none", 0.0), ("half", 0.5), ("full", 1.0)] {
        let mut h = uplift_harness();
        let globe = &mut h.state_mut().globe;
        globe.brush.erosion = erosion;
        globe.brush.strength_m = 6000.0;
        globe.view.zoom = 2.0;
        for _ in 0..3 {
            uplift_stroke(&mut h);
        }
        save(&canvas_image(&mut h), &format!("uplift-{name}"));
    }
}

/// Holds and drags the erode brush on a smooth slope to the sea, and saves
/// the picture, for a person to look at. Prints the time of the fine pass.
#[test]
#[ignore]
fn manual_screenshots_of_erode() {
    let _gpu = one_gpu_test();
    const N: usize = 8192;
    let mut state = state();
    state.globe.set_face_size(N);
    add_height(&mut state);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 5.0;
    let elevation = globe.map.elevation();
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f64 / N as f64, y as f64 / N as f64);
            let swell = 60.0 * (u * 31.0).sin() * (v * 27.0 + 1.0).cos();
            let meters = 9000.0 * (0.62 - v + 0.1 * u) + swell;
            globe
                .map
                .set(0, x, y, elevation.level(meters.clamp(-3000.0, 2500.0)));
        }
    }
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1000.0, 800.0), 2.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h.state_mut().globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Erode);
    h.state_mut().globe.brush.size_points = 130.0;
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    button(&mut h, egui::PointerButton::Primary, c, true);
    for i in 0..90 {
        let t = i as f32 / 90.0;
        let along = 180.0 * (t * std::f32::consts::TAU).sin();
        h.event(egui::Event::PointerMoved(
            c + egui::vec2(along, 0.3 * along),
        ));
        h.step();
    }
    let start = std::time::Instant::now();
    button(&mut h, egui::PointerButton::Primary, c, false);
    h.step();
    while h.state().globe.busy() {
        assert!(start.elapsed().as_secs() < 120, "the stroke did not end");
        h.step();
    }
    let globe = &h.state().globe;
    let km = globe.brush.radius_km(globe.radius(), 6371.0);
    eprintln!("the end of a stroke of {km:.0} km {:?}", start.elapsed());
    let id = h.state().globe.raster().unwrap();
    let state = h.state_mut();
    state.set_raster_rivers(id, false);
    state.set_raster_display(id, vale_store::RasterDisplay::Gradient);
    state.set_raster_smoothing(id, false);
    state.set_raster_hillshade(id, true);
    h.run_steps(3);
    save(&canvas_image(&mut h), "erode-slope");
}

/// Prints how often the ground changes under an erode brush that holds still
/// and under one that moves, with frames of 60 Hz.
#[test]
#[ignore]
fn manual_times_of_erode_changes() {
    let _gpu = one_gpu_test();
    const N: usize = 8192;
    let mut h = island_harness(N, 0.7, 2.0);
    h.state_mut().globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Erode);
    h.state_mut().globe.brush.size_points = 40.0;
    h.state_mut().globe.set_rivers_sync(false);
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    for (name, reach) in [("still", 0.0), ("moving", 150.0)] {
        button(&mut h, egui::PointerButton::Primary, c, true);
        h.run_steps(30);
        let (start, mut last) = (std::time::Instant::now(), std::time::Instant::now());
        assert!(h.state().globe.erode_window().is_some());
        let (mut count, mut longest, mut slowest) = (0, 0.0f64, 0.0f64);
        let mut times = Vec::new();
        while start.elapsed().as_secs_f64() < 4.0 {
            let frame = std::time::Instant::now();
            let along = reach * (2.0 * start.elapsed().as_secs_f32()).sin();
            h.event(egui::Event::PointerMoved(c + egui::vec2(along, 1.0)));
            h.state().globe.start_recording();
            h.step();
            let ops = h.state().globe.take_recording();
            if ops
                .iter()
                .any(|op| matches!(op, vale_globe::gpu::Op::Erode { .. }))
            {
                longest = longest.max(last.elapsed().as_secs_f64());
                last = std::time::Instant::now();
                count += 1;
            }
            let time = frame.elapsed().as_secs_f64();
            slowest = slowest.max(time);
            times.push(time);
            std::thread::sleep(std::time::Duration::from_secs_f64(
                (1.0 / 60.0 - time).max(0.0),
            ));
        }
        times.sort_by(f64::total_cmp);
        let late = times[times.len() * 95 / 100];
        eprintln!(
            "{name}: 95 percent of the frames under {:.0} ms, {:.0} changes in a second, longest wait {:.0} ms, slowest frame {:.0} ms",
            1000.0 * late,
            f64::from(count) / 4.0,
            1000.0 * longest,
            1000.0 * slowest
        );
        button(&mut h, egui::PointerButton::Primary, c, false);
        while h.state().globe.busy() {
            h.step();
        }
    }
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_an_erode_stroke_with_particles() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    h.state_mut().globe.brush.erode_particles = true;
    save(&canvas_image(&mut h), "particles-before");
    let before = all_levels(&h);
    let pos = h.state().globe.rect.center() + Vec2::new(60.0, 20.0);
    hold(&mut h, pos, 40);
    save(&canvas_image(&mut h), "particles-after");
    assert!(all_levels(&h) != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
}

#[test]
fn the_brush_panel_has_the_rivers_of_the_erode_mode_with_particles() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Erode").click();
    h.run_steps(2);
    assert!(h.query_all_by_label("Bends").next().is_none());
    h.get_by_label("Particles").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.erode_particles);
    assert!(h.query_all_by_label("Bends").next().is_some());
    assert!(h.query_all_by_label("Deposition").next().is_none());
}

/// A stroke that moves, so that the window of the particles moves with it.
fn particle_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    let c = h.state().globe.rect.center();
    button(h, egui::PointerButton::Primary, c, true);
    for i in 0..60 {
        h.event(egui::Event::PointerMoved(
            c + egui::vec2(3.0 * i as f32, 0.0),
        ));
        h.step();
    }
    button(h, egui::PointerButton::Primary, c, false);
    while h.state().globe.busy() {
        h.step();
    }
    h.run_steps(2);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn a_stroke_with_particles_is_equal_on_the_gpu_and_on_the_cpu() {
    let _gpu = one_gpu_test();
    let mut h = island_harness_on(headless::hardware_setup(), 2048, 0.7, 2.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    globe.brush.size_points = 60.0;
    globe.brush.erode_particles = true;
    h.run_steps(2);
    if h.state().globe.particles_on_gpu().is_none() {
        eprintln!("skipped: no hardware GPU");
        return;
    }
    let before = all_levels(&h);
    let gpu = particle_stroke(&mut h);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    let again = particle_stroke(&mut h);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    h.state_mut().globe.set_particles_on_gpu(false);
    let cpu = particle_stroke(&mut h);
    assert!(gpu != before);
    assert!(gpu == again, "two equal strokes differ");
    assert!(gpu == cpu, "the GPU and the CPU differ");
}

/// Prints the frame times of a stroke with particles and a brush radius of
/// 400 km, with the particles on the CPU and on the GPU.
#[test]
#[ignore = "manual"]
fn manual_frame_times_of_particles() {
    let _gpu = one_gpu_test();
    let mut h = island_harness_on(headless::hardware_setup(), 8192, 0.7, 2.0);
    h.state_mut().globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Erode);
    let globe = &mut h.state_mut().globe;
    globe.brush.erode_particles = true;
    // The worker always has a step to do.
    globe.brush.strength_m = *globe.brush.strength_limits().end();
    globe.set_rivers_sync(false);
    let per_point =
        globe.brush.radius_km(globe.radius(), 6371.0) / f64::from(globe.brush.size_points);
    globe.brush.size_points = (400.0 / per_point) as f32;
    h.run_steps(5);
    let c = h.state().globe.rect.center();
    let frame = |h: &mut Harness<'static, AppState>, along: f32| {
        let start = std::time::Instant::now();
        h.event(egui::Event::PointerMoved(c + egui::vec2(along, 1.0)));
        h.step();
        let time = start.elapsed().as_secs_f64();
        std::thread::sleep(std::time::Duration::from_secs_f64(
            (1.0 / 60.0 - time).max(0.0),
        ));
        1000.0 * time
    };
    let print = |name: &str, mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        let at = |part: usize| times[(times.len() - 1) * part / 100];
        eprintln!(
            "{name}: frames of {:.1} ms (median), {:.1} ms (95 percent), {:.1} ms (longest), {} frames",
            at(50),
            at(95),
            at(100),
            times.len()
        );
    };
    let idle = (0..240)
        .map(|i| frame(&mut h, 60.0 * (i as f32 * 0.05).sin()))
        .collect();
    print("no stroke", idle);
    for (name, on) in [
        ("compile", true),
        ("CPU", false),
        ("GPU", true),
        ("CPU", false),
        ("GPU", true),
    ] {
        h.state_mut().globe.set_particles_on_gpu(on);
        button(&mut h, egui::PointerButton::Primary, c, true);
        let start = std::time::Instant::now();
        let mut times = Vec::new();
        while start.elapsed().as_secs_f64() < 6.0 {
            times.push(frame(
                &mut h,
                60.0 * (3.0 * start.elapsed().as_secs_f32()).sin(),
            ));
        }
        print(name, times);
        let globe = &h.state().globe;
        eprintln!(
            "  a brush of {:.0} km on {} cells",
            globe.brush.radius_km(globe.radius(), 6371.0),
            globe.erode_window().map_or(0, |window| window.cells)
        );
        button(&mut h, egui::PointerButton::Primary, c, false);
        while h.state().globe.busy() {
            h.step();
        }
        assert!(h.state_mut().globe.undo());
        h.run_steps(5);
    }
}

/// An island with an uplift or a range brush that erodes with particles.
fn rising_harness(mode: Mode) -> Harness<'static, AppState> {
    let mut h = island_harness(1024, 0.35, 1.0);
    h.state_mut().globe.tool = Tool::Brush;
    choose_mode(&mut h, mode);
    let brush = &mut h.state_mut().globe.brush;
    (brush.uplift_particles, brush.range_particles) = (true, true);
    brush.erosion = 0.5;
    h.run_steps(2);
    h
}

/// Runs frames until the stroke ends. The worker can have its own thread.
fn finish_stroke(h: &mut Harness<'static, AppState>) {
    let start = std::time::Instant::now();
    while h.state().globe.busy() {
        h.step();
        assert!(start.elapsed().as_secs() < 120, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Paints a line along the equator with the pen, and lifts the pen.
fn rising_line(h: &mut Harness<'static, AppState>, latitude: f64) {
    h.state_mut().globe.pen_down();
    for i in 0..=24 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(f64::from(i) - 12.0, latitude)),
            flow: 0.5,
            radius: 0.06,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
}

fn rising_stroke(h: &mut Harness<'static, AppState>, sync: bool) -> Vec<u16> {
    h.state_mut().globe.set_rivers_sync(sync);
    rising_line(h, 0.0);
    finish_stroke(h);
    all_levels(h)
}

/// The stroke raises land, it is one undo step, and the speed of the worker
/// does not change it. Returns the levels before it and after it.
fn check_rising(h: &mut Harness<'static, AppState>) -> (Vec<u16>, Vec<u16>) {
    let before = all_levels(h);
    let sync = rising_stroke(h, true);
    let up = before.iter().zip(&sync).filter(|(old, new)| new > old);
    assert!(up.count() > 0);
    undo_stroke(h, &before);
    let own_thread = rising_stroke(h, false);
    assert!(
        sync == own_thread,
        "the speed of the worker changes the stroke"
    );
    undo_stroke(h, &before);
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(h) == sync);
    (before, sync)
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_with_particles_is_one_undo_step_and_equal_on_each_worker() {
    let _gpu = one_gpu_test();
    check_rising(&mut rising_harness(Mode::Uplift));
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_with_particles_stays_below_its_ceiling() {
    let _gpu = one_gpu_test();
    let mut h = rising_harness(Mode::Uplift);
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, 1000.0);
    let ceiling = brush.limits().ceiling;
    let (before, after) = check_rising(&mut h);
    for (&old, &new) in before.iter().zip(&after) {
        assert!(new <= old.max(ceiling), "{new} from {old} over {ceiling}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_range_stroke_with_particles_is_one_undo_step_and_equal_on_each_worker() {
    let _gpu = one_gpu_test();
    check_rising(&mut rising_harness(Mode::Range));
}

/// The second stroke begins while the worker has the first one.
#[test]
#[ignore = "gpu"]
fn a_stroke_during_the_work_of_the_particles_is_its_own_undo_step() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Range] {
        let mut h = rising_harness(mode);
        h.state_mut().globe.set_rivers_sync(false);
        let before = all_levels(&h);
        rising_line(&mut h, 0.0);
        assert!(h.state().globe.busy(), "{mode:?}");
        rising_line(&mut h, 6.0);
        finish_stroke(&mut h);
        let both = all_levels(&h);
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        let first = all_levels(&h);
        assert!(first != both && first != before, "{mode:?}");
        undo_stroke(&mut h, &before);
    }
}

/// Prints the time from pen up to the end of an uplift and of a range with
/// particles on a large heightmap.
#[test]
#[ignore = "manual"]
fn manual_times_of_an_uplift_and_a_range_with_particles() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Range] {
        let mut h = island_harness_on(headless::hardware_setup(), 8192, 0.7, 2.0);
        h.state_mut().globe.tool = Tool::Brush;
        choose_mode(&mut h, mode);
        let globe = &mut h.state_mut().globe;
        globe.set_rivers_sync(false);
        (globe.brush.uplift_particles, globe.brush.range_particles) = (true, true);
        h.run_steps(5);
        for name in ["first", "second"] {
            let start = std::time::Instant::now();
            rising_line(&mut h, 0.0);
            let (stroke, up) = (start.elapsed(), std::time::Instant::now());
            finish_stroke(&mut h);
            eprintln!(
                "{mode:?}, {name}: stroke {stroke:?}, after it {:?}",
                up.elapsed()
            );
        }
    }
}

/// Saves pictures of a held tap of Uplift with the outline of the brush, at
/// some places and settings.
#[test]
#[ignore = "gpu"]
fn manual_pictures_of_the_uplift_outline() {
    let _gpu = one_gpu_test();
    for irregularity in [0.0, 0.5, 1.0] {
        let places = [(0.0, 0.0, 0.0), (31.0, 12.0, 0.0), (-52.0, 20.0, 0.5)];
        for (k, (lon, lat, erosion)) in places.into_iter().enumerate() {
            let mut h = uplift_harness();
            let globe = &mut h.state_mut().globe;
            globe.view = GlobeView {
                zoom: 7.0,
                ..GlobeView::centered(lon, lat)
            };
            globe.brush.uplift_irregularity = irregularity;
            globe.brush.erosion = erosion;
            globe.brush.size_points = 110.0;
            h.run_steps(2);
            let at = h.state().globe.rect.center();
            for _ in 0..25 {
                button(&mut h, egui::PointerButton::Primary, at, true);
                h.step();
                button(&mut h, egui::PointerButton::Primary, at, false);
                h.step();
            }
            settle(&mut h);
            h.hover_at(at);
            h.run_steps(3);
            let name = format!("uplift-outline-{}-{k}", (irregularity * 100.0) as u32);
            save(&canvas_with_pointer(&mut h), &name);
        }
    }
}
