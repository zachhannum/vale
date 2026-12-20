//! The start of the app, and the rotation and the zoom of the globe.

use crate::*;

fn wheel(h: &mut Harness<'static, AppState>, unit: egui::MouseWheelUnit, delta: Vec2) {
    h.event(egui::Event::MouseWheel {
        unit,
        delta,
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
}

#[test]
fn the_app_opens_on_the_globe() {
    let args = Args::try_parse_from(["vale-app"]).unwrap();
    assert_eq!(args.workspace, Workspace::Globe);
    let h = harness();
    let s = h.state();
    assert_eq!(s.workspace, Workspace::Globe);
    assert!(s.composed.is_none());
    // The globe has the full width, with no side panels.
    assert_eq!(s.globe.rect.width(), 1280.0);
    assert!(h.query_by_label("Projection").is_none());
}

#[test]
fn the_atlas_is_reachable() {
    let mut h = harness();
    h.get_by_label("Atlas").click();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(s.workspace, Workspace::Atlas);
    assert!(s.atlas.place.is_some());
    assert!(h.query_by_label(vale_app::ui::panels::ADD_MENU).is_some());
    h.get_by_label("Globe").click();
    h.run_steps(2);
    assert_eq!(h.state().workspace, Workspace::Globe);

    for name in ["atlas", "map"] {
        let args = Args::try_parse_from(["vale-app", "--workspace", name]).unwrap();
        assert_eq!(args.workspace, Workspace::Atlas);
    }
}

#[test]
fn look_at_and_zoom_set_the_globe_view() {
    let args = Args::try_parse_from(["vale-app", "--look-at", "40,-30", "--zoom", "3"]).unwrap();
    let mut view = GlobeView::centered(0.0, 0.0);
    apply_globe_view(&args, &mut view).unwrap();
    assert_eq!(view.zoom, 3.0);
    let center = view.rot.inv_mul_vec([0.0, 0.0, 1.0]);
    assert!(angle(center, lonlat_to_dir(40.0, -30.0)) < 1e-9);
}

#[test]
fn a_mouse_drag_rotates_with_each_button() {
    for which in [
        egui::PointerButton::Primary,
        egui::PointerButton::Secondary,
        egui::PointerButton::Middle,
    ] {
        let mut h = harness();
        let grabbed = place(&h, A);
        button(&mut h, which, A, true);
        h.run_steps(1);
        h.event(egui::Event::PointerMoved(B));
        h.run_steps(1);
        button(&mut h, which, B, false);
        h.run_steps(1);
        assert!(off(&h, grabbed, B) < 0.05, "{which:?}");
        assert_eq!(h.state().globe.view.zoom, 1.0);
        assert!(!h.state().globe.nav.active());
    }
}

#[test]
fn a_shift_drag_twists_about_the_middle() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let middle = place(&h, center);
    let from = center + Vec2::new(100.0, 0.0);
    let to = center + Vec2::new(0.0, 100.0);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.run_steps(1);
    h.event(egui::Event::PointerMoved(to));
    h.run_steps(1);
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.run_steps(1);
    assert!(off(&h, middle, center) < 0.05);
    // A quarter turn clockwise on screen: north was up and now points right.
    let up = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(up, before) < 1e-6);
}

#[test]
fn the_wheel_zooms_about_the_pointer() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    wheel(&mut h, egui::MouseWheelUnit::Line, Vec2::new(0.0, 3.0));
    h.run_steps(30);
    assert!(h.state().globe.view.zoom > 1.1);
    assert!(off(&h, under, A) < 0.05);
}

#[test]
fn a_trackpad_scroll_rotates() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    wheel(&mut h, egui::MouseWheelUnit::Point, B - A);
    h.run_steps(30);
    assert_eq!(h.state().globe.view.zoom, 1.0);
    assert!(off(&h, under, B) < 1.0, "{}", off(&h, under, B));
}

#[test]
fn a_trackpad_pinch_zooms_about_the_pointer() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    h.event(egui::Event::Zoom(1.5));
    h.run_steps(2);
    assert!((h.state().globe.view.zoom - 1.5).abs() < 1e-6);
    assert!(off(&h, under, A) < 0.05);
}

#[test]
fn a_trackpad_rotate_gesture_twists_about_the_pointer() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let under = place(&h, center);
    h.hover_at(center);
    h.run_steps(1);
    // egui counts a clockwise turn as positive.
    h.event(egui::Event::Rotate(std::f32::consts::FRAC_PI_2));
    h.run_steps(2);
    assert!(off(&h, under, center) < 0.05);
    let right = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let up_before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(right, up_before) < 1e-6);
}

#[test]
fn one_finger_rotates() {
    let mut h = harness();
    let grabbed = place(&h, A);
    first_finger(&mut h, egui::TouchPhase::Start, A);
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::Move, B);
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::End, B);
    h.run_steps(2);
    assert!(off(&h, grabbed, B) < 0.05);
    assert!(!h.state().globe.nav.active());
}

#[test]
fn two_fingers_zoom_and_twist() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let middle = place(&h, center);
    first_finger(
        &mut h,
        egui::TouchPhase::Start,
        center - Vec2::new(50.0, 0.0),
    );
    h.run_steps(1);
    touch(
        &mut h,
        2,
        egui::TouchPhase::Start,
        center + Vec2::new(50.0, 0.0),
    );
    h.run_steps(1);
    // Twice as far apart, and a quarter turn clockwise on screen.
    first_finger(
        &mut h,
        egui::TouchPhase::Move,
        center - Vec2::new(0.0, 100.0),
    );
    touch(
        &mut h,
        2,
        egui::TouchPhase::Move,
        center + Vec2::new(0.0, 100.0),
    );
    h.run_steps(1);
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
    assert!(off(&h, middle, center) < 0.05);
    let right = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let up_before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(right, up_before) < 1e-6);
}

/// Two taps of one finger at `pos`. The second touch drags by `drag` before
/// it lifts.
fn double_tap_and_drag(h: &mut Harness<'static, AppState>, pos: Pos2, drag: Vec2) {
    use egui::TouchPhase::{End, Move, Start};
    first_finger(h, Start, pos);
    h.run_steps(1);
    first_finger(h, End, pos);
    h.run_steps(1);
    first_finger(h, Start, pos);
    h.run_steps(1);
    for i in 1..=4 {
        first_finger(h, Move, pos + drag * (i as f32 / 4.0));
        h.run_steps(1);
    }
    first_finger(h, End, pos + drag);
    h.run_steps(2);
}

#[test]
fn a_double_tap_zooms_in_and_a_double_tap_and_drag_up_zooms_out() {
    let mut h = harness_with_step(0.01);
    let grabbed = place(&h, A);
    double_tap_and_drag(&mut h, A, Vec2::ZERO);
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
    assert!(off(&h, grabbed, A) < 0.05);
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, -100.0));
    assert!((h.state().globe.view.zoom - 1.0).abs() < 1e-6);
    // The finger of the drag does not turn the globe.
    assert!(off(&h, grabbed, A) < 0.05);
}

#[test]
fn a_double_tap_does_not_zoom_with_the_measure_tool_and_a_drag_does() {
    let mut h = harness_with_step(0.01);
    h.state_mut().globe.tool = Tool::Measure;
    double_tap_and_drag(&mut h, A, Vec2::ZERO);
    assert_eq!(h.state().globe.view.zoom, 1.0);
    h.run_steps(50);
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, 100.0));
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
}

#[test]
fn a_double_tap_and_drag_zooms_the_flat_view() {
    let mut h = harness_with_step(0.01);
    h.state_mut().globe.world_view = vale_app::globe::WorldView::Flat;
    h.run_steps(2);
    let before = h.state().globe.flat.zoom;
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, 100.0));
    let zoom = h.state().globe.flat.zoom;
    assert!((zoom / before - 2.0).abs() < 1e-6, "{before} {zoom}");
}

#[test]
fn a_touch_on_the_tool_bar_does_not_move_the_globe() {
    let mut h = harness();
    let before = h.state().globe.view;
    first_finger(&mut h, egui::TouchPhase::Start, Pos2::new(600.0, 10.0));
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::Move, Pos2::new(650.0, 300.0));
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::End, Pos2::new(650.0, 300.0));
    h.run_steps(1);
    assert_eq!(h.state().globe.view, before);
}

#[test]
#[ignore = "gpu"]
fn navigate_is_unchanged_with_the_brush_tool_off() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    assert_eq!(h.state().globe.tool, Tool::Pan);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));
    let grabbed = place(&h, from);
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.run_steps(3);
    assert!(off(&h, grabbed, to) < 0.05);
    // A pen also rotates.
    let grabbed = place(&h, from);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, to, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    h.run_steps(3);
    assert!(off(&h, grabbed, to) < 0.05);

    let globe = &h.state().globe;
    assert!(!globe.busy());
    assert!(globe.stats.last().is_none());
    assert_eq!(globe.map.allocated_tiles(), 0);
    assert!(!globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn the_zoom_test_zooms_in_and_out_and_gives_the_frame_time() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let zoom = h.state().globe.view.zoom;
    h.state_mut().globe.start_zoom_test(0.5);
    let mut deepest = zoom;
    for _ in 0..10_000 {
        if !h.state().globe.zoom_testing() {
            break;
        }
        h.run_steps(1);
        deepest = deepest.max(h.state().globe.view.zoom);
    }
    let globe = &h.state().globe;
    assert!(!globe.zoom_testing());
    assert!(deepest > zoom * 10.0, "{deepest}");
    assert_eq!(globe.view.zoom, zoom);
    let report = globe.zoom_report.as_deref().unwrap();
    assert!(report.contains(" frames, mean "), "{report}");
    h.run_steps(2);
    assert!(h.query_by_label("Zoom test").is_some());
}

#[test]
#[ignore = "gpu"]
fn with_the_queue_a_finger_rotates_the_pen_paints_and_a_palm_does_nothing() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));

    let grabbed = place(&h, from);
    first_finger(&mut h, egui::TouchPhase::Start, from);
    h.step();
    first_finger(&mut h, egui::TouchPhase::Move, to);
    h.step();
    first_finger(&mut h, egui::TouchPhase::End, to);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    assert!(h.state().globe.stats.last().is_none());

    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);
    queue.push([pen_event(PenPhase::Down, from, 1.0)]);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    // A palm comes down and moves.
    let palm = c + Vec2::new(60.0, 90.0);
    touch(&mut h, 7, egui::TouchPhase::Start, palm);
    queue.push([pen_event(PenPhase::Move, c, 1.01)]);
    first_touch(&mut h, egui::TouchPhase::Move, c, Some(0.5));
    h.step();
    touch(
        &mut h,
        7,
        egui::TouchPhase::Move,
        palm + Vec2::new(30.0, -50.0),
    );
    queue.push([pen_event(PenPhase::Up, to, 1.02)]);
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    h.step();
    touch(&mut h, 7, egui::TouchPhase::End, palm);
    settle(&mut h);

    let globe = &h.state().globe;
    assert_eq!(globe.view, view);
    assert_eq!(globe.nav.palms, 1);
    assert!(globe.map.sample(under) > base);
    assert_eq!(globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn the_detail_changes_with_no_jump_while_the_view_zooms() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    // The places under the middle pixels at the first zoom.
    let img = canvas_image(&mut h);
    let pixels = middle_pixels(&img);
    let dirs: Vec<V3> = pixels.iter().map(|&(x, y)| pixel_dir(&h, x, y)).collect();
    let mut levels = Vec::new();
    let mut fields: Vec<Vec<f64>> = Vec::new();
    let mut zoom = 1.0;
    while zoom < 2.2 {
        h.state_mut().globe.view.zoom = zoom;
        let img = canvas_image(&mut h);
        // The display shows the field at each zoom.
        assert_shows_field(&h, &img, id);
        let globe = &h.state().globe;
        levels.push(globe.smoothing_level(id));
        fields.push(
            dirs.iter()
                .map(|d| globe.shown_field(id, *d).unwrap() * 255.0)
                .collect(),
        );
        zoom *= 1.03;
    }
    // The levels cross a whole level.
    let (first, last) = (levels[0], *levels.last().unwrap());
    assert!(first > 1.5 && last < 1.0, "{first} {last}");
    // A step of the zoom changes the level by log2(1.03), so a place
    // changes by that part of the grey range at most.
    let limit = 1.03f64.log2() * 255.0;
    let mut total = 0.0;
    for pair in fields.windows(2) {
        for (a, b) in pair[0].iter().zip(&pair[1]) {
            let step = (a - b).abs();
            assert!(step <= limit, "a step of {step}, limit {limit}");
            total += step;
        }
    }
    assert!(total > 50.0, "{total}");
}

/// Makes sure that the coarse levels of the smooth field keep the mean of
/// the ground. A tail of texels one level above sea level, with less than
/// half of the texels raised, is sea at each level. A far zoom reads the
/// coarse levels. `VALE_SCREENSHOTS` saves the far and the near view.
#[test]
#[ignore = "gpu"]
fn a_far_zoom_keeps_a_sparse_tail_of_raised_texels_below_the_coast() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness_of(render_state(), 1.0, 4096);
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    h.state_mut().globe.preview.graticule = false;
    let elevation = Elevation::default();
    let sea = elevation.level(0.0);
    let land = h
        .state()
        .globe
        .map
        .bands
        .color_at(elevation.meters(sea + 1));
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    let middle = lonlat_to_dir(4.0, 0.0);
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let a = angle(map.texel_dir(face, x, y), middle).to_degrees() / 12.0;
                // Up to 35 % of the texels one level above sea level.
                let p = 0.35 * (-a * a).exp();
                let mut z = ((face * n + y) * n + x) as u64;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
                let r = ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
                map.set(face, x, y, sea + u16::from(r < p));
            }
        }
    }
    for zoom in [1.0, 16.0] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(4.0, 0.0);
        globe.view.zoom = zoom;
        load(&mut h);
        screenshot::save(&mut h, &format!("sparse-tail-zoom-{zoom}"));
    }
    let globe = &mut h.state_mut().globe;
    globe.view.zoom = 1.0;
    load(&mut h);
    let img = canvas_image(&mut h);
    let raised = img
        .pixels()
        .filter(|p| close([p[0], p[1], p[2]], land))
        .count();
    assert!(raised < 20, "{raised} pixels of land");
}
