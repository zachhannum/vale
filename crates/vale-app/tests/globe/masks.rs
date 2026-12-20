//! The masks on the globe.

use crate::*;

#[test]
fn the_globe_draws_a_masked_polygon_only_inside_the_mask() {
    let (doc, id) = masked_square();
    let view = GlobeView::centered(20.0, 20.0);
    let rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 800.0));
    let mut pipeline = vale_app::pipeline::Pipeline::new();
    let (fills, strokes) = painted(|painter| {
        vale_app::ui::globe::vector_layer(painter, None, rect, &doc, &view, id, &mut pipeline);
    });
    assert!(!fills.is_empty() && !strokes.is_empty());
    assert_masked(&fills, &strokes, |p| view.unproject(rect, p));
}

/// The longitudes of the fill and of the stroke of `masked_square` on the
/// globe, with the mask on the fill and the stroke or not.
fn masked_square_lons(fill: bool, stroke: bool) -> ((f64, f64), (f64, f64)) {
    let (mut doc, id) = masked_square();
    masked::set_applies_mask(&mut doc, id, fill, stroke);
    let view = GlobeView::centered(20.0, 20.0);
    let rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 800.0));
    let mut pipeline = vale_app::pipeline::Pipeline::new();
    let (fills, strokes) = painted(|painter| {
        vale_app::ui::globe::vector_layer(painter, None, rect, &doc, &view, id, &mut pipeline);
    });
    let strokes: Vec<Pos2> = strokes.into_iter().flatten().collect();
    let unproject = |p| view.unproject(rect, p);
    (
        masked::lon_range(&fills, unproject),
        masked::lon_range(&strokes, unproject),
    )
}

#[test]
fn the_globe_draws_a_stroke_that_does_not_apply_the_mask_outside_it() {
    let ((_, fill_east), (stroke_west, stroke_east)) = masked_square_lons(true, false);
    assert!((fill_east - 20.0).abs() < 0.3, "fill {fill_east}");
    assert!(
        stroke_west.abs() < 0.3 && (stroke_east - 40.0).abs() < 0.3,
        "stroke {stroke_west} {stroke_east}"
    );
}

#[test]
fn the_globe_draws_a_fill_that_does_not_apply_the_mask_outside_it() {
    let ((fill_west, fill_east), (_, stroke_east)) = masked_square_lons(false, true);
    assert!(
        fill_west.abs() < 0.3 && (fill_east - 40.0).abs() < 0.3,
        "fill {fill_west} {fill_east}"
    );
    assert!((stroke_east - 20.0).abs() < 0.3, "stroke {stroke_east}");
}

/// The colors of the sea band and of the land band of a masked crater.
const MASK_SEA: [u8; 3] = [40, 40, 40];

const MASK_LAND: [u8; 3] = [150, 140, 120];

/// The crater of `crater_harness` at zoom 2, with the hidden polygon layer
/// of `raster_masked` over it.
fn masked_crater() -> (Harness<'static, AppState>, RasterId, masked::RasterMasked) {
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 2.0);
    let id = brush_layer(&h);
    let found = masked::raster_masked(h.state_mut(), id);
    h.run_steps(2);
    (h, id, found)
}

/// The canvas image with the polygon layer hidden, and then with it shown.
fn mask_images(
    h: &mut Harness<'static, AppState>,
    layer: vale_store::LayerId,
) -> (image::RgbaImage, image::RgbaImage) {
    masked::show(h.state_mut(), layer, false);
    let plain = canvas_image(h);
    masked::show(h.state_mut(), layer, true);
    let masked = canvas_image(h);
    (plain, masked)
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_cuts_a_fill_to_the_land_and_the_lakes_that_the_globe_draws() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    // A line at a stop that no height crosses makes the globe draw the band
    // edges from the cut heights.
    let bands = h.state_mut().globe.bands_mut(id).unwrap();
    lines::set_stops(
        bands,
        true,
        &[0.0, 5000.0],
        &[MASK_SEA, MASK_LAND, MASK_LAND],
    );
    let top = bands
        .stops()
        .iter()
        .position(|s| s.value == 5000.0)
        .unwrap();
    let line = StopLine {
        on: true,
        weight: LINE_WEIGHT,
        color: [0; 3],
        ..StopLine::default()
    };
    assert!(bands.set_line(top, line));
    let (plain, masked) = mask_images(&mut h, found.layer);
    masked::save_images("mask-globe", &plain, &masked);
    let globe = &h.state().globe;
    let agreement = masked::agreement(&plain, &masked, masked::inside_polygon(globe));
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
    let (wet, red) = masked::lake_red(globe, &plain, &masked);
    assert!(wet > 100 && red == 0, "{red} of {wet}");
}

/// The canvas with no line, and with the line of `masked_line` with a mask
/// of the land, with the strokes of `strokes` in its first rule.
fn land_masked_line_images(strokes: Vec<vale_style::Symbolizer>) -> [image::RgbaImage; 2] {
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let line = masked::masked_line(h.state_mut(), id, Stroke::solid(Color::rgb(0, 0, 0), 1.0));
    masked::set_land_mask(h.state_mut(), &line);
    let ground = canvas_image(&mut h);
    let rule = &mut h
        .state_mut()
        .doc
        .entry_mut(line.layer)
        .unwrap()
        .style
        .style
        .rules[0];
    rule.symbolizers = strokes;
    masked::show(h.state_mut(), line.layer, true);
    let drawn = canvas_image(&mut h);
    [ground, drawn]
}

/// A solid stroke of `color` and `width` that applies the mask or not.
fn mask_stroke(color: Color, width: f64, apply_mask: bool) -> vale_style::Symbolizer {
    let mut s = vale_style::StrokeSymbolizer::constant(Stroke::solid(color, width));
    s.apply_mask = apply_mask;
    vale_style::Symbolizer::Stroke(s)
}

#[test]
#[ignore = "gpu"]
fn a_stroke_that_does_not_apply_a_raster_mask_reaches_the_sea_on_the_globe() {
    let _gpu = one_gpu_test();
    let red = Color::rgb(200, 10, 10);
    let [ground, cut] = land_masked_line_images(vec![mask_stroke(red, 6.0, true)]);
    let [_, whole] = land_masked_line_images(vec![mask_stroke(red, 6.0, false)]);
    masked::save_images("mask-globe-stroke-whole", &cut, &whole);
    let on = |image, kind| masked::count_on(&ground, image, kind, masked::red);
    let (cut_land, cut_sea) = (
        on(&cut, masked::Ground::Land),
        on(&cut, masked::Ground::Sea),
    );
    let (whole_land, whole_sea) = (
        on(&whole, masked::Ground::Land),
        on(&whole, masked::Ground::Sea),
    );
    assert!(cut_land > 300 && cut_sea == 0, "{cut_land} {cut_sea}");
    assert!(
        whole_land > 300 && whole_sea > 300,
        "{whole_land} {whole_sea}"
    );
}

#[test]
#[ignore = "gpu"]
fn the_cut_of_a_raster_mask_draws_at_its_place_in_the_draw_order_on_the_globe() {
    let _gpu = one_gpu_test();
    // A narrow red stroke that the mask does not cut, under a wide green
    // stroke that it cuts to the land.
    let strokes = vec![
        mask_stroke(Color::rgb(200, 10, 10), 4.0, false),
        mask_stroke(Color::rgb(10, 200, 10), 10.0, true),
    ];
    let [ground, drawn] = land_masked_line_images(strokes);
    masked::save_images("mask-globe-order", &ground, &drawn);
    let on =
        |kind, color: fn(&image::Rgba<u8>) -> bool| masked::count_on(&ground, &drawn, kind, color);
    let (red_land, red_sea) = (
        on(masked::Ground::Land, masked::red),
        on(masked::Ground::Sea, masked::red),
    );
    let green_land = on(masked::Ground::Land, masked::green);
    assert!(
        red_land == 0 && red_sea > 300 && green_land > 300,
        "{red_land} {red_sea} {green_land}"
    );
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_offset_moves_the_edge_of_the_fill_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    for offset in [0.0, 4.0, -4.0] {
        masked::set_offset(h.state_mut(), found.layer, offset);
        let (plain, masked) = mask_images(&mut h, found.layer);
        masked::save_images(&format!("mask-globe-offset{offset}"), &plain, &masked);
        let inside = masked::inside_polygon(&h.state().globe);
        let agreement = masked::offset_agreement(&plain, &masked, inside, offset);
        assert!(
            agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
            "{offset}: {agreement:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_follows_the_smoothed_coast_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::ripple(&mut h.state_mut().globe.map);
    let sharp = canvas_image(&mut h);
    set_smoothing(&mut h, id, true, 24.0);
    assert!(h.state().globe.smoothing_level(id) >= 1.0);
    let (plain, masked) = mask_images(&mut h, found.layer);
    masked::save_images("mask-globe-smooth", &plain, &masked);
    let inside = masked::inside_polygon(&h.state().globe);
    let agreement = masked::agreement(&plain, &masked, &inside);
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
    // The smoothing moves the coast.
    let moved = masked::agreement(&sharp, &masked, &inside);
    assert!(moved.wrong > 200, "{moved:?}");
}

#[test]
#[ignore = "gpu"]
fn a_hidden_raster_layer_masks_a_fill_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let plain = canvas_image(&mut h);
    masked::show(h.state_mut(), found.raster, false);
    masked::show(h.state_mut(), found.layer, true);
    let masked = canvas_image(&mut h);
    masked::save_images("mask-globe-hidden", &plain, &masked);
    let inside = masked::inside_polygon(&h.state().globe);
    let agreement = masked::agreement(&plain, &masked, inside);
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
}

/// The canvas with no line, with the line of `masked_line` and no mask, and
/// with the line and a mask of each value.
fn line_images(stroke: Stroke) -> [image::RgbaImage; 3] {
    let (mut h, id, found) = masked_crater();
    // The line crosses itself over the crater, where the rivers would make a
    // lake that the mask leaves out.
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let line = masked::masked_line(h.state_mut(), id, stroke);
    let ground = canvas_image(&mut h);
    masked::show(h.state_mut(), line.layer, true);
    let plain = canvas_image(&mut h);
    masked::set_full_mask(h.state_mut(), &line, true);
    let masked = canvas_image(&mut h);
    [ground, plain, masked]
}

#[test]
#[ignore = "gpu"]
fn a_translucent_stroke_of_a_masked_layer_is_one_group() {
    let _gpu = one_gpu_test();
    let stroke = Stroke::solid(Color::rgba(200, 10, 10, 110), 6.0);
    let [ground, plain, masked] = line_images(stroke);
    masked::save_images("mask-translucent", &plain, &masked);
    // Where the line crosses itself, a group shows no darker than along the
    // line, as without the mask.
    let (wrong, drawn) = masked::differences(&ground, &plain, &masked, 8);
    assert!(drawn > 1000 && wrong * 1000 < drawn, "{wrong} of {drawn}");
}

#[test]
#[ignore = "gpu"]
fn a_tapered_stroke_of_a_masked_layer_has_round_pieces() {
    let _gpu = one_gpu_test();
    let stroke = Stroke {
        color: Color::rgb(200, 10, 10),
        width: 8.0,
        kind: StrokeKind::Taper { start: 0.2 },
    };
    let [ground, plain, masked] = line_images(stroke);
    masked::save_images("mask-taper", &plain, &masked);
    let (wrong, drawn) = masked::differences(&ground, &plain, &masked, 40);
    assert!(drawn > 1000 && wrong * 100 < drawn, "{wrong} of {drawn}");
}

/// The canvas image of the globe at zoom 2 over 0 degrees east and north,
/// with the layers of `masked::marker_masked`, a markers mask of `gap`
/// points, and a stroke that applies the mask or not. Returns the image and
/// the town in it.
fn marker_globe(gap: f32, apply: bool) -> (image::RgbaImage, Pos2) {
    let mut state = state();
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    add_height(&mut state);
    state.doc.frame.labels = false;
    let (line, _) = masked::add_marker_masked(&mut state.doc);
    let style = &mut state.doc.entry_mut(line).unwrap().style.style;
    style.mask = Some(match style.mask {
        Some(vale_style::Mask::Markers { layer, .. }) => vale_style::Mask::Markers { layer, gap },
        _ => unreachable!("the line has a markers mask"),
    });
    masked::set_applies_mask(&mut state.doc, line, false, apply);
    state.globe.preview.graticule = false;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.view.zoom = 2.0;
    state.sync_globe();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let image = canvas_image(&mut h);
    let globe = &h.state().globe;
    let town = globe
        .view
        .project(globe.rect, lonlat_to_dir(0.0, 0.0))
        .unwrap();
    let min = globe.rect.min;
    (image, town - egui::vec2(min.x.ceil(), min.y.ceil()))
}

#[test]
fn a_markers_mask_of_a_hidden_point_layer_cuts_no_hole() {
    use vale_app::ui::globe::{marker_holes, marker_masks};
    let (mut doc, line, point) = masked::marker_masked();
    let pipeline = vale_app::pipeline::Pipeline::new();
    let project = |d: V3| Some(Pos2::new(d[0] as f32, d[1] as f32));
    assert_eq!(marker_masks(&doc), vec![line]);
    assert!(!marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
    doc.set_visible(point, false);
    assert!(marker_masks(&doc).is_empty());
    assert!(marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
}

#[test]
fn a_markers_mask_cuts_no_hole_for_a_rule_outside_its_scale_range() {
    use vale_app::ui::globe::marker_holes;
    let (mut doc, line, point) = masked::marker_masked();
    let pipeline = vale_app::pipeline::Pipeline::new();
    let project = |d: V3| Some(Pos2::new(d[0] as f32, d[1] as f32));
    doc.entry_mut(point).unwrap().style.style.rules[0].max_scale = Some(1e5);
    assert!(marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
    assert!(!marker_holes(&doc, line, 1e4, &pipeline, project).is_empty());
}

#[test]
#[ignore = "gpu"]
fn a_markers_mask_stops_a_line_short_of_each_marker_on_the_globe() {
    let _gpu = one_gpu_test();
    let (image, town) = marker_globe(6.0, true);
    masked::save_images("mask-markers-globe", &image, &image);
    // The hole reaches the radius, the stroke, and the gap: 11 points.
    let start = masked::line_start(&image, town, 100);
    assert!(start.is_some_and(|s| (10..=13).contains(&s)), "{start:?}");
}

#[test]
#[ignore = "gpu"]
fn a_line_that_does_not_apply_a_markers_mask_crosses_the_marker_on_the_globe() {
    let _gpu = one_gpu_test();
    let (image, town) = marker_globe(6.0, false);
    // The line shows next to the stroke of the marker, at 5 points.
    let start = masked::line_start(&image, town, 100);
    assert!(start.is_some_and(|s| s <= 7), "{start:?}");
}
