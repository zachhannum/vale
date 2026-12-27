//! The times of each brush mode at its largest radius on a height layer of
//! 8,192 texels on a face.

use std::time::{Duration, Instant};

use egui_kittest::Harness;
use vale_app::document::Document;
use vale_app::globe::Tool;
use vale_app::globe::brush::{Sample, max_radius};
use vale_app::globe::math::{V3, lonlat_to_dir};
use vale_app::globe::view::GlobeView;
use vale_app::headless;
use vale_app::ui::AppState;
use vale_terrain::{Elevation, Heightmap, Mode, ROCK_STACK_CELL, ROCK_STACK_HARDNESS};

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
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, headless::hardware_setup());
    // The app in a window runs its workers on their threads.
    h.state_mut().globe.set_rivers_sync(false);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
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

/// Paints ranges that cross with the rock stacks on, erodes them, and saves a
/// sheet of the relief and the rock colors before and after Erode. Prints the
/// times. `VALE_ROCK_SHEET` is the path of the sheet.
#[test]
#[ignore = "manual"]
fn manual_rock_stack_sheet() {
    use vale_app::settings::Feature;
    const PANEL: (u32, u32) = (790, 560);
    let mut h = harness();
    // The land of the sheet comes from strokes too, as in a new world.
    let globe = &mut h.state_mut().globe;
    let map = Heightmap::new(FACE, Elevation::default().level(-300.0));
    globe.set_map(map);
    let id = h.state().selected_raster().unwrap();
    h.state_mut().set_raster_hillshade(id, true);
    h.state_mut().set_raster_rivers(id, false);
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, true).unwrap();
    let (lon, lat) = (-12.0, 4.0);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    let km_wide = 850.0;
    let km_each = globe.world_km / globe.radius();
    globe.view.zoom *= km_each * f64::from(PANEL.0) / km_wide;
    let world_km = globe.world_km;
    let ready = |s: &AppState| !s.globe.busy() && !s.globe.rivers_pending() && !s.globe.loading();
    run_until(&mut h, ready);
    let place = |x: f64, y: f64| {
        let deg = |km: f64| (km / world_km).to_degrees();
        lonlat_to_dir(lon + deg(x), lat + deg(y))
    };
    let mut panels = Vec::new();
    let mut shoot = |h: &mut Harness<'static, AppState>| {
        for colors in [false, true] {
            h.state_mut().rock_colors = colors;
            h.run_steps(3);
            let phase = run_until(h, ready);
            eprintln!("colors {colors}: {}", phase.text());
            h.run_steps(40);
            let image = h.render().unwrap();
            let c = h.state().globe.rect.center();
            let (x, y) = (c.x as u32 - PANEL.0 / 2, c.y as u32 - PANEL.1 / 2 + 45);
            let view = image::imageops::crop_imm(&image, x, y, PANEL.0, PANEL.1);
            panels.push(view.to_image());
        }
    };
    let strokes = [
        (Mode::Raise, 260.0, [-300.0, 10.0, 300.0, -10.0]),
        (Mode::Range, 60.0, [-330.0, -90.0, 250.0, 60.0]),
        (Mode::Uplift, 45.0, [-120.0, 190.0, 90.0, -180.0]),
        (Mode::Mountains, 60.0, [-60.0, 100.0, 330.0, 130.0]),
        (Mode::Uplift, 35.0, [-300.0, 20.0, 40.0, 130.0]),
        (Mode::Range, 50.0, [20.0, -150.0, 330.0, -40.0]),
        (Mode::Uplift, 50.0, [-200.0, -60.0, 220.0, 100.0]),
    ];
    for (mode, km, [x0, y0, x1, y1]) in strokes {
        h.state_mut().globe.brush.mode = mode;
        // Raise makes low land, and the other modes keep their own strength.
        if mode == Mode::Raise {
            h.state_mut().globe.brush.strength_m = 900.0;
        }
        h.run_steps(2);
        let edits = h.state().globe.edits();
        let bend = 25.0;
        let line = |t: f64| {
            let wave = bend * (t * 9.0).sin();
            place(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + wave)
        };
        paint(&mut h, km / world_km, 1.5, line);
        run_until(&mut h, |s| {
            !s.globe.busy() || (s.globe.holding().is_some() && s.globe.held_idle())
        });
        h.state_mut().globe.apply_held();
        let end = run_until(&mut h, |s| !s.globe.busy());
        eprintln!(
            "{mode:?} changed {}: {}",
            h.state().globe.edits() != edits,
            end.text()
        );
    }
    let map = &h.state().globe.map;
    eprintln!("{:?}", map.rock_stack_stats());
    for y in [-250.0, -100.0, 0.0, 100.0, 250.0] {
        let d = place(-100.0, y);
        let meters = map.elevation().meters(map.sample(d));
        eprintln!("{y}: {meters:.0} m, rock {:?}", map.rock_stack_type_at(d));
    }
    shoot(&mut h);
    let erode = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        brush.mode = Mode::Erode;
        h.run_steps(2);
        for pass in 0..3 {
            let radius = 130.0 / world_km;
            let draw = paint(h, radius, 5.0, |t| {
                let row = (t * 4.0).min(3.999);
                let side = if row as i32 % 2 == 0 {
                    row.fract()
                } else {
                    1.0 - row.fract()
                };
                place(-340.0 + 680.0 * side, 170.0 - 115.0 * row.floor())
            });
            let end = run_until(h, |s| !s.globe.busy());
            let stack = h.state().globe.map.has_rock_stack();
            eprintln!(
                "Erode {pass} stack {stack}: {} then {}",
                draw.text(),
                end.text()
            );
        }
    };
    erode(&mut h);
    shoot(&mut h);
    eprintln!("{:?}", h.state().globe.map.rock_stack_stats());
    for _ in 0..3 {
        assert!(h.state_mut().globe.undo());
        run_until(&mut h, |s| !s.globe.busy());
    }
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, false).unwrap();
    h.run_steps(3);
    erode(&mut h);
    let mut sheet = image::RgbaImage::new(PANEL.0 * 2 + 10, PANEL.1 * 2 + 10);
    for (i, panel) in panels.iter().enumerate() {
        let (x, y) = (i as u32 % 2, i as u32 / 2);
        let at = (x * (PANEL.0 + 10), y * (PANEL.1 + 10));
        image::imageops::replace(&mut sheet, panel, at.0.into(), at.1.into());
    }
    let path = std::env::var("VALE_ROCK_SHEET").unwrap_or("../../target/rock-stack.png".into());
    sheet.save(path).unwrap();
}

/// The hardness that the erosion sees around a height, from its rate.
fn hardness_of(rate: f64) -> f64 {
    ROCK_STACK_HARDNESS[0] - rate.ln() / 14f64.ln()
}

/// The mean and the standard deviation.
fn spread(values: &[f64]) -> (f64, f64) {
    let n = values.len().max(1) as f64;
    let mean = values.iter().sum::<f64>() / n;
    let sum: f64 = values.iter().map(|v| (v - mean).powi(2)).sum();
    (mean, (sum / n).sqrt())
}

/// Paints one mountain from the sea with many strokes, erodes it with plain
/// rock, with new rock for each stroke, and with a least layer thickness, and
/// saves a picture of each. Prints the size of the stacks and the contrast of
/// the rock. `VALE_MODES` is one of Range, Uplift, and Mountains,
/// `VALE_STROKES` is a list of `count:height in meters`, `VALE_MIN_LAYER` is
/// the least thickness, and `VALE_ROCK_DIR` is the folder of the pictures.
/// With no `VALE_ROCK_DIR`, it only paints and prints the heights.
#[test]
#[ignore = "manual"]
fn manual_rock_of_many_strokes() {
    use vale_app::settings::Feature;
    const PANEL: (u32, u32) = (525, 270);
    const SEA_M: f64 = -50.0;
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let modes = [Mode::Range, Mode::Uplift, Mode::Mountains];
    let name = var("VALE_MODES", "Range");
    let mode = modes
        .into_iter()
        .find(|m| format!("{m:?}") == name)
        .unwrap();
    let least: f64 = var("VALE_MIN_LAYER", "150").parse().unwrap();
    let dir = std::env::var("VALE_ROCK_DIR").ok();
    let mut h = harness();
    h.state_mut().globe.set_rivers_sync(true);
    let id = h.state().selected_raster().unwrap();
    h.state_mut().set_raster_hillshade(id, true);
    h.state_mut().set_raster_rivers(id, false);
    let (lon, lat) = (-12.0, 4.0);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    let world_km = globe.world_km;
    globe.view.zoom *= world_km / globe.radius() * f64::from(PANEL.0) / 620.0;
    let radius = 80.0 / world_km;
    let place = |x: f64, y: f64| {
        let deg = |km: f64| (km / world_km).to_degrees();
        lonlat_to_dir(lon + deg(x), lat + deg(y))
    };
    // A fixed number of samples for each frame gives equal strokes.
    let stroke = |h: &mut Harness<'static, AppState>, radius: f64, place: &dyn Fn(f64) -> V3| {
        h.run_steps(2);
        h.state_mut().globe.pen_down();
        for i in 0..200 {
            let dir = Some(place(f64::from(i) / 199.0));
            let flow = 0.5;
            let sample = Sample { dir, flow, radius };
            h.state_mut().globe.pen_sample(sample, Instant::now());
            if i % 5 == 4 {
                h.step();
            }
        }
        h.state_mut().globe.pen_up();
        let held = |s: &AppState| s.globe.holding().is_some() && s.globe.held_idle();
        run_until(h, |s| !s.globe.busy() || held(s));
        h.state_mut().globe.apply_held();
        run_until(h, |s| !s.globe.busy());
    };
    let shoot = |h: &mut Harness<'static, AppState>, name: String| {
        run_until(h, |s| !s.globe.busy() && !s.globe.loading());
        h.run_steps(30);
        let image = h.render().unwrap();
        let c = h.state().globe.rect.center();
        let (x, y) = (c.x as u32 - PANEL.0 / 2, c.y as u32 - PANEL.1 / 2);
        let view = image::imageops::crop_imm(&image, x, y, PANEL.0, PANEL.1);
        let path = format!("{}/{name}.png", dir.as_deref().unwrap());
        view.to_image().save(path).unwrap();
    };
    // The ground of one texel of each cell of the painted tiles.
    let grounds = |map: &Heightmap, tiles: &[usize]| -> Vec<Vec<f64>> {
        let elevation = map.elevation();
        let side = map.tile_size() / ROCK_STACK_CELL;
        let cells = |&index: &usize| {
            let tile = map.tile(index);
            (0..side * side)
                .map(|i| {
                    let at = (i / side * map.tile_size() + i % side) * ROCK_STACK_CELL;
                    tile.map_or(SEA_M, |t| elevation.meters(t[at]))
                })
                .collect()
        };
        tiles.iter().map(cells).collect()
    };
    for part in var("VALE_STROKES", "5:1000").split(',') {
        let (count, height) = part.split_once(':').unwrap();
        let (count, height): (u64, f64) = (count.parse().unwrap(), height.parse().unwrap());
        let plain = || Heightmap::new(FACE, Elevation::default().level(SEA_M));
        h.state_mut().globe.set_map(plain());
        let brush = &mut h.state_mut().globe.brush;
        brush.mode = mode;
        // The mode brings its own strength in the next frame.
        h.run_steps(3);
        let brush = &mut h.state_mut().globe.brush;
        (brush.strength_m, brush.mountains_height_m) = (height, height);
        // The first two maps are for Erode. The others have other seeds.
        let mut copies: Vec<Heightmap> = (0..6)
            .map(|k| {
                let mut map = plain();
                map.set_rock_stack(Some(7 + k / 2));
                map.set_rock_stack_min_layer(if k % 2 == 1 { least } else { 0.0 });
                map
            })
            .collect();
        if dir.is_none() {
            copies.clear();
        }
        for k in 0..count {
            let off = |n: u64| 15.0 * value_noise([k as f64 + 0.5, n as f64 + 0.5, 0.5]);
            let bend = |t: f64| 20.0 * (t * 7.0).sin();
            stroke(&mut h, radius, &|t| {
                place(
                    -300.0 + 600.0 * t + off(1),
                    bend(t) + off(2) + off(3) * (t - 0.5),
                )
            });
            // The copies take the same heights and the same seed of the stroke.
            let live = &h.state().globe.map;
            let size = live.tile_size();
            for map in &mut copies {
                map.begin_stroke_as(mode, k + 1);
                for index in 0..6 * (FACE / live.tile_size()).pow(2) {
                    let Some(tile) = live.tile(index) else {
                        continue;
                    };
                    if map.tile(index) == Some(tile) {
                        continue;
                    }
                    let (face, rect) = live.tile_rect(index);
                    for (i, &level) in tile.iter().enumerate() {
                        map.set(face, rect.x0 + i % size, rect.y0 + i / size, level);
                    }
                }
                map.end_stroke();
            }
        }
        let live = &h.state().globe.map;
        let tiles: Vec<usize> = (0..6 * (FACE / live.tile_size()).pow(2))
            .filter(|&i| live.tile(i).is_some())
            .collect();
        let before = grounds(live, &tiles);
        let mut land: Vec<f64> = before
            .iter()
            .flatten()
            .copied()
            .filter(|&m| m > 0.0)
            .collect();
        land.sort_by(f64::total_cmp);
        let at = |p: f64| {
            land.get((land.len() as f64 * p) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        println!(
            "{name} {count} x {height} m: land cells {}, mean {:.0} m, median {:.0}, 95% {:.0}, top {:.0}",
            land.len(),
            spread(&land).0,
            at(0.5),
            at(0.95),
            at(0.9999)
        );
        if dir.is_none() {
            continue;
        }
        for (k, map) in copies.iter().enumerate() {
            let stats = map.rock_stack_stats().unwrap();
            let rate = map.rock_stack_rate().unwrap();
            let (mut in_depth, mut all, mut thick) = (Vec::new(), Vec::new(), Vec::new());
            for (cells, &index) in before.iter().zip(&tiles) {
                let (face, rect) = map.tile_rect(index);
                let side = map.tile_size() / ROCK_STACK_CELL;
                for (i, &m) in cells.iter().enumerate().step_by(5) {
                    if m < 600.0 {
                        continue;
                    }
                    let (x, y) = (i % side * ROCK_STACK_CELL, i / side * ROCK_STACK_CELL);
                    let d = map.texel_dir(face, rect.x0 + x, rect.y0 + y);
                    let down: Vec<f64> = (0..)
                        .map(|k| m - 60.0 * f64::from(k))
                        .take_while(|&z| z > 0.0)
                        .map(|z| hardness_of(rate(d, z)))
                        .collect();
                    in_depth.push(spread(&down).1);
                    thick.push(m);
                    all.extend(down);
                }
            }
            println!(
                "  seed {} least {:>3}: pieces {:.1}, full {:.0}%, {:.0} B a cell, layer {:.0} m, hardness mean {:.2}, spread in depth {:.3}, in all {:.3}",
                k / 2,
                if k % 2 == 1 { least } else { 0.0 },
                stats.mean_pieces,
                100.0 * stats.full as f64 / stats.painted as f64,
                stats.bytes as f64 / stats.painted as f64,
                spread(&land).0 / stats.mean_pieces,
                spread(&all).0,
                spread(&in_depth).0,
                spread(&all).1
            );
        }
        copies.truncate(2);
        let mut control: Vec<Vec<f64>> = Vec::new();
        let layered = copies.split_off(1).pop().unwrap();
        let each = copies.pop().unwrap();
        let runs = [
            ("plain", None),
            ("again", None),
            ("stroke", Some(each)),
            ("least", Some(layered)),
        ];
        for (run, map) in runs {
            let on = map.is_some();
            if let Some(map) = map {
                h.state_mut().globe.set_map(map);
            }
            // The switch and the maps have the same seed.
            h.state_mut().globe.world_seed = 7;
            let settings = &mut h.state_mut().settings;
            settings.set_feature(Feature::RockStack, on).unwrap();
            h.state_mut().globe.brush.mode = Mode::Erode;
            h.run_steps(3);
            h.state_mut().globe.brush.strength_m = 7000.0;
            let steps = 3;
            for _ in 0..steps {
                stroke(&mut h, 130.0 / world_km, &|t| {
                    let row = (t * 3.0).min(2.999);
                    let part = row.fract();
                    let side = if row as i32 % 2 == 0 {
                        part
                    } else {
                        1.0 - part
                    };
                    place(-360.0 + 720.0 * side, 75.0 - 75.0 * row.floor())
                });
            }
            assert_eq!(h.state().globe.map.has_rock_stack(), on);
            shoot(&mut h, format!("{name}-{count}-{run}"));
            let map = &h.state().globe.map;
            let after = grounds(map, &tiles);
            let (mut cut, mut far) = (Vec::new(), Vec::new());
            for (t, cells) in before.iter().enumerate() {
                for (i, &m) in cells.iter().enumerate().filter(|c| *c.1 > 0.0) {
                    cut.push(m - after[t][i].max(0.0));
                    if !control.is_empty() {
                        far.push(after[t][i].max(0.0) - control[t][i].max(0.0));
                    }
                }
            }
            let (mean, sd) = spread(&far);
            print!(
                "  {run}: cut {:.0} m, from control: mean {mean:.1} m, spread {sd:.1} m",
                spread(&cut).0
            );
            if on {
                let side = map.tile_size() / ROCK_STACK_CELL;
                let (mut top, mut near) = (Vec::new(), Vec::new());
                for (t, &index) in tiles.iter().enumerate() {
                    let hard = map.rock_stack_hardness(index).unwrap();
                    for i in (0..side * side).filter(|i| after[t][*i] > 0.0) {
                        top.push(f64::from(hard[i]));
                        if i % side + 1 < side && after[t][i + 1] > 0.0 {
                            near.push(f64::from((hard[i] - hard[i + 1]).abs()));
                        }
                    }
                }
                print!(
                    ", surface hardness {:.2} spread {:.3}, step to the next cell {:.3}",
                    spread(&top).0,
                    spread(&top).1,
                    spread(&near).0
                );
            }
            println!();
            if control.is_empty() {
                control = after;
            }
            if !on {
                for _ in 0..steps {
                    assert!(h.state_mut().globe.undo());
                    run_until(&mut h, |s| !s.globe.busy());
                }
            }
        }
        let settings = &mut h.state_mut().settings;
        settings.set_feature(Feature::RockStack, false).unwrap();
        h.state_mut().globe.world_seed = 0;
        h.run_steps(3);
    }
}

/// Saves a sheet of a folds stroke across an older range on land from the
/// strokes of the app: the ground and the rock colors, after the folds and after
/// Erode. `VALE_FOLDS_LON` is the longitude of the middle, and 45 is on the edge
/// of a cube face. `VALE_ROCK_SHEET` is the path.
#[test]
#[ignore = "manual"]
fn manual_folds_sheet() {
    use vale_app::settings::Feature;
    const PANEL: (u32, u32) = (790, 560);
    let lon: f64 = std::env::var("VALE_FOLDS_LON").map_or(-12.0, |v| v.parse().unwrap());
    let path = std::env::var("VALE_ROCK_SHEET").unwrap_or("../../target/folds.png".into());
    let lat = 4.0;
    let mut h = harness();
    let globe = &mut h.state_mut().globe;
    globe.set_map(Heightmap::new(FACE, Elevation::default().level(-300.0)));
    let id = h.state().selected_raster().unwrap();
    h.state_mut().set_raster_hillshade(id, true);
    h.state_mut().set_raster_rivers(id, false);
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, true).unwrap();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    let km_each = globe.world_km / globe.radius();
    globe.view.zoom *= km_each * f64::from(PANEL.0) / 1050.0;
    let world_km = globe.world_km;
    let ready = |s: &AppState| !s.globe.busy() && !s.globe.rivers_pending() && !s.globe.loading();
    run_until(&mut h, ready);
    let place = |x: f64, y: f64| {
        let deg = |km: f64| (km / world_km).to_degrees();
        lonlat_to_dir(lon + deg(x), lat + deg(y))
    };
    let mut panels = Vec::new();
    let mut shoot = |h: &mut Harness<'static, AppState>| {
        for colors in [false, true] {
            h.state_mut().rock_colors = colors;
            h.run_steps(3);
            run_until(h, ready);
            h.run_steps(40);
            let image = h.render().unwrap();
            let c = h.state().globe.rect.center();
            let (x, y) = (c.x as u32 - PANEL.0 / 2, c.y as u32 - PANEL.1 / 2 + 45);
            let view = image::imageops::crop_imm(&image, x, y, PANEL.0, PANEL.1);
            panels.push(view.to_image());
        }
        h.state_mut().rock_colors = false;
        h.run_steps(3);
    };
    let strokes = [
        (Mode::Raise, 330.0, [-300.0, 10.0, 300.0, -10.0]),
        (Mode::Range, 50.0, [-160.0, 230.0, 60.0, -230.0]),
        (Mode::Folds, 90.0, [-360.0, -40.0, 360.0, -20.0]),
    ];
    for (mode, km, [x0, y0, x1, y1]) in strokes {
        if mode == Mode::Folds {
            shoot(&mut h);
        }
        h.state_mut().globe.brush.mode = mode;
        if mode == Mode::Raise {
            h.state_mut().globe.brush.strength_m = 900.0;
        }
        h.run_steps(2);
        let edits = h.state().globe.edits();
        let line = |t: f64| {
            let bend = 80.0 * (t * std::f64::consts::PI).sin();
            place(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + bend)
        };
        let draw = paint(&mut h, km / world_km, 4.0, line);
        let end = run_until(&mut h, |s| !s.globe.busy());
        assert!(h.state().globe.edits() != edits);
        eprintln!("{mode:?}: draw {}, end {}", draw.text(), end.text());
    }
    eprintln!("{:?}", h.state().globe.map.rock_stack_stats());
    shoot(&mut h);
    h.state_mut().globe.brush.mode = Mode::Erode;
    h.run_steps(2);
    // At the default strength the change is hard to see in the picture.
    h.state_mut().globe.brush.strength_m = 7000.0;
    for _ in 0..3 {
        let draw = paint(&mut h, 130.0 / world_km, 5.0, |t| {
            let row = (t * 4.0).min(3.999);
            let along = row.fract();
            let side = if row as i32 % 2 == 0 {
                along
            } else {
                1.0 - along
            };
            place(-420.0 + 840.0 * side, 190.0 - 115.0 * row.floor())
        });
        let end = run_until(&mut h, |s| !s.globe.busy());
        eprintln!("Erode: draw {}, end {}", draw.text(), end.text());
    }
    shoot(&mut h);
    for (part, name) in [(&panels[..2], "before"), (&panels[2..], "sheet")] {
        let rows = part.len() as u32 / 2;
        let mut sheet = image::RgbaImage::new(PANEL.0 * 2 + 10, (PANEL.1 + 10) * rows - 10);
        for (i, panel) in part.iter().enumerate() {
            let (x, y) = (i as u32 % 2, i as u32 / 2);
            let at = (x * (PANEL.0 + 10), y * (PANEL.1 + 10));
            image::imageops::replace(&mut sheet, panel, at.0.into(), at.1.into());
        }
        let path = if name == "sheet" {
            path.clone()
        } else {
            path.replace(".png", "-before.png")
        };
        sheet.save(path).unwrap();
    }
}
