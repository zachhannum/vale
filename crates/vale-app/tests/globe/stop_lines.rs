//! The lines of the color stops.

use crate::*;

#[test]
#[ignore = "gpu"]
fn a_stroke_across_a_stop_line_with_hillshade_and_smoothing_keeps_a_picture_equal_to_a_full_draw() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    // The coast runs across the middle of the stroke.
    let globe = &mut h.state_mut().globe;
    set_heights(&mut globe.map, |d| 400.0 * d[2] - 20.0);
    set_coast_line(&mut h, true);
    let id = brush_layer(&h);
    assert!(h.state_mut().set_raster_hillshade(id, true));
    set_smoothing(&mut h, id, true, 4.0);
    h.run_steps(3);
    assert_stroke_draws_its_rectangle(&mut h, &render_state);
}

/// The stroke is in the middle of a face, across a corner of the cube, and
/// across the 180 degree meridian of a small map. The others are near a pole
/// and on other projections.
#[test]
#[ignore = "gpu"]
fn a_stroke_in_the_flat_view_draws_its_rectangle_and_keeps_a_picture_equal_to_a_full_draw() {
    use vale_app::globe::WorldView;
    use vale_app::globe::flat::FlatView;
    use vale_sphere::{ProjectionKind, ProjectionSpec};
    let _gpu = one_gpu_test();
    for (kind, zoom, lon, lat, shade) in [
        (ProjectionKind::Equirectangular, 4.0, 0.0, 0.0, true),
        (ProjectionKind::Equirectangular, 40.0, 45.0, 35.3, true),
        (ProjectionKind::Equirectangular, 0.45, 90.0, 0.0, false),
        (ProjectionKind::EqualEarth, 12.0, 100.0, 50.0, false),
        (ProjectionKind::LambertAzimuthal, 6.0, 0.0, 89.0, true),
        (ProjectionKind::Orthographic, 6.0, 20.0, -30.0, false),
    ] {
        println!("{kind:?} at a zoom of {zoom}");
        let render_state = render_state();
        let mut h = gpu_harness_of(render_state.clone(), 1.0, 2048);
        let globe = &mut h.state_mut().globe;
        globe.world_view = WorldView::Flat;
        globe.flat = FlatView::new(ProjectionSpec::new(kind, 0.0, 0.0));
        globe.flat.zoom = zoom;
        globe.flat.look_at(lon, lat);
        globe.brush.size_points = 12.0;
        let level = f64::to_radians(lat).sin();
        set_heights(&mut globe.map, |d| 4000.0 * (d[2] - level) - 20.0);
        set_coast_line(&mut h, true);
        let id = brush_layer(&h);
        h.state_mut().set_raster_hillshade(id, shade);
        // The near view shows the texels with no smoothing.
        set_smoothing(&mut h, id, zoom < 20.0, 2.0);
        h.run_steps(3);
        assert_stroke_draws_its_rectangle(&mut h, &render_state);
    }
}

#[test]
#[ignore = "gpu"]
fn a_layer_that_is_not_selected_shows_its_full_detail_when_the_view_zooms_in() {
    let _gpu = one_gpu_test();
    use vale_app::globe::WorldView;
    // At these zooms, a texel of the layer is 2.5 pixels wide or more, and
    // the 40 pixels of the row hold columns of both levels.
    for (world_view, zoom) in [(WorldView::Globe, 40.0), (WorldView::Flat, 64.0)] {
        let (mut h, _) = layers_harness(&[]);
        let selected = plain_layer(h.state_mut(), "Selected", LAYER_FACE_SIZE);
        let fine = plain_layer(h.state_mut(), "Fine", 4096);
        let state = h.state_mut();
        // Columns of one texel, LOW and HIGH in turn, at the middle of face
        // 0. The copy of 2,048 texels has their mean.
        let map = state.globe.raster_map_mut(fine).unwrap();
        for y in 1792..2304 {
            for x in 1792..2304 {
                map.set(0, x, y, if x % 2 == 0 { LOW } else { HIGH });
            }
        }
        state.select(Some(LayerRef::Raster(selected)));
        h.run_steps(3);
        assert!(!h.state().globe.draws_full(fine));
        assert!(is_grey(middle(&mut h), LOW / 2 + HIGH / 2));

        let globe = &mut h.state_mut().globe;
        globe.world_view = world_view;
        globe.view.zoom = zoom;
        globe.flat.zoom = zoom;
        for _ in 0..20 {
            h.run_steps(1);
            if h.state().globe.view_details_ready() {
                break;
            }
        }
        let globe = &h.state().globe;
        assert_eq!(globe.view_detail_level(fine), Some(0), "{world_view:?}");
        assert!(globe.view_details_ready(), "{world_view:?}");
        let img = canvas_image(&mut h);
        let y = img.height() / 2;
        let row: Vec<u8> = (img.width() / 2 - 20..img.width() / 2 + 20)
            .map(|x| img.get_pixel(x, y).0[0])
            .collect();
        // The B-spline of columns of one texel swings by a third of the step
        // from LOW to HIGH. The copy shows no swing.
        let (least, most) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        let swing = (grey_of(HIGH) - grey_of(LOW)) / 3;
        assert!(most - least + 4 >= swing, "{world_view:?} {row:?}");
    }
}

/// A globe with the colors of a measured line, whose heights in meters are
/// `height` of the distance along `axis`. The highest stop
/// has a line, and no height crosses it, so the image with no coast line
/// draws the band edges in the same way.
fn measured_globe(axis: V3, height: impl Fn(f64) -> f64) -> Harness<'static, AppState> {
    let mut h = line_globe(
        RasterDisplay::Bands,
        axis,
        render_state(),
        MEASURE_COLORS,
        height,
    );
    set_top_line(&mut h);
    h
}

/// The dark part of each column in the middle third of the canvas, in
/// pixels. It is the change from the globe with no line.
fn line_columns(h: &mut Harness<'static, AppState>, name: &str) -> Vec<f32> {
    set_coast_line(h, false);
    let plain = canvas_image(h);
    set_coast_line(h, true);
    let lined = canvas_image(h);
    if std::env::var_os("VALE_LINE_IMAGES").is_some() {
        lined.save(format!("/tmp/line-{name}.png")).unwrap();
    }
    let height = lined.height();
    (lined.width() / 3..2 * lined.width() / 3)
        .map(|x| {
            (0..height)
                .map(|y| {
                    let a = f32::from(plain.get_pixel(x, y).0[0]).max(1.0);
                    let b = f32::from(lined.get_pixel(x, y).0[0]);
                    (a - b).max(0.0) / a
                })
                .sum()
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn each_pixel_near_a_stop_line_finds_the_crossing_of_its_column() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    h.state_mut().globe.view.zoom = 4.0;
    canvas_image(&mut h);
    let places = gpu::nearest_places(&render_state);
    assert_eq!(places.len(), 1);
    let (_, [width, _], payloads) = &places[0];
    let (rect, view) = (h.state().globe.rect, h.state().globe.view);
    let reach = (LINE_WEIGHT / 2.0).ceil() as i32 + 1;
    let from = view.project(rect, lonlat_to_dir(-10.0, 0.0)).unwrap();
    let to = view.project(rect, lonlat_to_dir(10.0, 0.0)).unwrap();
    for x in (rect.width() / 3.0) as u32..(2.0 * rect.width() / 3.0) as u32 {
        let x = x + rect.min.x as u32;
        // The equator on the screen at the middle of the column.
        let t = (x as f32 + 0.5 - from.x) / (to.x - from.x);
        let line = from.y + t * (to.y - from.y);
        let row = line.floor() as i32;
        for y in row - reach..=row + reach {
            let payload = payloads[y as usize * *width as usize + x as usize];
            let seed = edges::unpack(payload).unwrap_or_else(|| panic!("no place at {x}, {y}"));
            let step = if seed.axis { [0.0, 1.0] } else { [1.0, 0.0] };
            let along = seed.t as f32 / edges::T_STEPS as f32;
            let place = [
                seed.base[0] as f32 + step[0] * along,
                seed.base[1] as f32 + step[1] * along,
            ];
            let what = format!("{x}, {y}: {seed:?}, line at {line}");
            assert!(place[0].abs() < 0.01, "{what}");
            let found = y as f32 + 0.5 + place[1];
            assert!((found - line).abs() < 0.25, "{what}");
        }
    }
}

/// The axis of a coast that is level on the screen at the middle of the
/// canvas, along the rows of the texels.
const LEVEL: V3 = [0.0, 0.0, 1.0];

/// The axis of a coast at a slant to the screen and to the texels. Next to
/// flat ground, the coast is a staircase of the texels, so only an even
/// slope has a straight coast at a slant.
const SLANT: V3 = [0.0, 0.287_347, 0.957_826];

/// Measures the coast line of a `measured_globe` of each axis. Returns the
/// columns with the slope of the line on the screen.
fn measure_coasts(axes: &[V3], height: fn(f64) -> f64, name: &str) -> Vec<(Vec<LineColumn>, f32)> {
    axes.iter()
        .enumerate()
        .map(|(i, &axis)| {
            let mut h = measured_globe(axis, height);
            h.state_mut().globe.view = GlobeView::centered(0.0, 0.11);
            let columns = measure_line(&mut h, &format!("{name}-{i}"));
            let (first, last) = (&columns[0], &columns[columns.len() - 1]);
            let slope = (last.center - first.center) / (columns.len() - 1) as f32;
            (columns, slope)
        })
        .collect()
}

/// Makes sure that the line of each column has the weight of the stop
/// across the line, within 0.25 px.
fn assert_line_weight(axes: &[V3], height: fn(f64) -> f64, name: &str) {
    for (columns, slope) in measure_coasts(axes, height, name) {
        let across = 1.0 / (1.0 + slope * slope).sqrt();
        for (x, c) in columns.iter().enumerate() {
            let weight = c.weight * across;
            let what = format!("{name}, slope {slope}: {weight} at column {x}, {c:?}");
            assert!((weight - LINE_WEIGHT).abs() < 0.25, "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_on_an_even_slope_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL, SLANT], even_slope, "even slope");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_a_flat_sea_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL], flat_sea, "flat sea");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_flat_land_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL], flat_land, "flat land");
}

#[test]
#[ignore = "gpu"]
fn the_middle_of_a_stop_line_is_on_the_band_edge() {
    let _gpu = one_gpu_test();
    type Ground = fn(f64) -> f64;
    let cases: [(&[V3], Ground, &str); 3] = [
        (&[LEVEL, SLANT], even_slope, "even slope"),
        (&[LEVEL], flat_sea, "flat sea"),
        (&[LEVEL], flat_land, "flat land"),
    ];
    for (axes, height, name) in cases {
        for (columns, slope) in measure_coasts(axes, height, name) {
            let across = 1.0 / (1.0 + slope * slope).sqrt();
            for (x, c) in columns.iter().enumerate() {
                let off = (c.center - c.edge) * across;
                let what = format!("{name}, slope {slope}: {off} at column {x}, {c:?}");
                assert!(off.abs() < 0.25, "{what}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_shows_only_in_the_bands_display() {
    let _gpu = one_gpu_test();
    for display in [RasterDisplay::Gradient, RasterDisplay::Grey] {
        let mut h = line_harness(display, [0.0, 0.0, 1.0]);
        h.state_mut().globe.view = GlobeView::centered(45.0, 0.0);
        let columns = line_columns(&mut h, &format!("{display:?}"));
        assert!(
            columns.iter().all(|&c| c < 0.01),
            "{display:?}: {columns:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_switch_of_the_band_lines_hides_the_lines_and_their_passes() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(45.0, 0.0);
    let on = line_columns(&mut h, "lines-on");
    assert!(on.iter().all(|&c| c > 0.5), "{on:?}");

    let id = brush_layer(&h);
    assert!(h.state_mut().set_raster_lines(id, false));
    let off = line_columns(&mut h, "lines-off");
    assert!(off.iter().all(|&c| c < 0.01), "{off:?}");
    // A change of the heights runs no passes of the lines.
    let runs = gpu::line_runs(&render_state);
    set_heights(&mut h.state_mut().globe.map, |d| 3000.0 * (d[2] + 0.01));
    next_frame(&mut h);
    assert_eq!(gpu::line_runs(&render_state), runs);

    assert!(h.state_mut().set_raster_lines(id, true));
    let back = line_columns(&mut h, "lines-back");
    assert!(back.iter().all(|&c| c > 0.5), "{back:?}");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_has_no_gap_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    // The line goes through the corner at x, y, and z of 1.
    let s = 6f64.sqrt();
    let mut h = line_harness(RasterDisplay::Bands, [1.0 / s, 1.0 / s, -2.0 / s]);
    let lat = (1.0 / 3f64.sqrt()).asin().to_degrees();
    for zoom in [2.0, 15.0] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(45.0, lat);
        globe.view.zoom = zoom;
        let columns = line_columns(&mut h, &format!("corner-{zoom}"));
        // The line goes straight through the corner, so each column has the
        // same dark part, and it is more than the weight. The height filter
        // bends the line a little within one texel of the corner.
        let mut sorted = columns.clone();
        sorted.sort_by(f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        assert!(median >= LINE_WEIGHT * 0.9, "{median}");
        for (x, &c) in columns.iter().enumerate() {
            let what = format!("corner at zoom {zoom}: {c} at column {x}");
            assert!((0.9 * median..1.3 * median).contains(&c), "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_change_of_a_stop_line_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    let frame = |h: &mut Harness<'static, AppState>| {
        h.step();
        let rect = h.state().globe.rect;
        let img = h.render().unwrap();
        let c = rect.center();
        img.get_pixel(c.x as u32, c.y as u32).0[0]
    };
    let lined = frame(&mut h);
    set_coast_line(&mut h, false);
    let plain = frame(&mut h);
    assert!(u16::from(plain) > u16::from(lined) + 100, "{plain} {lined}");
    set_coast_line(&mut h, true);
    assert_eq!(frame(&mut h), lined);
}

/// The next frame and its image.
fn next_frame(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    h.step();
    h.render().unwrap()
}

/// The middle and the number of the dark pixels in the column at the middle
/// of the canvas, within 40 rows of the middle.
fn dark_rows(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> (f32, usize) {
    let c = h.state().globe.rect.center();
    let (x, y) = (c.x as u32, c.y as u32);
    let rows: Vec<u32> = (y - 40..y + 40)
        .filter(|&y| img.get_pixel(x, y).0[0] < 128)
        .collect();
    let sum: u32 = rows.iter().sum();
    (sum as f32 / rows.len().max(1) as f32 + 0.5, rows.len())
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_heights_moves_the_line_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = measured_globe([0.0, 0.0, 1.0], even_slope);
    h.state_mut().globe.view = GlobeView {
        zoom: 4.0,
        ..GlobeView::centered(0.0, 0.0)
    };
    h.run_steps(3);
    let before = next_frame(&mut h);
    // The ground rises, and the coast moves to the south.
    let lift = 0.01;
    set_heights(&mut h.state_mut().globe.map, |d| even_slope(d[2] + lift));
    let moved = next_frame(&mut h);
    assert!(moved != before);
    assert!(
        moved == next_frame(&mut h),
        "the frame of the change is not final"
    );
    let (rect, view) = (h.state().globe.rect, h.state().globe.view);
    let lat = -f64::asin(lift).to_degrees();
    let coast = view.project(rect, lonlat_to_dir(0.0, lat)).unwrap();
    let (middle, count) = dark_rows(&h, &moved);
    assert!(count > 0);
    assert!((middle - coast.y).abs() < 1.0, "{middle}, not {}", coast.y);
}

#[test]
#[ignore = "gpu"]
fn a_frame_with_no_change_does_not_run_the_passes_of_the_lines() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    h.run_steps(3);
    let first = next_frame(&mut h);
    let runs = gpu::line_runs(&render_state);
    assert!(runs > 0);
    for _ in 0..3 {
        assert!(next_frame(&mut h) == first);
    }
    assert_eq!(gpu::line_runs(&render_state), runs);
    // A change of the heights, of the view, or of a line runs the passes.
    set_heights(&mut h.state_mut().globe.map, |d| 3000.0 * (d[2] + 0.01));
    next_frame(&mut h);
    let lifted = gpu::line_runs(&render_state);
    assert!(lifted > runs);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.5);
    next_frame(&mut h);
    let turned = gpu::line_runs(&render_state);
    assert!(turned > lifted);
    let bands = &mut h.state_mut().globe.map.bands;
    let sea = bands.sea().unwrap();
    let mut line = bands.stops()[sea].line;
    line.weight *= 2.0;
    assert!(bands.set_line(sea, line));
    next_frame(&mut h);
    assert!(gpu::line_runs(&render_state) > turned);
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_weight_of_a_line_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = measured_globe([0.0, 0.0, 1.0], even_slope);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.11);
    h.run_steps(3);
    let first = next_frame(&mut h);
    let (_, thin) = dark_rows(&h, &first);
    assert_eq!(thin, LINE_WEIGHT as usize);
    let bands = &mut h.state_mut().globe.map.bands;
    let line = StopLine {
        on: true,
        weight: 8.0,
        color: [0; 3],
        ..StopLine::default()
    };
    assert!(bands.set_line(bands.sea().unwrap(), line));
    let wide = next_frame(&mut h);
    assert_eq!(dark_rows(&h, &wide).1, 8);
    assert!(
        wide == next_frame(&mut h),
        "the frame of the change is not final"
    );
}

#[test]
fn the_desktop_panel_sets_the_line_of_the_selected_stop() {
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.state_mut().globe.preview.selected = Some((id, sea));
    h.run_steps(2);
    h.get_by_label(vale_app::ui::pad::raster::LINE)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::pad::raster::LINE).click();
    h.run_steps(2);
    assert!(h.state().globe.map.bands.stops()[sea].line.on);
    h.get_by_label(vale_app::ui::pad::raster::FROM_FILL)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::pad::raster::FROM_FILL).click();
    h.run_steps(2);
    assert!(h.state().globe.map.bands.stops()[sea].line.darker);
}

#[test]
fn the_desktop_band_controls_rename_the_band() {
    use vale_app::ui::pad::raster::BAND_NAME;
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.state_mut().globe.preview.selected = Some((id, sea));
    h.run_steps(2);
    h.get_by_label(BAND_NAME).scroll_to_me();
    h.run();
    h.get_by_label(BAND_NAME).click();
    h.run_steps(1);
    h.event(egui::Event::Text("Lowland".into()));
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.name(sea), "Lowland");
    assert_eq!(h.state().globe.map.bands.name(sea + 1), "");
}

#[test]
fn the_desktop_list_has_one_row_per_band_with_the_card_controls() {
    use vale_app::ui::elevation::{BAND_COLOR, BAND_VALUE, REMOVE};
    use vale_app::ui::pad::raster::LINE;
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let count = h.state().globe.map.bands.colors().len();
    // The list has one row for each band, with the highest band first.
    let top = |h: &Harness<AppState>, i: usize| h.get_by_label(&band_row(i)).rect().top();
    for i in 1..count {
        assert!(top(&h, i) < top(&h, i - 1));
    }
    assert!(h.query_by_label(&band_row(count)).is_none());
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.get_by_label(&band_row(sea)).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.selected, Some((id, sea)));
    h.get_by_label(&band_row(sea)).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.selected, None);

    // The selected band has the controls of its card: the band at sea level
    // has no value field and no remove, and the lowest band has only its
    // color.
    let controls = |h: &Harness<AppState>| {
        [BAND_COLOR, BAND_VALUE, LINE, REMOVE]
            .map(|name| h.query_all_by_label(name).next().is_some())
    };
    for (band, want) in [
        (sea + 2, [true, true, true, true]),
        (sea, [true, false, true, false]),
        (0, [true, false, false, false]),
    ] {
        h.get_by_label(&band_row(band)).scroll_to_me();
        h.run();
        h.get_by_label(&band_row(band)).click();
        h.run_steps(2);
        assert_eq!(h.state().globe.preview.selected, Some((id, band)));
        assert_eq!(controls(&h), want, "{band}");
    }
    // The remove joins the band with the band below, which keeps its color.
    let before = h.state().globe.map.bands.colors().to_vec();
    h.get_by_label(&band_row(sea + 2)).click();
    h.run_steps(2);
    h.get_by_label(REMOVE).scroll_to_me();
    h.run();
    h.get_by_label(REMOVE).click();
    h.run_steps(2);
    let mut want = before.clone();
    want.remove(sea + 2);
    assert_eq!(h.state().globe.map.bands.colors(), want);
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_shows_only_where_the_values_cross_the_stop() {
    let _gpu = one_gpu_test();
    // Rough land from 150 m to 450 m, with many texels in one pixel. The slope
    // of the texels is large, but no value crosses sea level.
    const N: usize = 1024;
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    let wave = |d: V3, f: f64, p: f64| {
        (f * d[0] + p).sin() * (f * d[1] + 2.0 * p).cos() * (f * d[2] + 0.5 * p).sin()
    };
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                let d = globe.map.texel_dir(face, x, y);
                let fine = 90.0 * wave(d, 400.0, 0.3) + 60.0 * wave(d, 900.0, 1.1);
                globe
                    .map
                    .set(face, x, y, Elevation::default().level(300.0 + fine));
            }
        }
    }
    globe.view = GlobeView::centered(20.0, 10.0);
    let columns = line_columns(&mut h, "rough land");
    let dark: f32 = columns.iter().sum();
    assert!(dark < 1.0, "{dark}");

    // A height at the stop is in the upper band, so flat land at sea level
    // has no line.
    let globe = &mut h.state_mut().globe;
    let sea = globe.map.bands.level(0.0);
    globe.map.fill(sea);
    let columns = line_columns(&mut h, "flat land at sea level");
    let dark: f32 = columns.iter().sum();
    assert!(dark < 1.0, "{dark}");
}

#[test]
#[ignore = "gpu"]
fn the_display_shows_the_smooth_field_and_the_switch_shows_the_full_detail() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    // A texel of level 0 is larger than a pixel at the middle, so the full
    // detail is level 0 there.
    h.state_mut().globe.view.zoom = 2.0;
    set_smoothing(&mut h, id, true, 8.0);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 1.0, "{level}");
    let smooth = canvas_image(&mut h);
    assert_shows_field(&h, &smooth, id);

    set_smoothing(&mut h, id, false, 2.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let full = canvas_image(&mut h);
    assert_shows_field(&h, &full, id);
    let pixels = middle_pixels(&full);
    let differ: u32 = pixels
        .iter()
        .map(|&(x, y)| u32::from(smooth.get_pixel(x, y).0[0].abs_diff(full.get_pixel(x, y).0[0])))
        .sum();
    let mean = differ as f64 / pixels.len() as f64;
    assert!(mean > 20.0, "{mean}");
}

#[test]
#[ignore = "gpu"]
fn the_full_detail_is_the_level_of_one_pixel_at_a_far_view() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h.state_mut().globe.view.zoom = 0.5;
    let img = canvas_image(&mut h);
    let (x, y) = (img.width() / 2, img.height() / 2);
    let level = h.state().globe.pixel_level(pixel_dir(&h, x, y), 512);
    assert!(level >= 1.0, "{level}");
    assert_shows_field(&h, &img, id);

    h.state_mut().globe.view.zoom = 4.0;
    let img = canvas_image(&mut h);
    let level = h.state().globe.pixel_level(pixel_dir(&h, x, y), 512);
    assert!(level <= 0.0, "{level}");
    assert_shows_field(&h, &img, id);
}

#[test]
#[ignore = "gpu"]
fn a_size_of_zero_shows_the_full_detail() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 0.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let zero = canvas_image(&mut h);
    set_smoothing(&mut h, id, false, 2.0);
    let off = canvas_image(&mut h);
    assert!(zero == off, "a size of zero is not the full detail");
    set_smoothing(&mut h, id, true, 2.0);
    assert!(canvas_image(&mut h) != off);
}

#[test]
#[ignore = "gpu"]
fn a_bump_smaller_than_the_feature_size_has_no_line_with_the_smoothing() {
    const N: usize = 256;
    let _gpu = one_gpu_test();
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.map.fill(Elevation::default().level(-500.0));
    // Four texels above the sea at the middle of face +x.
    for (x, y) in [(127, 127), (128, 127), (127, 128), (128, 128)] {
        globe.map.set(0, x, y, Elevation::default().level(1000.0));
    }
    assert!(angle(globe.map.texel_dir(0, 128, 128), [1.0, 0.0, 0.0]) < 0.01);
    globe.view = GlobeView::centered(0.0, 0.0);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 2.0, "{level}");
    let smooth: f32 = line_columns(&mut h, "smooth bump").iter().sum();
    set_smoothing(&mut h, id, false, 8.0);
    let full: f32 = line_columns(&mut h, "full bump").iter().sum();
    assert!(full > 3.0, "{full}");
    assert!(smooth < 0.5, "{smooth}");
}

/// The dark part of the middle third of the canvas that the line of the
/// stop at `index` adds, in pixels.
fn stop_ink(h: &mut Harness<'static, AppState>, index: usize, name: &str) -> f32 {
    let set = |h: &mut Harness<'static, AppState>, on| {
        let line = vale_terrain::StopLine {
            on,
            weight: lines::LINE_WEIGHT,
            color: [0; 3],
            ..Default::default()
        };
        assert!(h.state_mut().globe.map.bands.set_line(index, line));
    };
    set(h, false);
    let plain = canvas_image(h);
    set(h, true);
    let lined = canvas_image(h);
    if std::env::var_os("VALE_LINE_IMAGES").is_some() {
        lined.save(format!("/tmp/line-{name}.png")).unwrap();
    }
    let (w, height) = (lined.width(), lined.height());
    let ink = |x, y| {
        let a = f32::from(plain.get_pixel(x, y).0[0]).max(1.0);
        let b = f32::from(lined.get_pixel(x, y).0[0]);
        (a - b).max(0.0) / a
    };
    (w / 3..2 * w / 3)
        .flat_map(|x| (0..height).map(move |y| (x, y)))
        .map(|(x, y)| ink(x, y))
        .sum()
}

/// A layer at `ground` meters with a bump of four texels at `top` meters at
/// the middle of face +x, and stops at -2000 m, sea level, and 1500 m. The
/// land has the full detail, and the sea floor has `sea_size` points.
fn bump_harness(ground: f64, top: f64, sea_size: f32) -> (Harness<'static, AppState>, RasterId) {
    const N: usize = 256;
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe
        .map
        .fill(vale_terrain::Elevation::default().level(ground));
    for (x, y) in [(127, 127), (128, 127), (127, 128), (128, 128)] {
        globe
            .map
            .set(0, x, y, vale_terrain::Elevation::default().level(top));
    }
    lines::set_stops(
        &mut globe.map.bands,
        true,
        &[-2000.0, 0.0, 1500.0],
        &[[255; 3]; 4],
    );
    globe.view = GlobeView::centered(0.0, 0.0);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 0.0);
    let state = h.state_mut();
    assert!(state.set_raster_sea_feature_size(id, sea_size));
    assert!(state.set_raster_blend_depth(id, 100.0));
    h.step();
    (h, id)
}

#[test]
#[ignore = "gpu"]
fn a_sea_bump_smaller_than_the_sea_floor_size_has_no_line_and_a_land_bump_keeps_it() {
    let _gpu = one_gpu_test();
    // The stop at -2000 m is the second stop, and the stop at 1500 m is the
    // fourth.
    let (mut h, id) = bump_harness(-3000.0, -1000.0, 8.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let level = h.state().globe.sea_smoothing_level(id);
    assert!(level >= 2.0, "{level}");
    let smooth = stop_ink(&mut h, 1, "smooth sea bump");
    assert!(h.state_mut().set_raster_sea_feature_size(id, 0.0));
    h.step();
    let full = stop_ink(&mut h, 1, "full sea bump");
    assert!(full > 3.0, "{full}");
    assert!(smooth < 0.5, "{smooth}");

    let (mut h, _) = bump_harness(500.0, 2500.0, 8.0);
    let land = stop_ink(&mut h, 3, "land bump");
    assert!(land > 3.0, "{land}");
}

#[test]
#[ignore = "gpu"]
fn the_readout_and_the_brush_read_the_full_detail_with_the_smoothing() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    assert!(h.state().globe.smoothing_level(id) >= 1.0);
    let c = h.state().globe.rect.center();
    let mut differ = false;
    for offset in [0.0, 7.0, 13.0, 21.0] {
        let pos = c + Vec2::new(offset, offset / 2.0);
        h.event(egui::Event::PointerMoved(pos));
        h.step();
        let dir = place(&h, pos);
        let map = &h.state().globe.map;
        let level = map.sample(dir);
        assert_eq!(h.state().cursor_value, Some(map.bands.value(level)));
        let shown = h.state().globe.shown_field(id, dir).unwrap();
        differ |= (shown - f64::from(level) / 65535.0).abs() > 0.02;
        h.state_mut().globe.pick(Some(dir));
        assert_eq!(h.state().globe.brush.flatten_level, Some(level));
    }
    assert!(differ, "the smooth field is the full detail");
}

/// A globe of sea with the colors of a measured line and the full detail.
/// `land` gives the texels of face +x that are land.
fn fine_globe(land: &[(usize, usize)]) -> Harness<'static, AppState> {
    let axis = [0.0, 0.0, 1.0];
    let mut h = measured_globe(axis, |_| -500.0);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.map.fill(Elevation::default().level(-500.0));
    for &(x, y) in land {
        globe.map.set(0, x, y, Elevation::default().level(1000.0));
    }
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h
}

/// The largest difference of a color channel between two images, in a
/// square of `half` pixels around the middle.
fn largest_change(a: &image::RgbaImage, b: &image::RgbaImage, half: u32) -> u8 {
    let (cx, cy) = (a.width() / 2, a.height() / 2);
    let mut most = 0;
    for y in cy - half..cy + half {
        for x in cx - half..cx + half {
            let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            for c in 0..3 {
                most = most.max(p[c].abs_diff(q[c]));
            }
        }
    }
    most
}

#[test]
#[ignore = "gpu"]
fn an_island_smaller_than_one_pixel_has_no_line_and_no_land_color() {
    let _gpu = one_gpu_test();
    let middle = FINE_FACE_SIZE / 2;
    let islands = [
        vec![(middle, middle)],
        vec![(middle, middle), (middle + 1, middle)],
        vec![
            (middle, middle),
            (middle, middle + 1),
            (middle + 1, middle),
            (middle + 1, middle + 1),
        ],
    ];
    let mut sea = fine_globe(&[]);
    for island in islands {
        let mut h = fine_globe(&island);
        // The island moves across the pixel centers in steps of about 0.2 px.
        for (lon, lat) in [
            (0.0, 0.0),
            (0.06, 0.0),
            (0.0, 0.06),
            (0.03, 0.09),
            (0.09, 0.03),
        ] {
            let view = GlobeView::centered(lon, lat);
            h.state_mut().globe.view = view;
            sea.state_mut().globe.view = view;
            let (shown, plain) = (canvas_image(&mut h), canvas_image(&mut sea));
            let change = largest_change(&shown, &plain, 12);
            assert!(change <= 2, "{island:?} at {lon}, {lat}: {change}");
        }
        // Closer, the island is larger than a pixel, and it shows.
        let view = GlobeView {
            zoom: 16.0,
            ..GlobeView::centered(0.0, 0.0)
        };
        h.state_mut().globe.view = view;
        sea.state_mut().globe.view = view;
        let (shown, plain) = (canvas_image(&mut h), canvas_image(&mut sea));
        assert!(largest_change(&shown, &plain, 12) > 100, "{island:?}");
    }
}

/// The cover of the ideal picture of a shape: each pixel has the part of
/// its square on land, and the part within `half` of the coast.
fn ideal_cover(shape: Shape, width: u32, height: u32, half: f64) -> Cover {
    const N: u32 = 8;
    let mut land = vec![0.0; (width * height) as usize];
    let mut ink = land.clone();
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) as usize;
            if shape.coast([x as f64 + 0.5, y as f64 + 0.5]) > half + 2.0 {
                land[i] = f64::from(shape.land([x as f64 + 0.5, y as f64 + 0.5]) > 0.0);
                continue;
            }
            for sy in 0..N {
                for sx in 0..N {
                    let p = [
                        x as f64 + (f64::from(sx) + 0.5) / f64::from(N),
                        y as f64 + (f64::from(sy) + 0.5) / f64::from(N),
                    ];
                    let k = 1.0 / f64::from(N * N);
                    if shape.land(p) > 0.0 {
                        land[i] += k;
                    }
                    if shape.coast(p) <= half {
                        ink[i] += k;
                    }
                }
            }
        }
    }
    Cover { width, land, ink }
}

/// The cover of a shape on the globe, with the full detail of a fine face.
fn drawn_cover(shape: Shape) -> Cover {
    let axis = [0.0, 0.0, 1.0];
    let mut h = measured_globe(axis, |_| -500.0);
    let view = GlobeView::centered(0.0, 0.0);
    let rect = h.state().globe.rect;
    let globe = &mut h.state_mut().globe;
    globe.view = view;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.map.fill(Elevation::default().level(-500.0));
    let r = view.radius(rect);
    let c = rect.center();
    for y in 0..FINE_FACE_SIZE {
        for x in 0..FINE_FACE_SIZE {
            let v = view.rot.mul_vec(globe.map.texel_dir(0, x, y));
            let p = [f64::from(c.x) + v[0] * r, f64::from(c.y) - v[1] * r];
            let m = (30.0 * shape.land(p)).clamp(-1000.0, 1000.0);
            globe.map.set(0, x, y, Elevation::default().level(m));
        }
    }
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    let frame = |h: &mut Harness<'static, AppState>| {
        h.remove_cursor();
        h.run_steps(2);
        h.render().unwrap()
    };
    set_coast_line(&mut h, false);
    let plain = frame(&mut h);
    set_coast_line(&mut h, true);
    let lined = frame(&mut h);
    let mut land = Vec::new();
    let mut ink = Vec::new();
    for (a, b) in plain.pixels().zip(lined.pixels()) {
        let red = f64::from(a.0[0]).max(1.0);
        land.push(f64::from(a.0[1]) / red);
        ink.push(((red - f64::from(b.0[0])) / red).max(0.0));
    }
    Cover {
        width: plain.width(),
        land,
        ink,
    }
}

/// The tips of the shapes on the screen: off the pixel centers by different
/// parts of a pixel, with an angle of the shape.
fn tips(rect: egui::Rect) -> [([f64; 2], f64); 2] {
    let c = rect.center();
    let (x, y) = (f64::from(c.x), f64::from(c.y));
    [
        ([x + 0.3, y + 0.17], 30f64.to_radians()),
        ([x + 0.71, y + 0.55], 75f64.to_radians()),
    ]
}

/// The canvas of the measured globe.
fn measured_rect() -> egui::Rect {
    measured_globe([0.0, 0.0, 1.0], |_| -500.0)
        .state()
        .globe
        .rect
}

/// The size of the frame of the GPU harness.
const FRAME: (u32, u32) = (640, 480);

#[test]
#[ignore = "gpu"]
fn a_corner_keeps_its_point_and_the_round_end_of_its_line() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for (tip, toward) in tips(measured_rect()) {
        for (degrees, convex) in [(90.0, true), (45.0, true), (90.0, false), (45.0, false)] {
            let angle = f64::to_radians(degrees) / 2.0;
            let shape = Shape::Corner {
                tip,
                toward,
                half: angle,
                convex,
            };
            let drawn = drawn_cover(shape);
            let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
            // Along the line through the middle of the corner.
            let dir = [toward.cos(), toward.sin()];
            let what = format!("{degrees} degrees, convex {convex}, at {tip:?}");
            let edge = |c: &Cover| {
                let x = c.crossings(false, tip, dir, 7.0);
                assert_eq!(x.len(), 1, "{what}: {x:?}");
                x[0]
            };
            let (a, b) = (edge(&drawn), edge(&ideal));
            assert!((a - b).abs() < 0.25, "{what}: edge at {a}, not {b}");
            let ink = |c: &Cover| {
                let x = c.crossings(true, tip, dir, 7.0);
                assert_eq!(x.len(), 2, "{what}: {x:?}");
                [x[0], x[1]]
            };
            let (a, b) = (ink(&drawn), ink(&ideal));
            for k in 0..2 {
                let off = (a[k] - b[k]).abs();
                assert!(off < 0.25, "{what}: line ends at {a:?}, not {b:?}");
            }
        }
    }
}

/// Makes sure that a channel has its width and the width of its lines in
/// each row, within 0.25 px.
fn assert_channel(width: f64, sea: bool) {
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for (at, toward) in tips(measured_rect()) {
        // About up and down on the screen.
        let along = toward + 50f64.to_radians();
        let shape = Shape::Channel {
            at,
            along,
            width,
            sea,
        };
        let drawn = drawn_cover(shape);
        let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
        let n = [-along.sin(), along.cos()];
        for k in -10..=10 {
            let from = [
                at[0] + f64::from(k) * along.cos(),
                at[1] + f64::from(k) * along.sin(),
            ];
            let span = |c: &Cover, ink: bool| {
                let x = c.crossings(ink, from, n, 8.0);
                assert!(x.len() >= 2, "{width}, sea {sea}, row {k}: {x:?}");
                x[x.len() - 1] - x[0]
            };
            for ink in [false, true] {
                let (a, b) = (span(&drawn, ink), span(&ideal, ink));
                let what = format!("{width}, sea {sea}, ink {ink}, row {k}: {a}, not {b}");
                assert!((a - b).abs() < 0.25, "{what}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn an_inlet_has_its_width_and_its_lines() {
    let _gpu = one_gpu_test();
    assert_channel(1.5, true);
    assert_channel(3.0, true);
}

#[test]
#[ignore = "gpu"]
fn a_ridge_two_pixels_wide_has_its_width_and_its_lines() {
    let _gpu = one_gpu_test();
    assert_channel(2.0, false);
}

#[test]
#[ignore = "gpu"]
fn the_line_around_a_small_island_has_its_weight() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for ((at, _), radius) in tips(measured_rect()).into_iter().zip([6.0, 9.5]) {
        let shape = Shape::Island { at, radius };
        let drawn = drawn_cover(shape);
        let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
        for ray in 0..64 {
            let a = f64::from(ray) * std::f64::consts::TAU / 64.0;
            let dir = [a.cos(), a.sin()];
            let from = [at[0] + radius * dir[0], at[1] + radius * dir[1]];
            let what = format!("radius {radius}, ray {ray}");
            let ink = |c: &Cover| {
                let x = c.crossings(true, from, dir, half + 2.0);
                assert_eq!(x.len(), 2, "{what}: {x:?}");
                x[1] - x[0]
            };
            let (w, ideal_w) = (ink(&drawn), ink(&ideal));
            assert!(
                (w - ideal_w).abs() < 0.25,
                "{what}: weight {w}, not {ideal_w}"
            );
            let edge = |c: &Cover| c.crossings(false, from, dir, 1.5);
            let (e, ideal_e) = (edge(&drawn), edge(&ideal));
            assert_eq!(e.len(), 1, "{what}: {e:?}");
            assert!(
                (e[0] - ideal_e[0]).abs() < 0.25,
                "{what}: edge {e:?}, not {ideal_e:?}"
            );
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_line_of_a_jagged_coast_has_its_weight_and_no_spikes() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    let c = measured_rect().center();
    let (cx, cy) = (f64::from(c.x), f64::from(c.y));
    let shape = Shape::Jagged { y: cy + 0.3 };
    let drawn = drawn_cover(shape);
    for k in -240..=240 {
        let x = cx + f64::from(k) / 4.0;
        let [y, slope] = shape.jagged(x);
        let n = 1.0 / (1.0 + slope * slope).sqrt();
        let found = drawn.crossings(true, [x, y], [slope * n, -n], half + 3.0);
        let what = format!("column {x}: {found:?}");
        let [a, b] = found[..] else {
            panic!("{what}");
        };
        assert!((b - a - 2.0 * half).abs() < 0.25, "{what}");
        assert!(((a + b) / 2.0).abs() < 0.25, "{what}");
    }
    // Each pixel that the line covers more than half is within half of the
    // weight of the coast.
    for py in (cy - 12.0) as u32..(cy + 12.0) as u32 {
        for px in (cx - 60.0) as u32..(cx + 60.0) as u32 {
            let ink = drawn.ink[(py * drawn.width + px) as usize];
            let d = shape.coast([f64::from(px) + 0.5, f64::from(py) + 0.5]);
            assert!(ink <= 0.5 || d < half + 0.25, "{px}, {py}: {ink} at {d}");
        }
    }
}

/// The places of the coasts at each zoom: on the equator across a face
/// edge, and on the circle of latitude through a cube corner. Each has the
/// longitude and the latitude of the middle of the view, in degrees.
const COAST_PLACES: [(&str, f64, f64); 2] = [
    ("face edge", 45.0, 0.0),
    ("cube corner", 45.0, 35.264_389_682_754_654),
];

const ZOOMS: [f64; 5] = [1.0, 4.0, 15.0, 40.0, vale_app::globe::view::ZOOM_MAX];

/// The latitude of the measured place nearest to the middle column of the
/// canvas, in degrees.
fn coast_lat(h: &Harness<'static, AppState>, found: &[lines::Across]) -> f64 {
    let scale = h.ctx.pixels_per_point();
    let globe = &h.state().globe;
    let origin = (globe.rect.min * scale).ceil();
    let middle = f64::from(globe.rect.width() * scale) / 2.0;
    let off = |a: &lines::Across| (a.at[0] - middle).abs();
    let near = found
        .iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap();
    let px = egui::pos2(near.at[0] as f32, near.at[1] as f32);
    let dir = globe.unproject(((origin.to_vec2() + px.to_vec2()) / scale).to_pos2());
    vale_terrain::math::dir_to_lonlat(dir.unwrap()).1
}

/// Makes sure that the coast line of `ground` has its weight across the
/// line and its middle on the band edge on the globe, at each zoom and
/// place, with 1 and 2 pixels per point.
fn assert_globe_coasts(ground: fn(f64) -> f64, name: &str) {
    for scale in [1.0, 2.0] {
        for (place, lon, lat) in COAST_PLACES {
            let z = lat.to_radians().sin();
            let mut h = gpu_harness_of(render_state(), scale, 64);
            lines::measured_scene(&mut h, move |d| ground(d[2] - z));
            // The filter of the heights moves the coast of flat ground by
            // part of a texel, which is more than the view at the highest
            // zoom. Each zoom looks at the coast that the last zoom found.
            let mut center = lat;
            for zoom in ZOOMS {
                let globe = &mut h.state_mut().globe;
                globe.view = GlobeView::centered(lon, center);
                globe.view.zoom = zoom;
                let what = format!("{name}, {place}, zoom {zoom}, {scale} px per point");
                let found = lines::measure_across(&mut h, &what);
                lines::assert_across(&found, scale, 20, &what);
                center = coast_lat(&h, &found);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_on_an_even_slope_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(even_slope, "even slope");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_a_flat_sea_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(flat_sea, "flat sea");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_flat_land_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(flat_land, "flat land");
}

/// Makes sure that a band edge stays within half a pixel of the place where
/// the vector layers draw it, in each column, at the highest zoom.
#[test]
#[ignore = "gpu"]
fn a_band_edge_stays_on_its_place_at_the_highest_zoom() {
    let _gpu = one_gpu_test();
    let (lon, lat) = (37.3f64, 52.1f64);
    let z = lat.to_radians().sin();
    let mut h = gpu_harness_of(render_state(), 2.0, 1024);
    lines::measured_scene(&mut h, move |d| lines::steep_slope(d[2] - z));
    set_coast_line(&mut h, false);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = vale_app::globe::view::ZOOM_MAX;
    let img = canvas_image(&mut h);
    let (view, rect) = (h.state().globe.view, h.state().globe.rect);
    let scale = h.ctx.pixels_per_point();
    let origin = (rect.min * scale).ceil();
    // The land is yellow and the sea is red, so green over red is 1 on land
    // and 0 on the sea. The land is north of the edge.
    let land = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        f32::from(p[1]) / f32::from(p[0]).max(1.0)
    };
    for x in (8..img.width() - 8).step_by(16) {
        let y = (1..img.height())
            .find(|&y| land(x, y) < 0.5)
            .expect("the canvas shows the edge");
        let (above, below) = (land(x, y - 1), land(x, y));
        let found = y as f32 - 0.5 + (above - 0.5) / (above - below);
        // The row where the globe crosses the latitude, by bisection.
        let at = |y: f32| Pos2::new(origin.x + x as f32 + 0.5, origin.y + y) / scale;
        let (mut north, mut south) = (0.0, img.height() as f32);
        for _ in 0..40 {
            let mid = (north + south) / 2.0;
            if view.unproject(rect, at(mid)).unwrap()[2] > z {
                north = mid;
            } else {
                south = mid;
            }
        }
        let want = (north + south) / 2.0;
        assert!(
            (found - want).abs() < 0.5,
            "column {x}: edge at {found}, not at {want}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_trace_of_the_coast_follows_the_line_that_the_globe_shows() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Bands);
    let id = brush_layer(&h);
    let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    let coast = h.state().doc.project.raster_layer(id).unwrap().id;
    let types = vale_store::SnapTypes {
        vertices: false,
        edges: false,
        stops: true,
    };
    h.state_mut().set_snap_target(lines, coast, types);
    h.state_mut().globe.tool = Tool::Line;
    load(&mut h);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(512);
    // The coast winds 6 degrees north and south of the equator. The other
    // stops are 19 degrees or more from it.
    set_heights(&mut globe.map, |d| {
        600.0 * d[2] + 60.0 * (8.0 * d[1].atan2(d[0])).sin()
    });
    globe.view = GlobeView::centered(16.0, 0.0);
    set_smoothing(&mut h, id, true, 4.0);
    load(&mut h);
    assert!(h.state().globe.lining());
    let mut levels = Vec::new();
    for zoom in [1.0, 2.5] {
        h.state_mut().globe.view.zoom = zoom;
        h.run_steps(2);
        let globe = &mut h.state_mut().globe;
        let lod = globe.smoothing_level(id);
        assert!(lod > 0.2 && lod.fract() > 0.0, "{lod}");
        levels.push(lod);
        let bands = &globe.display_map(id).unwrap().bands;
        let level = bands.coast_limit().unwrap() / 65535.0;
        let scale = globe.radius();
        let coast = |lon: f64, pts: f64| {
            let lat = (-0.1 * (8.0 * lon.to_radians()).sin()).asin().to_degrees();
            lonlat_to_dir(lon, lat + (pts / scale).to_degrees())
        };
        // The pen comes in from the north where the coast goes east, goes
        // along the coast 2 points north of it with a wiggle, and goes away.
        let mut samples = Vec::new();
        for i in 0..=20 {
            samples.push(coast(11.25, 20.0 - 0.9 * f64::from(i)));
        }
        for i in 0..=200 {
            let wiggle = (f64::from(i) * 0.3).sin();
            samples.push(coast(11.25 + 0.05 * f64::from(i), 2.0 + wiggle));
        }
        for i in 1..=20 {
            samples.push(coast(21.25 + 0.05 * f64::from(i), 2.0 + 2.0 * f64::from(i)));
        }
        globe.line_down();
        for &d in &samples {
            let pos = globe.view.project(globe.rect, d).unwrap();
            globe.line_sample(pos, Some(d), 1.0);
        }
        globe.line_up();
        let stroke = globe.take_line().unwrap();
        let kinds: String = stroke
            .runs
            .iter()
            .map(|r| match r {
                Run::Free(_) => 'F',
                Run::Traced(_) => 'T',
            })
            .collect();
        assert_eq!(kinds, "FTF", "zoom {zoom}");
        let Run::Traced(trace) = &stroke.runs[1] else {
            panic!("not a trace");
        };
        let line: Vec<V3> = trace.iter().map(|v| v.dir()).collect();
        assert!(line.len() > 2);
        // The field of the globe crosses the stop within 0.01 points of
        // each traced vertex. The two ends of the trace and the middle of
        // each segment are on the simplified line, within 0.15 points.
        let globe = &h.state().globe;
        let up = |d: V3| globe.shown_field(id, d).unwrap() >= level;
        let last = line.len() - 1;
        for (i, w) in line.windows(2).enumerate() {
            let across = normalize(cross(w[0], w[1]));
            let mid = normalize(add(w[0], w[1]));
            let end = |k: usize| if k == 0 || k == last { 0.15 } else { 0.01 };
            for (d, pts) in [(w[0], end(i)), (w[1], end(i + 1)), (mid, 0.15)] {
                let side = |k: f64| normalize(add(d, scale_v(across, k * pts / scale)));
                assert_ne!(up(side(1.0)), up(side(-1.0)), "zoom {zoom}");
            }
        }
    }
    assert!(levels[0] > levels[1] + 1.0);
}
