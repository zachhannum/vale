//! The sea floor and the coast modes.

use crate::*;

#[test]
#[ignore = "gpu"]
fn a_range_from_0_m_draws_level_0_as_a_flat_sea() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = Bands::with_range(0.0, 3000.0, true).unwrap();
    let land = bands.bands()[0].color;
    h.state_mut().globe.map.bands = bands;
    h.state_mut().globe.map.fill(0);
    let sea = middle(&mut h);
    assert!(close(sea, vale_terrain::FLAT_SEA), "{sea:?}");
    h.state_mut().globe.map.fill(1);
    let ground = middle(&mut h);
    assert!(close(ground, land), "{ground:?}");
}

#[test]
fn the_brush_panel_has_the_coastline_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Coastline").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Coastline);
    for label in [
        "Land", "Sea", "Scale", "Grain", "Detail", "Inlets", "None", "Rias", "Fjords", "Seed",
    ] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    assert!(h.query_all_by_label("Strength").next().is_none());
    // Width, Depth, and Reach show while the inlets are on.
    for label in ["Width", "Depth", "Reach"] {
        assert!(h.query_all_by_label(label).next().is_none(), "{label}");
    }
    h.get_by_label("Fjords").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    assert_eq!(brush.inlet_kind, vale_terrain::InletKind::Fjord);
    assert_eq!(brush.inlet_width_km, vale_terrain::FJORD_WIDTH_KM);
    for label in ["Width", "Depth", "Reach"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    screenshot::save(&mut h, "desktop-coastline-fjords");
}

/// A Coastline stroke with `inlets` along the coast of the island of
/// `set_island`. Returns the levels before and after the stroke.
fn coastline_stroke(
    inlets: vale_terrain::InletKind,
) -> (Harness<'static, AppState>, Vec<u16>, Vec<u16>) {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    globe.brush.set_inlet_kind(inlets);
    h.run_steps(2);
    settle_rivers(&mut h);
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let before = all_levels(&h);
    // The coast of the island is about 51° from its center.
    let samples = (0..=20)
        .map(|i| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(51.5, f64::from(i) - 10.0)),
            flow: 0.5,
            radius: 0.08,
        })
        .collect();
    let channels = h.state().globe.channels().unwrap().bytes().to_vec();
    pen_line_of(&mut h, samples, |h| {
        // The rivers do not change during the stroke.
        assert!(h.state().globe.channels().unwrap().bytes() == channels);
    });
    settle(&mut h);
    let after = all_levels(&h);
    (h, before, after)
}

#[test]
#[ignore = "gpu"]
fn a_coastline_stroke_with_fjords_drowns_the_valleys_in_one_undo_step() {
    use vale_terrain::InletKind;
    let _gpu = one_gpu_test();
    let sea = Elevation::default().level(0.0);
    let drowned = |before: &[u16], after: &[u16]| {
        let pairs = before.iter().zip(after);
        pairs.filter(|&(&b, &a)| b > sea && a < sea).count()
    };
    let (_, before, plain) = coastline_stroke(InletKind::None);
    assert!(plain != before);
    let (mut h, before, after) = coastline_stroke(InletKind::Fjord);
    let (plain, fjords) = (drowned(&before, &plain), drowned(&before, &after));
    assert!(fjords > plain + 50, "{fjords} and {plain}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

/// Runs frames until no stroke and no upload waits, and the rivers of the
/// last change are on the GPU.
fn settle_all(h: &mut Harness<'static, AppState>) {
    settle(h);
    settle_rivers(h);
    run_until_idle(h);
}

#[test]
#[ignore = "gpu"]
fn a_coastline_stroke_fills_the_inland_holes_in_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    // A low plain 20 m above the sea, with the only sea far from the
    // stroke, so no new water joins the old water.
    let map = &mut globe.map;
    let n = map.face_size();
    let sea_center = lonlat_to_dir(-90.0, 0.0);
    let (plain, deep) = (
        Elevation::default().level(20.0),
        Elevation::default().level(-500.0),
    );
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let far = angle(map.texel_dir(face, x, y), sea_center) > 0.5;
                map.set(face, x, y, if far { plain } else { deep });
            }
        }
    }
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    globe.brush.coast_sea_m = 1000.0;
    settle_all(&mut h);
    let before = (all_levels(&h), canvas_image(&mut h));
    let samples = (0..=20)
        .map(|i| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(30.0, f64::from(i) - 10.0)),
            flow: 0.5,
            radius: 0.08,
        })
        .collect();
    pen_line_of(&mut h, samples, |_| {});
    settle_all(&mut h);
    let after = all_levels(&h);
    let sea = Elevation::default().sea_level() as u16;
    let pairs = || before.0.iter().zip(&after);
    assert!(pairs().any(|(b, a)| a > b), "the land does not grow");
    // Each texel that was land is still land: the new water joins no old
    // water, so the fill lifts it to the lowest level of land.
    let lifted = pairs().filter(|&(&b, &a)| b >= sea && a == sea).count();
    assert!(lifted > 100, "{lifted}");
    assert!(pairs().all(|(&b, &a)| b < sea || a >= sea));
    // The GPU has the texels of the CPU: a new harness with the CPU map
    // draws the same picture.
    let shown = canvas_image(&mut h);
    let mut copy = gpu_harness();
    let globe = &mut copy.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    globe.set_map(h.state().globe.map.snapshot());
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    settle_all(&mut copy);
    assert!(canvas_image(&mut copy).as_raw() == shown.as_raw());
    drop(copy);
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    settle_all(&mut h);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

/// The bytes of the curves and of the index of lines on the GPU, with the
/// straightened lines.
fn line_bytes(
    lines: &vale_terrain::ChannelLines,
    straight: &vale_terrain::ChannelLines,
) -> [usize; 2] {
    let (a, b) = (lines.to_gpu(), straight.to_gpu());
    [
        (a.curves.len() + b.curves.len()) * 4,
        (a.index.len() + b.index.len()) * 4,
    ]
}

/// Prints the bytes of the river lines on the GPU and the delay of a
/// Coastline stroke with fjords on the first height layer of the project
/// file of `VALE_COAST_PROJECT`. Copy the file first: the test opens it.
#[test]
#[ignore = "gpu"]
fn manual_line_bytes_and_delay_of_a_coastline_stroke() {
    use vale_app::session::Session;
    use vale_terrain::{
        CoarseHeights, FlowMap, InletKind, WINDOW_CELLS, Window, WindowHeights, window_channels,
    };
    let Ok(path) = std::env::var("VALE_COAST_PROJECT") else {
        return;
    };
    let _gpu = one_gpu_test();
    let mut doc = Document::sample();
    let session = Session::open(std::path::Path::new(&path), &mut doc).unwrap();
    let km = doc.project.world.radius_km;
    let (_, map) = session.load_maps().unwrap().remove(0);
    let n = map.face_size();
    let sea = map.elevation().level(0.0);
    let land = map.elevation().level(300.0);
    let start = std::time::Instant::now();
    let flow = FlowMap::new(&CoarseHeights::new(&map));
    let channels = flow.channels(km);
    let global = line_bytes(channels.lines(), channels.straight_lines());
    eprintln!(
        "world {km} km, face {n}, global lines {global:?} bytes, {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    // A coast: sea at a place and land 1° east of it.
    let mut coast = None;
    'find: for lat in (-60..=60).step_by(3) {
        for lon in (-180..180).step_by(3) {
            let (lon, lat) = (f64::from(lon), f64::from(lat));
            let at = |lon: f64| map.sample(lonlat_to_dir(lon, lat));
            if at(lon) < sea && at(lon + 1.0) > land {
                coast = Some((lon + 0.5, lat));
                break 'find;
            }
        }
    }
    let (lon, lat) = coast.expect("a coast");
    let mut worst = [0, 0];
    for cell in [1, 2, 4] {
        let window = Window::centered(lonlat_to_dir(lon, lat), n, cell, WINDOW_CELLS);
        let near = window_channels(&WindowHeights::new(&map, window), &flow, km);
        let bytes = line_bytes(near.lines(), near.straight_lines());
        eprintln!("window of cell {cell} at {lon}, {lat}: {bytes:?} bytes");
        worst = [worst[0].max(bytes[0]), worst[1].max(bytes[1])];
    }
    let limit = 128 << 20;
    assert!(global[0].max(worst[0]) < limit && global[1].max(worst[1]) < limit);

    for inlets in [InletKind::None, InletKind::Ria, InletKind::Fjord] {
        let mut h = gpu_harness();
        let globe = &mut h.state_mut().globe;
        globe.world_km = km;
        globe.set_map(map.snapshot());
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = 4.0;
        globe.tool = Tool::Brush;
        globe.brush.mode = Mode::Coastline;
        globe.brush.set_inlet_kind(inlets);
        run_until_idle(&mut h);
        settle_rivers(&mut h);
        let samples = (0..=40)
            .map(|i| vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(lon, lat + f64::from(i) * 0.1 - 2.0)),
                flow: 0.5,
                radius: 30.0 / km,
            })
            .collect();
        let start = std::time::Instant::now();
        pen_line_of(&mut h, samples, |_| {});
        settle(&mut h);
        let stats = h.state().globe.stats.last().unwrap().clone();
        eprintln!(
            "{inlets:?}: stroke {:.0} ms, delay mean {:.1} ms, worst {:.1} ms, {} stamps",
            start.elapsed().as_secs_f64() * 1000.0,
            stats.delay_ms.mean(),
            stats.delay_ms.worst,
            stats.stamps_line(),
        );
    }
}

/// The middle of the ground above the lowest level of `base`, as a
/// direction.
fn ground_middle(h: &Harness<'static, AppState>, levels: &[u16], base: &[u16]) -> V3 {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let low = *base.iter().min().unwrap();
    let mut sum = [0.0; 3];
    for (i, &level) in levels.iter().enumerate() {
        let w = f64::from(level.saturating_sub(low));
        sum = add(
            sum,
            scale_v(map.texel_dir(i / (n * n), i % n, i / n % n), w),
        );
    }
    normalize(sum)
}

#[test]
#[ignore = "gpu"]
fn a_push_stroke_moves_the_ground_with_the_pen_and_one_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    h.state_mut().globe.brush.mode = Mode::Raise;
    uplift_stroke(&mut h);
    h.state_mut().globe.brush.mode = Mode::Push;
    h.run_steps(2);
    let before = (all_levels(&h), canvas_image(&mut h));
    let pushed = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(pushed.0 != before.0);
    assert!(pushed.1.as_raw() != before.1.as_raw());
    // The stroke moves the ground, and it adds no height.
    let (lo, hi) = (before.0.iter().min(), before.0.iter().max());
    assert!(pushed.0.iter().min() >= lo && pushed.0.iter().max() <= hi);
    // The stroke goes east, and the ground goes east with it.
    let (old, new) = (
        ground_middle(&h, &before.0, &before.0),
        ground_middle(&h, &pushed.0, &before.0),
    );
    assert!(new[1] > old[1] + 0.002, "{old:?} {new:?}");

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");
}

/// A harness in the ocean ridge mode on the empty world, with a crest above
/// the ground.
fn ridge_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::OceanRidge;
    brush.ridge_crest_m = -500.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn an_ocean_ridge_shows_on_the_globe_after_the_pen_goes_up() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a crest below the ground, which
    // changes nothing.
    h.state_mut().globe.brush.ridge_crest_m = vale_terrain::DEFAULT_ELEV_MIN;
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);

    // While the button is down, only the center line shows.
    h.state_mut().globe.brush.ridge_crest_m = -500.0;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    assert!(h.state().globe.ridge_preview().is_some());
    let part = canvas_with_pointer(&mut h);
    assert!(part.as_raw() == flat.as_raw());
    // After the button goes up, the ridge shows, and the heightmap of the
    // document waits for Apply.
    let (from, to) = uplift_ends(&h);
    for i in 13..=24 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    wait_held(&mut h);
    assert!(all_levels(&h) == before);
    let held = canvas_with_pointer(&mut h);
    let changed = held.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 1000, "{changed}");
    settle(&mut h);
    assert!(all_levels(&h) != before);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 2);
}

/// A harness in the seamounts mode on the empty world.
fn seamounts_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::Seamounts;
    brush.seamount_height_m = 1500.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn seamounts_show_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = seamounts_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the volcanoes show.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

/// Paints a stroke with the pen, and holds the pen still for
/// `held` frames before the pen up. Returns the levels after the stroke.
fn pen_stroke(
    h: &mut Harness<'static, AppState>,
    samples: &[vale_app::globe::brush::Sample],
    held: usize,
) -> Vec<u16> {
    h.state_mut().globe.pen_down();
    for &sample in samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.run_steps(held);
    h.state_mut().globe.pen_up();
    h.step();
    settle(h);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn a_seamounts_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_terrain::{Heightmap, SeamountStroke};
    let _gpu = one_gpu_test();
    let mut h = seamounts_harness(7);
    let before = all_levels(&h);
    let app = pen_stroke(&mut h, &ridge_samples_of(0.08), 4);

    // The same steps on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let steps = globe.pen_steps();
    assert!(steps.len() > 4, "{} steps", steps.len());
    let spec = brush.seamount_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let start = Heightmap::new(n, globe.map.base());
    let mut seamounts = SeamountStroke::new(spec, n);
    cpu.begin_stroke();
    for (places, seconds) in steps {
        for plan in seamounts.step(&start, places, *seconds) {
            cpu.seamounts(&plan);
        }
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let raised = cpu.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A pen that holds still grows the volcanoes under it, so a long hold
/// raises the ground more than a short hold.
#[test]
#[ignore = "gpu"]
fn a_long_seamounts_hold_raises_more_than_a_short_hold() {
    let _gpu = one_gpu_test();
    let mut h = seamounts_harness(7);
    let before = all_levels(&h);
    let samples = &ridge_samples_of(0.08)[..3];
    let raised = |levels: &[u16]| -> u64 {
        let pairs = levels.iter().zip(&before);
        pairs.map(|(a, b)| u64::from(a.saturating_sub(*b))).sum()
    };
    let short = raised(&pen_stroke(&mut h, samples, 1));
    let short_steps = h.state().globe.pen_steps().len();
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    let long = raised(&pen_stroke(&mut h, samples, 20));
    let long_steps = h.state().globe.pen_steps().len();
    assert!(long_steps > short_steps, "{long_steps} {short_steps}");
    assert!(short > 0);
    assert!(long > short, "{long} {short}");
}

/// A harness in the plateau mode on the empty world.
fn plateau_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Plateau;
    h.run_steps(2);
    h
}

#[test]
fn the_brush_panel_has_the_plateau_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Age").next().is_none());
    h.get_by_label(vale_app::ui::panels::PLATEAU).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Plateau);
    assert_eq!(
        (brush.plateau_height_m, brush.plateau_age_myr),
        (4000.0, 120.0)
    );
    for name in ["Radius", "Hardness", "Flow", "Height", "Age", "Seed"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Strength", "Density", "Erosion", "Apply", "Discard"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_plateau_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = plateau_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the plateau shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    // The plateau does not lower the ground.
    assert!(after.iter().zip(&before).all(|(a, b)| a >= b));
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_plateau_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_terrain::{Heightmap, PlateauStroke};
    let _gpu = one_gpu_test();
    let mut h = plateau_harness(7);
    let before = all_levels(&h);
    let app = pen_stroke(&mut h, &ridge_samples_of(0.16), 4);

    // The same steps on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let steps = globe.pen_steps();
    assert!(steps.len() > 4, "{} steps", steps.len());
    let spec = brush.plateau_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let start = Heightmap::new(n, globe.map.base());
    let mut plateau = PlateauStroke::new(spec, n);
    cpu.begin_stroke();
    for (places, seconds) in steps {
        for plan in plateau.step(&start, places, *seconds) {
            cpu.plateau(&plan);
        }
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let raised = cpu.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A pen that holds still spreads the plateau under it.
#[test]
#[ignore = "gpu"]
fn a_long_plateau_hold_covers_more_than_a_short_hold() {
    let _gpu = one_gpu_test();
    let mut h = plateau_harness(7);
    let before = all_levels(&h);
    let samples = &ridge_samples_of(0.08)[..3];
    let raised = |levels: &[u16]| levels.iter().zip(&before).filter(|(a, b)| a > b).count();
    let short = raised(&pen_stroke(&mut h, samples, 6));
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    let long = raised(&pen_stroke(&mut h, samples, 40));
    assert!(long > short, "{long} {short}");
}

/// A harness in the scarp mode on the empty world. The hillshade shows
/// the scarp, which the colors of the deep floor do not show.
fn scarp_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let id = brush_layer(&h);
    set_hillshade(&mut h, id, true, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Scarp;
    h.run_steps(2);
    h
}

#[test]
fn the_brush_panel_has_the_scarp_mode_and_its_settings() {
    use vale_app::ui::panels::{SCARP, SCARP_HINT, SLIDE_SCARS};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label(SLIDE_SCARS).next().is_none());
    h.get_by_label(SCARP).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Scarp);
    assert_eq!((brush.scarp_drop_m, brush.scarp_width_km), (2000.0, 20.0));
    assert_eq!((brush.scarp_steps, brush.scarp_scars), (1, false));
    for name in [
        SCARP_HINT,
        "Radius",
        "Hardness",
        "Flow",
        "Drop",
        "Width",
        "Steps",
        SLIDE_SCARS,
        "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Strength", "Height", "Age", "Erosion", "Apply", "Discard"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label(SLIDE_SCARS).click();
    h.run_steps(2);
    assert!(h.state().globe.brush.scarp_scars);
}

#[test]
#[ignore = "gpu"]
fn a_scarp_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = scarp_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the scarp shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let lowered = after.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(lowered > 100, "{lowered}");
    // With no slide scars, the scarp does not raise the ground.
    assert!(after.iter().zip(&before).all(|(a, b)| a <= b));
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_scarp_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, ScarpStroke};
    let _gpu = one_gpu_test();
    let mut h = scarp_harness(7);
    let brush = &mut h.state_mut().globe.brush;
    (brush.scarp_steps, brush.scarp_scars) = (3, true);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.scarp_spec(globe.world_km, globe.world_seed);
    assert_eq!((spec.seed, spec.steps, spec.scars), (7, 3, true));
    let mut cpu = Heightmap::new(n, globe.map.base());
    let mut scarp = ScarpStroke::new(spec, n, cpu.elevation());
    cpu.begin_stroke();
    for s in &stamps {
        let plan = scarp.stamp(&cpu, s.center, s.radius, s.hardness, s.flow);
        cpu.scarp(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let lowered = cpu.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(lowered > 100, "{lowered}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A harness in the abyssal hills mode on the empty world. The hillshade
/// shows the hills, which are too low for the colors.
fn abyssal_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let id = brush_layer(&h);
    set_hillshade(&mut h, id, true, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::AbyssalHills;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn abyssal_hills_show_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = abyssal_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the hills show.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    // The hills go above and below the floor.
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    let lowered = after.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(raised > 100 && lowered > 100, "{raised} {lowered}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn an_abyssal_hills_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{AbyssalStroke, Heightmap};
    let _gpu = one_gpu_test();
    let mut h = abyssal_harness(7);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.abyssal_spec(globe.world_km, globe.world_seed);
    assert_eq!((spec.seed, spec.rate, spec.hills), (7, 60.0, 1.0));
    let mut cpu = Heightmap::new(n, globe.map.base());
    let mut abyssal = AbyssalStroke::new(spec, n, cpu.elevation());
    cpu.begin_stroke();
    for s in &stamps {
        abyssal.push(vale_terrain::PenPlace {
            center: s.center,
            radius: s.radius,
            hardness: s.hardness,
            flow: s.flow,
        });
    }
    for plan in abyssal.plans() {
        cpu.abyssal(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 1000, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

#[test]
#[ignore = "gpu"]
fn an_ocean_ridge_stroke_gives_the_levels_of_the_cpu_ridge() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, RidgeLine};
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    h.state_mut().globe.pen_down();
    for sample in ridge_samples() {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.ridge_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut line = RidgeLine::new(spec, n, Elevation::default());
    for stamp in &stamps {
        // The flow of a mouse gives the full height.
        assert_eq!(stamp.flow, 1.0);
        line.push(stamp.center, stamp.flow);
    }
    assert!(line.len() > 20, "{}", line.len());
    let mut cpu = Heightmap::new(n, globe.map.base());
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.ridge(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    // The line is on two faces.
    let on_face = |face: usize| cpu[face * n * n..][..n * n] != before[face * n * n..][..n * n];
    assert!((0..6).filter(|face| on_face(*face)).count() >= 2);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The top is near the Crest setting. The rift mountains and the axial
    // high go above it by 800 m at most.
    let crest = Elevation::default().level(-500.0);
    let rim = Elevation::default().level(300.0) - crest + 2;
    let top = *app.iter().max().unwrap();
    let lift = crest - Elevation::default().level(-2500.0);
    assert!(
        top <= crest + rim && top + lift / 4 > crest,
        "{top} of {crest}"
    );
}

#[test]
#[ignore = "gpu"]
fn two_equal_ocean_ridge_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    assert_eq!(h.state().globe.world_seed, 7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = ridge_harness(7);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = ridge_harness(8);
    assert!(all_levels(&h) == before);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_an_ocean_ridge_stroke() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    let ridge = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(ridge.0 != before.0);
    assert!(ridge.1.as_raw() != before.1.as_raw());
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == ridge.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == ridge.1.as_raw(), "the render");
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    // The ridge of a stroke with the second settings.
    let mut h = ridge_harness(7);
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    h.state_mut().globe.brush.flow = 0.5;
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = ridge_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert!(globe.ridge_preview().is_some_and(|line| line.len() > 10));
    // The ridge shows, and the heightmap of the document waits for it.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    // Apply waits for the ridge of the new settings.
    let globe = &mut h.state_mut().globe;
    globe.brush.ridge_crest_m = -1500.0;
    globe.brush.flow = 0.5;
    globe.apply_held();
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    let applied = all_levels(&h);
    let worst = applied
        .iter()
        .zip(&direct)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_waits_for_the_settings_to_hold_still() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // The plans that went to the GPU.
    let plans = |h: &Harness<'static, AppState>| h.state().globe.stats.last().unwrap().stamps.count;
    let first = plans(&h);
    // A slider drag changes the setting in each frame.
    let start = std::time::Instant::now();
    for crest in [-1200.0, -1400.0, -1600.0] {
        h.state_mut().globe.brush.ridge_crest_m = crest;
        h.step();
        assert!(h.state().globe.held_updating());
    }
    if start.elapsed() < std::time::Duration::from_millis(200) {
        assert_eq!(plans(&h), first);
    }
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // One redraw follows the last setting.
    assert_eq!(plans(&h), 2 * first);
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_follows_the_size_of_the_brush() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    // A larger ridge covers the old one, and a smaller one puts back the
    // ground first. Thus a size and back gives the ridge of the stroke.
    for radius in [0.07, 0.13] {
        let mut h = ridge_harness(7);
        pen_line(&mut h, |_| {});
        wait_held(&mut h);
        let first = canvas_image(&mut h);
        // A locked size sets the radius on the sphere.
        h.state_mut().globe.brush.lock = Some(radius);
        wait_held(&mut h);
        assert!(canvas_image(&mut h).as_raw() != first.as_raw(), "{radius}");
        h.state_mut().globe.brush.lock = Some(0.1);
        wait_held(&mut h);
        settle(&mut h);
        let applied = all_levels(&h);
        let worst = applied
            .iter()
            .zip(&direct)
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(worst.unwrap() <= 2, "{radius}: {worst:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn discarding_a_held_ocean_ridge_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    for undo in [false, true] {
        let mut h = ridge_harness(7);
        let before = (all_levels(&h), canvas_image(&mut h));
        pen_line(&mut h, |_| {});
        wait_held(&mut h);
        // An undo discards the held stroke.
        let globe = &mut h.state_mut().globe;
        assert!(globe.can_undo());
        if undo {
            assert!(globe.undo());
        } else {
            globe.discard_held();
        }
        run_until_idle(&mut h);
        h.run_steps(2);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none() && !globe.can_undo(), "{undo}");
        assert!(all_levels(&h) == before.0, "{undo}");
        let image = canvas_image(&mut h);
        assert!(image.as_raw() == before.1.as_raw(), "{undo}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_new_stroke_or_another_mode_applies_a_held_ocean_ridge() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    h.state_mut().globe.brush.mode = Mode::Raise;
    run_until_idle(&mut h);
    let ridge = all_levels(&h);
    assert!(ridge != before);

    // The second stroke applies the first one, so one undo takes away the
    // second stroke only.
    // The second stroke starts far from the line of the first one.
    h.state_mut().globe.brush.mode = Mode::OceanRidge;
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let far = ridge_samples().into_iter().map(|mut sample| {
        let [x, y, z] = sample.dir.unwrap();
        sample.dir = Some(lonlat_to_dir(
            y.atan2(x).to_degrees(),
            z.asin().to_degrees() + 40.0,
        ));
        sample
    });
    pen_line_of(&mut h, far.collect(), |_| {});
    settle(&mut h);
    assert!(all_levels(&h) != ridge);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == ridge);
}

/// The samples of a stroke across the line of `ridge_samples`, which
/// starts and ends within 1.5 brush radii of it.
fn fracture_samples() -> Vec<vale_app::globe::brush::Sample> {
    let places = (0..=28).map(|i| (40.0, -10.0 + 0.5 * f64::from(i)));
    places
        .map(|(lon, lat)| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 0.1,
        })
        .collect()
}

/// The lowest level near each place of `fracture_samples` moved to the
/// longitude `lon`, within 1 degree of longitude.
fn trough_levels(h: &Harness<'static, AppState>, lon: f64) -> Vec<u16> {
    let map = &h.state().globe.map;
    let places = (0..=28).map(|i| -10.0 + 0.5 * f64::from(i));
    places
        .map(|lat| {
            let lons = (-20..=20).map(|k| lon + 0.05 * f64::from(k));
            lons.map(|lon| map.sample(lonlat_to_dir(lon, lat)))
                .min()
                .unwrap()
        })
        .collect()
}

/// The largest difference between two lists of levels.
fn worst_difference(a: &[u16], b: &[u16]) -> u16 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

/// The levels of the ridge of `pen_line` with this crest, applied, with the
/// fracture zone of `fracture_samples` or without it.
fn fracture_levels(crest_m: f64, fracture: bool) -> Vec<u16> {
    let mut h = ridge_harness(7);
    h.state_mut().globe.brush.ridge_crest_m = crest_m;
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    if fracture {
        pen_line_of(&mut h, fracture_samples(), |_| {});
        wait_held(&mut h);
    }
    settle(&mut h);
    all_levels(&h)
}

#[test]
#[ignore = "gpu"]
fn a_fracture_zone_across_a_held_ocean_ridge_deepens_the_ground_along_it() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let plain = band_levels(&h);
    drop(h);

    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let held = canvas_image(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    // The ridge stays held, with the new fracture zone.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert_eq!(globe.fracture_preview().len(), 1);
    assert!(canvas_image(&mut h).as_raw() != held.as_raw());
    settle(&mut h);
    let along = band_levels(&h);
    // The trough of the transform fault follows the boundary that the drawn
    // line snaps to, so it runs along the band near the line. A seeded
    // fracture zone only crosses the band, so the band has more deep places
    // with the drawn line. The trough breaks into pieces, so the count is of
    // places, not a mean.
    let deep = |levels: &[u16]| {
        let mut sorted = levels.to_vec();
        sorted.sort_unstable();
        let median = sorted[sorted.len() / 2];
        levels.iter().filter(|&&l| l + 2500 < median).count()
    };
    assert!(
        deep(&along) > deep(&plain),
        "{} {}",
        deep(&along),
        deep(&plain)
    );
}

/// The levels of `trough_levels` in a band from 38 to 44 degrees of
/// longitude around the line of `fracture_samples`.
fn band_levels(h: &Harness<'static, AppState>) -> Vec<u16> {
    [39.0, 41.0, 43.0]
        .into_iter()
        .flat_map(|lon| trough_levels(h, lon))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_fracture_zone_of_a_held_ocean_ridge_stays_after_a_settings_change() {
    let _gpu = one_gpu_test();
    let direct = fracture_levels(-1500.0, true);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    wait_held(&mut h);
    assert_eq!(h.state().globe.fracture_preview().len(), 1);
    settle(&mut h);
    let applied = all_levels(&h);
    let worst = worst_difference(&applied, &direct);
    assert!(worst <= 2, "{worst}");
}

#[test]
#[ignore = "gpu"]
fn undo_takes_away_the_last_fracture_zone_of_a_held_ocean_ridge() {
    let _gpu = one_gpu_test();
    let plain = fracture_levels(-500.0, false);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    assert!(h.state().globe.can_undo());
    assert!(h.state_mut().globe.undo());
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert!(globe.fracture_preview().is_empty());
    settle(&mut h);
    let worst = worst_difference(&all_levels(&h), &plain);
    assert!(worst <= 2, "{worst}");
}

#[test]
#[ignore = "gpu"]
fn a_short_stroke_far_from_a_held_ocean_ridge_applies_it() {
    let _gpu = one_gpu_test();
    let plain = fracture_levels(-500.0, false);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let far = (0..5).map(|i| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(50.0 + 0.5 * f64::from(i), 40.0)),
        flow: 0.5,
        radius: 0.1,
    });
    pen_line_of(&mut h, far.collect(), |_| {});
    // The new stroke is held or changed nothing. Without it, the levels
    // are those of the first ridge.
    for _ in 0..400 {
        let globe = &h.state().globe;
        if globe.holding().is_some() || !globe.busy() {
            break;
        }
        h.step();
    }
    assert!(h.state().globe.fracture_preview().is_empty());
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(all_levels(&h) == plain);
}

/// A harness in the range mode on the empty world, with this seed and this
/// erosion.
fn range_harness(seed: u32, erosion: f64) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::Range;
    brush.erosion = erosion;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the margin shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    assert!(h.state().globe.holding().is_none());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, MarginStroke};
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    // `a_margin_stroke_erodes_its_slope_after_the_last_stamp` tests the
    // erosion.
    h.state_mut().globe.brush.erosion = 0.0;
    let before = all_levels(&h);
    let app = margin_stroke(&mut h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.margin_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    set_coast(&mut cpu);
    let mut start = Heightmap::new(n, globe.map.base());
    set_coast(&mut start);
    let mut margin = MarginStroke::new(spec, n);
    cpu.begin_stroke();
    for s in &stamps {
        let plan = margin.stamp(&start, s.center, s.radius, s.hardness, s.flow);
        cpu.margin(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 500, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_does_not_change_the_land() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    let after = margin_stroke(&mut h);
    let sea = Elevation::default().level(0.0);
    let land = before.iter().filter(|&&level| level > sea).count();
    assert!(land > 1000, "{land}");
    let pairs = before.iter().zip(&after);
    let moved = pairs.clone().filter(|(a, b)| **a > sea && a != b).count();
    assert_eq!(moved, 0);
    // The stroke changes the sea floor, and the sea stays sea.
    let changed = pairs.clone().filter(|(a, b)| **a <= sea && a != b).count();
    assert!(changed > 500, "{changed}");
    assert!(pairs.filter(|(a, _)| **a <= sea).all(|(_, b)| *b <= sea));
}

#[test]
#[ignore = "gpu"]
fn two_equal_margin_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    let first = margin_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(margin_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = margin_harness(7);
    assert!(margin_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = margin_harness(8);
    let other = margin_stroke(&mut h);
    assert!(other != before && other != first);
}

/// A harness in the hotspot track mode on the empty world.
fn hotspot_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Hotspot;
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`, with the track applied.
fn hotspot_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

/// The levels of the stroke of `pen_line` with the settings of the brush,
/// on the CPU: the track, and the track after its erosion.
fn cpu_hotspot(h: &Harness<'static, AppState>) -> (Vec<u16>, Vec<u16>) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Erosion, Heightmap, HotspotLine, erode_hotspot, hotspot_window};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.hotspot_spec(0.1, globe.world_km, globe.world_seed);
    let mut line = HotspotLine::new(spec, n);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    let start = Heightmap::new(n, globe.map.base());
    line.finish(&start);
    assert!(!line.volcanoes().is_empty());
    let mut track = start.snapshot();
    track.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        track.hotspot(&plan);
        from = plan.end;
    }
    track.end_stroke();
    let window = hotspot_window(&line, n);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_hotspot(&mut erosion, &line, brush.erosion);
    let mut eroded = track.snapshot();
    eroded.begin_stroke();
    eroded.erode(&step);
    eroded.end_stroke();
    (levels_of_map(&track), levels_of_map(&eroded))
}

#[test]
#[ignore = "gpu"]
fn a_hotspot_track_goes_into_the_heightmap_at_pen_up_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = hotspot_harness(7);
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = (all_levels(&h), canvas_image(&mut h));
    // While the pen draws, only the line shows.
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.ridge_preview().is_some());
    });
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    run_until_idle(&mut h);
    // No card asks for Apply.
    assert!(h.query_all_by_label("Apply").next().is_none());
    assert!(h.query_all_by_label("Discard").next().is_none());
    let after = (all_levels(&h), canvas_image(&mut h));
    assert!(after.1.as_raw() != before.1.as_raw());

    // The track of the CPU, with the erosion of its islands.
    let (track, cpu) = cpu_hotspot(&h);
    let changed = cpu.iter().zip(&before.0).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    let worst = after.0.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    let eroded = track.iter().zip(&cpu).filter(|(t, c)| c < t).count();
    assert!(eroded > 10, "{eroded}");

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after.0);
    assert!(canvas_image(&mut h).as_raw() == after.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn two_equal_hotspot_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = hotspot_harness(7);
    let before = all_levels(&h);
    let first = hotspot_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(hotspot_stroke(&mut h) == first);
    // Without erosion, the stroke differs.
    assert!(h.state_mut().globe.undo());
    h.state_mut().globe.brush.erosion = 0.0;
    let plain = hotspot_stroke(&mut h);
    assert!(plain != first && plain != before);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = hotspot_harness(7);
    assert!(hotspot_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = hotspot_harness(8);
    let other = hotspot_stroke(&mut h);
    assert!(other != before && other != first);
}

/// Writes an image of the globe after a hotspot track stroke in the iPad
/// layout, near the islands, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_a_hotspot_track() {
    use vale_app::ui::Layout;
    let _gpu = one_gpu_test();
    let mut state = state();
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    add_height(&mut state);
    state.set_layout(Layout::Pad);
    state.globe.tool = Tool::Brush;
    state.globe.brush.mode = Mode::Hotspot;
    state.globe.preview.graticule = false;
    let size = (1194.0, 834.0);
    let mut h = headless::ui_harness_on(state, size, 1.0, render_state());
    h.set_render_every_step(true);
    h.run_steps(3);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    // The end of the line is the hotspot, at 80° east.
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(77.0, 3.0);
    globe.view.zoom = 9.0;
    h.run_steps(3);
    save(&h.render().unwrap(), "hotspot-pad-islands");
}

#[test]
fn the_brush_panel_has_the_hotspot_track_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Plate speed").next().is_none());
    h.get_by_label("Hotspot track").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Hotspot);
    assert!(brush.size_is_fixed());
    assert_eq!(
        (
            brush.hotspot_height_m,
            brush.hotspot_speed_mm,
            brush.hotspot_reefs
        ),
        (4000.0, 90.0, false)
    );
    for name in [
        "Draw the track toward the hotspot.",
        "Radius",
        "Flow",
        "Height",
        "Spacing",
        "Age progression",
        "Plate speed",
        "11 Myr for each 1,000 km",
        "Reefs",
        "Seed",
        "Erosion",
        "Branching",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Lock size",
        "Crest",
        "Apply",
        "Discard",
        "Wind",
        "Rain shadow",
        "Age",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // With no age progression, the age of the chain takes the place of the
    // plate speed.
    h.state_mut().globe.brush.hotspot_age_progression = false;
    h.run_steps(2);
    assert!(h.query_all_by_label("Age").next().is_some());
    for name in ["Plate speed", "11 Myr for each 1,000 km"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

/// A harness in the island chain mode on the empty world.
fn island_chain_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::IslandChain;
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`.
fn island_chain_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn an_island_chain_goes_into_the_heightmap_at_pen_up_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // While the pen draws, only the line shows.
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.ridge_preview().is_some());
    });
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    run_until_idle(&mut h);
    assert!(h.query_all_by_label("Apply").next().is_none());
    let after = (all_levels(&h), canvas_image(&mut h));
    let changed = after
        .0
        .iter()
        .zip(&before.0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 2000, "{changed}");
    assert!(after.1.as_raw() != before.1.as_raw());

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after.0);
    assert!(canvas_image(&mut h).as_raw() == after.1.as_raw());
}

/// The canvas above the card at its bottom.
fn canvas_top(h: &mut Harness<'static, AppState>) -> Vec<u8> {
    let image = canvas_image(h);
    let rows = image.height().saturating_sub(100);
    image::imageops::crop_imm(&image, 0, 0, image.width(), rows)
        .to_image()
        .into_raw()
}

#[test]
#[ignore = "gpu"]
fn cancel_stops_an_island_chain_with_no_change() {
    use vale_app::globe::Finish;
    use vale_app::ui::panels::CANCEL_FINISH;
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let globe = &mut h.state_mut().globe;
    globe.finish_show = std::time::Duration::ZERO;
    globe.set_rivers_sync(true);
    globe.hold_island_erosion(true);
    let before = (
        all_levels(&h),
        canvas_image(&mut h),
        h.state().globe.edits(),
    );
    pen_line(&mut h, |_| {});
    h.run_steps(2);
    // The laid chain shows, and its erosion waits.
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.can_cancel_finish());
    let top = canvas_top(&mut h);
    let rows = before.1.height().saturating_sub(100);
    let old_top = image::imageops::crop_imm(&before.1, 0, 0, before.1.width(), rows);
    assert!(top != old_top.to_image().into_raw());

    h.get_by_label(CANCEL_FINISH).click();
    h.step();
    h.state_mut().globe.hold_island_erosion(false);
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert!(!globe.can_undo());
    assert_eq!(globe.edits(), before.2);
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.query_by_label(CANCEL_FINISH).is_none());
}

/// The stroke of a worker that starts while the pen draws is the stroke of
/// the work after the pen goes up, in one undo step.
#[test]
#[ignore = "gpu"]
fn the_early_work_of_an_island_chain_does_not_change_the_stroke() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    // The line is long next to the brush radius, so it has early work.
    h.state_mut().globe.brush.size_points = 10.0;
    h.run_steps(2);
    let before = all_levels(&h);
    let late = island_chain_stroke(&mut h);
    assert!(late != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);

    h.state_mut().globe.set_rivers_sync(false);
    for pause in [2, 20] {
        let pause = std::time::Duration::from_millis(pause);
        pen_line(&mut h, |_| std::thread::sleep(pause));
        for _ in 0..4000 {
            h.step();
            if !h.state().globe.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(all_levels(&h) == late);
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert!(all_levels(&h) == before);
        assert!(!h.state().globe.can_undo());
    }
}

#[test]
#[ignore = "gpu"]
fn two_equal_island_chain_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let before = all_levels(&h);
    let first = island_chain_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(island_chain_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = island_chain_harness(7);
    assert!(island_chain_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = island_chain_harness(8);
    let other = island_chain_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
fn the_brush_panel_has_the_island_chain_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Land").next().is_none());
    h.get_by_label("Island chain").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::IslandChain);
    assert!(brush.size_is_fixed());
    assert_eq!(
        (brush.islands_height_m, brush.islands_land),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLANDS_LAND)
    );
    for name in [
        "Draw the line of the chain.",
        "Radius",
        "Flow",
        "Height",
        "Land",
        "Seed",
        "Erosion",
        "Branching",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Lock size",
        "Plate speed",
        "Apply",
        "Discard",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_range_stroke_gives_the_levels_of_the_cpu_range() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, RangeLine};
    let _gpu = one_gpu_test();
    let mut h = range_harness(7, 0.0);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.range_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut line = RangeLine::new(spec, n);
    for stamp in &stamps {
        // The flow of a mouse gives the full height.
        assert_eq!(stamp.flow, 1.0);
        line.push(stamp.center, stamp.flow);
    }
    assert!(line.len() > 20, "{}", line.len());
    let mut cpu = Heightmap::new(n, globe.map.base());
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.range(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    // The belt is on two faces.
    let on_face = |face: usize| cpu[face * n * n..][..n * n] != before[face * n * n..][..n * n];
    assert!((0..6).filter(|face| on_face(*face)).count() >= 2);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The top is near the height of the brush above the ground.
    let base = globe.map.base();
    let height = Elevation::default().level(brush.strength_m) - Elevation::default().level(0.0);
    let top = *app.iter().max().unwrap();
    assert!(top > base + height / 2 && top <= base + height, "{top}");
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_range_stroke() {
    let _gpu = one_gpu_test();
    let raised = uplift_stroke(&mut range_harness(7, 0.0));
    let mut h = range_harness(7, 0.5);
    let before = (all_levels(&h), canvas_image(&mut h));
    let range = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(range.0 != before.0);
    assert!(range.1.as_raw() != before.1.as_raw());
    // The plans and the erode steps are one stroke, and the steps lower the
    // range.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
    let sum = |levels: &[u16]| levels.iter().map(|&l| u64::from(l)).sum::<u64>();
    assert!(sum(&range.0) < sum(&raised));

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == range.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == range.1.as_raw(), "the render");
}

#[test]
#[ignore = "gpu"]
fn two_equal_range_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = range_harness(7, 0.5);
    assert_eq!(h.state().globe.world_seed, 7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = range_harness(7, 0.5);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = range_harness(8, 0.5);
    assert!(all_levels(&h) == before);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
fn the_brush_panel_has_the_range_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for name in ["Height", "Spacing", "Seed", "Erosion"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Range").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Range);
    assert_eq!(brush.range_spacing_km, 30.0);
    for name in [
        "Radius",
        "Flow",
        "Height",
        "Spacing",
        "Seed",
        "Erosion",
        "Wind",
        "Rain shadow",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Strength", "Angle", "Crest", "Scale"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The sliders set the spacing and the seed of the world.
    set_slider(&mut h, "Spacing", 120.0);
    set_slider(&mut h, "Seed", 42.0);
    let s = h.state();
    assert_eq!(s.globe.brush.range_spacing_km, 120.0);
    assert_eq!(s.doc.project.world.seed, 42);
    // On a small world, the lowest spacing is three pixels of the layer.
    h.state_mut().doc.project.world.radius_km = 400.0;
    h.run_steps(2);
    set_slider(&mut h, "Spacing", 0.1);
    let face = h.state().globe.map.face_size() as f64;
    let lowest = 3.0 * std::f64::consts::FRAC_PI_2 / face * 400.0;
    assert!(lowest < 5.0, "{lowest}");
    assert!((h.state().globe.brush.range_spacing_km - lowest).abs() < 1e-9);
}

/// Paints the area of the basin tests and the river of `ridge_samples` in
/// it, and waits for the held basin.
fn basin_with_river(h: &mut Harness<'static, AppState>) {
    basin_area(h);
    basin_stroke(h, AreaPaint::River, ridge_samples());
    assert_eq!(h.state().globe.basin_rivers(), 1);
}

#[test]
#[ignore = "gpu"]
fn a_subtract_stroke_cuts_the_basin_area_and_an_empty_area_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    let cut = basin_samples(65.0, 95.0, 0.0, BASIN_RADIUS);
    basin_area(&mut h);
    // While the pen is down, the cut shows in the outline of the area, and
    // the band does not show.
    let held = h.state().globe.area_preview().expect("the area").outline;
    let mut cut_shown = false;
    h.state_mut().globe.brush.area_paint = AreaPaint::Subtract;
    pen_line_of(&mut h, cut.clone(), |h| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let preview = h.state().globe.area_preview().expect("the area");
        assert!(preview.band.is_empty());
        cut_shown |= preview.outline != held;
    });
    assert!(cut_shown);
    wait_held(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let area = (AreaPaint::Add, basin_area_samples());
    let strokes = [area.clone(), (AreaPaint::Subtract, cut)];
    let cpu = cpu_basin(&h, &ground, &strokes, &[]);
    assert!(cpu != cpu_basin(&h, &ground, &[area], &[]));
    assert!(all_levels(&h) == cpu);
    drop(h);

    // A stroke that takes away the whole area puts back the ground, and
    // the basin stays held.
    let mut h = basin_harness(7);
    basin_area(&mut h);
    let all = basin_samples(0.0, 100.0, 0.0, 1.5 * BASIN_RADIUS);
    basin_stroke(&mut h, AreaPaint::Subtract, all);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert!(globe.area_preview().unwrap().outline.is_empty());
    // Apply reads the texels of the GPU back.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

/// An undo or a redo of the held basin, and the frames until its basin
/// arrives.
fn basin_step(h: &mut Harness<'static, AppState>, redo: bool) {
    let globe = &mut h.state_mut().globe;
    assert!(if redo { globe.redo() } else { globe.undo() });
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
}

/// The samples of the rivers of the undo tests.
fn basin_river(lat: f64) -> Vec<vale_app::globe::brush::Sample> {
    basin_samples(20.0, 55.0, lat, BASIN_RADIUS)
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_and_paint_again_the_strokes_of_a_held_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    let cut = basin_samples(70.0, 95.0, 0.0, BASIN_RADIUS);
    basin_area(&mut h);
    basin_stroke(&mut h, AreaPaint::Subtract, cut.clone());
    basin_stroke(&mut h, AreaPaint::River, basin_river(-3.0));
    assert_eq!(h.state().globe.basin_rivers(), 1);
    assert!(!h.state().globe.can_redo());
    // An undo takes back the last stroke, a river or a change of the area,
    // and a redo paints it again. The heightmap does not change.
    basin_step(&mut h, false);
    assert_eq!(h.state().globe.basin_rivers(), 0);
    basin_step(&mut h, false);
    let globe = &h.state().globe;
    assert!(globe.can_undo() && globe.can_redo());
    basin_step(&mut h, true);
    let globe = &h.state().globe;
    assert!(globe.can_redo() && globe.basin_rivers() == 0);
    assert!(all_levels(&h) == before && !globe.map.can_undo());
    // Apply puts the basin of the strokes before the undo into the
    // heightmap, as one undo step.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [
        (AreaPaint::Add, basin_area_samples()),
        (AreaPaint::Subtract, cut),
    ];
    assert!(all_levels(&h) == cpu_basin(&h, &ground, &strokes, &[]));
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before && !h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn an_undo_of_the_first_basin_stroke_puts_back_the_ground_and_ends_the_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    basin_area(&mut h);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    assert!(!globe.can_undo() && !globe.can_redo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_new_basin_stroke_after_an_undo_drops_the_redo() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    basin_area(&mut h);
    basin_stroke(&mut h, AreaPaint::River, basin_river(-3.0));
    basin_step(&mut h, false);
    assert!(h.state().globe.can_redo());
    basin_stroke(&mut h, AreaPaint::River, basin_river(3.0));
    let globe = &h.state().globe;
    assert!(!globe.can_redo() && globe.basin_rivers() == 1);
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [(AreaPaint::Add, basin_area_samples())];
    let cpu = cpu_basin(&h, &ground, &strokes, &[basin_river(3.0)]);
    assert!(all_levels(&h) == cpu);
}

#[test]
#[ignore = "gpu"]
fn a_held_basin_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    // The basin of a stroke with the second height.
    let mut h = basin_harness(7);
    let height = 0.5 * h.state().globe.brush.strength_m;
    h.state_mut().globe.brush.strength_m = height;
    basin_with_river(&mut h);
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = basin_harness(7);
    let before = all_levels(&h);
    basin_with_river(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    // The lines stay on the canvas while the basin is held.
    assert!(globe.area_preview().is_some());
    assert!(all_levels(&h) == before);
    let first = canvas_image(&mut h);
    h.state_mut().globe.brush.strength_m = height;
    wait_held(&mut h);
    assert!(all_levels(&h) == before);
    assert!(canvas_image(&mut h).as_raw() != first.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == direct);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
}

#[test]
#[ignore = "gpu"]
fn another_mode_or_tool_applies_a_held_basin() {
    let _gpu = one_gpu_test();
    for change in [
        (|g: &mut vale_app::globe::Globe| g.brush.mode = Mode::Range) as fn(&mut _),
        |g| g.tool = Tool::Pan,
    ] {
        let mut h = basin_harness(7);
        let ground = h.state().globe.map.snapshot();
        let before = all_levels(&h);
        basin_with_river(&mut h);
        let strokes = [(AreaPaint::Add, basin_area_samples())];
        let cpu = cpu_basin(&h, &ground, &strokes, &[ridge_samples()]);
        change(&mut h.state_mut().globe);
        run_until_idle(&mut h);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.area_preview().is_none());
        let app = all_levels(&h);
        assert!(app != before);
        assert!(app == cpu);
        // The basin is one undo step.
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert!(all_levels(&h) == before);
    }
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    h.state_mut().globe.set_rivers_sync(false);
    let before = all_levels(&h);
    pen_line_of(&mut h, basin_area_samples(), |_| {});
    // The river stroke starts while the worker makes the basin of the
    // area.
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    pen_line(&mut h, |_| {});
    assert_eq!(h.state().globe.basin_rivers(), 1);
    // The frames that run while the worker makes the basin.
    let mut waited = 0;
    let mut frames = 0;
    while h.state().globe.busy() {
        if h.state().globe.basin_pending() {
            waited += 1;
        }
        if h.state().globe.held_idle() {
            h.state_mut().globe.apply_held();
        }
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(waited > 0, "{waited}");
    let globe = &h.state().globe;
    assert!(!globe.basin_pending());
    assert!(globe.can_undo());
    assert!(all_levels(&h) != before);
    assert_eq!(globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_basin_stroke() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // A mouse stroke paints the area, and then the basin is applied.
    let basin = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(basin.0 != before.0);
    assert!(basin.1.as_raw() != before.1.as_raw());
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == basin.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == basin.1.as_raw(), "the render");
}

#[test]
fn the_brush_panel_has_the_basin_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Density").next().is_none());
    h.get_by_label("Basin").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Basin);
    assert_eq!(brush.basin_density_km, 20.0);
    for name in [
        "Radius",
        "Height",
        "Density",
        "Age",
        "Lakes",
        "River cut",
        "Deposition",
        "Uplift",
        "Erosion",
        "Branching",
        "Seed",
        "Wind",
        "Rain shadow",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The pressure sets the radius of the band, so the mode has no flow.
    for name in [
        "Hardness",
        "Flow",
        "Spacing",
        "Channel width",
        "Floodplain",
        "Strength",
        "Apply",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The sliders set the density and the seed of the world.
    set_slider(&mut h, "Density", 120.0);
    set_slider(&mut h, "Seed", 42.0);
    let s = h.state();
    assert_eq!(s.globe.brush.basin_density_km, 120.0);
    assert_eq!(s.doc.project.world.seed, 42);
}

/// A harness with an ocean ridge on the empty world, for the screenshots.
/// The stroke is 8,000 km long with a bend, and the brush radius is 1,000
/// km. `edit` changes the default brush.
fn ridge_shot(
    seed: u32,
    edit: impl Fn(&mut vale_app::globe::brush::BrushSettings),
) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(2048);
    state.doc.project.world.seed = seed;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.brush.mode = Mode::OceanRidge;
    edit(&mut globe.brush);
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=72 {
        let (lon, lat) = ridge_shot_place(f64::from(i) / 72.0);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 1000.0 / world_km,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    h
}

/// Saves the canvas with the full stroke and with the bend of the stroke,
/// each in the stepped tints and in grey.
fn save_ridge_shots(h: &mut Harness<'static, AppState>, name: &str) {
    let views = [("", (0.0, 0.0), 1.6), ("-near", (-16.0, -9.0), 4.0)];
    for (view, (lon, lat), zoom) in views {
        for (grey, tail) in [(false, ""), (true, "-grey")] {
            let globe = &mut h.state_mut().globe;
            globe.view = GlobeView::centered(lon, lat);
            globe.view.zoom = zoom;
            globe.preview.display = if grey {
                vale_store::RasterDisplay::Grey
            } else {
                vale_store::RasterDisplay::Bands
            };
            save(&canvas_image(h), &format!("{name}{view}{tail}"));
        }
    }
}

/// Writes images of an ocean ridge on the empty world, for a person to look
/// at: one ridge with the default settings, and one with a crest above the
/// sea.
#[test]
#[ignore]
fn manual_screenshots_of_an_ocean_ridge() {
    let _gpu = one_gpu_test();
    let mut h = ridge_shot(7, |_| {});
    save_ridge_shots(&mut h, "ocean-ridge-default");
    drop(h);
    let mut h = ridge_shot(7, |brush| brush.ridge_crest_m = RIDGE_SHOT_CREST_M);
    save_ridge_shots(&mut h, "ocean-ridge");
}

/// A picture of a part of a heightmap in the equirectangular projection.
/// `window` is the west, south, east, and north limit in degrees. `color`
/// gives the color of a pixel from the elevation in meters and from the
/// shade of the ground, from 0 to 1, with the light from the north-west.
fn map_picture(
    map: &vale_terrain::Heightmap,
    window: [f64; 4],
    width: u32,
    color: impl Fn(f64, f64) -> [u8; 3],
) -> image::RgbaImage {
    let [west, south, east, north] = window;
    let step = (east - west) / f64::from(width);
    let height = ((north - south) / step) as u32;
    let meters = |x: i64, y: i64| {
        let (lon, lat) = (
            west + (x as f64 + 0.5) * step,
            north - (y as f64 + 0.5) * step,
        );
        // The mean of 4 places in the pixel.
        let places = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
        let levels = places.map(|(dx, dy)| {
            let dir = lonlat_to_dir(lon + dx * step, lat + dy * step);
            Elevation::default().meters(map.sample(dir))
        });
        levels.iter().sum::<f64>() / 4.0
    };
    // The heights are 40 times higher for the shade.
    let km = step.to_radians() * 6371.0;
    let slope = |a: f64, b: f64| 40.0 * (a - b) / (2000.0 * km);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (i64::from(x), i64::from(y));
        let east = slope(meters(x + 1, y), meters(x - 1, y));
        let south = slope(meters(x, y + 1), meters(x, y - 1));
        let shade = 0.55 * (1.0 + east + south) / (1.0 + east * east + south * south).sqrt();
        let [r, g, b] = color(meters(x, y), shade.clamp(0.0, 1.0));
        image::Rgba([r, g, b, 255])
    })
}

/// Writes pictures of an ocean ridge that the CPU lays on the empty world,
/// for a person to look at: the stepped tints, the elevation in grey, the
/// shade of the ground, and smooth tints with the shade. `edit` changes the
/// default brush.
fn cpu_ridge_pictures(
    name: &str,
    n: usize,
    radius_km: f64,
    seed: u32,
    window: [f64; 4],
    edit: impl Fn(&mut vale_app::globe::brush::BrushSettings),
) {
    use vale_terrain::{Bands, Heightmap, LINE_SPACING, RidgeLine};
    let world_km = 6371.0;
    let mut brush = vale_app::globe::brush::BrushSettings::default();
    edit(&mut brush);
    let spec = brush.ridge_spec(radius_km / world_km, world_km, seed);
    let mut line = RidgeLine::new(spec, n, Elevation::default());
    let steps = (72f64.to_radians() / (LINE_SPACING * spec.radius)).ceil() as u32;
    for i in 0..=steps {
        let (lon, lat) = ridge_shot_place(f64::from(i) / f64::from(steps));
        line.push(lonlat_to_dir(lon, lat), 1.0);
    }
    let base = -2500.0;
    let mut map = Heightmap::new(n, Elevation::default().level(base));
    map.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        map.ridge(&plan);
        from = plan.end;
    }
    map.end_stroke();
    // `RIDGE_DUMP` names a folder for the elevations of two patches of the
    // ridge, as lines of latitude, longitude, and meters.
    if let Ok(folder) = std::env::var("RIDGE_DUMP") {
        let step = (90.0 / n as f64) * 0.75;
        let patches = [
            ("axis", [-12.0, -7.5, -8.0, -4.5]),
            ("flank", [-12.0, -11.0, -8.0, -8.0]),
        ];
        for (patch, [west, south, east, north]) in patches {
            let mut text = String::new();
            let (cols, rows) = (
                ((east - west) / step) as i32,
                ((north - south) / step) as i32,
            );
            for y in 0..rows {
                for x in 0..cols {
                    let (lon, lat) = (west + f64::from(x) * step, south + f64::from(y) * step);
                    let meters = Elevation::default().meters(map.sample(lonlat_to_dir(lon, lat)));
                    text += &format!("{lat},{lon},{meters}\n");
                }
            }
            std::fs::write(format!("{folder}/{name}-{patch}.csv"), text).unwrap();
        }
    }
    let bands = Bands::default().bands();
    let tints = map_picture(&map, window, 1400, |meters, _| {
        let band = bands.iter().find(|band| meters < band.max);
        band.unwrap_or(&bands[bands.len() - 1]).color
    });
    save(&tints, &format!("{name}-tints"));
    let top = brush.ridge_crest_m.max(base + 1.0);
    let grey = map_picture(&map, window, 1400, |meters, _| {
        let t = (meters - (base - 600.0)) / (top + 200.0 - (base - 600.0));
        [(255.0 * t.clamp(0.0, 1.0)) as u8; 3]
    });
    save(&grey, &format!("{name}-grey"));
    let shade = map_picture(&map, window, 1400, |_, shade| [(255.0 * shade) as u8; 3]);
    save(&shade, &format!("{name}-shade"));
    // Tints that change smoothly with the depth, with the shade on them.
    let relief = map_picture(&map, window, 1400, |meters, shade| {
        let t = ((meters - (base - 600.0)) / (top + 200.0 - (base - 600.0))).clamp(0.0, 1.0);
        let (deep, high) = ([25.0, 60.0, 150.0], [90.0, 215.0, 235.0]);
        let light = 0.35 + 1.2 * shade;
        std::array::from_fn(|c| ((deep[c] + (high[c] - deep[c]) * t) * light).min(255.0) as u8)
    });
    save(&relief, &format!("{name}-relief"));
}

/// The window of the ridge pictures with the full stroke, and the window
/// with the bend of the stroke.
const RIDGE_FAR: [f64; 4] = [-46.0, -27.0, 46.0, 27.0];

const RIDGE_NEAR: [f64; 4] = [-24.0, -20.0, 10.0, 0.0];

const RIDGE_SMALL: [f64; 4] = [-14.0, -12.0, 0.0, -3.8];

/// Set `RIDGE_PICTURES` to a part of a name to write only the pictures with
/// that part in their names.
#[test]
#[ignore]
fn manual_pictures_of_a_cpu_ocean_ridge() {
    type Edit = fn(&mut vale_app::globe::brush::BrushSettings);
    let which = std::env::var("RIDGE_PICTURES").unwrap_or_default();
    let raised: Edit = |brush| brush.ridge_crest_m = RIDGE_SHOT_CREST_M;
    let default: Edit = |_| {};
    let short: Edit = |brush| brush.ridge_segment_km = 100.0;
    let pictures = [
        ("short-near", 2048, 1000.0, 7, RIDGE_NEAR, short),
        ("short-small", 4096, 1000.0, 7, RIDGE_SMALL, short),
        ("raised-near", 2048, 1000.0, 7, RIDGE_NEAR, raised),
        ("raised-far", 2048, 1000.0, 7, RIDGE_FAR, raised),
        ("default-near", 2048, 1000.0, 7, RIDGE_NEAR, default),
        ("default-far", 2048, 1000.0, 7, RIDGE_FAR, default),
        ("seed-8-near", 2048, 1000.0, 8, RIDGE_NEAR, default),
        ("300-km-near", 2048, 300.0, 7, RIDGE_SMALL, default),
        ("coarse-near", 1024, 1000.0, 7, RIDGE_NEAR, default),
        ("fine-near", 4096, 1000.0, 7, RIDGE_NEAR, default),
        ("coarse-300-km-near", 1024, 300.0, 8, RIDGE_SMALL, default),
    ];
    for (name, n, radius_km, seed, window, edit) in pictures {
        if name.contains(&which) {
            cpu_ridge_pictures(
                &format!("cpu-ridge-{name}"),
                n,
                radius_km,
                seed,
                window,
                edit,
            );
        }
    }
}

/// The crest of the ridge of the screenshot, in meters.
const RIDGE_SHOT_CREST_M: f64 = 500.0;

#[test]
fn the_brush_panel_has_the_ocean_ridge_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    const SLIDERS: [&str; 5] = ["Crest", "Spreading", "Magma", "Segment", "Offset"];
    for name in SLIDERS.into_iter().chain(["Roughness", "Valley"]) {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Ocean ridge").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::OceanRidge);
    let values = [
        brush.ridge_crest_m,
        brush.ridge_spread_mm,
        brush.ridge_magma,
        brush.ridge_segment_km,
        brush.ridge_offset_km,
    ];
    assert_eq!(values, [-1500.0, 25.0, 0.0, 400.0, 100.0]);
    // The crest of the start is above the empty world, so the first stroke
    // makes a ridge.
    assert!(Elevation::default().level(brush.ridge_crest_m) > h.state().globe.map.base());
    for name in SLIDERS
        .into_iter()
        .chain(["Radius", "Flow", "Floor", "Ceiling"])
    {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Strength", "Seed", "Roughness", "Valley"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The line below the sliders gives the age of the crust at the edge of
    // the brush: the radius over the half spreading rate.
    let s = h.state();
    let km = s
        .globe
        .brush
        .radius_km(s.globe.radius(), s.doc.project.world.radius_km);
    let age = km / 12.5;
    assert!(age >= 10.0, "{age}");
    let line = format!("Edge age {age:.0} Myr");
    assert!(h.query_by_label(&line).is_some(), "{line}");
}

#[test]
fn the_brush_panel_has_the_trench_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Accretionary").next().is_none());
    h.get_by_label("Trench").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Trench);
    // The size is the width of the trench, so the zoom does not change it.
    assert!(brush.size_is_fixed());
    assert_eq!(brush.trench_depth_m, 2000.0);
    assert_eq!(brush.trench_age_myr, 100.0);
    let rise = format!("Outer rise {:.0} km", vale_terrain::outer_rise_km(100.0));
    assert_eq!(rise, "Outer rise 118 km");
    for name in [
        "Draw the axis of the trench.",
        "Age",
        "Bend",
        &rise,
        "Radius",
        "Flow",
        "Depth",
        "Flip side",
        "Accretionary",
        "Eroding",
        "Seed",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Erosion",
        "Shelf depth",
        "Dip",
        "Back-arc",
        "Far side",
        "Gap",
        "Continent",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Flip side").click();
    h.get_by_label("Eroding").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(
        (brush.trench_side, brush.trench_margin),
        (TrenchSide::Right, TrenchMargin::Eroding)
    );
    assert!(!brush.trench_arc && !brush.trench_back_arc);
    assert_eq!(brush.trench_dip_deg, 30.0);
    // The arc shows the dip and the back-arc.
    h.get_by_label("Arc").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.trench_arc);
    assert!(h.query_all_by_label("Dip").next().is_some());
    h.get_by_label("Back-arc").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.trench_back_arc);
    // The back-arc shows the far side and the gap.
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::RemnantArc);
    assert!(h.query_all_by_label("Remnant arc").next().is_some());
    assert!(h.query_all_by_label("Gap").next().is_some());
    h.get_by_label("Continent").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::Continent);
}

#[test]
#[ignore = "gpu"]
fn a_trench_stroke_gives_the_levels_of_the_cpu_trench() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, TrenchLine};
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let spec = brush.trench_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.age_myr, 100.0);
    let mut line = TrenchLine::new(spec, n, brush.elevation);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.trench(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The trench goes below the ground.
    assert!(app.iter().min() < before.iter().min());
}

#[test]
#[ignore = "gpu"]
fn two_equal_trench_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = trench_harness(7);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = trench_harness(8);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn a_held_trench_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    let second = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        brush.trench_depth_m = 3500.0;
        brush.trench_age_myr = 40.0;
        brush.trench_side = TrenchSide::Right;
        brush.trench_margin = TrenchMargin::Eroding;
        brush.trench_arc = true;
        brush.trench_dip_deg = 45.0;
        brush.trench_back_arc = true;
        brush.trench_far_side = FarSide::Continent;
        brush.flow = 0.5;
    };
    // The trench of a stroke with the second settings.
    let mut h = trench_harness(7);
    second(&mut h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = trench_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Trench));
    assert!(globe.ridge_preview().is_some_and(|line| line.len() > 10));
    // The trench shows, and the heightmap of the document waits for it.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    // A change of the settings lays the trench again. The sea has one
    // color, so the levels below show the change.
    second(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // Apply puts the trench of the new settings into the heightmap.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    let applied = all_levels(&h);
    let worst = applied
        .iter()
        .zip(&direct)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn the_axis_of_a_trench_has_teeth_on_the_side_of_the_overriding_plate() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    assert!(h.state().globe.trench_teeth().is_empty());
    // The line goes east, and the overriding plate is on its left: north,
    // which is up on the screen.
    let from = h.state().globe.project(lonlat_to_dir(-10.0, 0.0)).unwrap();
    let to = h.state().globe.project(lonlat_to_dir(10.0, 0.0)).unwrap();
    assert!(to.x > from.x);
    h.state_mut().globe.pen_down();
    for i in 0..=20 {
        let lon = -10.0 + f64::from(i);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, 0.0)),
            flow: 0.5,
            radius: 0.05,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    // The teeth show while the pen draws.
    assert!(!h.state().globe.trench_teeth().is_empty());
    h.state_mut().globe.pen_up();
    wait_held(&mut h);
    let up = |h: &Harness<'static, AppState>| {
        let teeth = h.state().globe.trench_teeth();
        assert!(!teeth.is_empty());
        teeth.iter().all(|t| t[2].y < t[0].y.min(t[1].y))
    };
    assert!(up(&h));
    // Flip side moves the teeth and the overriding plate to the south.
    tap_flip(&mut h);
    assert_eq!(h.state().globe.brush.trench_side, TrenchSide::Right);
    let teeth = h.state().globe.trench_teeth();
    assert!(teeth.iter().all(|t| t[2].y > t[0].y.max(t[1].y)));
    wait_held(&mut h);
    assert!(!up(&h));
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.trench_teeth().is_empty());
}

/// Clicks a Flip side button. The brush panel and the card of a held
/// trench each have one.
fn tap_flip(h: &mut Harness<'static, AppState>) {
    let buttons = h.query_all_by_label("Flip side").count();
    assert_eq!(buttons, 2);
    h.query_all_by_label("Flip side").next().unwrap().click();
    h.run_steps(2);
}

#[test]
#[ignore = "gpu"]
fn discarding_a_held_trench_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && !globe.can_undo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
fn the_brush_panel_has_the_margin_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Shelf depth").next().is_none());
    h.get_by_label("Margin").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Margin);
    assert!(!brush.size_is_fixed());
    assert_eq!(brush.margin_shelf_m, -130.0);
    for name in [
        "Paint over a rough shelf.",
        "Radius",
        "Hardness",
        "Flow",
        "Shelf depth",
        "Seed",
        "Erosion",
        "Branching",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // Only the sea floor gives the flow water, so the margin has no rain.
    for name in [
        "Strength",
        "Crest",
        "Magma",
        "Side",
        "Apply",
        "Discard",
        "Draw the shelf break.",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn no_line_draws_at_the_top_of_the_range() {
    use vale_app::globe::preview::line_uniforms;
    use vale_terrain::Stop;
    let _gpu = one_gpu_test();
    // Ground that rises to the top of the range and stays there, with no
    // coast line.
    let top = |along: f64| (12000.0 * along).min(vale_terrain::DEFAULT_ELEV_MAX);
    let white = [[255; 3]; 3];
    let mut h = line_globe(
        RasterDisplay::Bands,
        [0.0, 0.0, 1.0],
        render_state(),
        white,
        top,
    );
    set_coast_line(&mut h, false);
    h.state_mut().globe.view = GlobeView::centered(0.0, 60.0);
    let plain = canvas_image(&mut h);

    // The stop at the top refuses a line, and a copy with a line there
    // drops it.
    let line = StopLine {
        on: true,
        weight: LINE_WEIGHT,
        color: [0; 3],
        ..StopLine::default()
    };
    let bands = &mut h.state_mut().globe.map.bands;
    let last = bands.stops().len() - 1;
    assert!(!bands.set_line(last, line));
    let mut stops: Vec<Stop> = bands.stops().to_vec();
    stops[last].line = line;
    let copy = Bands::from_range_parts(bands.min(), bands.max(), true, &stops, bands.colors());
    *bands = copy.unwrap();
    assert!(!bands.stops()[last].line.on);
    assert_eq!(line_uniforms(bands, 2.0)[last][0][3], 0.0);
    let lined = canvas_image(&mut h);
    assert!(plain == lined, "a line shows at the top of the range");

    // A line at the stop below the top shows on the slope.
    let bands = &mut h.state_mut().globe.map.bands;
    let inner = last - 1;
    assert!(bands.set_line(inner, line));
    let inner_lined = canvas_image(&mut h);
    let dark = inner_lined
        .pixels()
        .zip(plain.pixels())
        .filter(|(a, b)| u16::from(a.0[0]) + 40 < u16::from(b.0[0]))
        .count();
    assert!(dark > 20, "{dark}");
}

/// Each mode paints a layer with no sea or no land, and its stroke has one
/// undo step.
#[test]
#[ignore = "gpu"]
fn each_mode_paints_a_range_with_no_sea_or_no_land() {
    use vale_terrain::Mode::*;
    let _gpu = one_gpu_test();
    let modes = [
        Raise,
        Lower,
        Smooth,
        Flatten,
        Paint,
        Terrace,
        Shape,
        Carve,
        Ridge,
        Deposit,
        Erode,
        Weather,
        Uplift,
        Warp,
        OceanRidge,
        Range,
        Mountains,
        Island,
        Compress,
        Push,
        Noise,
        Basin,
        Seamounts,
        AbyssalHills,
        Margin,
        Hotspot,
        IslandChain,
        Plateau,
        Trench,
        Scarp,
        Coastline,
    ];
    for (min, max) in [(0.0, 3000.0), (200.0, 3000.0), (-6000.0, -200.0)] {
        let range = Elevation::new(min, max).unwrap();
        let mut h = gpu_harness();
        let id = h.state().doc.project.rasters()[0].id;
        let keep = vale_terrain::RangeMode::Keep;
        h.state_mut().set_raster_range(id, range, keep).unwrap();
        h.state_mut().globe.tool = Tool::Brush;
        // The ground is in the middle of the range, with a hill on it.
        let globe = &mut h.state_mut().globe;
        globe.map.fill(range.level((min + max) / 2.0));
        globe.map.set_undo_steps(false);
        globe.map.set_undo_steps(true);
        h.run_steps(3);
        choose_mode(&mut h, Raise);
        pen_stroke_on_the_equator(&mut h);
        let mut still = Vec::new();
        for mode in modes {
            let what = format!("{mode:?} on {min}..{max}");
            choose_mode(&mut h, mode);
            assert_eq!(h.state().globe.brush.mode, mode, "{what}");
            let before = all_levels(&h);
            let after = pen_stroke_on_the_equator(&mut h);
            if after == before {
                still.push(mode);
                continue;
            }
            assert!(h.state_mut().globe.undo(), "{what}");
            settle(&mut h);
            assert!(all_levels(&h) == before, "{what}");
        }
        eprintln!("{min}..{max}: no change from {still:?}");
    }
}
