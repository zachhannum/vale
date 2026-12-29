//! The unit tests of the globe.

use eframe::egui::Vec2;
use vale_store::{Geometry, GeometryKind, Hillshade, LonLat};

use super::*;
use draw::{TOOTH_HEIGHT, toothed};
use math::lonlat_to_dir;
use paint::{light, point_scale};

#[test]
fn a_new_height_layer_starts_at_the_start_elevation_in_its_range() {
    let start = |min, max| start_level(Elevation::new(min, max).unwrap());
    let range = Elevation::default();
    assert_eq!(start(range.min, range.max), range.level(START_ELEVATION));
    assert_eq!(start(0.0, 3000.0), 0);
    assert_eq!(start(200.0, 3000.0), 0);
    assert_eq!(start(-1000.0, 1000.0), 0);
    let deep = Elevation::new(-6000.0, -200.0).unwrap();
    assert_eq!(start(deep.min, deep.max), deep.level(START_ELEVATION));
}

#[test]
fn the_teeth_of_a_trench_are_on_the_side_of_the_overriding_plate() {
    // A line to the right of the screen and then down, in short steps.
    let mut line: Vec<Pos2> = (0..=50).map(|i| Pos2::new(2.0 * i as f32, 0.0)).collect();
    line.extend((1..=50).map(|i| Pos2::new(100.0, 2.0 * i as f32)));
    let left = toothed(&line, true);
    assert_eq!(left.teeth.len(), 7);
    let middle = |t: [Pos2; 3]| t[0].lerp(t[1], 0.5);
    // The spacing is even around the corner.
    assert_eq!(middle(left.teeth[0]), Pos2::new(14.0, 0.0));
    assert_eq!(middle(left.teeth[4]), Pos2::new(100.0, 26.0));
    // Left of a line to the right is up, and left of a line down is to
    // the right of the screen.
    assert_eq!(left.teeth[0][2], Pos2::new(14.0, -TOOTH_HEIGHT));
    assert_eq!(left.teeth[4][2], Pos2::new(100.0 + TOOTH_HEIGHT, 26.0));
    let right = toothed(&line, false);
    assert_eq!(right.teeth[0][2], Pos2::new(14.0, TOOTH_HEIGHT));
    assert_eq!(right.teeth[4][2], Pos2::new(100.0 - TOOTH_HEIGHT, 26.0));
    // The outline is one path: it goes out to each tip and back, and no
    // point of the line lies under the base of a tooth.
    let outline = &left.outline;
    assert_eq!(outline[0], line[0]);
    assert_eq!(outline[outline.len() - 1], line[line.len() - 1]);
    for tooth in &left.teeth {
        let i = outline.iter().position(|&p| p == tooth[0]).unwrap();
        assert_eq!(&outline[i..i + 3], &[tooth[0], tooth[2], tooth[1]]);
    }
    assert!(
        outline
            .iter()
            .all(|p| line.contains(p) || left.teeth.iter().any(|t| t.contains(p)))
    );
    let base = |p: &Pos2| p.y == 0.0 && p.x > 8.5 && p.x < 19.5;
    assert!(!outline.iter().any(base));
}

#[test]
fn the_pieces_of_a_ridge_plan_are_small_parts_of_its_rectangles() {
    let brush = BrushSettings::default();
    let n = 8192;
    let mut line = RidgeLine::new(brush.ridge_spec(0.1, 6371.0, 7), n, Elevation::default());
    for i in 0..=30 {
        line.push(lonlat_to_dir(f64::from(i), 0.0), 1.0);
    }
    let LineOp::Ridge(plan) = BrushLine::Ridge(line).plan(0).0 else {
        unreachable!();
    };
    let texels = |r: TexelRect| (r.x1 - r.x0) * (r.y1 - r.y0);
    let whole: usize = plan.rects.iter().flatten().map(|&r| texels(r)).sum();
    assert!(whole > 4 * RIDGE_PIECE_TEXELS, "{whole}");
    let pieces: Vec<_> = line_pieces(&*plan, |p| &mut p.line, true).collect();
    assert!(pieces.len() > 4, "{}", pieces.len());
    let mut parts: Vec<(usize, TexelRect)> = Vec::new();
    for piece in &pieces {
        let rects: Vec<_> = piece.rects.iter().enumerate().collect();
        let rects: Vec<_> = rects.into_iter().filter(|(_, r)| r.is_some()).collect();
        assert_eq!(rects.len(), 1);
        let (face, rect) = (rects[0].0, rects[0].1.unwrap());
        let whole = plan.rects[face].unwrap();
        assert!(texels(rect) <= RIDGE_PIECE_TEXELS);
        assert!(rect.x0 >= whole.x0 && rect.x1 <= whole.x1);
        assert!(rect.y0 >= whole.y0 && rect.y1 <= whole.y1);
        let overlaps = |(f, r): &(usize, TexelRect)| {
            *f == face && r.x0 < rect.x1 && rect.x0 < r.x1 && r.y0 < rect.y1 && rect.y0 < r.y1
        };
        assert!(!parts.iter().any(overlaps));
        parts.push((face, rect));
    }
}

#[test]
fn a_frame_scales_the_widths_by_the_page() {
    let frame = |pixels_per_page_point| FramePlace {
        center: [0.0; 2],
        map_center: [0.0; 2],
        units_to_pixels: 1.0,
        rotation: 0.0,
        points_per_radian: 1.0,
        pixels_per_page_point,
    };
    assert_eq!(point_scale(2.0, None), 2.0);
    assert_eq!(point_scale(2.0, Some(&frame(0.5))), 0.5);
    assert_eq!(point_scale(2.0, Some(&frame(3.0))), 3.0);
}
use snap::LayerTargets;
use snap::tests::{layer, pen};

#[test]
fn the_default_light_is_from_the_northwest_and_45_degrees_up() {
    let [east, north, up, exaggeration] = light(&Hillshade::default());
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(east, -0.5), "{east}");
    assert!(near(north, 0.5), "{north}");
    assert!(near(up, std::f32::consts::FRAC_1_SQRT_2), "{up}");
    assert_eq!(exaggeration, 1.0);
}

#[test]
fn a_stroke_from_an_outline_with_reshape_on_shows_its_feature() {
    let square = vec![vec![
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 10.0],
        [0.0, 10.0],
        [0.0, 0.0],
    ]];
    let areas = layer(
        9,
        GeometryKind::Polygon,
        vec![Geometry::Polygons(vec![square])],
    );
    let uuid = areas.features[0].uuid();
    let built = Arc::new(LayerTargets::build(areas.id, &areas));
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
        view: GlobeView::centered(5.0, 0.0),
        draw_layer: Some(LayerId(9)),
        fillable: true,
        tool: Tool::Polygon,
        ..Globe::default()
    };
    globe.set_targets(Some(Arc::new(Targets::new(vec![built], Vec::new()))));
    globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
    let stroke = |globe: &mut Globe, lon: f64, lat: f64| {
        globe.line_down();
        globe.line_sample(Pos2::ZERO, Some(lonlat_to_dir(lon, lat)), 1.0);
        let reshape = globe.reshape_preview();
        globe.line_up();
        globe.take_line();
        reshape
    };
    assert_eq!(stroke(&mut globe, 5.0, 0.2), None);
    globe.line.reshape = true;
    assert_eq!(stroke(&mut globe, 5.0, 0.2), Some(uuid));
    assert_eq!(stroke(&mut globe, 5.0, 5.0), None);
}

#[test]
fn a_stroke_of_the_polygon_brush_shows_its_band_and_does_not_snap() {
    let ours = layer(9, GeometryKind::Polygon, Vec::new());
    let built = Arc::new(LayerTargets::build(ours.id, &ours));
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
        view: GlobeView::centered(5.0, 0.0),
        draw_layer: Some(LayerId(9)),
        fillable: true,
        tool: Tool::PolygonBrush,
        ..Globe::default()
    };
    globe.set_targets(Some(Arc::new(Targets::new(vec![built], Vec::new()))));
    globe.line.brush_size = 10.0;
    assert!(globe.sweeping() && globe.stroking());
    globe.line_down();
    globe.line_keys(true, false);
    assert_eq!(globe.stroke_mode(), Some(PolygonMode::Add));
    globe.line_sample(Pos2::new(10.0, 10.0), Some(lonlat_to_dir(5.0, 0.0)), 1.0);
    globe.line_sample(Pos2::new(20.0, 10.0), Some(lonlat_to_dir(6.0, 0.0)), 0.5);
    let band = globe.sweep_preview().expect("a band");
    assert_eq!(
        band,
        vec![(Pos2::new(10.0, 10.0), 10.0), (Pos2::new(20.0, 10.0), 5.0)]
    );
    assert!(globe.snap_highlight().is_none());
    globe.line_up();
    let stroke = globe.take_line().expect("a stroke");
    assert!(stroke.sweep);
    assert_eq!(stroke.pressure, vec![1.0, 0.5]);
    assert_eq!(stroke.mode, PolygonMode::Add);
}

#[test]
fn a_subtract_stroke_of_the_polygon_brush_shows_no_band() {
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
        view: GlobeView::centered(5.0, 0.0),
        draw_layer: Some(LayerId(9)),
        fillable: true,
        tool: Tool::PolygonBrush,
        ..Globe::default()
    };
    for (option, band) in [(false, true), (true, false)] {
        globe.line_down();
        globe.line_keys(false, option);
        globe.line_sample(Pos2::new(10.0, 10.0), Some(lonlat_to_dir(5.0, 0.0)), 1.0);
        globe.line_sample(Pos2::new(20.0, 10.0), Some(lonlat_to_dir(6.0, 0.0)), 0.5);
        assert_eq!(globe.sweep_preview().is_some(), band);
        assert_eq!(globe.erase_stroke().is_some(), !band);
        if let Some((dirs, pressure, _)) = globe.erase_stroke() {
            assert_eq!((dirs.len(), pressure), (2, &[1.0, 0.5][..]));
        }
        globe.line_up();
        assert!(globe.erase_stroke().is_none());
    }
}

#[test]
fn a_hover_shows_where_the_stroke_starts() {
    let line = |id: u32, part: Vec<LonLat>| {
        layer(id, GeometryKind::Line, vec![Geometry::Lines(vec![part])])
    };
    let ours = line(9, vec![[0.0, 0.0], [10.0, 0.0]]);
    let other = line(1, vec![[0.0, 5.0], [5.0, 5.0], [10.0, 5.0]]);
    let built = [&ours, &other].map(|l| Arc::new(LayerTargets::build(l.id, l)));
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
        view: GlobeView::centered(5.0, 0.0),
        draw_layer: Some(LayerId(9)),
        lineable: true,
        tool: Tool::Line,
        ..Globe::default()
    };
    globe.set_targets(Some(Arc::new(Targets::new(built.to_vec(), Vec::new()))));
    globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
    let at =
        |globe: &Globe, lon: f64, lat: f64| globe.view.project(globe.rect, lonlat_to_dir(lon, lat));
    let lit = |globe: &mut Globe, lon: f64, lat: f64| {
        globe.input.pos = at(globe, lon, lat);
        globe.snap_highlight().and_then(|h| h.point)
    };
    let near = |p: Option<V3>, lon: f64, lat: f64| {
        p.is_some_and(|p| angle(p, lonlat_to_dir(lon, lat)) < 1e-9)
    };
    // Near the end of a line in the layer: the stroke extends it.
    assert!(near(lit(&mut globe, 10.5, 0.5), 10.0, 0.0));
    // Near a vertex of another layer: the start snaps to it.
    assert!(near(lit(&mut globe, 5.3, 5.3), 5.0, 5.0));
    // Far from each target.
    assert_eq!(lit(&mut globe, 5.0, 20.0), None);
    // With snapping off, only the end of a line shows.
    globe.snap.on = false;
    assert_eq!(lit(&mut globe, 5.3, 5.3), None);
    assert!(near(lit(&mut globe, 10.5, 0.5), 10.0, 0.0));
    // While the stroke starts at that end, the end shows.
    globe.line_down();
    globe.line_sample(Pos2::ZERO, Some(lonlat_to_dir(10.5, 0.5)), 1.0);
    assert!(near(
        globe.snap_highlight().and_then(|h| h.point),
        10.0,
        0.0
    ));
}

#[test]
fn the_highlight_shows_the_traced_span() {
    let part = (0..=10).map(|i| [3.0 * f64::from(i), 0.0]).collect();
    let river = layer(1, GeometryKind::Line, vec![Geometry::Lines(vec![part])]);
    let targets = Targets::new(
        vec![Arc::new(LayerTargets::build(river.id, &river))],
        Vec::new(),
    );
    // A globe of 300 points radius.
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
        view: GlobeView::centered(15.0, 0.0),
        draw_layer: Some(LayerId(9)),
        lineable: true,
        tool: Tool::Line,
        ..Globe::default()
    };
    globe.set_targets(Some(Arc::new(targets)));
    globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
    globe.line_down();
    let samples = pen(&[[0.0, 6.0], [4.0, 0.0], [20.0, 0.0], [24.0, 8.0]], 0.0);
    let mut traced = false;
    let mut left = false;
    for &p in &samples {
        globe.line_sample(Pos2::ZERO, Some(p), 1.0);
        let lit = globe.snap_highlight().filter(|h| h.span.len() > 1);
        if let Some(h) = lit {
            traced = true;
            assert!(h.point.is_some());
            assert!(h.span.iter().all(|d| d[2].abs() < 1e-9));
        } else if traced {
            left = true;
        }
    }
    assert!(traced, "no highlight while the stroke traces");
    assert!(left, "the highlight stays after the stroke leaves");
    assert!(globe.snap_highlight().is_none());
    globe.line_up();
    assert!(globe.snap_highlight().is_none());
    let stroke = globe.take_line().expect("a stroke");
    assert!(
        stroke
            .runs
            .iter()
            .any(|r| matches!(r, Run::Traced(v) if v.len() > 1))
    );
}

#[test]
fn a_layer_that_loads_takes_blocks_until_its_map_is_replaced() {
    let id = RasterId(3);
    let mut globe = Globe::with_face_size(64);
    let reduced = || Heightmap::new(2048, 1000);
    assert!(globe.add_reduced(id, reduced(), 8192, true));
    globe.set_loading(id);
    assert!(globe.streaming() && globe.loading_raster(id));
    assert!(globe.value_map(id).is_none());
    let rect = TexelRect {
        x0: 0,
        y0: 0,
        x1: 64,
        y1: 64,
    };
    let block = |face, level| LoadBlock::Rect {
        face,
        rect,
        data: vec![level; 64 * 64],
    };
    assert!(globe.load_block(id, &block(2, 5000)));
    assert_eq!(globe.display_map(id).unwrap().get(2, 10, 10), 5000);
    assert!(!globe.load_block(RasterId(4), &block(2, 5000)));

    // The end of the load gives the map to the readers.
    globe.end_loading(id);
    assert!(!globe.streaming());
    assert_eq!(globe.value_map(id).unwrap().get(2, 10, 10), 5000);

    // A map that replaces the map of a layer that loads takes no block.
    globe.set_loading(id);
    globe.set_reduced(id, reduced());
    assert!(!globe.loading_raster(id));
    assert!(!globe.load_block(id, &block(3, 7000)));
    assert_eq!(globe.display_map(id).unwrap().get(3, 10, 10), 1000);
}

/// A seamounts stroke has one step at the worker at a time. A pen that
/// holds still makes steps at its place. After the pen up, the places in
/// hand make one more step, and then the stroke is idle.
#[test]
fn a_seamounts_stroke_has_one_step_at_a_time_and_one_step_after_the_pen_up() {
    let (n, km, seed, radius) = (1024, 6371.0, 7, 0.1f64);
    let map = Heightmap::new(n, Elevation::default().level(-4000.0));
    let brush = BrushSettings {
        mode: Mode::Seamounts,
        ..Default::default()
    };
    let stamps: Vec<vale_terrain::Stamp> = (0..10)
        .map(|i| vale_terrain::Stamp {
            center: lonlat_to_dir(f64::from(i) * 0.12 * radius.to_degrees(), 0.0),
            radius,
            hardness: 0.5,
            flow: 0.5,
            mode: Mode::Seamounts,
            level: 0,
            strength: 0.0,
            lower: 0.0,
            talus: 0.0,
            scale: 0.0,
            seed,
            motion: [0.0; 3],
            ridged: false,
            relief: 0.0,
            grain: 0.0,
            channel: Default::default(),
            invert: false,
            inlet: Default::default(),
            limits: Default::default(),
        })
        .collect();
    let mut sea = SeaStroke::of(&brush, km, seed, n).unwrap();
    let now = Instant::now();
    let places = |step: Option<(Vec<vale_terrain::PenPlace>, f64)>| {
        let (places, seconds) = step.expect("a step");
        assert_eq!(seconds, STEP_SYNC_SECONDS);
        places.len()
    };
    sea.extend(&map, &stamps[..4], now);
    let held = Sample {
        dir: Some(stamps[3].center),
        flow: 0.5,
        radius,
    };
    sea.hold(&brush, held);
    assert_eq!(places(sea.ask_step(&map, now, false, true)), 4);
    // The next places wait while a step is at the worker.
    sea.extend(&map, &stamps[4..8], now);
    assert!(sea.ask_step(&map, now, false, true).is_none());
    sea.take_step(true);
    assert!(!sea.plans.is_empty());
    // They wait while the plans of the last step wait for the GPU.
    assert!(sea.ask_step(&map, now, false, true).is_none());
    sea.plans.clear();
    assert_eq!(places(sea.ask_step(&map, now, false, true)), 4);
    sea.take_step(true);
    sea.plans.clear();
    // A pen that holds still makes a step at its place.
    for _ in 0..3 {
        assert_eq!(places(sea.ask_step(&map, now, false, true)), 1);
        sea.take_step(true);
        sea.plans.clear();
    }
    // After the pen up, the places in hand make one more step.
    sea.extend(&map, &stamps[8..], now);
    assert_eq!(places(sea.ask_step(&map, now, true, true)), 2);
    assert!(sea.waiting());
    assert!(sea.ask_step(&map, now, true, true).is_none());
    sea.take_step(true);
    sea.plans.clear();
    for _ in 0..3 {
        assert!(sea.ask_step(&map, now, true, true).is_none());
        sea.take_step(true);
        assert!(!sea.waiting() && sea.plans.is_empty());
    }
}

/// The directions of a circle around a place, in degrees.
fn circle(lon: f64, lat: f64, radius: f64) -> Vec<V3> {
    (0..72)
        .map(|k| (f64::from(k) * 5.0).to_radians().sin_cos())
        .map(|(s, c)| lonlat_to_dir(lon + radius * c, lat + radius * s))
        .collect()
}

#[test]
fn a_ring_of_a_preview_breaks_at_the_edge_of_the_globe_and_of_the_flat_map() {
    let mut globe = Globe {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0)),
        view: view::GlobeView::centered(0.0, 0.0),
        ..Globe::default()
    };
    let whole = globe.ring_lines(&circle(0.0, 0.0, 10.0));
    assert_eq!(whole.len(), 1);
    assert_eq!(whole[0].first(), whole[0].last());
    assert!(globe.ring_lines(&circle(180.0, 0.0, 10.0)).is_empty());

    // The two ends of the part are on the edge of the globe, and no line
    // joins them. The ring starts in view and out of view.
    let radius = globe.radius() as f32;
    let center = globe.rect.center();
    for lon in [88.0, -88.0] {
        let parts = globe.ring_lines(&circle(lon, 0.0, 10.0));
        assert_eq!(parts.len(), 1, "{lon}");
        let (first, last) = (parts[0][0], parts[0][parts[0].len() - 1]);
        for end in [first, last] {
            assert!((end.distance(center) - radius).abs() < 0.1, "{lon}");
        }
        assert!(first.distance(last) > 0.2 * radius, "{lon}");
    }

    globe.world_view = WorldView::Flat;
    let parts = globe.ring_lines(&circle(180.0, 0.0, 10.0));
    assert!(parts.len() > 1);
    for pair in parts.iter().flat_map(|p| p.windows(2)) {
        assert!(pair[0].distance(pair[1]) < 0.1 * radius);
    }
}

#[test]
fn the_steps_of_a_short_hold_stay_for_a_short_time_after_the_pen_goes_up() {
    let start = Instant::now();
    let after = |seconds: f64| start + std::time::Duration::from_secs_f64(seconds);
    let mut erode = Eroding::default();
    erode.count(start, 1000.0, false);
    // No step starts in this time, because the worker has one.
    erode.count(after(0.4), 1000.0, false);
    let owed = erode.owed;
    assert!(owed >= PARTICLE_STEP_MYR, "{owed}");
    erode.count(after(0.5), 1000.0, true);
    assert_eq!(erode.owed, owed.min(PARTICLE_OWED_END_MYR));
    erode.count(after(0.6 + PARTICLE_END_SECONDS), 1000.0, true);
    assert_eq!(erode.owed, 0.0);
}

#[test]
fn a_step_stands_for_more_time_only_if_the_worker_is_too_slow_for_the_strength() {
    let take = |owed: f64, most: usize| {
        let mut erode = Eroding {
            owed,
            ..Eroding::default()
        };
        let (runs, time) = erode.take_steps(most);
        assert!((erode.owed + runs as f64 * time - owed).abs() < 1e-9);
        (runs, time)
    };
    // The worker keeps up.
    assert_eq!(take(0.15, 4), (1, PARTICLE_STEP_MYR));
    assert_eq!(take(0.35, 4), (3, PARTICLE_STEP_MYR));
    // The steps that wait go into the steps of one request.
    let (runs, time) = take(1.2, 4);
    assert_eq!(runs, 4);
    assert!((time - 0.3).abs() < 1e-9, "{time}");
    // A step has a limit, and the rest waits.
    assert_eq!(take(4.0, 4), (4, PARTICLE_STEP_MOST_MYR));
}
