//! The render of the globe.

use crate::*;

#[test]
#[ignore = "gpu"]
fn the_screenshot_draws_the_heightmap_on_the_globe() {
    let _gpu = one_gpu_test();
    let mut state = state();
    add_height(&mut state);
    show_as(&mut state, RasterDisplay::Grey);
    // A high patch in the middle of the face that looks at the eye.
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let n = state.globe.map.face_size();
    for y in n / 2 - 40..n / 2 + 40 {
        for x in n / 2 - 40..n / 2 + 40 {
            state.globe.map.set(0, x, y, u16::MAX);
        }
    }
    let (img, state) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/test-globe.png").unwrap();
    let rect = state.globe.rect;
    let at = |dx: f32, dy: f32| {
        let p = rect.center() + Vec2::new(dx, dy);
        img.get_pixel(p.x as u32, p.y as u32).0
    };
    let (patch, disk, outside) = (at(4.0, 4.0), at(150.0, 104.0), at(-600.0, 0.0));
    assert!(patch[0] > 240, "{patch:?}");
    assert!(disk[0] > 40 && disk[0] < 140, "{disk:?}");
    assert_eq!(disk[0], disk[1]);
    assert_ne!(outside, disk);
    assert!(state.composed.is_none());
}

#[test]
#[ignore = "gpu"]
fn a_translucent_line_has_one_alpha_at_a_corner_and_a_crossing() {
    let _gpu = one_gpu_test();
    for pixels_per_point in [1.0, 2.0] {
        check_translucent_line(pixels_per_point);
    }
}

fn check_translucent_line(pixels_per_point: f32) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.view = GlobeView::centered(10.0, 0.0);
    // An even red ground under the lines.
    let ground = state.doc.add_imported(
        geojson::read_str(
            "ground",
            r#"{"type":"Polygon","coordinates":[[[-40,-40],[60,-40],[60,40],[-40,40],[-40,-40]]]}"#,
        )
        .unwrap(),
    )[0];
    let style = &mut state.doc.entry_mut(ground).unwrap().style;
    style.set_fill(Some(Color::rgb(255, 0, 0)));
    style.set_stroke(None);
    // A line with a right angle at (0, 0), and a line that crosses itself.
    let lines = state.doc.add_imported(
        geojson::read_str(
            "lines",
            r#"{"type":"MultiLineString","coordinates":[[[-30,0],[0,0],[0,30]],[[30,-30],[50,-10],[50,-30],[30,-10]]]}"#,
        )
        .unwrap(),
    )[0];
    let style = &mut state.doc.entry_mut(lines).unwrap().style;
    style.set_fill(None);
    style.set_stroke(Some(Stroke::solid(Color::rgba(0, 0, 255, 128), 8.0)));

    let size = (1280.0, 800.0);
    let (img, state) = headless::ui_png(state, size, pixels_per_point.into()).unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save(format!(
        "../../target/app/test-globe-translucent-line-{pixels_per_point}x.png"
    ))
    .unwrap();
    let (rect, view) = (state.globe.rect, state.globe.view);
    let pixel = |p: Pos2| img.get_pixel(p.x as u32, p.y as u32).0;
    let at = |dir: V3| view.project(rect, dir).unwrap() * pixels_per_point;
    let middle = pixel(at(lonlat_to_dir(-15.0, 0.0)));
    // The line mixes with the ground.
    assert!(middle[0] > 80 && middle[0] < 180, "{middle:?}");
    assert!(middle[2] > 80 && middle[2] < 180, "{middle:?}");
    let even = |center: Pos2, what: &str| {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let p = pixel(center + Vec2::new(dx as f32, dy as f32));
                for c in 0..3 {
                    let d = (i32::from(p[c]) - i32::from(middle[c])).abs();
                    assert!(d <= 2, "{what} {dx} {dy}: {p:?} and {middle:?}");
                }
            }
        }
    };
    even(at(lonlat_to_dir(0.0, 0.0)), "corner");
    let (a, b) = (lonlat_to_dir(30.0, -30.0), lonlat_to_dir(50.0, -10.0));
    let (c, d) = (lonlat_to_dir(50.0, -30.0), lonlat_to_dir(30.0, -10.0));
    let crossing = normalize(cross(cross(a, b), cross(c, d)));
    let crossing = if crossing[0] < 0.0 {
        scale_v(crossing, -1.0)
    } else {
        crossing
    };
    even(at(crossing), "crossing");
    assert_eq!(pixel(at(slerp(a, b, 0.2))), middle);
}

#[test]
fn face_size_sets_the_heightmap_of_the_globe() {
    let args = Args::try_parse_from(["vale-app", "--face-size", "512", "--stroke-test"]).unwrap();
    assert!(args.stroke_test);
    let mut state = state();
    apply_globe(&args, &mut state.globe, FACE_SIZE).unwrap();
    assert_eq!(state.globe.map.face_size(), 512);
    assert_eq!(state.globe.stats.face_size, 512);

    let args = Args::try_parse_from(["vale-app"]).unwrap();
    apply_globe(&args, &mut state.globe, FACE_SIZE).unwrap();
    assert_eq!(state.globe.map.face_size(), FACE_SIZE);

    let args = Args::try_parse_from(["vale-app", "--face-size", "0"]).unwrap();
    assert!(apply_globe(&args, &mut state.globe, FACE_SIZE).is_err());
}

/// Worker threads compile the pipelines of the globe, so the frames on the
/// test thread create none, and the first frames draw the globe.
#[test]
#[ignore = "gpu"]
fn the_first_frame_of_the_globe_creates_no_pipeline_on_its_thread() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let image = canvas_image(&mut h);
    assert_eq!(compile::pipelines_on_this_thread(), 0);
    let (w, hh) = image.dimensions();
    assert_ne!(image.get_pixel(w / 2, hh / 2), image.get_pixel(2, 2));
}

/// A frame where the globe does not change copies the kept picture of the
/// globe, and draws none of its passes.
#[test]
#[ignore = "gpu"]
fn a_frame_where_the_globe_does_not_change_copies_the_globe_picture() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    settle(&mut h);
    let image = canvas_image(&mut h);
    let before = gpu::kept_stats(&render_state);
    assert!(before.full > 0, "{before:?}");
    // The pointer moves over the canvas, and only the UI changes.
    let c = h.state().globe.rect.center();
    h.event(egui::Event::PointerMoved(c + Vec2::new(5.0, 5.0)));
    h.run_steps(3);
    let after = gpu::kept_stats(&render_state);
    assert_eq!((after.full, after.partial), (before.full, before.partial));
    assert!(after.skipped >= before.skipped + 3, "{before:?} {after:?}");
    assert!(canvas_image(&mut h) == image);
}
