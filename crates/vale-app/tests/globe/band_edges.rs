//! The band edges at a close zoom.

use crate::gpu_times::{Times, add_trace_times, summary, timed_setup};
use crate::*;
use vale_app::globe::WorldView;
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
/// middle of face 0.
fn close_globe(display: RasterDisplay) -> Harness<'static, AppState> {
    let mut h = gpu_harness_of(render_state(), 1.0, N);
    show_as(h.state_mut(), display);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    let bands = &mut globe.map.bands;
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
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 28.0;
    h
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
