//! The times of each brush mode at its largest radius on a height layer of
//! 8,192 texels on a face.

mod gpu_times;

use std::time::{Duration, Instant};

use egui_kittest::Harness;
use gpu_times::{Times, add_trace_times, summary, timed_setup, worst};
use vale_app::document::Document;
use vale_app::globe::Tool;
use vale_app::globe::WorldView;
use vale_app::globe::brush::{Sample, max_radius};
use vale_app::globe::edge_cache::CacheOptions;
use vale_app::globe::gpu::{cache_stats, set_cache_options};
use vale_app::globe::math::{V3, lonlat_to_dir};
use vale_app::globe::view::GlobeView;
use vale_app::headless;
use vale_app::ui::AppState;
use vale_terrain::{Elevation, Mode, RockRule, Stop, StopLine};

/// The face size of the layer.
const FACE: usize = 8192;
/// The longest wait for one phase of a stroke.
const LIMIT: Duration = Duration::from_secs(600);

fn value_noise(p: V3) -> f64 {
    let cell = p.map(f64::floor);
    let corner = |dx: f64, dy: f64, dz: f64| {
        let [x, y, z] = [cell[0] + dx, cell[1] + dy, cell[2] + dz].map(|v| v as i64 as u32);
        let mut v =
            x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ z.wrapping_mul(83_492_791);
        v ^= v >> 13;
        v = v.wrapping_mul(0x5bd1_e995);
        f64::from((v ^ (v >> 15)) & 0xffff) / 32767.5 - 1.0
    };
    let [tx, ty, tz] = [0, 1, 2].map(|i| {
        let t = p[i] - cell[i];
        t * t * (3.0 - 2.0 * t)
    });
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x00 = lerp(corner(0.0, 0.0, 0.0), corner(1.0, 0.0, 0.0), tx);
    let x10 = lerp(corner(0.0, 1.0, 0.0), corner(1.0, 1.0, 0.0), tx);
    let x01 = lerp(corner(0.0, 0.0, 1.0), corner(1.0, 0.0, 1.0), tx);
    let x11 = lerp(corner(0.0, 1.0, 1.0), corner(1.0, 1.0, 1.0), tx);
    lerp(lerp(x00, x10, ty), lerp(x01, x11, ty), tz)
}

/// Hills of 6 sizes, from -1 to 1. The largest hills are `1 / scale`
/// radians wide.
fn hills(d: V3, scale: f64) -> f64 {
    let octave = |i: i32| value_noise(d.map(|v| v * scale * f64::from(1 << i))) / f64::from(1 << i);
    (0..6).map(octave).sum::<f64>() / 1.97
}

/// The ground of face 0, in meters: land with hills to the west of a coast
/// near the meridian 0, and deep sea floor to the east.
fn ground_m(d: V3) -> f64 {
    let lon = d[1].atan2(d[0]).to_degrees();
    let coast = lon + 6.0 * hills(d, 3.0);
    let t = (0.5 - coast / 6.0).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let land = 900.0 + 1100.0 * hills(d, 10.0);
    let sea = -4000.0 + 600.0 * hills(d, 10.0);
    sea + (land - sea) * t
}

/// A harness on the hardware GPU with a height layer of `FACE` texels on a
/// face, with its rivers on, and the ground of `ground_m` on face 0. The
/// workers run on their threads, as in the app.
fn harness() -> Harness<'static, AppState> {
    harness_with(1.0, headless::hardware_setup())
}

/// `harness` with this number of pixels for each point, on this setup.
fn harness_with(
    pixel_ratio: f64,
    setup: eframe::egui_wgpu::WgpuSetup,
) -> Harness<'static, AppState> {
    harness_and_gpu(pixel_ratio, setup).0
}

/// `harness_with` with its renderer. The frames do not wait for the cache of
/// the band edges, as in the app. With `VALE_BAND_EDGES=texels`, no pass reads
/// the cache.
fn harness_and_gpu(
    pixel_ratio: f64,
    setup: eframe::egui_wgpu::WgpuSetup,
) -> (Harness<'static, AppState>, eframe::egui_wgpu::RenderState) {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let ids: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in ids {
        state.doc.set_visible(id, false);
    }
    state.globe.set_face_size(FACE);
    let id = state.add_height();
    state.set_raster_rivers(id, true);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    let start = Instant::now();
    let elevation = Elevation::default();
    for y in 0..FACE {
        for x in 0..FACE {
            let d = globe.map.texel_dir(0, x, y);
            globe.map.set(0, x, y, elevation.level(ground_m(d)));
        }
    }
    eprintln!("ground in {:.1} s", start.elapsed().as_secs_f64());
    let options = eframe::egui_wgpu::RendererOptions::PREDICTABLE;
    let gpu = egui_kittest::wgpu::create_render_state(setup, options);
    vale_app::trace::attach_gpu(&gpu);
    let mut h = headless::ui_harness_on(state, (1194.0, 834.0), pixel_ratio, gpu.clone());
    // The app in a window runs its workers on their threads.
    h.state_mut().globe.set_rivers_sync(false);
    h.set_render_every_step(true);
    h.run_steps(3);
    let options = CacheOptions {
        live: true,
        off: std::env::var("VALE_BAND_EDGES").is_ok_and(|v| v == "texels"),
        ..CacheOptions::default()
    };
    set_cache_options(&gpu, options);
    (h, gpu)
}

/// The frame times of a phase, in milliseconds, and its length.
#[derive(Default)]
struct Phase {
    frames: Vec<f64>,
    total: f64,
    timed_out: bool,
}

impl Phase {
    fn worst(&self) -> f64 {
        self.frames.iter().copied().fold(0.0, f64::max)
    }

    fn median(&self) -> f64 {
        let mut f = self.frames.clone();
        f.sort_by(f64::total_cmp);
        f.get(f.len() / 2).copied().unwrap_or(0.0)
    }

    fn slow(&self) -> usize {
        self.frames.iter().filter(|&&f| f > 33.0).count()
    }

    fn text(&self) -> String {
        format!(
            "{:.2} s{} (frames {}, median {:.0} ms, worst {:.0} ms, {} over 33 ms)",
            self.total / 1000.0,
            if self.timed_out { " TIMED OUT" } else { "" },
            self.frames.len(),
            self.median(),
            self.worst(),
            self.slow()
        )
    }
}

/// Runs 3 frames, so the work of the last change can start, and then frames
/// until `done` is true, or for `LIMIT`.
fn run_until(h: &mut Harness<'static, AppState>, done: impl Fn(&AppState) -> bool) -> Phase {
    let start = Instant::now();
    let mut phase = Phase::default();
    while phase.frames.len() < 3 || !done(h.state()) {
        if start.elapsed() > LIMIT {
            phase.timed_out = true;
            break;
        }
        let at = Instant::now();
        h.step();
        phase.frames.push(at.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(1));
    }
    phase.total = start.elapsed().as_secs_f64() * 1000.0;
    phase
}

/// The place at `t` from 0 to 1 of a stroke along the equator, `degrees`
/// long, with its middle on the meridian 0.
fn equator(t: f64, degrees: f64) -> V3 {
    lonlat_to_dir(degrees * (t - 0.5), 0.0)
}

/// The place at `t` from 0 to 1 of a scribble of 12 rows. A row is 6 brush
/// radii long, and the rows are 0.35 radii apart.
fn scribble(t: f64, radius: f64) -> V3 {
    let rows = 12.0;
    let along = (t * rows).min(rows - 1e-9);
    let (row, part) = (along.floor(), along.fract());
    let part = if row % 2.0 == 0.0 { part } else { 1.0 - part };
    let (x, y) = (
        6.0 * (part - 0.5),
        0.35 * (row + along.fract() - 0.5 * rows),
    );
    lonlat_to_dir((x * radius).to_degrees(), (y * radius).to_degrees())
}

/// Paints a stroke of `seconds` through `place`, a function of the part of
/// the stroke, with a pen that gives a sample each 1/120 s.
fn paint(
    h: &mut Harness<'static, AppState>,
    radius: f64,
    seconds: f64,
    place: impl Fn(f64) -> V3,
) -> Phase {
    let rate = 120.0;
    let count = (seconds * rate) as usize;
    let place = |i: usize| place(i as f64 / (count - 1) as f64);
    let mut phase = Phase::default();
    h.state_mut().globe.pen_down();
    let start = Instant::now();
    let mut sent = 0;
    while sent < count {
        let due = ((start.elapsed().as_secs_f64() * rate) as usize + 1).min(count);
        // The frame of the app takes the pen samples too.
        let at = Instant::now();
        for i in sent..due {
            let sample = Sample {
                dir: Some(place(i)),
                flow: 0.5,
                radius,
            };
            h.state_mut().globe.pen_sample(sample, Instant::now());
        }
        sent = due;
        h.step();
        phase.frames.push(at.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(1));
    }
    h.state_mut().globe.pen_up();
    phase.total = start.elapsed().as_secs_f64() * 1000.0;
    phase
}

/// Prints the times of a stroke of each brush mode at its largest radius:
/// the frames while the pen paints, the work after pen up, Apply for a held
/// stroke, and the undo. `VALE_MODES` limits the modes to a list of names,
/// for example `Raise,Island`.
#[test]
#[ignore = "manual"]
fn manual_times_of_each_mode_at_its_largest_radius() {
    use Mode::*;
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
        Folds,
        Mountains,
        Island,
        Compress,
        Tilt,
        Land,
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
    let only = std::env::var("VALE_MODES").ok();
    let mut h = harness();
    let rivers = run_until(&mut h, |s| !s.globe.rivers_pending());
    eprintln!("first rivers {}", rivers.text());
    for mode in modes {
        let name = format!("{mode:?}");
        if only
            .as_ref()
            .is_some_and(|o| !o.split(',').any(|m| m == name))
        {
            continue;
        }
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(2);
        run_until(&mut h, |s| !s.globe.rivers_pending());
        let radius = max_radius(mode, h.state().globe.world_km);
        let edits = h.state().globe.edits();
        let painting = paint(&mut h, radius, 2.0, |t| equator(t, 20.0));
        let finish = run_until(&mut h, |s| {
            !s.globe.busy() || (s.globe.holding().is_some() && s.globe.held_idle())
        });
        let held = h.state().globe.holding().is_some();
        let apply = held.then(|| {
            h.state_mut().globe.apply_held();
            run_until(&mut h, |s| !s.globe.busy())
        });
        let changed = h.state().globe.edits() != edits;
        let rivers = run_until(&mut h, |s| !s.globe.rivers_pending());
        let at = Instant::now();
        let undone = changed && h.state_mut().globe.undo();
        let undo_call = at.elapsed().as_secs_f64() * 1000.0;
        let undo = run_until(&mut h, |s| !s.globe.busy());
        run_until(&mut h, |s| !s.globe.rivers_pending());
        let km = radius * h.state().globe.world_km;
        eprintln!(
            "MODE {name} radius {radius:.3} rad ({km:.0} km), changed {changed}\n  \
             paint {}\n  after pen up {}\n  apply {}\n  rivers {}\n  undo call {undo_call:.0} ms, \
             undone {undone}, then {}",
            painting.text(),
            finish.text(),
            apply.map_or("none".to_string(), |a| a.text()),
            rivers.text(),
            undo.text(),
        );
    }
}

/// Prints the times of an Island chain stroke at its largest radius, 3
/// times as long as the stroke of the test above, at the same speed. It
/// paints the stroke 3 times.
#[test]
#[ignore = "manual"]
fn manual_times_of_a_long_island_chain() {
    let mut h = harness();
    run_until(&mut h, |s| !s.globe.rivers_pending());
    h.state_mut().globe.brush.mode = Mode::IslandChain;
    h.run_steps(2);
    let radius = max_radius(Mode::IslandChain, h.state().globe.world_km);
    for _ in 0..3 {
        let painting = paint(&mut h, radius, 6.0, |t| equator(t, 60.0));
        let finish = run_until(&mut h, |s| !s.globe.busy());
        eprintln!(
            "LONG IslandChain\n  paint {}\n  after pen up {}",
            painting.text(),
            finish.text()
        );
        h.state_mut().globe.undo();
        run_until(&mut h, |s| !s.globe.busy() && !s.globe.rivers_pending());
    }
}

/// Prints the times of a short stroke and of a scribble of 12 seconds of the
/// Plateau mode at 750 km and at 250 km.
#[test]
#[ignore = "manual"]
fn manual_times_of_plateau_strokes() {
    let mut h = harness();
    run_until(&mut h, |s| !s.globe.rivers_pending());
    h.state_mut().globe.brush.mode = Mode::Plateau;
    h.run_steps(2);
    for km in [750.0, 250.0] {
        let radius = km / h.state().globe.world_km;
        for (name, seconds) in [("short stroke", 2.0), ("scribble", 12.0)] {
            let painting = if name == "scribble" {
                paint(&mut h, radius, seconds, |t| scribble(t, radius))
            } else {
                paint(&mut h, radius, seconds, |t| equator(t, 20.0))
            };
            let finish = run_until(&mut h, |s| !s.globe.busy());
            eprintln!(
                "PLATEAU {km:.0} km, {name}\n  paint {}\n  after pen up {}",
                painting.text(),
                finish.text()
            );
            assert!(h.state_mut().globe.undo());
            run_until(&mut h, |s| !s.globe.busy() && !s.globe.rivers_pending());
        }
    }
}

/// Prints the times of a short stroke and of a scribble of 12 seconds of the
/// Abyssal hills mode at 500 km and at 150 km.
#[test]
#[ignore = "manual"]
fn manual_times_of_abyssal_strokes() {
    let mut h = harness();
    run_until(&mut h, |s| !s.globe.rivers_pending());
    h.state_mut().globe.brush.mode = Mode::AbyssalHills;
    h.run_steps(2);
    for km in [500.0, 150.0] {
        let radius = km / h.state().globe.world_km;
        for (name, seconds) in [("short stroke", 2.0), ("scribble", 12.0)] {
            let painting = if name == "scribble" {
                paint(&mut h, radius, seconds, |t| scribble(t, radius))
            } else {
                paint(&mut h, radius, seconds, |t| equator(t, 20.0))
            };
            let finish = run_until(&mut h, |s| !s.globe.busy());
            eprintln!(
                "ABYSSAL {km:.0} km, {name}\n  paint {}\n  after pen up {}",
                painting.text(),
                finish.text()
            );
            assert!(h.state_mut().globe.undo());
            run_until(&mut h, |s| !s.globe.busy() && !s.globe.rivers_pending());
        }
    }
}

/// Paints a Raise stroke of two seconds along the coast at a zoom, and takes
/// it back. Adds the times of its frames to `times`.
fn stroke_in_bands(h: &mut Harness<'static, AppState>, zoom: f64, times: &mut Times) {
    let globe = &mut h.state_mut().globe;
    globe.view.zoom = zoom;
    globe.flat.zoom = zoom;
    h.run_steps(5);
    let dir = tempfile::tempdir().unwrap();
    let path = vale_app::trace::start(dir.path()).unwrap();
    paint(h, 0.12 / zoom, 2.0, |t| {
        lonlat_to_dir(0.0, 40.0 / zoom * (t - 0.5))
    });
    vale_app::trace::stop();
    add_trace_times(&path, times);
    run_until(h, |s| !s.globe.busy());
    h.state_mut().globe.undo();
    run_until(h, |s| !s.globe.busy());
}

/// Prints the GPU and CPU times of the frames of a stroke in the Bands
/// display, at the pixels of an iPad: on the globe and in the flat view, with
/// and without the hillshade and the band lines.
#[test]
#[ignore = "manual"]
fn manual_gpu_times_of_a_stroke_in_bands() {
    let mut h = harness_with(2.0, timed_setup());
    vale_app::trace::install();
    let id = h.state().globe.raster().unwrap();
    h.state_mut().set_raster_rivers(id, false);
    h.state_mut()
        .set_raster_display(id, vale_store::RasterDisplay::Bands);
    let globe = &mut h.state_mut().globe;
    globe.brush.mode = Mode::Raise;
    let bands = &mut globe.map.bands;
    for stop in 1..bands.stops().len() - 1 {
        let line = StopLine {
            on: true,
            ..StopLine::default()
        };
        assert!(bands.set_line(stop, line));
    }
    for (view, name) in [(WorldView::Globe, "globe"), (WorldView::Flat, "flat")] {
        h.state_mut().globe.world_view = view;
        for (shade, lines) in [(false, false), (false, true), (true, false), (true, true)] {
            h.state_mut().set_raster_hillshade(id, shade);
            h.state_mut().set_raster_lines(id, lines);
            for zoom in [16.0, 48.0, 150.0] {
                let mut times = Times::new();
                stroke_in_bands(&mut h, zoom, &mut times);
                eprintln!(
                    "{name}, hillshade {shade}, lines {lines}, zoom {zoom}, median/95% in ms: {}",
                    summary(times)
                );
            }
        }
    }
}

/// Gives the layer 30 stops, 100 m apart, and sea level, in the Bands display.
fn thirty_bands(h: &mut Harness<'static, AppState>) {
    let id = h.state().globe.raster().unwrap();
    h.state_mut().set_raster_rivers(id, false);
    h.state_mut()
        .set_raster_display(id, vale_store::RasterDisplay::Bands);
    let bands = &mut h.state_mut().globe.map.bands;
    let (min, max) = (bands.min(), bands.max());
    let inner = (0..30).map(|i| 100.0 * f64::from(i));
    let values = std::iter::once(min).chain(inner).chain([max]);
    let stops: Vec<Stop> = values
        .map(|value| Stop {
            value,
            line: StopLine::default(),
        })
        .collect();
    let colors: Vec<[u8; 3]> = (0..31).map(|i| [8 * i, 140, 190]).collect();
    *bands = vale_terrain::Bands::from_range_parts(min, max, true, &stops, &colors).unwrap();
}

/// Adds a random height of up to 60 m to each texel near the equator of face
/// 0, so that most cells cross a stop.
fn roughen(h: &mut Harness<'static, AppState>) {
    let map = &mut h.state_mut().globe.map;
    let elevation = Elevation::default();
    let mut random = 1_u64;
    for y in FACE / 2 - 800..FACE / 2 + 800 {
        for x in 0..FACE {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let more = (random >> 40) as f64 / f64::from(1 << 24) * 60.0;
            let d = map.texel_dir(0, x, y);
            map.set(0, x, y, elevation.level(ground_m(d) + more));
        }
    }
    h.run_steps(40);
}

/// Prints the GPU and CPU times of the frames of a pan with 30 stops, on
/// smooth and on rough ground, at the pixels of an iPad and at one screen for
/// each second: the median, the 95th percentile, and the longest.
#[test]
#[ignore = "manual"]
fn manual_gpu_times_of_a_pan_in_bands() {
    let (mut h, gpu) = harness_and_gpu(2.0, timed_setup());
    vale_app::trace::install();
    thirty_bands(&mut h);
    let id = h.state().globe.raster().unwrap();
    for rough in [false, true] {
        if rough {
            roughen(&mut h);
        }
        for (view, name) in [(WorldView::Globe, "globe"), (WorldView::Flat, "flat")] {
            h.state_mut().globe.world_view = view;
            for (shade, zoom) in [(false, 16.0), (true, 16.0), (false, 24.0), (false, 48.0)] {
                h.state_mut().set_raster_hillshade(id, shade);
                let name = format!("{name}, rough {rough}, hillshade {shade}, zoom {zoom}");
                pan_in_bands(&mut h, &gpu, zoom, &name);
            }
        }
    }
}

/// Jumps to a zoom, and then pans at one screen for each second.
fn pan_in_bands(
    h: &mut Harness<'static, AppState>,
    gpu: &eframe::egui_wgpu::RenderState,
    zoom: f64,
    name: &str,
) {
    let trace = |h: &mut Harness<'static, AppState>, run: &mut dyn FnMut(&mut _)| {
        let dir = tempfile::tempdir().unwrap();
        let path = vale_app::trace::start(dir.path()).unwrap();
        run(h);
        vale_app::trace::stop();
        let mut times = Times::new();
        add_trace_times(&path, &mut times);
        worst(times)
    };
    let look = |h: &mut Harness<'static, AppState>, lon: f64| {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, 0.0);
        globe.view.zoom = zoom;
        globe.flat.zoom = zoom;
        globe.flat.look_at(lon, 0.0);
    };
    let mut frames = 0;
    let before = cache_stats(gpu);
    let times = trace(h, &mut |h| {
        look(h, 0.0);
        h.step();
        frames = 1;
        while cache_stats(gpu).missing > 0 && frames < 100 {
            h.step();
            frames += 1;
        }
        h.run_steps(2);
    });
    let stats = cache_stats(gpu);
    eprintln!(
        "jump, {name}: {frames} frames, {} tiles, {} passes from the texels, {times}",
        stats.wanted,
        stats.exact - before.exact,
    );
    let globe = &h.state().globe;
    let at = |lon| globe.project(lonlat_to_dir(lon, 0.0)).unwrap().x;
    // The pan crosses the coast and the land to the west of it.
    let step = f64::from(globe.rect.width() / 60.0 / (at(0.01) - at(0.0))) * 0.01;
    let mut late = 0;
    let times = trace(h, &mut |h| {
        for i in 1..=120 {
            look(h, -step * f64::from(i));
            h.step();
            late += u32::from(cache_stats(gpu).missing > 0);
        }
    });
    let end = cache_stats(gpu);
    eprintln!(
        "pan, {name}: {late} frames with a missing tile, {} tiles made, {} passes from the \
         texels, {} of {} chunks free, {} cells cut, {} blocks failed, {times}",
        end.made_tiles - stats.made_tiles,
        end.exact - stats.exact,
        end.free_chunks,
        end.chunks,
        end.cut,
        end.failed,
    );
}

/// Prints the GPU memory of the rock overlay, and the times of the frames of a
/// pan and of a stroke with the overlay off and on, at the pixels of an iPad.
/// The land near the equator of face 0 has rock layers.
#[test]
#[ignore = "manual"]
fn manual_times_of_the_rock_overlay() {
    let (mut h, gpu) = harness_and_gpu(2.0, timed_setup());
    vale_app::trace::install();
    let id = h.state().globe.raster().unwrap();
    h.state_mut().set_raster_rivers(id, false);
    run_until(&mut h, |s| !s.globe.busy());
    let state = h.state_mut();
    assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
    // The rock is new where the stroke lifts the sea floor.
    let map = &mut state.globe.map;
    let elevation = Elevation::default();
    let texels = (3072..5120).flat_map(|y| (0..FACE).map(move |x| (y, x)));
    let land: Vec<(i64, i64, u16)> = texels
        .map(|(y, x)| (y, x, map.get(0, x as i64, y as i64)))
        .filter(|&(.., level)| elevation.meters(level) > 0.0)
        .map(|(y, x, level)| (y as i64, x as i64, level))
        .collect();
    for &(y, x, _) in &land {
        map.set(0, x as usize, y as usize, elevation.level(-100.0));
    }
    map.begin_stroke_with(RockRule::New, 1, 0.003);
    for &(y, x, level) in &land {
        map.set(0, x as usize, y as usize, level);
    }
    assert!(map.end_stroke());
    state.globe.brush.mode = Mode::Erode;
    h.run_steps(40);
    for on in [false, true] {
        h.state_mut().globe.preview.rock = on;
        run_until(&mut h, |s| !s.pipeline.vtiles().loading());
        let bytes = vale_globe::gpu::tile_bytes(&gpu);
        eprintln!("overlay {on}: {:.1} MB on the GPU", bytes as f64 / 1e6);
        for zoom in [1.0, 4.0, 16.0, 48.0] {
            pan_in_bands(&mut h, &gpu, zoom, &format!("overlay {on}, zoom {zoom}"));
        }
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(-10.0, 0.0);
        globe.view.zoom = 8.0;
        let place = |t: f64| lonlat_to_dir(-14.0 + 8.0 * t, 0.0);
        let pen = paint(&mut h, 0.02, 3.0, place);
        let end = run_until(&mut h, |s| {
            !s.globe.busy() && !s.pipeline.vtiles().loading()
        });
        eprintln!("overlay {on}: stroke {}", pen.text());
        eprintln!("overlay {on}: after the stroke {}", end.text());
        h.state_mut().globe.undo();
        run_until(&mut h, |s| !s.globe.busy());
    }
}

/// Prints the times of a stroke of 6 seconds around half of the globe, with the
/// whole globe on the screen, for Raise and for the Land mode.
#[test]
#[ignore = "manual"]
fn manual_times_of_land_on_the_whole_globe() {
    let mut h = harness_with(2.0, timed_setup());
    vale_app::trace::install();
    run_until(&mut h, |s| !s.globe.rivers_pending());
    let km = h.state().globe.world_km;
    for (mode, roughness) in [(Mode::Raise, 0.0), (Mode::Land, 0.0), (Mode::Land, 0.5)] {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(2);
        h.state_mut().globe.brush.land_roughness = roughness;
        for radius_km in [300.0, 800.0, 1900.0] {
            let dir = tempfile::tempdir().unwrap();
            let path = vale_app::trace::start(dir.path()).unwrap();
            let painting = paint(&mut h, radius_km / km, 6.0, |t| {
                lonlat_to_dir(160.0 * (t - 0.5), 25.0 * (9.0 * t).sin())
            });
            let finish = run_until(&mut h, |s| !s.globe.busy());
            vale_app::trace::stop();
            let mut times = Times::new();
            add_trace_times(&path, &mut times);
            eprintln!(
                "WHOLE {mode:?} roughness {roughness}, {radius_km} km\n  paint {}\n  after pen up {}\n  {}",
                painting.text(),
                finish.text(),
                worst(times)
            );
            h.state_mut().globe.undo();
            run_until(&mut h, |s| !s.globe.busy() && !s.globe.rivers_pending());
        }
    }
}
