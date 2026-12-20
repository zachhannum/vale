//! The display of the heights: the ramp, the gradient, and the preview.

use crate::*;

#[test]
#[ignore = "gpu"]
fn the_ramp_has_separate_colors_above_and_below_sea_level() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = &mut h.state_mut().globe.map.bands;
    two_bands(bands, [0, 0, 200], [200, 0, 0]);
    for meters in [-5000.0, -1500.0, -100.0] {
        let [r, g, b] = color_at(&mut h, meters);
        assert!(r <= 2 && g <= 2 && b >= 98, "{meters}: {:?}", [r, g, b]);
    }
    for meters in [100.0, 1500.0, 5000.0] {
        let [r, g, b] = color_at(&mut h, meters);
        assert!(r >= 98 && g <= 2 && b <= 2, "{meters}: {:?}", [r, g, b]);
    }
    // Ground at 0 m is sea.
    let [r, _, b] = color_at(&mut h, 0.0);
    assert!(r <= 2 && b >= 98, "{:?}", [r, b]);
}

#[test]
#[ignore = "gpu"]
fn the_preview_shows_the_color_of_the_band() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = h.state().globe.map.bands.bands();
    for meters in [-3000.0, -150.0, 300.0, 1500.0, 4500.0] {
        let band = bands.iter().find(|b| b.min <= meters && meters < b.max);
        let color = color_at(&mut h, meters);
        assert!(close(color, band.unwrap().color), "{meters}: {color:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_grey_display_shows_the_plain_greyscale() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let [r, g, b] = color_at(&mut h, 1500.0);
    assert!(r != g || g != b);
    h.get_by_label("Grey").click();
    h.step();
    let grey = middle(&mut h);
    let level = (f32::from(Elevation::default().level(1500.0)) / 65535.0 * 255.0).round() as u8;
    assert!(close(grey, [level; 3]), "{grey:?}");
    h.get_by_label("Bands").click();
    h.step();
    assert_eq!(middle(&mut h), [r, g, b]);
}

#[test]
#[ignore = "gpu"]
fn the_gradient_display_has_a_smooth_ramp() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    // Two heights in the band from 1000 m to 2000 m.
    let (low, high) = (color_at(&mut h, 1200.0), color_at(&mut h, 1800.0));
    assert_eq!(low, high);
    // The choice of the display has the name of the gradient control.
    let role = egui::accesskit::Role::Button;
    h.get_by_role_and_label(role, "Gradient").click();
    h.step();
    let id = h.state().shown_raster().unwrap().id;
    let display = h.state().doc.project.raster(id).unwrap().display;
    assert_eq!(display, RasterDisplay::Gradient);
    let (low, high) = (color_at(&mut h, 1200.0), color_at(&mut h, 1800.0));
    assert_ne!(low, high);
    let map = h.state().globe.map.bands.clone();
    let bands = map.bands();
    let band = |m: f64| *bands.iter().find(|b| b.min <= m && m < b.max).unwrap();
    // The color at the middle of a band is the color of the band, and the
    // color between two middles follows the blend.
    for meters in [1500.0, 1200.0, 1800.0, 2400.0, 2600.0, -1500.0, -600.0] {
        let shown = color_at(&mut h, meters);
        let want = band(meters).gradient_at(meters);
        assert!(close(shown, want), "{meters}: {shown:?} and {want:?}");
    }
    assert!(close(color_at(&mut h, 1500.0), band(1500.0).color));
    // An inner edge has no step.
    let (below, above) = (color_at(&mut h, 1999.0), color_at(&mut h, 2001.0));
    assert!(close(below, above), "{below:?} and {above:?}");
    // From an end of the range to the middle of the band at that end, the
    // color does not change.
    let colors = map.colors();
    for meters in [-5900.0, -5100.0] {
        assert!(close(color_at(&mut h, meters), colors[0]), "{meters}");
    }
    for meters in [5100.0, 5900.0] {
        assert!(close(color_at(&mut h, meters), colors[colors.len() - 1]));
    }
    // Sea level is a hard edge between the two bands next to it.
    let sea = map.sea().unwrap();
    assert!(close(color_at(&mut h, 1.0), colors[sea]));
    assert!(close(color_at(&mut h, -1.0), colors[sea - 1]));
}

#[test]
#[ignore = "gpu"]
fn a_change_of_a_stop_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let before = color_at(&mut h, 300.0);
    // The frame that changes the stop also draws the globe.
    let frame = |h: &mut Harness<'static, AppState>| {
        h.step();
        let rect = h.state().globe.rect;
        let img = h.render().unwrap();
        let c = rect.center();
        let p = img.get_pixel(c.x as u32, c.y as u32).0;
        [p[0], p[1], p[2]]
    };
    // The stop at 200 m colors the band at 300 m.
    let bands = &mut h.state_mut().globe.map.bands;
    let index = bands.stops().iter().position(|s| s.value == 200.0).unwrap();
    assert!(bands.remove(index));
    let removed = frame(&mut h);
    assert_ne!(removed, before);
    // The new band from 250 m keeps the color until it gets its own.
    let bands = &mut h.state_mut().globe.map.bands;
    let added = bands.add(250.0).unwrap();
    assert_eq!(frame(&mut h), removed);
    h.state_mut().globe.map.bands.set_color(added, [255, 0, 0]);
    let shown = frame(&mut h);
    assert_ne!(shown, removed);
    h.state_mut().globe.map.bands.move_to(added, 400.0);
    let moved = frame(&mut h);
    assert_ne!(moved, shown);
}

#[test]
fn the_gradient_adds_moves_and_removes_a_stop() {
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let count = h.state().globe.map.bands.stops().len();
    // The choice of the display, a button, has the same name.
    let role = egui::accesskit::Role::Unknown;
    let rect = h.get_by_role_and_label(role, GRADIENT).rect();
    let bands = Bands::default();
    let x = |meters: f64| stop_x(rect, &DESKTOP, &bands, meters);
    let on_bar = |meters: f64| Pos2::new(x(meters), rect.top() + DESKTOP.bar / 2.0);
    let handle = |meters: f64| Pos2::new(x(meters), rect.top() + DESKTOP.bar + 6.0);
    let stops = |h: &Harness<'static, AppState>| h.state().globe.map.bands.stops().to_vec();

    button(&mut h, egui::PointerButton::Primary, on_bar(5000.0), true);
    h.step();
    button(&mut h, egui::PointerButton::Primary, on_bar(5000.0), false);
    h.step();
    let added = stops(&h);
    assert_eq!(added.len(), count + 1);
    let index = count - 1;
    assert!((added[index].value - 5000.0).abs() < 80.0, "{added:?}");
    assert_eq!(h.state().globe.preview.selected, Some((id, index)));

    // A sideways drag on the handle moves the stop.
    button(&mut h, egui::PointerButton::Primary, handle(5000.0), true);
    h.step();
    for meters in [4600.0, 4300.0, 4100.0] {
        h.event(egui::Event::PointerMoved(handle(meters)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, handle(4100.0), false);
    h.step();
    let moved = stops(&h)[index].value;
    assert!((moved - 4100.0).abs() < 80.0, "{moved}");
    assert_eq!(stops(&h).len(), count + 1);

    // Sea level stays.
    let sea = h.state().globe.map.bands.sea().unwrap();
    button(&mut h, egui::PointerButton::Primary, handle(0.0), true);
    h.step();
    h.event(egui::Event::PointerMoved(handle(-3000.0)));
    h.step();
    button(&mut h, egui::PointerButton::Primary, handle(-3000.0), false);
    h.step();
    assert_eq!(stops(&h)[sea].value, 0.0);

    // A click on the selected stop clears the selection, and the next
    // click selects the stop again.
    for selected in [None, Some((id, index))] {
        button(&mut h, egui::PointerButton::Primary, handle(moved), true);
        h.step();
        button(&mut h, egui::PointerButton::Primary, handle(moved), false);
        h.step();
        assert_eq!(h.state().globe.preview.selected, selected);
    }
    h.get_by_label(vale_app::ui::elevation::REMOVE)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::elevation::REMOVE).click();
    h.step();
    assert_eq!(stops(&h).len(), count);
}

#[test]
#[ignore = "gpu"]
fn no_seam_shows_at_a_face_edge_or_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    assert_no_seam(RasterDisplay::Grey);
}

#[test]
#[ignore = "gpu"]
fn the_gradient_shows_no_seam_at_a_face_edge_or_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    assert_no_seam(RasterDisplay::Gradient);
}

/// Makes sure that the globe shows no seam at the 8 corners and at the
/// middles of the 12 edges of the cube, in a display. The bands are grey,
/// so the colors of the Gradient display are near the Grey display.
fn assert_no_seam(display: RasterDisplay) {
    const N: usize = 16;
    const ZOOM: f64 = 15.0;
    let mut h = gpu_harness_of(render_state(), 1.0, N);
    show_as(h.state_mut(), display);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    grey_bands(&mut globe.map.bands);
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                globe.map.set(face, x, y, noise(face, x, y));
            }
        }
    }
    // The 8 corners and the middles of the 12 edges.
    let mut places = Vec::new();
    for x in [-1.0, 0.0, 1.0f64] {
        for y in [-1.0, 0.0, 1.0f64] {
            for z in [-1.0, 0.0, 1.0f64] {
                if x.abs() + y.abs() + z.abs() >= 2.0 {
                    places.push([x, y, z]);
                }
            }
        }
    }
    assert_eq!(places.len(), 20);
    // The filter changes the height by one texel step over one texel at most.
    // A seam is a jump of a large part of a texel step in one pixel.
    for [x, y, z] in places {
        let lat = z.atan2(x.hypot(y)).to_degrees();
        let lon = y.atan2(x).to_degrees();
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = ZOOM;
        let img = canvas_image(&mut h);
        let texel = h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2
            / N as f64;
        let limit = (3.0 * 255.0 / texel).ceil() as u8 + 1;
        assert!(limit < 12, "{limit}");
        let mut seen = [u8::MAX, 0];
        for py in 0..img.height() - 1 {
            for px in 0..img.width() - 1 {
                let v = img.get_pixel(px, py).0[0];
                seen = [seen[0].min(v), seen[1].max(v)];
                for other in [img.get_pixel(px + 1, py), img.get_pixel(px, py + 1)] {
                    let step = v.abs_diff(other.0[0]);
                    let place = [x, y, z];
                    assert!(
                        step <= limit,
                        "{display:?}: {step} at {px}, {py}, {place:?}"
                    );
                }
            }
        }
        // The B-spline shows a peak of one texel less high, so the view of
        // a few texels of noise has a range of about 60 to 140 levels.
        assert!(seen[1] - seen[0] > 40, "{display:?}: {seen:?}");
    }
}

/// The largest step of the grey level from a pixel to the pixel next to it,
/// and the range of the grey levels.
fn largest_step(img: &image::RgbaImage) -> (u8, u8) {
    let (mut step, mut seen) = (0, [u8::MAX, 0]);
    for py in 0..img.height() - 1 {
        for px in 0..img.width() - 1 {
            let v = img.get_pixel(px, py).0[0];
            seen = [seen[0].min(v), seen[1].max(v)];
            for other in [img.get_pixel(px + 1, py), img.get_pixel(px, py + 1)] {
                step = step.max(v.abs_diff(other.0[0]));
            }
        }
    }
    (step, seen[1] - seen[0])
}

/// The middle of face 0 is a corner of four tiles. The face +z has no tile.
#[test]
#[ignore = "gpu"]
fn no_seam_shows_at_a_tile_edge_at_each_zoom() {
    const N: usize = 2 * vale_terrain::TILE_SIZE;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.preview.graticule = false;
    // A slope from the south pole to the north pole. The face +z has the
    // level of the north pole, which is the base level.
    let slope = |z: f64| (32768.0 + 24000.0 * z.min(0.55)) as u16;
    globe.map.fill(slope(1.0));
    for face in [0, 1, 2, 3, 5] {
        for y in 0..N {
            for x in 0..N {
                let level = slope(globe.map.texel_dir(face, x, y)[2]);
                globe.map.set(face, x, y, level);
            }
        }
    }
    assert_eq!(globe.map.allocated_tiles(), 5 * 4);
    // The whole globe, then the tile corner, then the edge of the face with
    // no tile. The level is the same on the two sides of that edge.
    for (lon, lat, zoom, range) in [
        (0.0, 0.0, 1.0, 100),
        (20.0, 30.0, 1.0, 70),
        (0.0, 0.0, 8.0, 20),
        (0.0, 0.0, 60.0, 2),
        (0.0, 45.0, 8.0, 0),
    ] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = zoom;
        let img = canvas_image(&mut h);
        // The part of the canvas that is well inside the edge of the globe.
        let radius = h.state().globe.view.radius(h.state().globe.rect);
        let half = ((0.6 * radius) as u32).min(img.width().min(img.height()) / 2 - 1);
        let (x, y) = (img.width() / 2 - half, img.height() / 2 - half);
        let img = image::imageops::crop_imm(&img, x, y, 2 * half, 2 * half).to_image();
        let (step, seen) = largest_step(&img);
        // The slope gives a step of 1 grey level at most.
        assert!(step <= 2, "a step of {step} at {lon}, {lat}, zoom {zoom}");
        assert!(
            seen >= range,
            "a range of {seen} at {lon}, {lat}, zoom {zoom}"
        );
    }
    // Noise in the four tiles at the corner. A texel is many pixels wide, and
    // the filter changes the height by one texel step over one texel at most.
    let globe = &mut h.state_mut().globe;
    for y in N / 2 - 8..N / 2 + 8 {
        for x in N / 2 - 8..N / 2 + 8 {
            globe.map.set(0, x, y, noise(0, x % 16, y % 16));
        }
    }
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 480.0;
    let img = canvas_image(&mut h);
    let texel =
        h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2 / N as f64;
    let limit = (3.0 * 255.0 / texel).ceil() as u8 + 1;
    assert!(limit < 12, "{limit}");
    let (step, seen) = largest_step(&img);
    assert!(step <= limit, "a step of {step} in the noise");
    assert!(seen > 60, "{seen}");
}

#[test]
#[ignore = "gpu"]
fn a_large_change_reaches_the_gpu_in_parts() {
    let _gpu = one_gpu_test();
    let all = [0, 1, 2, 3, 4, 5];
    // The first and the last face change again while strips wait.
    let again = [0, 5];
    let mut parts = gpu_harness();
    parts.state_mut().globe.uploads.budget = 16 * BRUSH_FACE_SIZE;
    set_noise(&mut parts, &all, 0);
    parts.step();
    assert!(parts.state().globe.busy());
    assert!(!parts.state().globe.can_undo());
    set_noise(&mut parts, &again, 6);
    let mut steps = 0;
    while parts.state().globe.busy() {
        parts.step();
        steps += 1;
        assert!(steps < 400, "the texels did not reach the GPU");
    }
    // Each frame sends two budgets, and the six faces are 96 budgets.
    assert!(steps >= 40, "{steps}");

    let mut whole = gpu_harness();
    set_noise(&mut whole, &all, 0);
    set_noise(&mut whole, &again, 6);
    whole.step();
    assert!(!whole.state().globe.busy());

    for (lon, lat) in [(15.0, 25.0), (-165.0, -25.0), (100.0, 80.0)] {
        for h in [&mut parts, &mut whole] {
            h.state_mut().globe.view = GlobeView::centered(lon, lat);
        }
        let (a, b) = (canvas_image(&mut parts), canvas_image(&mut whole));
        assert!(
            a.as_raw() == b.as_raw(),
            "the render differs at {lon}, {lat}"
        );
    }
}

/// A map of smooth waves over the sphere.
fn set_waves(map: &mut vale_terrain::Heightmap) {
    let n = map.face_size();
    let axes = [[0.3, 0.8, 0.5], [-0.7, 0.2, 0.6], [0.5, -0.4, 0.75]];
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let d = map.texel_dir(face, x, y);
                let w: f64 = axes
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        (d.iter().zip(a).map(|(p, q)| p * q).sum::<f64>() * (9.0 + 4.0 * i as f64))
                            .sin()
                    })
                    .sum();
                map.set(face, x, y, (32768.0 + 9000.0 * w) as u16);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_smooth_field_has_no_seam_at_a_face_edge_or_at_a_cube_corner() {
    const N: usize = 256;
    const HALF: u32 = 20;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.preview.graticule = false;
    grey_bands(&mut globe.map.bands);
    set_waves(&mut globe.map);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    for x in [-1.0, 0.0, 1.0f64] {
        for y in [-1.0, 0.0, 1.0f64] {
            for z in [-1.0, 0.0, 1.0f64] {
                if x.abs() + y.abs() + z.abs() < 2.0 {
                    continue;
                }
                let lat = z.atan2(x.hypot(y)).to_degrees();
                let lon = y.atan2(x).to_degrees();
                let globe = &mut h.state_mut().globe;
                globe.view = GlobeView::centered(lon, lat);
                globe.view.zoom = 1.5;
                show_as(h.state_mut(), RasterDisplay::Grey);
                let grey = canvas_image(&mut h);
                let level = h.state().globe.smoothing_level(id);
                assert!(level >= 1.0, "{level}");
                // The pixels around the place show the field of the CPU,
                // which has no seam.
                let (cx, cy) = (grey.width() / 2, grey.height() / 2);
                let mut field = Vec::new();
                for py in cy - HALF..=cy + HALF {
                    for px in cx - HALF..=cx + HALF {
                        let value = field_grey(&h, id, px, py);
                        let shown = f64::from(grey.get_pixel(px, py).0[0]);
                        let place = [x, y, z];
                        assert!(
                            (shown - value).abs() <= 2.0,
                            "{shown} and {value} at {px}, {py}, {place:?}"
                        );
                        field.push(value);
                    }
                }
                // The largest step of the field from a pixel to the next.
                let side = (2 * HALF + 1) as usize;
                let mut step = 0f64;
                for j in 0..side {
                    for i in 0..side {
                        let v = field[j * side + i];
                        if i + 1 < side {
                            step = step.max((v - field[j * side + i + 1]).abs());
                        }
                        if j + 1 < side {
                            step = step.max((v - field[(j + 1) * side + i]).abs());
                        }
                    }
                }
                // The bands are grey, so the steps of the Gradient display
                // are near those of the field.
                show_as(h.state_mut(), RasterDisplay::Gradient);
                let img = canvas_image(&mut h);
                let crop = image::imageops::crop_imm(
                    &img,
                    cx - HALF,
                    cy - HALF,
                    2 * HALF + 1,
                    2 * HALF + 1,
                )
                .to_image();
                let (largest, _) = largest_step(&crop);
                let limit = (3.0 * step).ceil() as u8 + 3;
                assert!(
                    largest <= limit,
                    "a step of {largest} at {:?}, limit {limit}",
                    [x, y, z]
                );
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stroke_shows_in_the_smooth_display_while_the_pen_is_down() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    h.state_mut().globe.preview.graticule = false;
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 1.0, "{level}");
    let before = canvas_image(&mut h);
    let c = h.state().globe.rect.center();
    let under = place(&h, c - Vec2::new(35.0, 0.0));
    let base = h.state().globe.map.base();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    // The frame with the pen still down, cut as `canvas_image` cuts it.
    let rect = h.state().globe.rect;
    let (x0, y0) = (rect.min.x.ceil(), rect.min.y.ceil());
    let frame = h.render().unwrap();
    let during = image::imageops::crop_imm(
        &frame,
        x0 as u32,
        y0 as u32,
        before.width(),
        before.height(),
    )
    .to_image();
    // The CPU heightmap gets the stroke after the pen goes up.
    assert!(h.state().globe.busy());
    assert_eq!(h.state().globe.map.sample(under), base);
    // A place under the stroke, far from the brush circle at the pen.
    let at = from + Vec2::new(5.0, 0.0);
    let (px, py) = ((at.x - x0) as u32, (at.y - y0) as u32);
    let red = |img: &image::RgbaImage| img.get_pixel(px, py).0[0];
    assert!(
        red(&during) > red(&before) + 4,
        "{} and {}",
        red(&during),
        red(&before)
    );
    button(&mut h, egui::PointerButton::Primary, to, false);
    settle(&mut h);
}
