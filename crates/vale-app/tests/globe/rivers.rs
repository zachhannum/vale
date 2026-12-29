//! The rivers, the lakes, and the carve and the ridge modes.

use vale_app::globe::preview::RiverStyle;

use crate::*;

/// The number of pixels of the canvas that show a river on land.
fn river_pixels(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> usize {
    let globe = &h.state().globe;
    let land = Elevation::default().level(150.0);
    let min = globe.rect.min.ceil();
    let pixels = img.enumerate_pixels().filter(|(x, y, p)| {
        let [r, g, b, _] = p.0.map(i32::from);
        let pos = min + Vec2::new(*x as f32 + 0.5, *y as f32 + 0.5);
        let on_land = globe
            .unproject(pos)
            .is_some_and(|dir| globe.map.sample(dir) >= land);
        on_land && b > r + 60 && b > g + 30
    });
    pixels.count()
}

#[test]
#[ignore = "gpu"]
fn rivers_show_on_the_globe_and_a_switch_hides_them() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    set_island(&mut h.state_mut().globe.map);
    let on = canvas_image(&mut h);
    save(&on, "rivers-on");
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let count = river_pixels(&h, &on);
    assert!(count > 300, "{count}");

    h.get_by_label("Rivers").click();
    h.run_steps(2);
    assert!(!h.state().panel_raster().unwrap().rivers);
    let off = canvas_image(&mut h);
    save(&off, "rivers-off");
    assert_eq!(river_pixels(&h, &off), 0);
}

#[test]
#[ignore = "gpu"]
fn carve_cuts_a_valley_along_a_river_and_stays_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "carve-before");

    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = || (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(face, x, y)| map.get(face, x as i64, y as i64))
            .collect()
    };
    let before = levels(map);
    // The rivers of the app are the rivers of the whole heightmap.
    let channels = channel_map(&CoarseHeights::new(map), 6371.0);
    assert!(channels.bytes() == h.state().globe.channels().unwrap().bytes());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "carve-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    let (mut on_river, mut cut) = (0, 0);
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        let (distance, flow) = channels.sample(face, at(x), at(y));
        assert!(new <= old, "{new} over {old}");
        assert!(new >= old.min(sea), "{new} under the sea from {old}");
        // The valley of the largest river is 6 channel texels wide on each side.
        if flow == 0 || distance > 6.1 {
            assert_eq!(new, old, "far from a river, at {distance}");
        }
        if distance < 0.5 && flow > 0 && new < old {
            on_river += 1;
        }
        if new + 20 < old {
            cut += 1;
        }
    }
    assert!(on_river > 20, "{on_river}");
    assert!(cut > 200, "{cut}");
}

#[test]
fn the_brush_panel_has_the_carve_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Carve").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);
}

#[test]
#[ignore = "gpu"]
fn ridge_raises_the_land_between_the_rivers_and_leaves_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Ridge;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "ridge-before");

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
    assert!(channels.bytes() == h.state().globe.channels().unwrap().bytes());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "ridge-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    // The rise of each texel that the stroke raised, near a river and far
    // from each river.
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        assert!(new >= old, "{new} under {old}");
        if old <= sea {
            assert_eq!(new, old, "the sea floor");
        }
        if new == old {
            continue;
        }
        let (distance, _) = channels.sample(face, at(x), at(y));
        if distance < 0.5 {
            near.push(f64::from(new - old));
        } else if distance > 3.0 {
            far.push(f64::from(new - old));
        }
    }
    let (near, far) = (mean(&near), mean(&far));
    assert!(far > 2.0 * near, "{near} {far}");
}

#[test]
#[ignore = "gpu"]
fn ridge_in_a_near_view_reads_the_window() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Ridge;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(x, y)| map.get(0, x as i64, y as i64))
            .collect()
    };
    let map = &h.state().globe.map;
    let before = levels(map);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    let flow = FlowMap::new(&CoarseHeights::new(map));
    let window = window_channels(&WindowHeights::new(map, w), &flow, 6371.0);
    assert!(window.bytes() == h.state().globe.window().unwrap().bytes());
    let channels = flow.channels(6371.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / N as f64 - 0.5;

    mouse_stroke(&mut h);
    settle(&mut h);
    let after = levels(&h.state().globe.map);
    // The rise of each texel that the stroke raised: near a river of the
    // window, far from each river of the window, and far from each river of
    // the window but near a river of the channel map.
    let (mut near, mut far, mut far_in_window) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        if new == old {
            continue;
        }
        assert!(new > old, "{new} under {old}");
        let (u, v) = w.channel_of_texel(x as i64, y as i64);
        let (distance, _) = window.lookup(u, v).expect("the window covers the stroke");
        let rise = f64::from(new - old);
        if distance < 0.5 {
            near.push(rise);
        } else if distance > 3.0 {
            far.push(rise);
            if channels.sample(0, at(x), at(y)).0 < 0.5 {
                far_in_window.push(rise);
            }
        }
    }
    let (near, far, far_in_window) = (mean(&near), mean(&far), mean(&far_in_window));
    assert!(far > 2.0 * near, "{near} {far}");
    assert!(far_in_window > 2.0 * near, "{near} {far_in_window}");
}

#[test]
fn the_brush_panel_has_the_channel_width_and_the_floodplain_of_the_carve_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let shown =
        |h: &Harness<'static, AppState>, label| h.query_all_by_label(label).next().is_some();
    for (mode, rows) in [
        ("Raise", [false, false]),
        ("Carve", [true, true]),
        ("Erode", [true, false]),
        ("Uplift", [false, false]),
    ] {
        h.get_by_label(mode).click();
        h.run_steps(2);
        let rows_shown = [shown(&h, "Channel width"), shown(&h, "Floodplain")];
        assert_eq!(rows_shown, rows, "{mode}");
    }
    h.get_by_label("Carve").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (0.6, 10.0));
    set_slider(&mut h, "Channel width", 2.0);
    set_slider(&mut h, "Floodplain", 25.0);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (2.0, 25.0));
    // The stamps of the stroke get the channels in radians.
    let shape = brush.channel_shape(1000.0);
    assert!((shape.width - 0.002).abs() < 1e-12, "{shape:?}");
    assert!((shape.floodplain - 0.025).abs() < 1e-12, "{shape:?}");
}

/// The elevation of a world with continents, in meters.
fn continents(d: V3) -> f64 {
    let wave = |a: f64, b: f64, c: f64, phase: f64| (a * d[0] + b * d[1] + c * d[2] + phase).sin();
    let broad = wave(2.1, 1.3, -0.7, 0.4) + 0.8 * wave(-1.2, 2.6, 1.9, 2.0);
    (1300.0 * broad + 1500.0 * hills(d, 6.0) - 300.0).max(-2500.0)
}

/// Writes images of both layouts with rivers, for a person to look at. The
/// last image is near a cube edge.
#[test]
#[ignore]
fn manual_screenshots_with_rivers() {
    use vale_app::ui::Layout;
    let _gpu = one_gpu_test();
    for (layout, size, zoom, name) in [
        (Layout::Plain, (1440.0, 900.0), 1.0, "rivers-desktop"),
        (Layout::Pad, (1194.0, 834.0), 1.0, "rivers-pad"),
        (Layout::Plain, (1440.0, 900.0), 6.0, "rivers-zoom"),
    ] {
        let mut state = state();
        state.set_layout(layout);
        state.globe.tool = Tool::Brush;
        state.globe.brush.mode = Mode::Carve;
        if zoom > 1.0 {
            state.globe.view = GlobeView::centered(45.0, 20.0);
            state.globe.view.zoom = zoom;
        }
        let map = &mut state.globe.map;
        let n = map.face_size();
        for face in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let meters = continents(map.texel_dir(face, x, y));
                    map.set(face, x, y, Elevation::default().level(meters));
                }
            }
        }
        let (img, state) = headless::ui_png(state, size, 1.0).unwrap();
        assert!(state.globe.channels().is_some_and(ChannelMap::has_rivers));
        save(&img, name);
    }
}

/// The part of the ground in the middle of the window that is nearer to a
/// river than one channel texel of the channel map. The first number is for
/// the rivers of the window, and the second number is for the rivers of the
/// channel map. Each part goes up with the length of the rivers on that
/// ground.
fn river_parts(globe: &vale_app::globe::Globe) -> (f64, f64) {
    let (window, channels) = (globe.window().unwrap(), globe.channels().unwrap());
    let w = window.window();
    // The size of a channel texel of the map in channel texels of the window.
    let scale = (2 * w.face_size) as f64 / (channels.size() * w.cell) as f64;
    let (mut fine, mut coarse, mut all) = (0, 0, 0);
    for v in (64..window.size() - 64).step_by(2) {
        for u in (64..window.size() - 64).step_by(2) {
            all += 1;
            let [distance, flow] = window.texel(u, v);
            fine += usize::from(flow > 0 && f64::from(distance) <= 32.0 * scale);
            let d = w.dir((u as f64 + 0.5) / 2.0, (v as f64 + 0.5) / 2.0);
            let (distance, flow) = channels.at(d);
            coarse += usize::from(flow > 0 && distance <= 1.0);
        }
    }
    (fine as f64 / all as f64, coarse as f64 / all as f64)
}

#[test]
#[ignore = "gpu"]
fn zooming_in_gives_finer_rivers() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    let globe = &h.state().globe;
    let window = globe.window().expect("a near view has a window");
    assert_eq!(window.window().cell, 1);
    assert!(window.has_rivers());
    // The window has more length of rivers on the same ground.
    let (fine, coarse) = river_parts(globe);
    assert!(coarse > 0.0 && fine > 1.5 * coarse, "{fine} and {coarse}");
    let img = canvas_image(&mut h);
    save(&img, "rivers-near");
    let count = river_pixels(&h, &img);
    assert!(count > 300, "{count}");
}

#[test]
#[ignore = "gpu"]
fn a_far_view_draws_the_global_rivers() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 1.0);
    assert!(h.state().globe.window().is_none());
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let img = canvas_image(&mut h);
    let count = river_pixels(&h, &img);
    assert!(count > 50, "{count}");

    // The window goes away when the view goes back.
    h.state_mut().globe.view.zoom = 8.0;
    h.run_steps(2);
    assert!(h.state().globe.window().is_some());
    h.state_mut().globe.view.zoom = 1.0;
    h.run_steps(2);
    assert!(h.state().globe.window().is_none());
    let img = canvas_image(&mut h);
    assert_eq!(river_pixels(&h, &img), count);
}

/// The cut of the channels of the brush on the map of `h`, with a depth of 0.
fn channel_cut(h: &Harness<'static, AppState>) -> ChannelCut {
    let globe = &h.state().globe;
    ChannelCut {
        shape: globe.brush.channel_shape(6371.0),
        depth: 0.0,
        texel: std::f64::consts::FRAC_PI_2 / globe.map.face_size() as f64,
    }
}

#[test]
#[ignore = "gpu"]
fn carve_in_a_near_view_changes_only_the_ground_near_the_rivers() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(x, y)| map.get(0, x as i64, y as i64))
            .collect()
    };
    let map = &h.state().globe.map;
    let before = levels(map);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    // The window of the app has the rivers of the heightmap.
    let flow = FlowMap::new(&CoarseHeights::new(map));
    let window = window_channels(&WindowHeights::new(map, w), &flow, 6371.0);
    assert!(window.bytes() == h.state().globe.window().unwrap().bytes());
    // The rivers of the cut. A stroke changes the rivers.
    let rivers = Rivers::of(&h);

    mouse_stroke(&mut h);
    settle(&mut h);
    let map = &h.state().globe.map;
    let after = levels(map);
    let cut = channel_cut(&h);
    let mut changed = 0;
    for (i, (x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        if new == old {
            continue;
        }
        assert!(new < old, "{new} over {old}");
        // The cut changes nothing past one texel beyond the floodplain. The
        // GPU texel centers can differ a little from the CPU ones.
        let past = rivers.past_floodplain(map, &cut, (0, x, y));
        let past = past.expect("a channel is near");
        assert!(past <= 1.1, "{past} texels past the floodplain at {x} {y}");
        changed += 1;
    }
    assert!(changed > 100, "{changed}");
}

#[test]
#[ignore = "gpu"]
fn carve_in_a_far_view_changes_only_the_ground_near_the_rivers() {
    const N: usize = 1024;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    // A far view has no window, so the brush cuts along the rivers of the
    // coarse copy.
    assert!(globe.window().is_none());
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    let before = all_levels(&h);
    let rivers = Rivers::of(&h);

    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let after = all_levels(&h);
    let cut = channel_cut(&h);
    let (a, b) = (
        place(&h, c - Vec2::new(40.0, 0.0)),
        place(&h, c + Vec2::new(40.0, 0.0)),
    );
    let radius = h.state().globe.brush.radius(h.state().globe.radius());
    let map = &h.state().globe.map;
    let (mut changed, mut bed, mut kept) = (0, 0, 0);
    for (i, (&old, &new)) in before.iter().zip(&after).enumerate() {
        let (face, x, y) = (i / (N * N), i % N, i / N % N);
        if new == old {
            // The land under the middle of the brush and past the floodplains
            // stays.
            let d = map.texel_dir(face, x, y);
            let under = (0..=8).any(|k| angle(d, slerp(a, b, f64::from(k) / 8.0)) < 0.5 * radius);
            if under && old > Elevation::default().level(0.0) {
                let past = rivers.past_floodplain(map, &cut, (face, x, y));
                kept += usize::from(past.is_none_or(|past| past > 2.0));
            }
            continue;
        }
        let past = rivers.past_floodplain(map, &cut, (face, x, y));
        assert!(new < old, "{new} over {old}");
        let past = past.expect("a channel is near");
        assert!(
            past <= 1.1,
            "{past} texels past the floodplain at {face} {x} {y}"
        );
        changed += 1;
        bed += usize::from(new + 100 < old);
    }
    assert!(changed > 100 && bed > 20, "{changed} {bed}");
    assert!(kept > 1000, "{kept}");
}

#[test]
#[ignore = "gpu"]
fn the_river_width_slider_changes_the_lines() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    h.state_mut().globe.preview.panel = true;
    h.run_steps(2);
    assert!(h.query_all_by_label("River width").next().is_some());
    let state_of = |h: &Harness<'static, AppState>| {
        let globe = &h.state().globe;
        let n = globe.map.face_size() as i64;
        let levels: Vec<u16> = (0..n * n).map(|i| globe.map.get(0, i % n, i / n)).collect();
        let channels = globe.channels().unwrap().bytes().to_vec();
        (levels, channels, globe.window().unwrap().bytes().to_vec())
    };
    let before = state_of(&h);
    let img = canvas_image(&mut h);
    let thin = river_pixels(&h, &img);
    h.state_mut().globe.preview.river_width = 3.0;
    let img = canvas_image(&mut h);
    let wide = river_pixels(&h, &img);
    assert!(thin > 100 && wide > thin * 3 / 2, "{thin} and {wide}");
    assert!(state_of(&h) == before);
}

#[test]
#[ignore = "gpu"]
fn the_river_sliders_make_thin_and_clear_lines() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    h.state_mut().globe.preview.panel = true;
    h.run_steps(2);
    assert!(h.query_all_by_label("River opacity").next().is_some());
    let img = canvas_image(&mut h);
    let normal = river_pixels(&h, &img);
    h.state_mut().globe.preview.river_width = 0.05;
    let img = canvas_image(&mut h);
    let thin = river_pixels(&h, &img);
    assert!(normal > 100 && thin * 3 / 2 < normal, "{thin} and {normal}");
    h.state_mut().globe.preview.river_opacity = 0.0;
    let img = canvas_image(&mut h);
    assert_eq!(river_pixels(&h, &img), 0);
}

/// Sets the style of the rivers.
fn set_style(h: &mut Harness<'static, AppState>, style: RiverStyle) {
    h.state_mut().globe.preview.river_style = style;
    h.run_steps(3);
}

/// The mean difference of two pictures, for each color of a pixel.
fn difference(a: &image::RgbaImage, b: &image::RgbaImage) -> f64 {
    assert_eq!(a.dimensions(), b.dimensions());
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    sum as f64 / a.len() as f64
}

#[test]
#[ignore = "gpu"]
fn the_width_and_the_opacity_change_the_flow_style() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    let lines = canvas_image(&mut h);
    set_style(&mut h, RiverStyle::Flow);
    assert_eq!(
        h.state().globe.flow_window(),
        h.state().globe.window().map(|w| w.window())
    );
    let flow = canvas_image(&mut h);
    save(&flow, "rivers-flow");
    assert!(difference(&lines, &flow) > 0.5);
    let pixels = |h: &mut Harness<'static, AppState>, width: f32| {
        h.state_mut().globe.preview.river_width = width;
        let img = canvas_image(h);
        river_pixels(h, &img)
    };
    let (thin, normal, wide) = (
        pixels(&mut h, 0.5),
        pixels(&mut h, 1.0),
        pixels(&mut h, 3.0),
    );
    assert!(thin < normal && normal < wide, "{thin}, {normal}, {wide}");
    h.state_mut().globe.preview.river_opacity = 0.0;
    let img = canvas_image(&mut h);
    assert_eq!(river_pixels(&h, &img), 0);
    // The lines come back.
    let preview = &mut h.state_mut().globe.preview;
    (preview.river_width, preview.river_opacity) = (1.0, 0.9);
    set_style(&mut h, RiverStyle::Lines);
    assert!(h.state().globe.flow_window().is_none());
    assert!(canvas_image(&mut h) == lines);
}

#[test]
#[ignore = "gpu"]
fn a_far_view_with_the_flow_style_shows_the_lines() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.6, 1.0);
    let lines = canvas_image(&mut h);
    set_style(&mut h, RiverStyle::Flow);
    assert!(h.state().globe.flow_window().is_none());
    assert!(canvas_image(&mut h) == lines);
    h.state_mut().globe.view.zoom = 8.0;
    h.run_steps(3);
    assert!(h.state().globe.flow_window().is_some());
    h.state_mut().globe.view.zoom = 1.0;
    h.run_steps(3);
    assert!(h.state().globe.flow_window().is_none());
    assert!(canvas_image(&mut h) == lines);
}

#[test]
#[ignore = "gpu"]
fn the_flow_style_follows_a_stroke_and_its_undo_from_the_worker() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    set_style(&mut h, RiverStyle::Flow);
    h.state_mut().globe.set_rivers_sync(false);
    let settled = |h: &mut Harness<'static, AppState>| {
        settle_rivers(h);
        // The fade ends after the rivers arrive.
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.run_steps(3);
        canvas_image(h)
    };
    // The brush panel makes the canvas smaller.
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Raise;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 1500.0;
    let before = settled(&mut h);
    let c = h.state().globe.rect.center();
    mouse_drag(
        &mut h,
        c + Vec2::new(-120.0, 0.0),
        c + Vec2::new(120.0, 20.0),
    );
    let after = settled(&mut h);
    assert!(difference(&before, &after) > 0.5);
    h.state_mut().globe.undo();
    let undone = settled(&mut h);
    assert!(
        difference(&before, &undone) < 0.01,
        "{}",
        difference(&before, &undone)
    );
}

/// A drag of the primary mouse button from one place to another.
fn mouse_drag(h: &mut Harness<'static, AppState>, from: Pos2, to: Pos2) {
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
}

/// Writes images of a near view with the window of small rivers, for a
/// person to look at.
#[test]
#[ignore]
fn manual_screenshots_with_a_river_window() {
    let _gpu = one_gpu_test();
    let mut state = state();
    let globe = &mut state.globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 7.0;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.strength_m = 3000.0;
    globe.debug = true;
    set_small_island(&mut globe.map, 0.6);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1440.0, 900.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    assert!(h.state().globe.window().is_some());
    let shot = |h: &mut Harness<'static, AppState>, name: &str| {
        h.remove_cursor();
        h.run_steps(2);
        save(&h.render().unwrap(), name);
    };
    shot(&mut h, "rivers-window");
    h.state_mut().globe.preview.river_width = 3.0;
    shot(&mut h, "rivers-window-wide");
    h.state_mut().globe.preview.river_width = 1.0;

    let c = h.state().globe.rect.center();
    for (from, to) in [
        (Vec2::new(-300.0, -200.0), Vec2::new(250.0, -120.0)),
        (Vec2::new(-250.0, 0.0), Vec2::new(300.0, 60.0)),
        (Vec2::new(-200.0, 220.0), Vec2::new(200.0, 150.0)),
    ] {
        mouse_drag(&mut h, c + from, c + to);
    }
    shot(&mut h, "rivers-window-carved");

    // The view moves, and the frame comes before the next window. The frame
    // shows the window of the view before, and the channel map around it.
    h.state_mut().globe.set_rivers_sync(false);
    h.state_mut().globe.view = GlobeView::centered(22.0, 0.0);
    h.state_mut().globe.view.zoom = 7.0;
    h.step();
    assert!(h.state().globe.rivers_pending());
    save(&h.render().unwrap(), "rivers-window-replaced");
}

#[test]
#[ignore = "gpu"]
fn a_river_stroke_adds_a_river_and_makes_the_basin_again() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    basin_area(&mut h);
    let area = canvas_image(&mut h);
    // The river shows while the pen draws it, and a tap draws no river.
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    let mut drawn = false;
    pen_line_of(&mut h, ridge_samples(), |h| {
        let preview = h.state().globe.area_preview().expect("the basin");
        drawn |= preview.rivers.len() == 1;
    });
    assert!(drawn);
    wait_held(&mut h);
    basin_stroke(&mut h, AreaPaint::River, ridge_samples()[..1].to_vec());
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert_eq!(globe.basin_rivers(), 1);
    let preview = globe.area_preview().expect("the basin");
    assert!(preview.rivers.len() == 1 && preview.rivers[0].len() > 5);
    assert!(all_levels(&h) == before);
    assert!(canvas_image(&mut h).as_raw() != area.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [(AreaPaint::Add, basin_area_samples())];
    let cpu = cpu_basin(&h, &ground, &strokes, &[ridge_samples()]);
    assert!(cpu != cpu_basin(&h, &ground, &strokes, &[]));
    assert!(all_levels(&h) == cpu);
    // The area and the river are one stroke and one undo step.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_river_or_subtract_stroke_with_no_basin_area_changes_nothing() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    for paint in [AreaPaint::River, AreaPaint::Subtract] {
        basin_stroke(&mut h, paint, ridge_samples());
        run_until_idle(&mut h);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none(), "{paint:?}");
        assert!(globe.area_preview().is_none(), "{paint:?}");
        assert!(!globe.can_undo(), "{paint:?}");
        assert!(all_levels(&h) == before.0, "{paint:?}");
        assert!(
            canvas_image(&mut h).as_raw() == before.1.as_raw(),
            "{paint:?}"
        );
    }
}

/// The elevation of an island around `center`, in meters. The coast is
/// about 0.5 radians from the center, and the valleys run to the coast.
fn island_meters(d: V3, center: V3) -> f64 {
    let ridges = (d[0] * 23.0).sin() * (d[1] * 19.0).cos() + (d[2] * 29.0).sin();
    let cone = 2600.0 * (1.0 - angle(d, center) / 0.5);
    (cone + 250.0 * ridges).max(-2500.0)
}

/// Puts an island on a height layer.
fn set_layer_island(h: &mut Harness<'static, AppState>, id: RasterId, lon: f64, lat: f64) {
    let center = lonlat_to_dir(lon, lat);
    let map = h.state_mut().globe.raster_map_mut(id).unwrap();
    let n = map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let meters = island_meters(map.texel_dir(face, x, y), center);
                if meters > -2500.0 {
                    map.set(face, x, y, Elevation::default().level(meters));
                }
            }
        }
    }
}

/// The number of pixels with the color of a river in the left half and in
/// the right half of the canvas.
fn river_halves(h: &mut Harness<'static, AppState>) -> [usize; 2] {
    let img = canvas_image(h);
    let half = img.width() / 2;
    let river = |p: &image::Rgba<u8>| {
        let [r, g, b, _] = p.0.map(i32::from);
        b > r + 25 && b > g + 8
    };
    let count = |left: bool| {
        let pixels = img.enumerate_pixels();
        let side = pixels.filter(|(x, _, p)| (*x < half) == left && river(p));
        side.count()
    };
    [count(true), count(false)]
}

#[test]
#[ignore = "gpu"]
fn each_visible_height_layer_shows_its_rivers() {
    let _gpu = one_gpu_test();
    let mut state = state();
    state.globe.preview.graticule = false;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.set_face_size(LAYER_FACE_SIZE);
    // The island of the first layer is at the left, and the island of the
    // second layer is at the right. The land of each layer has no blue.
    let west = add_height(&mut state);
    let east = add_height(&mut state);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    set_layer_island(&mut h, west, -40.0, 0.0);
    set_layer_island(&mut h, east, 40.0, 0.0);
    for id in [west, east] {
        let bands = h.state_mut().globe.bands_mut(id).unwrap();
        two_bands(bands, [120; 3], [150, 140, 120]);
    }
    // The top layer is one half clear, so the layer below it shows.
    h.state_mut().set_raster_opacity(east, 0.5);
    load(&mut h);
    assert_eq!(h.state().globe.raster(), Some(east));
    canvas_image(&mut h)
        .save("../../target/app/test-layer-rivers.png")
        .unwrap();
    let both = river_halves(&mut h);
    assert!(both[0] > 40 && both[1] > 40, "{both:?}");
    // The layer that the brush does not paint has its own channel map on
    // the GPU. A channel map has 512 texels of 4 bytes along a face of 256,
    // and one more layer of texels holds its lakes.
    let one = 7 * 512 * 512 * 4;
    assert_eq!(h.state().globe.river_bytes(), 2 * one);

    // The rivers of a layer follow its opacity and its visibility.
    h.state_mut().set_raster_opacity(east, 1.0);
    let top = river_halves(&mut h);
    assert!(top[0] == 0 && top[1] > both[1], "{top:?}");
    h.state_mut().set_raster_opacity(east, 0.5);
    h.state_mut().set_raster_visible(east, false);
    let west_only = river_halves(&mut h);
    assert!(west_only[0] > both[0] && west_only[1] == 0, "{west_only:?}");
    // A hidden layer has no channel map for the picture.
    load(&mut h);
    assert_eq!(h.state().globe.river_bytes(), one);
    h.state_mut().set_raster_visible(east, true);
    load(&mut h);
    let again = river_halves(&mut h);
    assert!(again[0] > 40 && again[1] > 40, "{again:?}");

    // The selection does not change the rivers of a layer.
    h.state_mut().select(Some(LayerRef::Raster(west)));
    load(&mut h);
    let other = river_halves(&mut h);
    assert!(other[0] > 40 && other[1] > 40, "{other:?}");
    assert!(
        other[0].abs_diff(again[0]) * 4 < again[0],
        "{other:?} and {again:?}"
    );
    assert!(
        other[1].abs_diff(again[1]) * 4 < again[1],
        "{other:?} and {again:?}"
    );

    // Each layer has its own switch of the rivers. A layer with its rivers
    // off has no channel map.
    assert!(h.state_mut().set_raster_rivers(west, false));
    load(&mut h);
    let east_only = river_halves(&mut h);
    assert!(east_only[0] == 0 && east_only[1] > 40, "{east_only:?}");
    assert_eq!(h.state().globe.river_bytes(), one);
    assert!(h.state_mut().set_raster_rivers(east, false));
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    // A global switch does not change the rivers of a layer.
    h.state_mut().globe.preview.rivers = true;
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    assert!(h.state_mut().set_raster_rivers(west, true));
    assert!(h.state_mut().set_raster_rivers(east, true));
    load(&mut h);
    let back = river_halves(&mut h);
    assert!(back[0] > 40 && back[1] > 40, "{back:?}");

    // A layer that is not a height has no rivers and no channel map.
    h.state_mut().remove_raster(west);
    h.state_mut().remove_raster(east);
    let plain = plain_layer(h.state_mut(), "Plain", LAYER_FACE_SIZE);
    let center = lonlat_to_dir(0.0, 0.0);
    let map = h.state_mut().globe.raster_map_mut(plain).unwrap();
    for y in 0..LAYER_FACE_SIZE {
        for x in 0..LAYER_FACE_SIZE {
            let meters = island_meters(map.texel_dir(0, x, y), center);
            map.set(0, x, y, Elevation::default().level(meters));
        }
    }
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    assert_eq!(h.state().globe.river_bytes(), 0);
}

/// The level of the heightmap at a direction, as a blend of the 4 texels
/// around it.
fn blended_level(map: &vale_terrain::Heightmap, d: V3) -> f64 {
    let (face, a, b) = vale_terrain::face_of(d);
    let n = map.face_size() as f64;
    let texel = |a: f64| (vale_terrain::warp(a) + 1.0) * 0.5 * n - 0.5;
    let (u, v) = (texel(a), texel(b));
    let (x, y) = (u.floor(), v.floor());
    let (tx, ty) = (u - x, v - y);
    let at = |dx: f64, dy: f64| f64::from(map.get(face, (x + dx) as i64, (y + dy) as i64));
    let top = at(0.0, 0.0) * (1.0 - tx) + at(1.0, 0.0) * tx;
    let bottom = at(0.0, 1.0) * (1.0 - tx) + at(1.0, 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The pixels of the canvas that show the globe.
fn lake_pixels(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> Vec<LakePixel> {
    let globe = &h.state().globe;
    let channels = globe.channels().unwrap();
    let min = globe.rect.min.ceil();
    let pixel = |(x, y, p): (u32, u32, &image::Rgba<u8>)| {
        let pos = min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        let dir = globe.unproject(pos)?;
        Some(LakePixel {
            dir,
            level: blended_level(&globe.map, dir),
            lake: channels.lake_level(dir),
            rgb: [p[0], p[1], p[2]],
        })
    };
    img.enumerate_pixels().filter_map(pixel).collect()
}

/// The change of the level for a change of the height of `meters` near the
/// lake.
fn levels_of(meters: f64) -> f64 {
    f64::from(Elevation::default().level(700.0 + meters))
        - f64::from(Elevation::default().level(700.0))
}

#[test]
#[ignore = "gpu"]
fn lakes_show_on_the_globe_and_the_rivers_switch_hides_them() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    assert!(h.state().globe.channels().unwrap().has_lakes());
    let img = canvas_image(&mut h);
    save(&img, "lakes-on");
    let pixels = lake_pixels(&h, &img);
    let margin = levels_of(30.0);
    let wet: Vec<&LakePixel> = pixels
        .iter()
        .filter(|p| p.level < p.lake - margin)
        .collect();
    let blue = wet.iter().filter(|p| p.blue()).count();
    assert!(
        wet.len() > 200 && blue == wet.len(),
        "{blue} of {}",
        wet.len()
    );
    // The ground above the water is dry, away from the rivers.
    let channels = h.state().globe.channels().unwrap();
    let dry = pixels
        .iter()
        .filter(|p| p.lake > 0.0 && p.level > p.lake + margin && channels.at(p.dir).0 > 3.0);
    let dry: Vec<&LakePixel> = dry.collect();
    assert!(
        dry.len() > 50 && dry.iter().all(|p| !p.blue()),
        "{}",
        dry.len()
    );

    h.get_by_label("Rivers").click();
    h.run_steps(2);
    assert!(!h.state().panel_raster().unwrap().rivers);
    let off = canvas_image(&mut h);
    save(&off, "lakes-off");
    assert_eq!(river_pixels(&h, &off), 0);
}

#[test]
#[ignore = "gpu"]
fn a_river_line_stops_at_a_lake_and_starts_at_the_outlet() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    let img = canvas_image(&mut h);
    let pixels = lake_pixels(&h, &img);
    let channels = h.state().globe.channels().unwrap();
    let margin = levels_of(30.0);
    let wet: Vec<&LakePixel> = pixels
        .iter()
        .filter(|p| p.level < p.lake - margin)
        .collect();
    // The channel map has rivers in the lake, and the lake shows no line.
    let under = wet.iter().filter(|p| {
        let (distance, flow) = channels.at(p.dir);
        flow > 0 && distance < 0.5
    });
    assert!(under.count() > 10);
    let first = wet[0].rgb;
    for p in &wet {
        let near = (0..3).all(|i| first[i].abs_diff(p.rgb[i]) <= 3);
        assert!(
            near,
            "{:?} and {:?} at {} below {}",
            first, p.rgb, p.level, p.lake
        );
    }
    // A river leaves the lake at the low side of the rim.
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(crater);
    let top = lonlat_to_dir(lon, lat - 17.2);
    let below = pixels.iter().filter(|p| {
        let near = angle(p.dir, crater) < 2.5 * CRATER_RADIUS;
        let downhill = angle(p.dir, top) > angle(crater, top) + CRATER_RADIUS;
        near && downhill && p.lake == 0.0 && p.blue()
    });
    let below = below.count();
    assert!(below > 20, "{below}");
}

/// Each pixel of the crater below the rim is water, and each pixel above it
/// is dry, away from the rivers. The rim is the lake level at the middle of the crater.
fn assert_shore(h: &mut Harness<'static, AppState>, crater: V3, name: &str) {
    let img = canvas_image(h);
    save(&img, name);
    let globe = &h.state().globe;
    let channels = globe.channels().unwrap();
    let rim = channels.lake_level(crater);
    assert!(rim > 0.0);
    let pixels = lake_pixels(h, &img);
    let margin = levels_of(30.0);
    let near_river = |d: V3| {
        // The distance byte of the window, in channel texels of the window.
        let window = globe.window().and_then(|w| {
            let (u, v) = w.window().channel_of_dir(d)?;
            let inside = |a: f64| a >= 0.0 && a < w.size() as f64;
            (inside(u) && inside(v)).then(|| w.texel(u as usize, v as usize))
        });
        let fine = window.is_some_and(|[distance, flow]| flow > 0 && distance < 6 * 32);
        channels.at(d).0 < 3.0 || fine
    };
    let (mut wet, mut dry) = (0, 0);
    for p in pixels
        .iter()
        .filter(|p| angle(p.dir, crater) < CRATER_RADIUS)
    {
        if p.level < rim - margin {
            wet += 1;
            let (level, rgb) = (p.level, p.rgb);
            assert!(
                p.blue(),
                "a dry pixel below the rim {rim} at {level} {rgb:?}"
            );
        } else if p.level > rim + margin && !near_river(p.dir) {
            dry += 1;
            let (level, rgb) = (p.level, p.rgb);
            assert!(
                !p.blue(),
                "a wet pixel above the rim {rim} at {level} {rgb:?}"
            );
        }
    }
    assert!(wet > 5000 && dry > 1000, "{wet} and {dry}");
}

#[test]
#[ignore = "gpu"]
fn the_shore_of_a_lake_has_no_steps_of_the_coarse_cells() {
    let _gpu = one_gpu_test();
    // A cell of the coarse copy is 4 texels wide.
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(2048, crater, 10.0);
    assert_shore(&mut h, crater, "lake-shore");
}

#[test]
#[ignore = "gpu"]
fn a_lake_across_a_face_edge_has_no_seam() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(45.0, 0.0);
    let mut h = crater_harness(2048, crater, 10.0);
    assert_shore(&mut h, crater, "lake-edge");
    // The lake has water on both faces.
    let img = canvas_image(&mut h);
    let pixels = lake_pixels(&h, &img);
    let faces: std::collections::BTreeSet<usize> = pixels
        .iter()
        .filter(|p| p.blue() && angle(p.dir, crater) < 0.5 * CRATER_RADIUS)
        .map(|p| vale_terrain::face_of(p.dir).0)
        .collect();
    assert_eq!(faces.len(), 2, "{faces:?}");
}

#[test]
#[ignore = "gpu"]
fn the_lakes_follow_each_stroke_and_each_undo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let crater = lonlat_to_dir(0.0, 0.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    // The view is on the top of the island, and the island has no pit.
    globe.view = GlobeView::centered(0.0, -17.2);
    set_crater(&mut globe.map, crater, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Lower;
    globe.brush.strength_m = 1000.0;
    globe.brush.size_points = 30.0;
    h.step();
    settle_rivers(&mut h);
    let lakes = |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().has_lakes();
    assert!(!lakes(&h));

    // The stroke digs a pit. Painting does not wait for its lake.
    mouse_stroke(&mut h);
    settle(&mut h);
    assert!(h.state().globe.can_undo());
    assert!(h.state().globe.rivers_pending());
    assert!(!lakes(&h));
    settle_rivers(&mut h);
    assert!(lakes(&h));

    assert!(h.state_mut().globe.undo());
    settle_rivers(&mut h);
    assert!(!lakes(&h));
    assert!(h.state_mut().globe.redo());
    settle_rivers(&mut h);
    assert!(lakes(&h));
}

#[test]
#[ignore = "gpu"]
fn the_smallest_lake_slider_hides_a_smaller_lake() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    assert!(h.query_all_by_label("Smallest lake").next().is_some());
    assert!(h.state().globe.channels().unwrap().has_lakes());
    // The crater covers about 800,000 km² on a world of the size of the
    // Earth.
    h.state_mut().globe.preview.lake_km2 = 1_000_000.0;
    settle_rivers(&mut h);
    assert!(!h.state().globe.channels().unwrap().has_lakes());
    let img = canvas_image(&mut h);
    let wet = lake_pixels(&h, &img)
        .iter()
        .filter(|p| p.lake > 0.0)
        .count();
    assert_eq!(wet, 0);
    h.state_mut().globe.preview.lake_km2 = 2000.0;
    settle_rivers(&mut h);
    assert!(h.state().globe.channels().unwrap().has_lakes());
}

#[test]
#[ignore = "gpu"]
fn manual_pictures_of_a_river_that_the_polygon_brush_cuts() {
    use vale_app::globe::combine::StrokeArea;
    use vale_app::globe::sweep;
    use vale_store::{Feature, Geometry, GeometryKind};
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let mut view = GlobeView::centered(0.0, 0.0);
    view.zoom = 6.0;
    state.globe.view = view;
    let land = state.doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-15.0, -15.0],
        [15.0, -15.0],
        [15.0, 15.0],
        [-15.0, 15.0],
        [-15.0, -15.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    let uuid = feature.uuid();
    assert!(state.doc.project.add_feature(land, feature));
    let style = &mut state.doc.entry_mut(land).unwrap().style;
    style.set_fill(Some(Color::rgb(120, 160, 90)));
    style.set_stroke(None);

    // The scale of the first render.
    let scale = 300.0 * view.zoom;
    // A river from a source in the west to the sea in the south east, thin
    // at the source and wide at the mouth, and a tributary from the north.
    let river = |from: [f64; 2], to: [f64; 2], wiggle: f64| {
        let n = 2000;
        let samples: Vec<V3> = (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let len = dx.hypot(dy);
                let w = wiggle * (t * 25.0).sin() * (1.0 - t * 0.5);
                let lon = from[0] + dx * t - dy / len * w;
                let lat = from[1] + dy * t + dx / len * w;
                lonlat_to_dir(lon, lat)
            })
            .collect();
        let pressure: Vec<f32> = (0..=n).map(|k| 0.15 + 0.85 * k as f32 / n as f32).collect();
        sweep::sweep(&samples, &pressure, 14.0, scale, 0.35).unwrap()
    };
    for (from, to, wiggle) in [
        ([-10.0, 6.0], [17.0, -9.0], 0.6),
        ([2.0, 12.0], [3.5, -2.8], 0.4),
    ] {
        let area = StrokeArea::of_sweep(&river(from, to, wiggle), scale).unwrap();
        let layer = state.doc.project.layer(land).unwrap();
        let g = layer.features[0].geometry.clone();
        let cut = area.subtract(&g).unwrap().unwrap();
        assert!(state.doc.project.set_geometry(land, uuid, cut));
    }
    let (img, _) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    img.save("../../target/app/test-polygon-brush-river.png")
        .unwrap();
}

/// The left edge of the sea in each row of the middle of `img`, in pixels,
/// with land in yellow and sea in red. The edge has the part of a pixel
/// from the land color, so it moves by less than one pixel.
fn sea_edges(img: &image::RgbaImage) -> Vec<f64> {
    let land = |x: u32, y: u32| {
        let [r, g, _, _] = img.get_pixel(x, y).0;
        (f64::from(g) / f64::from(r).max(1.0)).min(1.0)
    };
    let (w, h) = (img.width(), img.height());
    (h / 5..4 * h / 5)
        .filter_map(|y| {
            let first = (8..w - 8).find(|&x| land(x, y) < 0.5)?;
            let start = first - 8;
            let sum: f64 = (start..first + 8).map(|x| land(x, y)).sum();
            Some(f64::from(start) + sum)
        })
        .collect()
}

/// A low row of single texels on a diagonal: the coast of the channel is a
/// smooth curve across each texel, with no corner at a texel edge. The test
/// compares the bend of the coast over a few rows with the bend over half a
/// texel. Over a quarter of the rows, a smooth curve bends much less, and a
/// corner bends almost as much.
#[test]
#[ignore = "gpu"]
fn the_coast_of_a_thin_channel_has_no_corner_at_a_texel_edge() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    let n = globe.map.face_size();
    two_bands(&mut globe.map.bands, [255, 0, 0], [255, 255, 0]);
    globe
        .map
        .fill(vale_terrain::Elevation::default().level(500.0));
    for i in 0..n {
        globe
            .map
            .set(0, i, i, vale_terrain::Elevation::default().level(-2000.0));
    }
    let middle = globe.map.texel_dir(0, n / 2, n / 2);
    let lat = middle[2].asin().to_degrees();
    let lon = middle[1].atan2(middle[0]).to_degrees();
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = 1.0;
    settle(&mut h);
    let globe = &mut h.state_mut().globe;
    let radius = globe.view.radius(globe.rect);
    // A texel is about 60 pixels wide.
    globe.view.zoom = 60.0 / (radius * std::f64::consts::FRAC_PI_2 / n as f64);
    let img = canvas_image(&mut h);
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        save(&img, "test-thin-channel");
    }
    let texel =
        h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2 / n as f64;
    let edges = sea_edges(&img);
    assert!(edges.len() as f64 > 3.0 * texel, "{}", edges.len());
    // The largest bend of the coast over `k` rows on each side.
    let bend = |k: usize| {
        (k..edges.len() - k)
            .map(|i| (edges[i + k] - 2.0 * edges[i] + edges[i - k]).abs())
            .fold(0.0, f64::max)
    };
    let long = (texel / 2.0).round() as usize;
    let short = long / 4;
    let (near, far) = (bend(short), bend(long));
    assert!(far > 1.0, "the coast is straight: {far}");
    assert!(
        near < far / 4.0,
        "a corner: {near} over {short} rows, {far} over {long} rows"
    );
}
