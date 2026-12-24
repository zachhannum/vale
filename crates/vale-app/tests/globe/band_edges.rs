//! The band edges at a close zoom.

use crate::gpu_times::{Times, add_trace_times, summary, timed_setup};
use crate::*;
use vale_app::globe::WorldView;
use vale_app::globe::edge_cache::{CacheOptions, CacheStats};
use vale_app::globe::gpu::{cache_stats, drop_kept, set_cache_options};
use vale_app::trace;

/// The face size of the test layers.
const N: usize = 512;
/// The slope of the test edges against the texel grid.
const SLOPE: f64 = 0.13;
/// A stop on land, in meters.
const LAND_STOP: f64 = 1000.0;

/// The heights below and above a straight edge, in meters.
#[derive(Clone, Copy, Debug)]
struct Ground {
    name: &'static str,
    low: f64,
    high: f64,
}

/// Flat ground at a stop and a cliff at a stop, at sea level and on land.
const GROUNDS: [Ground; 4] = [
    Ground {
        name: "flat-sea",
        low: 0.0,
        high: 900.0,
    },
    Ground {
        name: "cliff-sea",
        low: -900.0,
        high: 900.0,
    },
    Ground {
        name: "flat-land",
        low: LAND_STOP - 1.0,
        high: 1900.0,
    },
    Ground {
        name: "cliff-land",
        low: 100.0,
        high: 1900.0,
    },
];

/// A globe with 512 texels on a face, with the stops 0 m and `LAND_STOP`, a
/// thin line on both, and a zoom of about 20 pixels for each texel at the
/// middle of face 0. With `VALE_BAND_EDGES=texels`, no pass reads the cache.
fn close_globe(display: RasterDisplay) -> Harness<'static, AppState> {
    let gpu = render_state();
    let mut h = gpu_harness_of(gpu.clone(), 1.0, N);
    if std::env::var("VALE_BAND_EDGES").is_ok_and(|v| v == "texels") {
        let off = CacheOptions {
            off: true,
            ..CacheOptions::default()
        };
        set_cache_options(&gpu, off);
    }
    show_two_stops(h.state_mut(), display);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 28.0;
    h
}

/// Shows the height layer alone, with a stop at sea level and a stop on land
/// that have a thin line.
fn show_two_stops(state: &mut AppState, display: RasterDisplay) {
    show_as(state, display);
    hide_rivers(state);
    state.globe.preview.graticule = false;
    let bands = &mut state.globe.map.bands;
    let colors = [[90, 140, 190], [200, 200, 150], [150, 110, 80]];
    lines::set_stops(bands, true, &[0.0, LAND_STOP], &colors);
    for stop in [1, 2] {
        let line = StopLine {
            on: true,
            weight: 1.0,
            color: [30; 3],
            ..StopLine::default()
        };
        assert!(bands.set_line(stop, line));
    }
}

/// The place of a texel of face 0 from the middle of the face, in texels.
fn from_middle(x: usize, y: usize) -> (f64, f64) {
    let at = |i: usize| i as f64 + 0.5 - N as f64 / 2.0;
    (at(x), at(y))
}

/// Sets the texels of face 0 near its middle, and `ground.low` elsewhere.
fn set_ground(h: &mut Harness<'static, AppState>, low: f64, height: impl Fn(f64, f64) -> f64) {
    let map = &mut h.state_mut().globe.map;
    set_heights(map, |_| low);
    let e = Elevation::default();
    for y in N / 2 - 60..N / 2 + 60 {
        for x in N / 2 - 60..N / 2 + 60 {
            let (a, b) = from_middle(x, y);
            map.set(0, x, y, e.level(height(a, b)));
        }
    }
}

/// The straight edge, with islands and channels one and two texels wide.
fn features(ground: Ground) -> impl Fn(f64, f64) -> f64 {
    move |x, y| {
        let (i, j) = (x.floor() as i64, y.floor() as i64);
        let island = matches!((i, j), (-10, -6) | (-4..=-3, -7..=-6) | (3..=9, -6));
        let channel = (i == -7 && j < 9) || ((4..=5).contains(&i) && j < 9);
        let up = y - SLOPE * x > 0.3;
        if island || (up && !channel) {
            ground.high
        } else {
            ground.low
        }
    }
}

/// The name of a picture. `VALE_PICTURE_TAG` names the version of the app.
fn picture(img: &image::RgbaImage, name: &str) {
    let tag = std::env::var("VALE_PICTURE_TAG").unwrap_or_else(|_| "now".into());
    save(img, &format!("edges-{name}-{tag}"));
}

/// A coast with bays, islands, and cliffs, in meters.
fn natural(d: V3, flat: bool) -> f64 {
    let mut sum = 0.0;
    for k in 0..6 {
        let f = 5.0 * f64::from(1 << k);
        sum += value_noise(d.map(|v| v * f + 7.3)) / 1.75f64.powi(k);
    }
    match (sum > 0.1, flat) {
        (true, _) => 350.0 + 1500.0 * (sum - 0.1),
        (false, true) => 0.0,
        (false, false) => -300.0 + 2000.0 * (sum - 0.1),
    }
}

/// Makes sure that the canvas and the value that the snap targets read are on
/// the correct side of a straight edge.
fn assert_edge_is_straight(h: &mut Harness<'static, AppState>, stop: f64, what: &str) {
    let img = canvas_image(h);
    let globe = &h.state().globe;
    let id = brush_layer(h);
    let level = globe.map.bands.limit(if stop > 0.0 { 2 } else { 1 }) / 65535.0;
    for (d, high) in lines::edge_sides(N) {
        let at = globe.project(d).unwrap() - globe.rect.min;
        lines::assert_side(img.get_pixel(at.x as u32, at.y as u32), high, what);
        let shown = globe.shown_field(id, d).unwrap();
        assert_eq!(shown >= level, high, "{what}: {shown}");
    }
}

/// The blue band below `stop` and the yellow band above it, with no line.
fn edge_globe(display: RasterDisplay, stop: f64) -> Harness<'static, AppState> {
    let mut h = close_globe(display);
    let bands = &mut h.state_mut().globe.map.bands;
    let (blue, yellow) = ([40, 60, 200], [220, 200, 40]);
    match stop > 0.0 {
        true => lines::set_stops(bands, true, &[0.0, stop], &[blue, blue, yellow]),
        false => lines::two_bands(bands, blue, yellow),
    }
    h
}

#[test]
#[ignore = "gpu"]
fn a_straight_band_edge_has_no_stairs_on_the_globe_and_in_the_flat_view() {
    let _gpu = one_gpu_test();
    for ground in GROUNDS {
        let stop = if ground.name.ends_with("land") {
            LAND_STOP
        } else {
            0.0
        };
        let mut h = edge_globe(RasterDisplay::Bands, stop);
        lines::set_edge(&mut h.state_mut().globe.map, ground.low, ground.high);
        assert_edge_is_straight(&mut h, stop, ground.name);
        let globe = &mut h.state_mut().globe;
        globe.world_view = WorldView::Flat;
        globe.flat.zoom = 40.0;
        globe.flat.look_at(0.0, 0.0);
        assert_edge_is_straight(&mut h, stop, &format!("{}, flat view", ground.name));
    }
}

#[test]
#[ignore = "gpu"]
fn the_coast_of_the_gradient_display_has_no_stairs() {
    let _gpu = one_gpu_test();
    for ground in &GROUNDS[..2] {
        let mut h = edge_globe(RasterDisplay::Gradient, 0.0);
        lines::set_edge(&mut h.state_mut().globe.map, ground.low, ground.high);
        assert_edge_is_straight(&mut h, 0.0, ground.name);
    }
}

/// A rough coast with 30 stops 100 m apart, on a map of 512 texels. A texel
/// covers about 5 points.
fn cache_globe() -> (Harness<'static, AppState>, egui_wgpu::RenderState) {
    let gpu = render_state();
    let mut h = gpu_harness_of(gpu.clone(), 1.0, N);
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    set_heights(&mut globe.map, |d| natural(d, true));
    let stops: Vec<f64> = (0..30).map(|i| f64::from(i) * 100.0).collect();
    let colors: Vec<[u8; 3]> = (0..31)
        .map(|i| [8 * i, 250 - 7 * i, 60 + 40 * (i % 4)])
        .collect();
    lines::set_stops(&mut globe.map.bands, true, &stops, &colors);
    look(&mut h, 20.0, 10.0, 6.0);
    (h, gpu)
}

/// Turns the globe and the flat view to a place in degrees.
fn look(h: &mut Harness<'static, AppState>, lon: f64, lat: f64, zoom: f64) {
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = zoom;
    globe.flat.zoom = 1.6 * zoom;
    globe.flat.look_at(lon, lat);
}

/// The pixels with a channel that differs by more than `by`.
fn apart(a: &image::RgbaImage, b: &image::RgbaImage, by: u8) -> usize {
    let far =
        |(a, b): (&image::Rgba<u8>, &image::Rgba<u8>)| (0..3).any(|i| a[i].abs_diff(b[i]) > by);
    a.pixels().zip(b.pixels()).filter(|pair| far(*pair)).count()
}

/// The canvas with a cache that starts empty.
fn fresh(
    h: &mut Harness<'static, AppState>,
    gpu: &egui_wgpu::RenderState,
    options: CacheOptions,
) -> (image::RgbaImage, CacheStats) {
    set_cache_options(gpu, options);
    let picture = canvas_image(h);
    (picture, cache_stats(gpu))
}

/// Makes sure that the canvas with the cache is the canvas with the edges
/// from the texels. An edge moves by less than a pixel, so at most 3% of the
/// pixels change, and at most 0.4% change much.
fn assert_cache_shows_the_texels(
    h: &mut Harness<'static, AppState>,
    gpu: &egui_wgpu::RenderState,
    name: &str,
) {
    let off = CacheOptions {
        off: true,
        ..CacheOptions::default()
    };
    let before = cache_stats(gpu);
    let (texels, exact) = fresh(h, gpu, off);
    assert_eq!(exact.cached, before.cached, "{name}");
    let (cache, stats) = fresh(h, gpu, CacheOptions::default());
    assert_eq!(stats.exact, exact.exact, "{name}: {stats:?}");
    assert!(
        stats.cached > exact.cached && stats.wanted > 0,
        "{name}: {stats:?}"
    );
    assert_eq!((stats.missing, stats.failed), (0, 0), "{name}: {stats:?}");
    let all = texels.pixels().len();
    let (some, much) = (apart(&texels, &cache, 8), apart(&texels, &cache, 96));
    println!("{name}: {some} and {much} of {all} pixels, {stats:?}");
    assert!(
        some * 100 < all * 3,
        "{name}: {some} of {all} pixels differ"
    );
    assert!(
        much * 1000 < all * 4,
        "{name}: {much} of {all} pixels differ much"
    );
}

#[test]
#[ignore = "gpu"]
fn the_cache_shows_the_edges_of_the_texels() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = cache_globe();
    let id = brush_layer(&h);
    // The middle of a face, a cube corner, and a cube edge.
    let corner = f64::atan(0.5_f64.sqrt()).to_degrees();
    for (lon, lat, place) in [
        (20.0, 10.0, "face"),
        (45.0, corner, "corner"),
        (45.0, 0.0, "edge"),
    ] {
        for view in [WorldView::Globe, WorldView::Flat] {
            h.state_mut().globe.world_view = view;
            for (zoom, shade) in [(6.0, false), (24.0, true)] {
                h.state_mut().set_raster_hillshade(id, shade);
                look(&mut h, lon, lat, zoom);
                let name = format!("{place}, {view:?}, zoom {zoom}");
                assert_cache_shows_the_texels(&mut h, &gpu, &name);
            }
        }
    }
    // The limb, where the levels are coarse, and the lines of the stops.
    h.state_mut().globe.world_view = WorldView::Globe;
    set_smoothing(&mut h, id, true, 6.0);
    look(&mut h, 20.0, 10.0, 1.2);
    assert_cache_shows_the_texels(&mut h, &gpu, "limb");
    set_smoothing(&mut h, id, false, 6.0);
    let bands = &mut h.state_mut().globe.map.bands;
    for stop in [1, 5, 9] {
        let line = StopLine {
            on: true,
            weight: 2.0,
            color: [0; 3],
            ..StopLine::default()
        };
        assert!(bands.set_line(stop, line));
    }
    look(&mut h, 20.0, 10.0, 6.0);
    assert_cache_shows_the_texels(&mut h, &gpu, "lines");
}

#[test]
#[ignore = "gpu"]
fn a_pan_that_puts_tiles_out_of_the_cache_equals_a_new_draw() {
    let _gpu = one_gpu_test();
    for view in [WorldView::Globe, WorldView::Flat] {
        let (mut h, gpu) = cache_globe();
        h.state_mut().globe.world_view = view;
        let small = CacheOptions {
            limit: Some(6 << 20),
            ..CacheOptions::default()
        };
        look(&mut h, 0.0, 0.0, 12.0);
        set_cache_options(&gpu, small);
        let start = cache_stats(&gpu);
        for i in 0..40 {
            look(&mut h, 4.0 * f64::from(i), 20.0, 12.0);
            h.run_steps(2);
        }
        let kept = canvas_image(&mut h);
        let end = cache_stats(&gpu);
        assert_eq!(end.exact, start.exact, "{end:?}");
        assert!(end.evicted > start.evicted + 10, "{end:?}");
        assert!(end.bytes <= 6 << 20 && end.tiles <= end.slots, "{end:?}");
        assert_eq!(end.missing, 0, "{end:?}");
        let (new, _) = fresh(&mut h, &gpu, CacheOptions::default());
        assert_eq!(apart(&kept, &new, 0), 0, "{view:?}: {end:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_view_that_does_not_fit_the_cache_reads_the_texels() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = cache_globe();
    let off = CacheOptions {
        off: true,
        ..CacheOptions::default()
    };
    let (texels, _) = fresh(&mut h, &gpu, off);
    // Too few slots, and too few records.
    for limit in [200 << 10, 1400 << 10] {
        let small = CacheOptions {
            limit: Some(limit),
            ..CacheOptions::default()
        };
        let (picture, stats) = fresh(&mut h, &gpu, small);
        assert_eq!(apart(&picture, &texels, 0), 0, "{limit}: {stats:?}");
    }
    let (_, stats) = fresh(&mut h, &gpu, CacheOptions::default());
    assert_eq!(stats.missing, 0, "{stats:?}");
}

/// The report of a full pool comes after the frame that found it full.
#[test]
#[ignore = "gpu"]
fn the_frames_go_on_until_a_pool_that_is_too_small_shows_the_texels() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = cache_globe();
    let off = CacheOptions {
        off: true,
        ..CacheOptions::default()
    };
    fresh(&mut h, &gpu, off);
    let texels = h.render().unwrap();
    let small = CacheOptions {
        limit: Some(1400 << 10),
        live: true,
        frame_tiles: Some(1000),
        ..CacheOptions::default()
    };
    set_cache_options(&gpu, small);
    h.step();
    let mut picture = h.render().unwrap();
    for _ in 0..200 {
        h.step();
        if !h.ctx.has_requested_repaint() {
            break;
        }
        picture = h.render().unwrap();
    }
    assert!(!h.ctx.has_requested_repaint(), "the frames do not end");
    let stats = cache_stats(&gpu);
    assert!(stats.failed > 0, "{stats:?}");
    assert_eq!(apart(&picture, &texels, 0), 0, "{stats:?}");
}

/// The new layers need a larger cache in the same frame as the first layer
/// reads the old one.
#[test]
#[ignore = "gpu"]
fn a_layer_keeps_its_edges_in_the_frame_that_makes_the_cache_larger() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = cache_globe();
    let first = brush_layer(&h);
    let state = h.state_mut();
    let bands = state.globe.map.bands.clone();
    let new = [40.0, 80.0].map(|more| {
        let id = state.add_height();
        state.set_raster_display(id, RasterDisplay::Bands);
        state.set_raster_rivers(id, false);
        state.set_raster_opacity(id, 0.4);
        *state.globe.bands_mut(id).unwrap() = bands.clone();
        let map = state.globe.raster_map_mut(id).unwrap();
        set_heights(map, |d| natural(d, false) + more);
        id
    });
    for id in [first, new[0], new[1]] {
        set_smoothing(&mut h, id, false, 2.0);
    }
    look(&mut h, 20.0, 10.0, 2.6);
    for id in new {
        h.state_mut().set_raster_visible(id, false);
    }
    let (_, alone) = fresh(&mut h, &gpu, CacheOptions::default());
    for id in new {
        h.state_mut().set_raster_visible(id, true);
    }
    h.step();
    drop_kept(&gpu);
    let grown = h.render().unwrap();
    let stats = cache_stats(&gpu);
    assert!(stats.slots > alone.slots, "{alone:?} {stats:?}");
    h.step();
    drop_kept(&gpu);
    let next = h.render().unwrap();
    assert_eq!(apart(&grown, &next, 0), 0, "{alone:?} {stats:?}");
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_stops_or_of_the_heights_makes_the_edges_again() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = cache_globe();
    let first = canvas_image(&mut h);
    let assert_new = |h: &mut Harness<'static, AppState>, name: &str| {
        let kept = canvas_image(h);
        let stats = cache_stats(&gpu);
        assert_eq!(stats.missing, 0, "{name}: {stats:?}");
        let (new, _) = fresh(h, &gpu, CacheOptions::default());
        assert_eq!(apart(&kept, &new, 0), 0, "{name}: {stats:?}");
        kept
    };
    let bands = &mut h.state_mut().globe.map.bands;
    let stops: Vec<f64> = (0..30).map(|i| f64::from(i) * 90.0).collect();
    let colors: Vec<[u8; 3]> = (0..31)
        .map(|i| [8 * i, 250 - 7 * i, 60 + 40 * (i % 4)])
        .collect();
    lines::set_stops(bands, true, &stops, &colors);
    let moved = assert_new(&mut h, "stops");
    assert!(apart(&first, &moved, 8) > 1000);

    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 14.0);
    assert_new(&mut h, "smoothing");
    set_smoothing(&mut h, id, false, 14.0);

    h.get_by_label("Brush").click();
    h.run_steps(2);
    settle(&mut h);
    mouse_stroke(&mut h);
    settle(&mut h);
    let painted = assert_new(&mut h, "stroke");
    assert!(apart(&moved, &painted, 8) > 100);
    h.state_mut().undo();
    settle(&mut h);
    assert_new(&mut h, "undo");
    h.state_mut().redo();
    settle(&mut h);
    let again = assert_new(&mut h, "redo");
    assert_eq!(apart(&painted, &again, 0), 0);

    set_heights(&mut h.state_mut().globe.map, |d| natural(d, false) + 40.0);
    assert_new(&mut h, "new heights");
    show_as(h.state_mut(), RasterDisplay::Grey);
    for _ in 0..40 {
        h.step();
        h.render().unwrap();
    }
    let stats = cache_stats(&gpu);
    assert_eq!((stats.bytes, stats.slots), (0, 0), "{stats:?}");
}

#[test]
#[ignore = "gpu"]
fn the_missing_tiles_arrive_in_a_few_frames_and_each_pixel_has_a_color() {
    let _gpu = one_gpu_test();
    let live = CacheOptions {
        live: true,
        frame_tiles: Some(3),
        ..CacheOptions::default()
    };
    for view in [WorldView::Globe, WorldView::Flat] {
        let (mut h, gpu) = cache_globe();
        h.state_mut().globe.world_view = view;
        look(&mut h, 20.0, 10.0, 6.0);
        set_cache_options(&gpu, live);
        // The first tiles of a layer: the picture has the edges in each frame.
        let first = |h: &mut Harness<'static, AppState>| {
            h.step();
            h.render().unwrap()
        };
        let mut frames = Vec::new();
        for _ in 0..12 {
            frames.push((first(&mut h), cache_stats(&gpu)));
        }
        let (_, start) = &frames[0];
        assert!(start.missing > 0, "{start:?}");
        assert_eq!(frames[11].1.missing, 0, "{:?}", frames[11].1);
        // A jump to other ground at the same zoom.
        look(&mut h, 150.0, -20.0, 6.0);
        let mut missing = Vec::new();
        let mut pictures = Vec::new();
        for _ in 0..30 {
            pictures.push(first(&mut h));
            missing.push(cache_stats(&gpu).missing);
            if missing.last() == Some(&0) {
                break;
            }
        }
        println!("{view:?}: {missing:?}");
        assert!(missing[0] > 0 && missing.last() == Some(&0), "{missing:?}");
        assert!(missing.is_sorted_by(|a, b| a > b), "{missing:?}");
        let complete = canvas_image(&mut h);
        let (new, _) = fresh(&mut h, &gpu, CacheOptions::default());
        assert_eq!(apart(&complete, &new, 0), 0);
        // The ground with no edges is near the complete picture, so no pixel
        // of the first frame is black or empty.
        let rect = h.state().globe.rect;
        let c = rect.center();
        for (i, picture) in pictures.iter().enumerate() {
            for y in 0..200 {
                for x in 0..200 {
                    let pixel = picture.get_pixel(c.x as u32 - 100 + x, c.y as u32 - 100 + y);
                    assert!(pixel[1] >= 40 && pixel[3] == 255, "frame {i}: {pixel:?}");
                }
            }
        }
    }
}

/// Saves the pictures of the band edges for a person to look at.
#[test]
#[ignore = "manual"]
fn manual_band_edge_pictures() {
    let _gpu = one_gpu_test();
    for ground in GROUNDS {
        let mut h = close_globe(RasterDisplay::Bands);
        set_ground(&mut h, ground.low, features(ground));
        picture(&canvas_image(&mut h), ground.name);
    }
    let mut h = close_globe(RasterDisplay::Gradient);
    set_ground(&mut h, 0.0, features(GROUNDS[0]));
    picture(&canvas_image(&mut h), "gradient");
    for (flat, name) in [(true, "coast-flat"), (false, "coast-cliff")] {
        let mut h = close_globe(RasterDisplay::Bands);
        let id = brush_layer(&h);
        set_heights(&mut h.state_mut().globe.map, |d| natural(d, flat));
        for (zoom, part) in [(1.0, "whole"), (6.0, "middle"), (20.0, "near")] {
            h.state_mut().globe.view.zoom = zoom;
            picture(&canvas_image(&mut h), &format!("{name}-{part}"));
        }
        assert!(h.state_mut().set_raster_hillshade(id, true));
        picture(&canvas_image(&mut h), &format!("{name}-near-shade"));
    }
}

/// The islands and lakes of `a` that `b` does not have: the groups of pixels
/// that differ, in a place where `b` has one color. Gives the first pixel and
/// the count of the pixels of each.
fn specks(a: &image::RgbaImage, b: &image::RgbaImage) -> Vec<([u32; 2], usize)> {
    let (w, h) = a.dimensions();
    let far = |a: &image::Rgba<u8>, b: &image::Rgba<u8>| (0..3).any(|i| a[i].abs_diff(b[i]) > 24);
    let around = |[x, y]: [u32; 2], by: u32| {
        (y.saturating_sub(by)..(y + by + 1).min(h))
            .flat_map(move |y| (x.saturating_sub(by)..(x + by + 1).min(w)).map(move |x| [x, y]))
    };
    let at = |img: &image::RgbaImage, [x, y]: [u32; 2]| *img.get_pixel(x, y);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for first in (0..h).flat_map(|y| (0..w).map(move |x| [x, y])) {
        if !far(&at(a, first), &at(b, first)) || !seen.insert(first) {
            continue;
        }
        let mut group = vec![first];
        let mut next = 0;
        while next < group.len() {
            for p in around(group[next], 1) {
                if far(&at(a, p), &at(b, p)) && seen.insert(p) {
                    group.push(p);
                }
            }
            next += 1;
        }
        let one_color =
            (group.iter().flat_map(|p| around(*p, 2))).all(|p| !far(&at(b, p), &at(b, first)));
        if one_color {
            out.push((first, group.len()));
        }
    }
    out
}

/// The globe with a sea stop and a land stop, each with a thin line.
fn speck_globe() -> (Harness<'static, AppState>, egui_wgpu::RenderState) {
    let gpu = render_state();
    let mut h = gpu_harness_of(gpu.clone(), 1.0, N);
    show_two_stops(h.state_mut(), RasterDisplay::Bands);
    (h, gpu)
}

/// The specks of a random view of a rough coast that only the cache shows,
/// and those that only the texels show.
fn view_specks(
    h: &mut Harness<'static, AppState>,
    gpu: &egui_wgpu::RenderState,
    i: u32,
) -> [Vec<([u32; 2], usize)>; 2] {
    let lon = f64::from(i) * 137.508 % 360.0 - 180.0;
    let lat = (f64::from(i) * 0.618_034 % 1.0 * 2.0 - 1.0)
        .asin()
        .to_degrees();
    look(h, lon, lat, [3.0, 6.0, 12.0, 20.0][i as usize % 4]);
    let off = CacheOptions {
        off: true,
        ..CacheOptions::default()
    };
    let (texels, _) = fresh(h, gpu, off);
    let (cache, _) = fresh(h, gpu, CacheOptions::default());
    [specks(&cache, &texels), specks(&texels, &cache)]
}

/// An island or a lake at the limit of its size can show in one picture only,
/// but it is then not larger than a dot of the line.
#[test]
#[ignore = "gpu"]
fn the_cache_has_the_small_islands_and_lakes_of_the_texels() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = speck_globe();
    for (flat, views) in [(true, [0, 5, 7]), (false, [17, 30, 42])] {
        set_heights(&mut h.state_mut().globe.map, |d| natural(d, flat));
        for i in views {
            for (at, size) in view_specks(&mut h, &gpu, i).concat() {
                assert!(size <= 12, "flat {flat}, view {i}, {at:?}: {size} pixels");
            }
        }
    }
}

/// Prints the islands and lakes that only the cache or only the texels show,
/// in random views of two rough coasts.
#[test]
#[ignore = "manual"]
fn manual_specks_of_the_band_edges() {
    let _gpu = one_gpu_test();
    let (mut h, gpu) = speck_globe();
    let kinds = ["only the cache", "only the texels"];
    let mut all = [Vec::new(), Vec::new()];
    for flat in [true, false] {
        set_heights(&mut h.state_mut().globe.map, |d| natural(d, flat));
        for i in 0..60 {
            for (way, found) in view_specks(&mut h, &gpu, i).into_iter().enumerate() {
                for (at, size) in found {
                    println!(
                        "{}: flat {flat}, view {i}, {at:?}, {size} pixels",
                        kinds[way]
                    );
                    all[way].push(size);
                }
            }
        }
    }
    for (kind, sizes) in kinds.iter().zip(&all) {
        let largest = sizes.iter().max();
        println!("{kind}: {} specks, the largest {largest:?}", sizes.len());
    }
}

/// Prints the GPU time of the pass of the height layer on the hardware GPU, at
/// 2560 by 1920 pixels, with a rough coast, the hillshade, and 3 or 24 bands.
#[test]
#[ignore = "manual"]
fn manual_band_edge_frame_times() {
    let _gpu = one_gpu_test();
    let options = egui_wgpu::RendererOptions::PREDICTABLE;
    let gpu = egui_kittest::wgpu::create_render_state(timed_setup(), options);
    println!("{}", gpu.adapter.get_info().name);
    trace::attach_gpu(&gpu);
    trace::install();
    let mut h = gpu_harness_of(gpu, 4.0, N);
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    let id = brush_layer(&h);
    h.state_mut().set_raster_hillshade(id, true);
    set_heights(&mut h.state_mut().globe.map, |d| natural(d, true));
    for bands in [3, 24] {
        let stops: Vec<f64> = (0..bands - 1).map(|i| f64::from(i) * 100.0).collect();
        let colors: Vec<[u8; 3]> = (0..bands).map(|i| [10 * i as u8, 140, 190]).collect();
        lines::set_stops(&mut h.state_mut().globe.map.bands, true, &stops, &colors);
        for zoom in [1.0, 3.0, 6.0, 20.0, 60.0] {
            h.state_mut().globe.view.zoom = zoom;
            canvas_image(&mut h);
            let dir = tempfile::tempdir().unwrap();
            let path = trace::start(dir.path()).unwrap();
            for i in 0..40 {
                // A small turn, so each frame draws the globe again.
                let lon = 0.01 / zoom * f64::from(i + 1);
                let mut view = GlobeView::centered(lon, 0.0);
                view.zoom = zoom;
                h.state_mut().globe.view = view;
                h.step();
            }
            trace::stop();
            let mut times = Times::new();
            add_trace_times(&path, &mut times);
            times.retain(|kind, _| *kind == "GPU layer pass");
            let times = summary(times);
            println!("{bands} bands, zoom {zoom}, median/95% in ms: {times}");
        }
    }
}
