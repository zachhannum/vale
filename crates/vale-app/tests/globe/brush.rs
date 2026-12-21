//! The brush, its modes, and its strokes.

use crate::*;
use vale_app::ui::Layout;

#[test]
#[ignore = "gpu"]
fn a_stroke_draws_again_only_its_rectangle_and_the_kept_picture_equals_a_full_draw() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    assert_stroke_draws_its_rectangle(&mut h, &render_state);
}

#[test]
#[ignore = "gpu"]
fn painting_changes_the_globe() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Brush").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    let view = h.state().globe.view;
    let before = canvas_image(&mut h);
    mouse_stroke(&mut h);
    settle(&mut h);
    let after = canvas_image(&mut h);
    // The drag paints and does not rotate.
    assert_eq!(h.state().globe.view, view);
    let (w, hh) = before.dimensions();
    let under = (w / 2 + 7, hh / 2 + 5);
    let far = (w / 2 + 7, hh / 2 + 120);
    let red = |img: &image::RgbaImage, (x, y): (u32, u32)| img.get_pixel(x, y).0[0];
    assert!(
        red(&after, under) > red(&before, under) + 4,
        "{} and {}",
        red(&after, under),
        red(&before, under)
    );
    assert_eq!(
        after.get_pixel(far.0, far.1),
        before.get_pixel(far.0, far.1)
    );
}

#[test]
#[ignore = "gpu"]
fn the_debug_panel_shows_the_stroke_delay() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    assert!(h.query_by_label_contains("Stroke delay").is_none());
    h.get_by_label("Debug").click();
    h.get_by_label("Brush").click();
    h.run_steps(2);
    assert!(h.query_by_label("Stroke delay: no stroke").is_some());
    assert!(h.state().globe.rect.width() < 640.0);
    mouse_stroke(&mut h);
    settle(&mut h);
    for _ in 0..400 {
        if h.state().globe.stats.last().unwrap().delay_ms.count > 0 {
            break;
        }
        h.step();
    }
    h.run_steps(2);
    let label = h.get_by_label_contains("Stroke delay: last");
    let text = label.accesskit_node().value().unwrap();
    // "Stroke delay: last 1.23 ms, mean ..."
    let number = text
        .strip_prefix("Stroke delay: last ")
        .and_then(|rest| rest.split_once(" ms"))
        .map(|(number, _)| number.parse::<f64>());
    assert!(matches!(number, Some(Ok(ms)) if ms > 0.0), "{text}");
    assert!(h.query_by_label_contains("GPU: ").is_some());
    assert!(h.query_by_label_contains("Frame interval").is_some());
    assert!(h.query_by_label_contains("is not included").is_some());
}

#[test]
#[ignore = "gpu"]
fn a_stroke_reaches_the_cpu_heightmap_and_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    let before = canvas_image(&mut h);
    let base = h.state().globe.map.base();
    let c = mouse_stroke(&mut h);
    let under = place(&h, c);
    // The stroke is on the GPU only, until its texels come back.
    settle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.map.sample(under) > base);
    assert!(globe.map.allocated_tiles() > 0);
    assert!(globe.can_undo());
    let painted = canvas_image(&mut h);
    assert_ne!(painted.as_raw(), before.as_raw());

    assert!(h.state_mut().globe.undo());
    assert_eq!(h.state().globe.map.sample(under), base);
    assert_eq!(h.state().globe.map.allocated_tiles(), 0);
    let after = canvas_image(&mut h);
    assert!(
        after.as_raw() == before.as_raw(),
        "the render is not as before"
    );
}

#[test]
#[ignore = "gpu"]
fn in_the_brush_tool_a_pen_paints_and_the_other_input_moves_the_globe() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));

    // The secondary button and a finger rotate, and they do not paint.
    let grabbed = place(&h, from);
    button(&mut h, egui::PointerButton::Secondary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    button(&mut h, egui::PointerButton::Secondary, to, false);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    let grabbed = place(&h, from);
    first_finger(&mut h, egui::TouchPhase::Start, from);
    h.step();
    first_finger(&mut h, egui::TouchPhase::Move, to);
    h.step();
    first_finger(&mut h, egui::TouchPhase::End, to);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    assert!(h.state().globe.stats.last().is_none());

    // A pen paints, and it does not rotate.
    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, c, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, to, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    settle(&mut h);
    assert_eq!(h.state().globe.view, view);
    assert!(h.state().globe.map.sample(under) > base);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn the_stroke_test_runs_and_gives_the_stroke_delay() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    let kind = vale_app::globe::stroke_test::Kind::Brush(0.25);
    h.state_mut().globe.start_stroke_test(kind);
    assert!(h.state().globe.busy());
    settle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    let report = globe.test_report.as_deref().unwrap();
    assert!(report.contains("raise, 160 pt"), "{report}");
    assert!(report.contains("smooth, 160 pt"), "{report}");
    assert!(report.contains("Stroke 3: raise, 4 pt"), "{report}");
    assert!(report.contains("Stroke 4: smooth, 4 pt"), "{report}");
    assert_eq!(report.matches("Stroke delay: last ").count(), 4, "{report}");
    assert_eq!(report.matches("Passes in a frame").count(), 4, "{report}");
    assert_eq!(globe.stats.backlog, 0);
    assert!(globe.stats.last().unwrap().delay_ms.count >= 1);
    assert_eq!(globe.brush, brush);
    // The stroke is in the CPU heightmap, on both sides of a face edge.
    let base = globe.map.base();
    assert!(globe.map.sample(lonlat_to_dir(30.0, 21.0)) > base);
    assert!(globe.map.sample(lonlat_to_dir(60.0, 21.0)) > base);
    assert!(h.query_by_label("Stroke test").is_some());
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame.save("../../target/app/test-brush-debug.png").unwrap();
}

#[test]
#[ignore = "gpu"]
fn the_ridge_test_applies_one_ridge_and_gives_its_time() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    let before = h.state().globe.map.sample(lonlat_to_dir(45.0, 20.0));
    assert!(h.query_by_label("Run ridge test").is_some());
    h.state_mut().select_height();
    let kind = vale_app::globe::stroke_test::Kind::Ridge;
    h.state_mut().globe.start_stroke_test(kind);
    assert!(h.state().globe.busy());
    settle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    let report = globe.test_report.as_deref().unwrap();
    assert!(report.contains("Stroke 1 (OceanRidge): "), "{report}");
    assert!(report.contains(" s from pen up to done"), "{report}");
    assert_eq!(globe.brush, brush);
    assert_eq!(globe.holding(), None);
    // The ridge is applied to the CPU heightmap.
    assert_ne!(globe.map.sample(lonlat_to_dir(45.0, 20.0)), before);
}

#[test]
#[ignore = "gpu"]
fn a_fast_stroke_of_a_small_brush_does_not_fall_behind() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.size_points = 4.0;
    h.run_steps(1);
    let base = h.state().globe.map.base();
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(110.0, 0.0), c + Vec2::new(110.0, 0.0));
    let under = place(&h, c);
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    // One frame took all stamps of the move.
    assert_eq!(h.state().globe.stats.backlog, 0);
    button(&mut h, egui::PointerButton::Primary, to, false);
    settle(&mut h);
    h.run_steps(2);

    let globe = &h.state().globe;
    let stroke = globe.stats.last().unwrap();
    // The move gives half of the stamps, and the release gives the other half.
    assert!(stroke.stamps.worst >= 150.0, "{}", stroke.stamps_line());
    assert!(stroke.stamps.count <= 3, "{}", stroke.stamps_line());
    // 32 stamps go in one pass on each face that they touch.
    let passes = stroke.passes.worst;
    assert!(
        passes >= stroke.stamps.worst / 32.0,
        "{}",
        stroke.passes_line()
    );
    assert!(
        passes <= stroke.stamps.worst / 8.0,
        "{}",
        stroke.passes_line()
    );
    assert_eq!(globe.stats.backlog, 0);
    assert!(globe.map.sample(under) > base);
    assert!(globe.map.sample(place(&h, c + Vec2::new(100.0, 0.0))) > base);
    assert_eq!(globe.map.sample(place(&h, c + Vec2::new(0.0, 40.0))), base);
}

#[test]
#[ignore = "gpu"]
fn the_four_modes_work_with_a_mouse_and_with_a_pen() {
    let _gpu = one_gpu_test();
    for pen in [false, true] {
        let mut h = gpu_harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(1);
        let base = h.state().globe.map.base();
        let under = place(&h, h.state().globe.rect.center());
        let level = Elevation::default().level(3000.0);
        h.state_mut().globe.brush.flatten_level = Some(level);
        let mut stroke = |mode: Mode| {
            h.state_mut().globe.brush.mode = mode;
            match pen {
                true => pen_stroke(&mut h),
                false => drop(mouse_stroke(&mut h)),
            }
            settle(&mut h);
            h.state().globe.map.sample(under)
        };
        let raised = stroke(Mode::Raise);
        assert!(raised > base, "pen {pen}: {raised}");
        // The ground next to the stroke is lower, so the middle goes down.
        let smooth = stroke(Mode::Smooth);
        assert!(smooth < raised && smooth > base, "pen {pen}: {smooth}");
        let lowered = stroke(Mode::Lower);
        assert!(lowered < smooth, "pen {pen}: {lowered}");
        let flat = stroke(Mode::Flatten);
        assert!(flat > lowered && flat <= level, "pen {pen}: {flat}");
        assert_eq!(h.state().globe.stats.last().unwrap().id, 4);
    }
}

#[test]
fn the_brush_panel_locks_the_ground_size_of_the_brush() {
    let mut h = harness();
    assert!(h.query_by_label("Lock size").is_none());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for label in ["Raise", "Lower", "Smooth", "Flatten", "Radius", "Hardness"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    assert!(h.query_by_label("Pick from globe").is_none());
    h.get_by_label("Flatten").click();
    h.run_steps(2);
    assert!(h.query_by_label("Pick from globe").is_some());

    // Without the lock, the brush covers half of the ground at twice the zoom.
    let world_km = h.state().doc.project.world.radius_km;
    let km = |h: &Harness<'static, AppState>| {
        let globe = &h.state().globe;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let before = km(&h);
    assert!((before - 36.0 / h.state().globe.radius() * world_km).abs() < 1e-6);
    h.state_mut().globe.view.zoom = 2.0;
    h.run_steps(1);
    assert!((km(&h) - before / 2.0).abs() < 1e-6);

    h.get_by_label("Lock size").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.lock.is_some());
    let locked = km(&h);
    assert!((locked - before / 2.0).abs() < 1e-6);
    for zoom in [0.5, 1.0, 8.0, 40.0] {
        h.state_mut().globe.view.zoom = zoom;
        h.run_steps(1);
        assert!((km(&h) - locked).abs() < 1e-6, "zoom {zoom}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_debug_panel_shows_240_samples_per_second_for_a_pen_from_the_queue() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    h.state_mut().globe.debug = true;
    h.run_steps(2);
    assert!(h.query_by_label("Pen and timing").is_some());
    assert!(h.query_by_label("Pen source: UIKit").is_some());
    assert!(h.query_by_label("Last stroke: none").is_some());
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);

    // Each frame has two samples in the queue and one touch in egui, as on
    // iPad at 120 frames per second.
    let at = |i: u32| from.lerp(to, i as f32 / 40.0);
    let time = |i: u32| 500.0 + f64::from(i) / 240.0;
    queue.push([pen_event(PenPhase::Down, from, time(0))]);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    for i in (1..40).step_by(2) {
        queue.push([
            pen_event(PenPhase::Move, at(i), time(i)),
            pen_event(PenPhase::Move, at(i + 1), time(i + 1)),
        ]);
        first_touch(&mut h, egui::TouchPhase::Move, at(i + 1), Some(0.5));
        h.step();
    }
    queue.push([pen_event(PenPhase::Up, to, time(41))]);
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    settle(&mut h);
    h.run_steps(2);

    let globe = &h.state().globe;
    assert!((globe.pen.stats.rate().unwrap() - 240.0).abs() < 1e-6);
    assert_eq!(globe.view, view);
    assert!(globe.map.sample(under) > base);
    // The touches in egui did not start a second stroke.
    assert_eq!(globe.stats.last().unwrap().id, 1);
    assert!(
        h.query_by_label("Last stroke: 42 samples, 240 per second")
            .is_some()
    );
    assert!(h.query_by_label("Pen force: 0.50").is_some());
    assert!(h.query_by_label_contains("Tilt: 57°").is_some());
}

#[test]
#[ignore = "gpu"]
fn the_brush_circle_follows_a_pen_that_hovers() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    assert_eq!(h.state().globe.input.pos, None);
    let c = h.state().globe.rect.center();
    for (i, pos) in [c, c + Vec2::new(30.0, -20.0)].into_iter().enumerate() {
        queue.push([pen_event(PenPhase::Hover, pos, i as f64)]);
        h.step();
        assert_eq!(h.state().globe.input.pos, Some(pos));
    }
    assert!(h.state().cursor_lonlat.is_some());
    assert_eq!(
        h.state().globe.pen.stats.hover_line(),
        "Hover: seen, height 0.40"
    );
    // The view did not move, and no stroke started.
    assert!(h.state().globe.stats.last().is_none());

    // A pen above the tool bar has no circle.
    queue.push([pen_event(PenPhase::Hover, Pos2::new(300.0, 10.0), 2.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);
    queue.push([pen_event(PenPhase::Hover, c, 3.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(c));
    queue.push([pen_event(PenPhase::HoverEnd, c, 4.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);

    // A hover event at the start of a stroke arrives after the pen is down.
    // After the stroke, the circle does not go back to the start.
    let to = c + Vec2::new(40.0, 0.0);
    queue.push([
        pen_event(PenPhase::Down, c, 5.0),
        pen_event(PenPhase::Hover, c, 5.0),
    ]);
    h.step();
    queue.push([pen_event(PenPhase::Move, to, 5.1)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(to));
    queue.push([pen_event(PenPhase::Up, to, 5.2)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);
    settle(&mut h);
    let near = to + Vec2::new(5.0, 5.0);
    queue.push([pen_event(PenPhase::Hover, near, 5.3)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(near));
}

#[test]
#[ignore = "gpu"]
fn the_flow_map_follows_each_stroke_and_each_undo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.map.fill(Elevation::default().level(-100.0));
    globe.tool = Tool::Brush;
    globe.brush.strength_m = 4000.0;
    globe.brush.size_points = 60.0;
    h.run_steps(2);
    assert!(!h.state().globe.channels().unwrap().has_rivers());

    // The stroke makes a ridge above the sea. Its sides have a slope.
    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.map.sample(place(&h, c)) > Elevation::default().level(0.0));
    assert!(globe.channels().unwrap().has_rivers());

    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(!h.state().globe.channels().unwrap().has_rivers());

    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(h.state().globe.channels().unwrap().has_rivers());
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_flow_map() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.view = GlobeView::centered(0.0, 0.0);
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    h.step();
    settle_rivers(&mut h);
    let rivers =
        |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().bytes().to_vec();
    let before = rivers(&h);
    assert!(h.state().globe.channels().unwrap().has_rivers());

    let c = mouse_stroke(&mut h);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);
    settle(&mut h);
    // The stroke is complete, and its rivers are not.
    let globe = &h.state().globe;
    assert!(globe.map.sample(under) > level);
    assert!(globe.can_undo());
    assert!(globe.rivers_pending());
    assert_eq!(rivers(&h), before);

    settle_rivers(&mut h);
    assert_ne!(rivers(&h), before);
}

#[test]
#[ignore = "gpu"]
fn the_keyboard_shortcuts_undo_and_redo_a_stroke_of_each_mode() {
    use egui::{Key, Modifiers};
    use vale_terrain::{Elevation, Mode};
    let _gpu = one_gpu_test();
    let redo_keys = [
        (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
        (Modifiers::COMMAND, Key::Y),
    ];
    let modes = [Mode::Raise, Mode::Lower, Mode::Smooth, Mode::Flatten];
    for (i, mode) in modes.into_iter().enumerate() {
        let mut h = gpu_harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.state_mut().globe.brush.flatten_level = Some(Elevation::default().level(3000.0));
        h.run_steps(1);
        // A hill gives the smooth mode a slope.
        mouse_stroke(&mut h);
        settle(&mut h);
        h.state_mut().globe.brush.mode = mode;
        settle_canvas(&mut h);
        let under = place(&h, h.state().globe.rect.center());
        let before = (h.state().globe.map.sample(under), canvas_image(&mut h));
        mouse_stroke(&mut h);
        settle(&mut h);
        let after = (h.state().globe.map.sample(under), canvas_image(&mut h));
        assert_ne!(after.0, before.0, "{mode:?}");
        assert!(!h.state().globe.can_redo(), "{mode:?}");

        let check = |h: &mut Harness<'static, AppState>, want: &(u16, image::RgbaImage)| {
            assert_eq!(h.state().globe.map.sample(under), want.0, "{mode:?}");
            let image = canvas_image(h);
            assert!(image.as_raw() == want.1.as_raw(), "{mode:?}: the render");
        };
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        check(&mut h, &before);
        assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
        let (modifiers, key) = redo_keys[i % 2];
        h.key_press_modifiers(modifiers, key);
        h.step();
        check(&mut h, &after);
        assert!(!h.state().globe.can_redo(), "{mode:?}");

        // Two steps go back to the empty world.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        assert!(!h.state().globe.can_undo(), "{mode:?}");
        assert_eq!(h.state().globe.map.allocated_tiles(), 0, "{mode:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_shortcut_does_nothing_during_a_stroke() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let under = place(&h, c);
    let painted = h.state().globe.map.sample(under);
    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.step();
    assert!(h.state().globe.busy());
    button(&mut h, egui::PointerButton::Primary, c, false);
    settle(&mut h);
    assert!(h.state().globe.map.sample(under) >= painted);
    assert!(!h.state().globe.can_redo());
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_stroke_on_the_window_of_the_brush() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Erode);
    let brush = &mut h.state_mut().globe.brush;
    brush.size_points = 6.0;
    brush.strength_m = 3000.0;
    h.run_steps(2);
    let rivers =
        |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().bytes().to_vec();
    let before = (all_levels(&h), rivers(&h));

    // The stroke goes over the land of the island.
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(30.0, 10.0), c + Vec2::new(30.0, 10.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=30 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 30.0)));
        h.step();
        let window = h
            .state()
            .globe
            .erode_window()
            .expect("the window of the brush");
        assert!(window.cell < 4);
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(&mut h);
    let eroded = (all_levels(&h), rivers(&h));
    assert!(lowered(&before.0, &eroded.0) > 10_000);
    // The rivers of the view follow the new ground.
    assert!(eroded.1 != before.1);

    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(rivers(&h) == before.1);
    assert!(!h.state().globe.can_undo());

    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == eroded.0);
    assert!(rivers(&h) == eroded.1);
}

/// Draws a stroke of a brush mode along the line of `ridge_shot_place`,
/// and runs the frames until the brush is idle. Returns the time of the
/// longest frame after pen up, in milliseconds.
fn ridge_shot_stroke(h: &mut Harness<'static, AppState>, mode: Mode, radius_km: f64) -> f64 {
    use std::time::Instant;
    h.state_mut().globe.brush.mode = mode;
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=72 {
        let (lon, lat) = ridge_shot_place(f64::from(i) / 72.0);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: radius_km / world_km,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    let mut longest = 0.0f64;
    for _ in 0..400 {
        let at = Instant::now();
        h.step();
        longest = longest.max(at.elapsed().as_secs_f64() * 1000.0);
        let globe = &mut h.state_mut().globe;
        if globe.holding().is_some() {
            globe.apply_held();
        }
        if !h.state().globe.busy() {
            break;
        }
    }
    longest
}

/// Prints the times of an undo that starts while the save of a large
/// stroke runs, on a project with faces of 8,192 texels: the longest call
/// on the UI thread, and the time until the undo is in the world.
#[test]
#[ignore = "manual"]
fn manual_undo_during_the_save_of_a_large_stroke() {
    use std::time::Instant;
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    let ms = |at: Instant| at.elapsed().as_secs_f64() * 1000.0;
    for (name, mode, radius_km) in [
        ("ocean ridge", Mode::OceanRidge, 300.0),
        ("wide ocean ridge", Mode::OceanRidge, 900.0),
        ("raise", Mode::Raise, 60.0),
    ] {
        ridge_shot_stroke(&mut h, mode, radius_km);
        // The frame after pen up starts the save, and the undo follows it.
        h.state_mut().save_tick(false, Instant::now());
        h.state_mut().wait_steps = false;
        let start = Instant::now();
        h.state_mut().undo();
        let mut longest = ms(start);
        while h.state().stepping() {
            let at = Instant::now();
            h.state_mut().save_tick(false, Instant::now());
            longest = longest.max(ms(at));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let applied = ms(start);
        h.state_mut().wait_steps = true;
        let session = h.state_mut().session.as_mut().unwrap();
        let tiles = session.last_save().tiles_written;
        println!(
            "{name}: undo during the save of {tiles} tiles: longest call on the UI thread \
             {longest:.0} ms, undo in the world after {applied:.0} ms"
        );
        h.state_mut().redo();
        h.run_steps(5);
        h.state_mut().session.as_ref().unwrap().wait_for_save();
    }
}

/// Prints the times of the save and of the undo of an ocean ridge stroke and
/// of a paint stroke on a project with faces of 8,192 texels: the longest
/// frame after pen up, the save on the UI thread and to its end, the undo,
/// and the frames after the undo.
#[test]
#[ignore = "manual"]
fn manual_save_and_undo_times_of_a_large_stroke() {
    use std::time::Instant;
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    let ms = |at: Instant| at.elapsed().as_secs_f64() * 1000.0;
    for (name, mode, radius_km) in [
        ("ocean ridge", Mode::OceanRidge, 300.0),
        ("raise", Mode::Raise, 60.0),
    ] {
        let longest = ridge_shot_stroke(&mut h, mode, radius_km);
        // The save after the stroke, as the frame after pen up starts it.
        let at = Instant::now();
        h.state_mut().save_tick(false, Instant::now());
        let save = ms(at);
        let session = h.state_mut().session.as_mut().unwrap();
        session.wait_for_save();
        let thread = ms(at);
        let stats = session.last_save();
        let at = Instant::now();
        h.state_mut().undo();
        let undo = ms(at);
        let at = Instant::now();
        let mut frames = 0;
        for _ in 0..400 {
            h.step();
            frames += 1;
            let globe = &h.state().globe;
            if !globe.busy() && !globe.loading() {
                break;
            }
        }
        let after = ms(at);
        println!(
            "{name}: longest frame after pen up {longest:.0} ms, save on the UI thread \
             {save:.0} ms, save to its end {thread:.0} ms ({} tiles written), undo {undo:.0} ms, \
             {frames} frames after the undo in {after:.0} ms",
            stats.tiles_written
        );
        h.state_mut().redo();
        h.run_steps(5);
    }
}

/// Saves a picture of an Add stroke and a Subtract stroke on a held area of
/// the Basin mode and the Mountains mode, while the pen is down.
#[test]
#[ignore = "gpu"]
fn manual_area_band_while_the_pen_is_down() {
    let _gpu = one_gpu_test();
    let sample = |lon: f64, lat: f64| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(lon, lat)),
        flow: 0.5,
        radius: BASIN_RADIUS,
    };
    for mode in [Mode::Basin, Mode::Mountains] {
        for paint in [AreaPaint::Add, AreaPaint::Subtract] {
            let mut h = basin_harness(7);
            h.state_mut().globe.brush.mode = mode;
            h.run_steps(2);
            basin_stroke(&mut h, AreaPaint::Add, basin_area_samples());
            h.state_mut().globe.brush.area_paint = paint;
            h.state_mut().globe.pen_down();
            for j in 0..=40 {
                let s = sample(40.0, -50.0 + 1.5 * j as f64);
                h.state_mut().globe.pen_sample(s, std::time::Instant::now());
                h.step();
            }
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                h.step();
            }
            screenshot::save(&mut h, &format!("area-down-{mode:?}-{paint:?}"));
            h.state_mut().globe.pen_up();
        }
    }
}

/// Saves a picture of an Add stroke and a Subtract stroke of the Polygon
/// brush on a polygon layer, while the pen is down.
#[test]
#[ignore = "gpu"]
fn manual_polygon_brush_band_while_the_pen_is_down() {
    use vale_app::globe::combine::PolygonMode;
    use vale_store::{Feature, Geometry, GeometryKind};
    let _gpu = one_gpu_test();
    for mode in [PolygonMode::Add, PolygonMode::Subtract] {
        let mut doc = Document::sample();
        let id = doc.add_layer(GeometryKind::Polygon);
        for lon in [0.0, 45.0] {
            let ring = vec![
                [lon - 15.0, -15.0],
                [lon + 15.0, -15.0],
                [lon + 15.0, 15.0],
                [lon - 15.0, 15.0],
                [lon - 15.0, -15.0],
            ];
            let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
            assert!(doc.project.add_feature(id, feature));
        }
        let mut state = AppState::new(doc).unwrap();
        state.headless = true;
        state.select(Some(LayerRef::Vector(id)));
        let mut h = headless::ui_harness_on(state, (640.0, 480.0), 1.0, render_state());
        h.set_render_every_step(true);
        h.run_steps(3);
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(15.0, 0.0);
        globe.tool = Tool::PolygonBrush;
        h.run_steps(3);
        h.get_by_label(&format!("{mode:?}")).click();
        h.run_steps(3);
        assert_eq!(h.state().globe.line.polygon_mode, mode);
        h.state_mut().globe.line_down();
        for i in 0..=60 {
            let dir = lonlat_to_dir(5.0, -30.0 + f64::from(i) * 0.75);
            let globe = &mut h.state_mut().globe;
            let pos = globe.project(dir).unwrap();
            globe.line_sample(pos, Some(dir), 1.0);
            h.step();
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        screenshot::save(&mut h, &format!("polygon-brush-down-{mode:?}"));
        h.state_mut().globe.line_up();
    }
}

/// The levels of each tile of a heightmap, with the base level in a tile
/// that has no memory.
fn tile_levels(map: &vale_terrain::Heightmap) -> Vec<Vec<u16>> {
    let side = map.face_size().div_ceil(map.tile_size());
    let len = map.tile_size() * map.tile_size();
    (0..vale_terrain::FACES * side * side)
        .map(|i| {
            map.tile(i)
                .map_or_else(|| vec![map.base(); len], <[u16]>::to_vec)
        })
        .collect()
}

/// The tiles of `now` that differ from `want`, as keys.
fn differing_tiles(
    map: &vale_terrain::Heightmap,
    now: &[Vec<u16>],
    want: &[Vec<u16>],
) -> Vec<(usize, usize, usize)> {
    (0..now.len())
        .filter(|&i| now[i] != want[i])
        .map(|i| map.tile_key(i))
        .collect()
}

/// The heightmap of the globe equals `want`, and the project file holds
/// the same tiles.
fn assert_tiles(h: &Harness<'static, AppState>, want: &[Vec<u16>], what: &str) {
    let state = h.state();
    let map = &state.globe.map;
    let wrong = differing_tiles(map, &tile_levels(map), want);
    assert!(wrong.is_empty(), "{what}: tiles {wrong:?} differ");
    let session = state.session.as_ref().unwrap();
    session.wait_for_save();
    let file = session.load_map(&state.doc.project.rasters()[0]).unwrap();
    let wrong = differing_tiles(map, &tile_levels(&file), want);
    assert!(
        wrong.is_empty(),
        "{what}: tiles {wrong:?} of the file differ"
    );
}

/// The globe on the screen equals the globe after a new upload of the
/// heightmap.
fn assert_canvas_matches_map(h: &mut Harness<'static, AppState>, what: &str) {
    settle_canvas(h);
    let shown = lines::canvas_image(h);
    h.state_mut().globe.map.mark_reset();
    settle_canvas(h);
    let fresh = lines::canvas_image(h);
    let wrong = shown
        .pixels()
        .zip(fresh.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(wrong, 0, "{what}: {wrong} pixels differ from a new upload");
}

/// A stroke of `mode` along an arc from `lon0`, across many tiles.
fn stroke_across_tiles(h: &mut Harness<'static, AppState>, mode: Mode, lon0: f64) {
    h.state_mut().globe.brush.mode = mode;
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=40 {
        let t = f64::from(i) / 40.0;
        let (lon, lat) = (lon0 + 30.0 * t, 10.0 * (std::f64::consts::PI * t).sin());
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 250.0 / world_km,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    settle(h);
    h.state_mut().save_tick(false, std::time::Instant::now());
    h.state().session.as_ref().unwrap().wait_for_save();
    h.run_steps(2);
}

/// A harness with a project file that holds one height layer, with the
/// brush on and the globe near the stroke of `stroke_across_tiles`.
fn tiles_harness(dir: &std::path::Path) -> Harness<'static, AppState> {
    let mut state = state();
    state.session = Some(Session::open(&dir.join("project.gpkg"), &mut state.doc).unwrap());
    let spec = RasterSpec {
        name: "Height".to_string(),
        unit: vale_store::HEIGHT_UNIT.to_string(),
        min: -6000.0,
        max: 6000.0,
        face_size: 2048,
    };
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.save_waiting().unwrap();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.set_zoom(2.0);
    h.state_mut().globe.view.rot = GlobeView::centered(0.0, 0.0).rot;
    h
}

/// After a command buffer fails on the GPU, the stroke that waits for its
/// texels ends with no change, the brush stops, and the heightmap and the
/// project file keep the strokes before the failure.
#[test]
#[ignore = "gpu"]
fn a_gpu_failure_keeps_the_heightmap_and_the_file() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = tiles_harness(dir.path());
    let before = tile_levels(&h.state().globe.map);
    stroke_across_tiles(&mut h, Mode::Raise, -20.0);
    let first = tile_levels(&h.state().globe.map);
    assert_ne!(first, before, "the stroke changes the heightmap");

    // The pen goes up, the readback goes to the GPU, and then the GPU fails.
    h.state_mut().globe.brush.mode = Mode::Raise;
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=10 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-5.0 + f64::from(i), 0.0)),
            flow: 0.5,
            radius: 250.0 / world_km,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    h.state().globe.fail_gpu_for_test();
    settle(&mut h);
    h.state_mut().save_tick(false, std::time::Instant::now());
    assert_tiles(&h, &first, "after a GPU failure");

    stroke_across_tiles(&mut h, Mode::Raise, 0.0);
    assert_tiles(&h, &first, "after a stroke that follows a GPU failure");
}

/// An undo, or with `redo` a redo, of the project file.
fn file_step(h: &mut Harness<'static, AppState>, redo: bool) {
    if redo {
        h.state_mut().redo();
    } else {
        h.state_mut().undo();
    }
    for _ in 0..50 {
        h.state_mut().save_tick(false, std::time::Instant::now());
        h.step();
        if !h.state().stepping() && !h.state().globe.busy() {
            break;
        }
    }
    h.run_steps(3);
}

/// The readback at the end of a stroke brings back each tile of its
/// rectangle, so the strokes, their undo, and their redo keep the heights,
/// in the heightmap, in the project file, and on the globe.
#[test]
#[ignore = "gpu"]
fn strokes_across_tiles_keep_their_heights_through_undo_and_redo() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = tiles_harness(dir.path());

    let before = tile_levels(&h.state().globe.map);
    stroke_across_tiles(&mut h, Mode::Raise, -20.0);
    let first = tile_levels(&h.state().globe.map);
    assert_ne!(first, before, "the stroke changes the heightmap");
    assert_tiles(&h, &first, "after the first stroke");
    stroke_across_tiles(&mut h, Mode::Erode, -5.0);
    let second = tile_levels(&h.state().globe.map);
    assert_tiles(&h, &second, "after the second stroke");

    file_step(&mut h, false);
    assert_tiles(&h, &first, "after an undo");
    assert_canvas_matches_map(&mut h, "after an undo");
    file_step(&mut h, false);
    assert_tiles(&h, &before, "after two undos");
    file_step(&mut h, true);
    assert_tiles(&h, &first, "after a redo");
    file_step(&mut h, true);
    assert_tiles(&h, &second, "after two redos");
    assert_canvas_matches_map(&mut h, "after two redos");
}

#[test]
fn the_floor_and_the_ceiling_lock_the_ground_outside_them() {
    let mut brush = vale_app::globe::brush::BrushSettings::default();
    let (low, high) = (brush.level(-100.0), brush.level(100.0));
    assert!(!brush.locks(low) && !brush.locks(high));
    (brush.floor_on, brush.floor_m) = (true, 0.0);
    assert!(brush.locks(low) && !brush.locks(high));
    assert!(!brush.locks(brush.level(0.0)));
    brush.floor_on = false;
    (brush.ceiling_on, brush.ceiling_m) = (true, 0.0);
    assert!(!brush.locks(low) && brush.locks(high));
}

/// A harness with the wgpu renderer, a height layer, the Brush tool, and
/// the Raise mode, in `layout` and in a window of `size`.
fn layout_harness(layout: Layout, size: (f64, f64)) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    add_height(&mut state);
    state.set_layout(layout);
    state.globe.tool = Tool::Brush;
    let mut h = headless::ui_harness_on(state, size, 1.0, render_state());
    h.set_render_every_step(true);
    h.run_steps(3);
    choose_mode(&mut h, vale_terrain::Mode::Raise);
    h
}

/// The number of pixels of the frame in the color of the brush circle over
/// locked ground.
fn amber_pixels(h: &mut Harness<'static, AppState>) -> usize {
    let [r, g, b, _] = vale_app::ui::pad::theme::WARN.to_array();
    let near = |p: &image::Rgba<u8>| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs();
        d(p.0[0], r) + d(p.0[1], g) + d(p.0[2], b) < 40
    };
    h.render().unwrap().pixels().filter(|p| near(p)).count()
}

#[test]
#[ignore = "gpu"]
fn the_brush_circle_is_amber_over_locked_ground_and_the_trace_has_the_limits() {
    let _gpu = one_gpu_test();
    vale_app::trace::install();
    let layouts = [
        (Layout::Pad, (1194.0, 834.0)),
        (Layout::Desktop, (1440.0, 900.0)),
    ];
    for (layout, size) in layouts {
        let what = format!("{layout:?}");
        let mut h = layout_harness(layout, size);
        let c = h.state().globe.rect.center();
        let dir = h.state().globe.unproject(c).unwrap();
        h.event(egui::Event::PointerMoved(c));
        h.run_steps(2);
        assert!(!h.state().globe.locked(dir), "{what}");
        assert_eq!(amber_pixels(&mut h), 0, "{what}");

        // Ground below the floor and ground above the ceiling.
        let cases = [(Some(5000.0), None), (None, Some(-8000.0))];
        for (floor, ceiling) in cases {
            let what = format!("{what} {floor:?} {ceiling:?}");
            let brush = &mut h.state_mut().globe.brush;
            brush.floor_on = floor.is_some();
            brush.floor_m = floor.unwrap_or(0.0);
            brush.ceiling_on = ceiling.is_some();
            brush.ceiling_m = ceiling.unwrap_or(1000.0);
            h.run_steps(2);
            assert!(h.state().globe.locked(dir), "{what}");
            let amber = amber_pixels(&mut h);
            assert!(amber > 100, "{what}: {amber}");
            if floor.is_some() {
                screenshot::save(&mut h, &format!("locked-circle-{layout:?}"));
            }

            // The trace has the floor and the ceiling of the stroke.
            let dir = tempfile::tempdir().unwrap();
            vale_app::trace::start(dir.path()).unwrap();
            mouse_stroke(&mut h);
            settle(&mut h);
            let trace = std::fs::read_to_string(vale_app::trace::stop().unwrap()).unwrap();
            let begin = trace.lines().find(|l| l.contains("stroke.begin")).unwrap();
            assert!(begin.contains(&format!("{floor:?}")), "{begin}");
            assert!(begin.contains(&format!("{ceiling:?}")), "{begin}");
        }
    }
}
