//! The tiles and the textures of the frames.

use crate::*;

#[test]
fn the_tiles_that_a_long_pan_leaves_behind_go() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.tile_cap = 30;
    let at = margin(&h);
    pinch(&mut h, at, 100.0, 400.0, 0.0, Vec2::ZERO);
    settle(&mut h);
    let id = frame(&h, 0).id;
    let renders = h.state().atlas.tile_renders();
    for step in 0..4 {
        h.state_mut().atlas.view.offset -= vec2(500.0, 0.0);
        settle(&mut h);
        let count = h.state().atlas.tile_count();
        assert!(count <= 30, "step {step}: {count}");
        assert_eq!(h.state().atlas.frame_paint(id).unwrap().blank, 0);
    }
    assert!(h.state().atlas.tile_renders() > renders);
}

#[test]
fn a_fast_two_finger_pan_shows_no_blank_square() {
    let mut h = zoomed_pad(4.0);
    h.state_mut().atlas.tile_cap = 30;
    let id = frame(&h, 0).id;
    let (a, b) = (pos2(500.0, 500.0), pos2(700.0, 500.0));
    touch(&mut h, 1, egui::TouchPhase::Start, a, None);
    h.step();
    touch(&mut h, 2, egui::TouchPhase::Start, b, None);
    h.step();
    for i in 1..=30 {
        let d = -vec2(40.0, 25.0) * i as f32;
        touch(&mut h, 1, egui::TouchPhase::Move, a + d, None);
        touch(&mut h, 2, egui::TouchPhase::Move, b + d, None);
        h.step();
        let painted = h.state().atlas.frame_paint(id).unwrap();
        assert_eq!(painted.blank, 0, "step {i}: {painted:?}");
    }
    let d = -vec2(40.0, 25.0) * 30.0;
    touch(&mut h, 2, egui::TouchPhase::End, b + d, None);
    h.step();
    touch(&mut h, 1, egui::TouchPhase::End, a + d, None);
    h.step();
}

#[test]
fn a_change_of_the_content_of_a_frame_renders_its_tiles_again() {
    let mut h = zoomed_pad(3.0);
    let id = frame(&h, 0).id;
    let composes = h.state().atlas.composes;
    let renders = h.state().atlas.tile_renders();
    atlas::set_graticule_color(h.state_mut(), id, [255, 0, 0, 255]);
    h.step();
    assert_eq!(h.state().atlas.composes, composes + 1);
    // The old tiles show until the new tiles are ready.
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert!(painted.previous > 0, "{painted:?}");
    assert_eq!(painted.blank, 0);
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!(painted.previous, 0);
    assert_eq!(painted.blank, 0);
    assert!(h.state().atlas.tile_renders() > renders + 8);
    assert_eq!(h.state().atlas.composes, composes + 1);
}

#[test]
fn a_quick_run_of_changes_shows_the_old_tiles_and_not_the_overview() {
    let mut h = zoomed_pad(3.0);
    let id = frame(&h, 0).id;
    for i in 0..12u8 {
        atlas::set_graticule_color(h.state_mut(), id, [255, 20 * i, 0, 255]);
        h.step();
        let painted = h.state().atlas.frame_paint(id).unwrap();
        assert_eq!(painted.overview, 0, "step {i}: {painted:?}");
        assert_eq!(painted.blank, 0, "step {i}");
    }
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!(painted.previous, 0);
    assert_eq!(painted.overview, 0);
}

#[test]
fn a_pass_of_the_ui_renders_eight_tiles_at_most() {
    let mut h = zoomed_pad(3.0);
    let id = frame(&h, 0).id;
    let renders = h.state().atlas.tile_renders();
    atlas::set_graticule_color(h.state_mut(), id, [0, 0, 255, 255]);
    h.step();
    // The overviews of the new lists take a part of the eight renders.
    let first = h.state().atlas.tile_renders() - renders;
    assert!((1..8).contains(&first), "{first}");
    assert!(h.ctx.has_requested_repaint());
    h.step();
    assert!(h.state().atlas.tile_renders() > renders + first);
}

#[test]
fn the_texture_of_a_frame_is_on_whole_pixels() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.view.zoom = 1.37;
    h.state_mut().atlas.view.offset = vec2(13.3, -7.9);
    h.run_steps(3);
    let rects = h.state().atlas.texture_rects();
    assert!(!rects.is_empty());
    for r in rects {
        // Whole pixels, up to the rounding of a float.
        for v in [r.min.x, r.min.y, r.max.x, r.max.y] {
            assert!((v - v.round()).abs() < 1e-3, "{r:?}");
        }
    }
}

#[test]
fn the_texture_of_a_frame_holds_the_whole_neatline() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 1).id;
    let width = 8.0;
    let set = |h: &mut Pad, on: bool| {
        let frame = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
        frame.neatline.width = width;
        frame.neatline.on = on;
    };
    set(&mut h, true);
    h.run_steps(3);
    let place = h.state().atlas.place.unwrap();
    let bbox = place.rect_to_screen(shape_bbox(&frame(&h, 1).shape));
    let reach = |h: &Pad| {
        let r = h.state().atlas.list_bounds(id).unwrap();
        bbox.min.x - r.min.x
    };
    // Half the width of the neatline is outside the shape.
    assert!(reach(&h) >= width as f32 / 2.0, "{}", reach(&h));
    set(&mut h, false);
    h.run_steps(3);
    assert!(reach(&h) < 1.0);
}

#[test]
fn a_tap_of_two_fingers_undoes_and_a_tap_of_three_redoes_in_the_atlas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    // A tap lasts less than 0.3 seconds, and a step of the harness is short.
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .with_step_dt(0.01)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), s);
    h.run_steps(3);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    assert_eq!(open_page(&h).frames.len(), 2);

    let empty = pos2(100.0, 715.0);
    fingers_tap(&mut h, 2, empty);
    assert_eq!(open_page(&h).frames.len(), 1);
    fingers_tap(&mut h, 3, empty);
    assert_eq!(open_page(&h).frames.len(), 2);

    // Command+Z and Shift+Command+Z do the same.
    let key = |h: &mut Pad, modifiers| {
        h.event(egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.run_steps(3);
    };
    key(&mut h, Modifiers::COMMAND);
    assert_eq!(open_page(&h).frames.len(), 1);
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(open_page(&h).frames.len(), 2);
}

/// The UI of the atlas with a frame and a scale bar, with or without the GPU
/// renderer of the maps. Returns the picture and the number of textures that
/// the GPU drew.
fn atlas_picture(gpu: bool) -> (image::RgbaImage, usize) {
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let render_state = egui_kittest::wgpu::create_render_state(
        setup,
        eframe::egui_wgpu::RendererOptions::PREDICTABLE,
    );
    let mut s = labeled_state();
    if gpu {
        s.map_renderer = Some(MapRenderer::new(&render_state).expect("the device has compute"));
    }
    let mut h = vale_app::headless::ui_harness_on(s, (1194.0, 834.0), 1.0, render_state);
    h.set_render_every_step(true);
    h.run_steps(3);
    atlas::add_frame(h.state_mut());
    atlas::add_item(h.state_mut(), ItemKind::ScaleBar);
    h.run_steps(4);
    let drawn = h.state().atlas.gpu_textures();
    (h.render().unwrap(), drawn)
}

#[test]
#[ignore = "gpu"]
fn gpu_vello_draws_the_atlas_with_the_pixels_of_the_cpu() {
    let _gpu = one_gpu_test();
    let (cpu, none) = atlas_picture(false);
    let (gpu, drawn) = atlas_picture(true);
    assert_eq!(none, 0);
    // The map of the frame and the scale bar.
    assert_eq!(drawn, 2);
    std::fs::create_dir_all("../../target/app").unwrap();
    gpu.save("../../target/app/test-atlas-gpu.png").unwrap();
    let differ = cpu
        .pixels()
        .zip(gpu.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(x, y)| x.abs_diff(y) > 16))
        .count();
    let part = differ as f64 / f64::from(cpu.width() * cpu.height());
    // Only the antialiasing of some edges differs.
    assert!(part < 0.002, "{differ} pixels differ");
}

#[test]
#[ignore = "gpu"]
fn a_start_in_the_atlas_has_glass_widgets() {
    let _gpu = one_gpu_test();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state(), (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    // The handle of the dock and the other widgets read the glass of this
    // frame, with no frame of the globe before it.
    assert!(vale_app::ui::pad::widgets::is_glass(&h.ctx));
}

#[test]
fn freeing_the_caches_of_the_atlas_takes_the_tiles_and_the_next_pass_makes_them_again() {
    let mut h = inset_pad(BOARDS[0]);
    settle(&mut h);
    assert!(h.state().atlas.tile_count() > 0);
    h.state_mut().free_atlas_caches();
    assert_eq!(h.state().atlas.tile_count(), 0);
    assert_eq!(h.state().atlas.mask_count(), 0);
    settle(&mut h);
    assert!(h.state().atlas.tile_count() > 0);
}

#[test]
fn a_report_of_low_memory_frees_the_caches_one_time() {
    let mut h = inset_pad(BOARDS[0]);
    settle(&mut h);
    assert!(h.state().atlas.tile_count() > 0);
    h.state().system.warn_memory();
    h.state_mut().poll_system();
    assert_eq!(h.state().atlas.tile_count(), 0);
    assert_eq!(h.state().atlas.mask_count(), 0);
    settle(&mut h);
    assert!(h.state().atlas.tile_count() > 0);
    h.state_mut().poll_system();
    assert!(h.state().atlas.tile_count() > 0);
}
