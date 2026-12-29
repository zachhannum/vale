//! The globe workspace: the navigation, the brush, and the drawing of the
//! globe. Each part of the workspace has its own file in `tests/globe`.

mod common;

mod images;
mod lines;
mod masked;
mod screenshot;

use clap::Parser;
use eframe::egui::{self, Pos2, Vec2};
use eframe::egui_wgpu;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use lines::{CRATER_RADIUS, set_crater};
use lines::{
    LINE_WEIGHT, LineColumn, MEASURE_COLORS, canvas_image, even_slope, flat_land, flat_sea,
    grey_bands, hide_rivers, measure_line, measure_stops, set_coast_line, set_heights,
    set_top_line, show_as, two_bands,
};
use masked::{assert_masked, masked_square, painted};
use vale_app::cli::{Args, apply_globe, apply_globe_view};
use vale_app::document::Document;
use vale_app::globe::brush::{AreaPaint, slerp};
use vale_app::globe::math::{V3, add, angle, cross, lonlat_to_dir, normalize, scale as scale_v};
use vale_app::globe::snap::Run;
use vale_app::globe::view::GlobeView;
use vale_app::globe::{FACE_SIZE, Tool};
use vale_app::globe::{compile, edges, gpu};
use vale_app::headless;
use vale_app::pen::{PenEvent, PenPhase, PenQueue};
use vale_app::session::Session;
use vale_app::ui::gradient::{DESKTOP, GRADIENT, band_row, stop_x};
use vale_app::ui::{AppState, LayerRef, RasterSpec, Workspace, draw};
use vale_import::geojson;
use vale_store::{RasterDisplay, RasterId};
use vale_style::{Color, Stroke, StrokeKind};
use vale_terrain::{
    Bands, ChannelCut, ChannelMap, CoarseHeights, Elevation, FarSide, FlowMap, Limits, Mode, Rain,
    StopLine, TrenchMargin, TrenchSide, WindowHeights, channel_map, window_channels,
};

mod globe {
    mod areas;
    mod band_edges;
    mod brush;
    mod compiles;
    mod display;
    mod erode;
    mod hillshade;
    mod land_modes;
    mod layers;
    mod masks;
    mod navigation;
    mod render;
    mod rivers;
    mod rock;
    mod sea_floor;
    mod stop_lines;
}

/// The sample world with its vector layers hidden, so that each place of the
/// globe shows the heightmap.
fn state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let ids: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in ids {
        state.doc.set_visible(id, false);
    }
    state
}

/// A harness of a world with a height layer that the brush paints.
fn harness() -> Harness<'static, AppState> {
    harness_with_step(1.0 / 4.0)
}

/// A harness with steps of `dt` seconds. A double tap needs short steps.
fn harness_with_step(dt: f32) -> Harness<'static, AppState> {
    let mut state = state();
    add_height(&mut state);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(dt)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

/// The place on the globe under a screen position.
fn place(h: &Harness<'static, AppState>, pos: Pos2) -> V3 {
    let globe = &h.state().globe;
    globe.view.unproject(globe.rect, pos).unwrap()
}

/// The distance on screen from a place on the globe to a screen position.
fn off(h: &Harness<'static, AppState>, place: V3, pos: Pos2) -> f32 {
    let globe = &h.state().globe;
    (globe.view.project(globe.rect, place).unwrap() - pos).length()
}

fn button(h: &mut Harness<'static, AppState>, button: egui::PointerButton, pos: Pos2, down: bool) {
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::PointerButton {
        pos,
        button,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    });
}

fn touch(h: &mut Harness<'static, AppState>, id: u64, phase: egui::TouchPhase, pos: Pos2) {
    touch_with_force(h, id, phase, pos, None);
}

fn touch_with_force(
    h: &mut Harness<'static, AppState>,
    id: u64,
    phase: egui::TouchPhase,
    pos: Pos2,
    force: Option<f32>,
) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force,
    });
}

/// The first finger is also the pointer, as in the window on iPad.
fn first_finger(h: &mut Harness<'static, AppState>, phase: egui::TouchPhase, pos: Pos2) {
    first_touch(h, phase, pos, None);
}

/// The first touch is also the pointer. A touch with a force is a pen.
fn first_touch(
    h: &mut Harness<'static, AppState>,
    phase: egui::TouchPhase,
    pos: Pos2,
    force: Option<f32>,
) {
    touch_with_force(h, 1, phase, pos, force);
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

const A: Pos2 = Pos2::new(600.0, 350.0);

const B: Pos2 = Pos2::new(680.0, 420.0);

/// The face size of the brush tests.
const BRUSH_FACE_SIZE: usize = 256;

/// One test at a time makes a wgpu device. Software adapters fail when two
/// threads make devices at the same time.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A harness with the wgpu renderer and a height layer that the brush
/// paints. Each step renders, so each step runs the GPU work of the globe.
fn gpu_harness() -> Harness<'static, AppState> {
    gpu_harness_on(render_state())
}

fn render_state() -> egui_wgpu::RenderState {
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let options = egui_wgpu::RendererOptions::PREDICTABLE;
    let gpu = egui_kittest::wgpu::create_render_state(setup, options);
    let info = gpu.adapter.get_info();
    println!("adapter: {} ({:?})", info.name, info.backend);
    gpu
}

/// A harness as `gpu_harness` on this render state.
fn gpu_harness_on(render_state: egui_wgpu::RenderState) -> Harness<'static, AppState> {
    gpu_harness_at(render_state, 1.0)
}

/// A harness as `gpu_harness` with `pixels_per_point`.
fn gpu_harness_at(
    render_state: egui_wgpu::RenderState,
    pixels_per_point: f64,
) -> Harness<'static, AppState> {
    gpu_harness_of(render_state, pixels_per_point, BRUSH_FACE_SIZE)
}

/// A harness as `gpu_harness` with a height layer of `face_size` texels.
fn gpu_harness_of(
    render_state: egui_wgpu::RenderState,
    pixels_per_point: f64,
    face_size: usize,
) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    add_height(&mut state);
    let size = (640.0, 480.0);
    let mut h = headless::ui_harness_on(state, size, pixels_per_point, render_state);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

/// Runs frames until the stroke is in the CPU heightmap. A held stroke is
/// applied.
fn settle(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        let globe = &mut h.state_mut().globe;
        if globe.holding().is_some() {
            globe.apply_held();
        }
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the stroke did not end");
}

/// Runs frames until the canvas stops moving. The width of the brush panel
/// follows the controls of the mode, and the canvas follows the panel.
fn settle_canvas(h: &mut Harness<'static, AppState>) {
    let mut still = 0;
    for _ in 0..20 {
        let rect = h.state().globe.rect;
        h.step();
        still = if h.state().globe.rect == rect {
            still + 1
        } else {
            0
        };
        if still == 2 {
            return;
        }
    }
    panic!("the canvas did not stop");
}

/// Chooses a brush mode as the UI does. The next frame brings back the
/// settings that the mode keeps, so the settings of a test go after it.
fn choose_mode(h: &mut Harness<'static, AppState>, mode: vale_terrain::Mode) {
    h.state_mut().globe.brush.mode = mode;
    h.step();
}

/// A drag of the primary mouse button across the middle of the globe. Returns
/// the middle.
fn mouse_stroke(h: &mut Harness<'static, AppState>) -> Pos2 {
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    c
}

/// Paints a stroke across the middle of the canvas while the view is still.
/// Each step of the stroke draws again only a rectangle around the change,
/// and the kept picture is then equal to a full draw. The end of a stroke
/// changes the rivers, which draws the whole picture, so the pictures are
/// from before the end.
fn assert_stroke_draws_its_rectangle(
    h: &mut Harness<'static, AppState>,
    render_state: &egui_wgpu::RenderState,
) {
    h.get_by_label("Brush").click();
    h.run_steps(2);
    settle(h);
    let canvas = h.state().globe.rect;
    let area = |r: [u32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let whole = (canvas.width() * canvas.height()) as u32;
    let differ = |a: &image::RgbaImage, b: &image::RgbaImage| {
        a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count()
    };
    let picture = |h: &mut Harness<'static, AppState>| {
        // The outline of the brush follows the pointer one frame late.
        h.run_steps(2);
        let frame = h.render().unwrap();
        let (min, size) = (canvas.min.ceil(), canvas.size().floor());
        image::imageops::crop_imm(
            &frame,
            min.x as u32,
            min.y as u32,
            size.x as u32 - 1,
            size.y as u32 - 1,
        )
        .to_image()
    };
    let c = canvas.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    let first = picture(h);
    let mut last = first.clone();
    for i in 1..=8 {
        let start = gpu::kept_stats(render_state);
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        let kept = picture(h);
        let end = gpu::kept_stats(render_state);
        assert_eq!(end.full, start.full, "{start:?} {end:?}");
        assert!(end.partial > start.partial, "{start:?} {end:?}");
        let rect = end.last_rect.unwrap();
        assert!(area(rect) < whole / 4, "{rect:?} of {canvas:?}");
        // The next step starts from the full draw.
        gpu::drop_kept(render_state);
        last = picture(h);
        assert!(gpu::kept_stats(render_state).full > end.full);
        let wrong = differ(&kept, &last);
        assert_eq!(wrong, 0, "{wrong} pixels differ from a full draw");
        // The same with the band edges of all texels made again.
        gpu::set_cache_options(render_state, Default::default());
        let wrong = differ(&kept, &picture(h));
        assert_eq!(wrong, 0, "{wrong} pixels differ from new band edges");
    }
    assert!(differ(&first, &last) > 100, "the stroke changed no picture");
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
}

/// A pen stroke across the middle of the globe, with half of the full force.
fn pen_stroke(h: &mut Harness<'static, AppState>) {
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    first_touch(h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    for i in 1..=8 {
        let pos = from.lerp(to, i as f32 / 8.0);
        first_touch(h, egui::TouchPhase::Move, pos, Some(0.5));
        h.step();
    }
    first_touch(h, egui::TouchPhase::End, to, Some(0.5));
    h.step();
}

/// A GPU harness with no graticule, and the color at the middle of the globe.
fn preview_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.preview.panel = true;
    globe.view = GlobeView::centered(0.0, 0.0);
    h.step();
    h
}

/// Sets the whole world to one elevation and returns the color at the middle
/// of the globe.
fn color_at(h: &mut Harness<'static, AppState>, meters: f64) -> [u8; 3] {
    h.state_mut()
        .globe
        .map
        .fill(Elevation::default().level(meters));
    middle(h)
}

fn middle(h: &mut Harness<'static, AppState>) -> [u8; 3] {
    let img = canvas_image(h);
    let p = img.get_pixel(img.width() / 2, img.height() / 2).0;
    [p[0], p[1], p[2]]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
}

/// A level for a texel with no relation to the texels next to it.
fn noise(face: usize, x: usize, y: usize) -> u16 {
    let mut v = (face as u32 * 73_856_093) ^ (x as u32 * 19_349_663) ^ (y as u32 * 83_492_791);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    (v ^ (v >> 15)) as u16
}

/// Sets each texel of some faces to noise.
fn set_noise(h: &mut Harness<'static, AppState>, faces: &[usize], seed: usize) {
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    for &face in faces {
        for y in 0..n {
            for x in 0..n {
                // The noise takes small numbers only.
                let block = (x / 16 * 16 + y / 16) as u16;
                let level = noise(face + seed, x % 16, y % 16) ^ block.wrapping_mul(251);
                map.set(face, x, y, level);
            }
        }
    }
}

fn pen_event(phase: PenPhase, pos: Pos2, time: f64) -> PenEvent {
    let hovers = matches!(phase, PenPhase::Hover | PenPhase::HoverEnd);
    PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: if hovers { 0.0 } else { 0.5 },
        altitude: Some(1.0),
        azimuth: Some(2.0),
        height: hovers.then_some(0.4),
        time,
        // The touch of `first_touch`.
        touch: if hovers { 0 } else { 1 },
    }
}

/// A harness in the brush tool, with a pen queue as on iPad.
fn queue_harness() -> (Harness<'static, AppState>, PenQueue) {
    let mut h = gpu_harness();
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    (h, queue)
}

/// A smooth value from -1 to 1 for each place, with no pattern.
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
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let plane = |dz: f64| {
        let low = mix(corner(0.0, 0.0, dz), corner(1.0, 0.0, dz), tx);
        let high = mix(corner(0.0, 1.0, dz), corner(1.0, 1.0, dz), tx);
        mix(low, high, ty)
    };
    mix(plane(0.0), plane(1.0), tz)
}

/// Hills of 4 sizes, from -1 to 1. The largest hills are `1 / scale` radians
/// wide.
fn hills(d: V3, scale: f64) -> f64 {
    let octave = |i: i32| value_noise(d.map(|v| v * scale * f64::from(1 << i))) / f64::from(1 << i);
    (0..4).map(octave).sum::<f64>() / 1.875
}

/// The elevation of an island with hills around `center`, in meters. The
/// coast is about 0.9 radians from the center.
fn island(d: V3, center: V3) -> f64 {
    let cone = 2600.0 * (1.0 - angle(d, center) / 0.9);
    (cone + 900.0 * hills(d, 5.0)).max(-2500.0)
}

/// Puts the island in the middle of the view of `centered(0, 0)`.
fn set_island(map: &mut vale_terrain::Heightmap) {
    let center = lonlat_to_dir(0.0, 0.0);
    let n = map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let meters = island(map.texel_dir(face, x, y), center);
                map.set(face, x, y, Elevation::default().level(meters));
            }
        }
    }
}

fn save(img: &image::RgbaImage, name: &str) {
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save(format!("../../target/app/{name}.png")).unwrap();
}

/// Runs frames until the rivers of the last change are on the GPU.
fn settle_rivers(h: &mut Harness<'static, AppState>) {
    for _ in 0..4000 {
        h.step();
        if !h.state().globe.rivers_pending() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the rivers did not arrive");
}

/// The mean of the numbers, which are not empty.
fn mean(values: &[f64]) -> f64 {
    assert!(values.len() > 20, "{}", values.len());
    values.iter().sum::<f64>() / values.len() as f64
}

/// Puts an island with small hills at longitude 0 and latitude 0, in the
/// middle of face 0. The coast is about `radius` radians from the middle.
fn set_small_island(map: &mut vale_terrain::Heightmap, radius: f64) {
    let center = lonlat_to_dir(0.0, 0.0);
    let n = map.face_size();
    // The sea floor is at the base level from 1.4 times the radius.
    let half = ((1.4 * radius / std::f64::consts::FRAC_PI_2 * n as f64) as usize).min(n / 2);
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let d = map.texel_dir(0, x, y);
            let slope = 1.0 - angle(d, center) / radius;
            let cone = 2600.0 * slope * if slope < 0.0 { 4.0 } else { 1.0 };
            let meters = cone + 900.0 * hills(d, 5.0 / radius);
            if meters > -2500.0 {
                map.set(0, x, y, Elevation::default().level(meters));
            }
        }
    }
}

/// A harness with the small island in the middle of the view. With a face
/// size of 1024 at least, a near view has a window of small rivers.
fn island_harness(face_size: usize, radius: f64, zoom: f64) -> Harness<'static, AppState> {
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    island_harness_on(setup, face_size, radius, zoom)
}

/// `island_harness` on the device of this setup.
fn island_harness_on(
    setup: eframe::egui_wgpu::WgpuSetup,
    face_size: usize,
    radius: f64,
    zoom: f64,
) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    add_height(&mut state);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = zoom;
    set_small_island(&mut globe.map, radius);
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

/// The channel lines of the app at one time: the lines of the window and
/// its place, and the lines of the whole map.
struct Rivers {
    window: Option<(vale_terrain::Window, vale_terrain::ChannelLines)>,
    global: Option<vale_terrain::ChannelLines>,
}

impl Rivers {
    fn of(h: &Harness<'static, AppState>) -> Rivers {
        let globe = &h.state().globe;
        Rivers {
            window: globe.window().map(|w| (w.window(), w.lines().clone())),
            global: globe.channels().map(|c| c.lines().clone()),
        }
    }

    /// How far a texel is past the outer edge of the floodplain of the
    /// nearest channel, in texels. The channels of the window come first, as
    /// in the Carve mode. `None`: no channel is near.
    fn past_floodplain(
        &self,
        map: &vale_terrain::Heightmap,
        cut: &ChannelCut,
        (face, x, y): (usize, usize, usize),
    ) -> Option<f64> {
        let p = map.texel_dir(face, x, y);
        let past = |curves: &mut dyn Iterator<Item = &vale_terrain::ChannelCurve>| {
            curves
                .map(|curve| cut.past_edge(curve, p) / cut.texel)
                .reduce(f64::min)
        };
        let in_window = self.window.as_ref().and_then(|(window, lines)| {
            let (u, v) = if window.face == face {
                window.channel_of_texel(x as i64, y as i64)
            } else {
                window.channel_of_dir(p)?
            };
            if !window.covers(u, v) {
                return None;
            }
            let bin = lines.window_bin(0.5 * (u + 0.5), 0.5 * (v + 0.5))?;
            Some(past(&mut lines.near(bin)))
        });
        in_window.unwrap_or_else(|| {
            let lines = self.global.as_ref()?;
            let bin = lines.texel_bin(face, x, y, map.face_size())?;
            past(&mut lines.near(bin))
        })
    }
}

/// The level of each texel of the heightmap.
fn all_levels(h: &Harness<'static, AppState>) -> Vec<u16> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

/// The sum of the levels that the ground went down.
fn lowered(before: &[u16], after: &[u16]) -> u64 {
    let drops = before.iter().zip(after).map(|(&old, &new)| {
        assert!(new <= old, "{new} over {old}");
        u64::from(old - new)
    });
    drops.sum()
}

/// Holds the primary mouse button at one place for a number of frames. The
/// mouse does not move.
fn hold(h: &mut Harness<'static, AppState>, pos: Pos2, frames: usize) {
    button(h, egui::PointerButton::Primary, pos, true);
    h.run_steps(frames);
    button(h, egui::PointerButton::Primary, pos, false);
    h.step();
    settle(h);
}

/// Sets the slider or the stepper with this label to `value`, as a screen
/// reader does.
fn set_slider(h: &mut Harness<'static, AppState>, label: &str, value: f64) {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role};
    let node = match h.query_by_role_and_label(Role::Slider, label) {
        Some(node) => node,
        None => h.get_by_role_and_label(Role::SpinButton, label),
    };
    let (target_node, target_tree) = node.accesskit_node().locate();
    h.event(egui::Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetValue,
        target_node,
        target_tree,
        data: Some(ActionData::NumericValue(value)),
    }));
    h.run_steps(2);
}

/// A harness with the empty world in a far view, and the uplift brush.
fn uplift_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Uplift);
    let brush = &mut h.state_mut().globe.brush;
    brush.size_points = 40.0;
    brush.strength_m = 3000.0;
    brush.deposition = 0.0;
    h.run_steps(2);
    h
}

/// The two ends of the stroke of the uplift tests.
fn uplift_ends(h: &Harness<'static, AppState>) -> (Pos2, Pos2) {
    let c = h.state().globe.rect.center();
    (c - Vec2::new(90.0, 20.0), c + Vec2::new(90.0, 20.0))
}

/// Presses the primary mouse button and moves it along the first part of the
/// stroke of the uplift tests. The button stays down.
fn uplift_part(h: &mut Harness<'static, AppState>, moves: usize) {
    // The width of the brush panel follows the mode, and the canvas follows
    // the panel.
    h.run_steps(2);
    let (from, to) = uplift_ends(h);
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=moves {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
}

/// The frame with the pointer, cut to the canvas of the globe. The pointer
/// stays where it is, so a stroke continues.
fn canvas_with_pointer(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    let rect = h.state().globe.rect;
    let (x, y) = (rect.min.x.ceil() as u32, rect.min.y.ceil() as u32);
    let (w, h_) = (rect.width().floor() as u32, rect.height().floor() as u32);
    let frame = h.render().unwrap();
    image::imageops::crop_imm(&frame, x, y, w - 1, h_ - 1).to_image()
}

/// Paints the stroke of the uplift tests. Returns the levels after it.
fn uplift_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    uplift_part(h, 24);
    let (_, to) = uplift_ends(h);
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
    all_levels(h)
}

/// Lifts the button at the end of the stroke that `uplift_part` began, after
/// the rest of its moves. Returns the levels after the stroke.
fn uplift_stroke_end(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    let (from, to) = uplift_ends(h);
    for i in 13..=24 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
    all_levels(h)
}

/// Paints a stroke along the equator with the pen of the globe. The places
/// of the stroke do not follow the layout of the window. Returns the levels
/// after it.
fn pen_stroke_on_the_equator(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.pen_down();
    for i in 0..=24 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(f64::from(i) - 12.0, 0.0)),
            flow: 0.5,
            radius: 0.06,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(h);
    all_levels(h)
}

/// The samples of the ocean ridge stroke of the pen: a line with a bend
/// across a face edge.
fn ridge_samples() -> Vec<vale_app::globe::brush::Sample> {
    ridge_samples_of(0.1)
}

/// The samples of `ridge_samples` with a brush of this radius, in radians.
fn ridge_samples_of(radius: f64) -> Vec<vale_app::globe::brush::Sample> {
    let places = (0..=30).map(|i| {
        let t = f64::from(i);
        (20.0 + 2.0 * t, (t - 15.0).abs() * 1.2 - 9.0)
    });
    places
        .map(|(lon, lat)| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius,
        })
        .collect()
}

/// Runs frames until the held stroke shows on the GPU.
fn wait_held(h: &mut Harness<'static, AppState>) {
    // A change of the settings waits for them to hold still.
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
        if h.state().globe.held_idle() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the stroke is not held");
}

/// Runs frames until the stroke ends. A held stroke stays held.
fn run_until_idle(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the stroke did not end");
}

/// Paints the stroke of `ridge_samples` with the pen API, one sample in each
/// frame. `each` runs after each frame of the stroke.
fn pen_line(h: &mut Harness<'static, AppState>, each: impl FnMut(&Harness<'static, AppState>)) {
    pen_line_of(h, ridge_samples(), each);
}

/// Paints the stroke of these samples with the pen API, as `pen_line` does.
fn pen_line_of(
    h: &mut Harness<'static, AppState>,
    samples: Vec<vale_app::globe::brush::Sample>,
    mut each: impl FnMut(&Harness<'static, AppState>),
) {
    h.state_mut().globe.pen_down();
    for sample in samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
        each(h);
    }
    h.state_mut().globe.pen_up();
    h.step();
}

/// Puts land north of 8° of latitude, 500 m high, and a rough shelf at
/// 150 m from 8° to 6.5° of latitude, on the sea floor of the heightmap.
fn set_coast(map: &mut vale_terrain::Heightmap) {
    let north = lonlat_to_dir(0.0, 90.0);
    let n = map.face_size();
    let (land, shelf) = (
        Elevation::default().level(500.0),
        Elevation::default().level(-150.0),
    );
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                match angle(map.texel_dir(face, x, y), north).to_degrees() {
                    a if a < 82.0 => map.set(face, x, y, land),
                    a if a < 83.5 => map.set(face, x, y, shelf),
                    _ => {}
                }
            }
        }
    }
}

/// A harness in the margin mode on the empty world, which is deep sea, with
/// the land of `set_coast`.
fn margin_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let globe = &mut state.globe;
    globe.brush.mode = Mode::Margin;
    let mut map = vale_terrain::Heightmap::new(globe.map.face_size(), globe.map.base());
    set_coast(&mut map);
    globe.set_map(map);
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`.
fn margin_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

/// The levels of each texel of a heightmap, in the order of `all_levels`.
fn levels_of_map(map: &vale_terrain::Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

/// A harness in the basin mode on the empty world, with this seed.
fn basin_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    // The sea is outside a basin, so the basin tests are on land. The fill
    // is not an undo step of the tests.
    state.globe.map.fill(Elevation::default().level(300.0));
    state.globe.map.set_undo_steps(false);
    state.globe.map.set_undo_steps(true);
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Basin;
    h.run_steps(2);
    h
}

/// The radius of the brush of the basin tests, in radians.
const BASIN_RADIUS: f64 = 0.2;

/// The samples of a stroke of the basin tests along a line of latitude
/// `lat`, from `from` to `to` degrees of longitude, with a brush of
/// `radius` radians.
fn basin_samples(from: f64, to: f64, lat: f64, radius: f64) -> Vec<vale_app::globe::brush::Sample> {
    let steps = (to - from).abs().ceil() as usize;
    (0..=steps)
        .map(|k| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(
                from + (to - from) * k as f64 / steps as f64,
                lat,
            )),
            flow: 0.5,
            radius,
        })
        .collect()
}

/// The samples of the area of the basin tests, around the line of
/// `ridge_samples`.
fn basin_area_samples() -> Vec<vale_app::globe::brush::Sample> {
    basin_samples(15.0, 85.0, 0.0, BASIN_RADIUS)
}

/// Paints a stroke of these samples with `paint` in the basin mode, and
/// runs frames until the basin is held and follows its strokes, or until
/// the stroke ends.
fn basin_stroke(
    h: &mut Harness<'static, AppState>,
    paint: AreaPaint,
    samples: Vec<vale_app::globe::brush::Sample>,
) {
    h.state_mut().globe.brush.area_paint = paint;
    pen_line_of(h, samples, |_| {});
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
        let globe = &h.state().globe;
        if globe.held_idle() || !globe.busy() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the basin stroke did not end");
}

/// Paints the area of the basin tests, and waits for its held basin.
fn basin_area(h: &mut Harness<'static, AppState>) {
    basin_stroke(h, AreaPaint::Add, basin_area_samples());
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
}

/// The places and the pressures of the points of a basin stroke of these
/// samples with `paint`, on the CPU.
fn basin_points(
    h: &Harness<'static, AppState>,
    paint: AreaPaint,
    samples: Vec<vale_app::globe::brush::Sample>,
) -> Vec<(V3, f64)> {
    use vale_app::globe::brush::{BrushSettings, Stroke};
    let globe = &h.state().globe;
    let brush = BrushSettings {
        area_paint: paint,
        ..globe.brush
    };
    let n = globe.map.face_size();
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    stamps
        .iter()
        .map(|stamp| (stamp.center, stamp.flow))
        .collect()
}

/// The levels of the CPU basin on `ground` of the area of these strokes and
/// the rivers of these samples.
fn cpu_basin(
    h: &Harness<'static, AppState>,
    ground: &vale_terrain::Heightmap,
    strokes: &[(AreaPaint, Vec<vale_app::globe::brush::Sample>)],
    rivers: &[Vec<vale_app::globe::brush::Sample>],
) -> Vec<u16> {
    use vale_app::globe::area::{band, combine, ring_dirs};
    use vale_terrain::BasinLine;
    let mut area = Vec::new();
    let mut anchor = None;
    for (paint, samples) in strokes {
        let points = basin_points(h, *paint, samples.clone());
        let anchor = *anchor.get_or_insert(points[0].0);
        let radius = samples[0].radius;
        let band = band(&points, radius);
        let subtract = *paint == AreaPaint::Subtract;
        area = combine(&area, (&band, radius), subtract, anchor);
    }
    let globe = &h.state().globe;
    let (brush, n, km) = (globe.brush, globe.map.face_size(), globe.world_km);
    let spec = brush.basin_spec(km, globe.world_seed, globe.world_rain);
    assert_eq!(spec.seed, 7);
    let mut line = BasinLine::new(spec, &ring_dirs(&area), n);
    for samples in rivers {
        line.begin_river();
        for (dir, _) in basin_points(h, AreaPaint::River, samples.clone()) {
            line.push(dir);
        }
    }
    let mut cpu = ground.snapshot();
    cpu.basin(&vale_terrain::basin(ground, &line));
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect()
}

/// The place of the stroke of the ridge pictures at `t` from 0 to 1, in
/// degrees of longitude and latitude. The stroke is 8,000 km long on a world
/// of 6,371 km, and it has a bend.
fn ridge_shot_place(t: f64) -> (f64, f64) {
    let lat = 14.0 * (std::f64::consts::PI * (t - 0.5)).sin();
    (-36.0 + 72.0 * t, lat)
}

/// A harness in the trench mode on the empty world.
fn trench_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Trench;
    h.run_steps(2);
    h
}

/// The face size of the raster layers of the tests of the layer order.
const LAYER_FACE_SIZE: usize = 256;

/// A raster layer with no unit and a range from 0 to 100, in the Grey
/// display.
fn plain_layer(state: &mut AppState, name: &str, face_size: usize) -> RasterId {
    let spec = RasterSpec {
        name: name.to_string(),
        unit: String::new(),
        min: 0.0,
        max: 100.0,
        face_size,
        rock_cell: None,
    };
    let id = state.add_raster(spec).unwrap();
    state.set_raster_display(id, RasterDisplay::Grey);
    id
}

/// The grey of a level in the greyscale preview, at the middle of the
/// globe.
fn grey_of(level: u16) -> u8 {
    (f32::from(level) / 65535.0 * 255.0).round() as u8
}

/// A GPU harness of a world with one flat raster layer for each level, from
/// the bottom. The preview is greyscale with no graticule, the vector layers
/// are hidden, and the last layer is selected.
fn layers_harness(levels: &[u16]) -> (Harness<'static, AppState>, Vec<RasterId>) {
    let mut state = state();
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    let mut ids = Vec::new();
    for (at, level) in levels.iter().enumerate() {
        let id = plain_layer(&mut state, &format!("Layer {at}"), LAYER_FACE_SIZE);
        state.globe.raster_map_mut(id).unwrap().fill(*level);
        ids.push(id);
    }
    show_as(&mut state, RasterDisplay::Grey);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    (h, ids)
}

fn is_grey(color: [u8; 3], level: u16) -> bool {
    close(color, [grey_of(level); 3])
}

const LOW: u16 = 16000;

const HIGH: u16 = 50000;

/// Runs frames until each visible layer has its texels on the GPU.
fn load(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        let globe = &h.state().globe;
        if !globe.busy() && !globe.loading() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the layers did not reach the GPU");
}

/// A globe whose heights rise along `axis`, so that the stop at sea level
/// is the great circle at a right angle to `axis`. Only that stop has a
/// line. Each color stop is white, so the line is the only dark color.
fn line_harness(display: RasterDisplay, axis: V3) -> Harness<'static, AppState> {
    line_harness_on(display, axis, render_state())
}

/// A harness as `line_harness` on this render state.
fn line_harness_on(
    display: RasterDisplay,
    axis: V3,
    render_state: egui_wgpu::RenderState,
) -> Harness<'static, AppState> {
    let white = [[255; 3]; 3];
    line_globe(display, axis, render_state, white, |along| 3000.0 * along)
}

/// A globe whose heights in meters are `height` of the distance along
/// `axis`, with the stops of `measure_stops`. Only the stop at sea level has
/// a line.
fn line_globe(
    display: RasterDisplay,
    axis: V3,
    render_state: egui_wgpu::RenderState,
    colors: [[u8; 3]; 3],
    height: impl Fn(f64) -> f64,
) -> Harness<'static, AppState> {
    const N: usize = 64;
    let mut h = gpu_harness_of(render_state, 1.0, N);
    show_as(h.state_mut(), display);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    measure_stops(&mut globe.map.bands, colors);
    set_heights(&mut globe.map, |d| {
        height(d.iter().zip(axis).map(|(a, b)| a * b).sum())
    });
    set_coast_line(&mut h, true);
    h
}

/// The raster layer that the brush paints.
fn brush_layer(h: &Harness<'static, AppState>) -> RasterId {
    h.state().shown_raster().unwrap().id
}

/// Turns the smoothing of a raster layer on or off, with a feature size in
/// points on land and on the sea floor.
fn set_smoothing(h: &mut Harness<'static, AppState>, id: RasterId, on: bool, points: f32) {
    let state = h.state_mut();
    assert!(state.set_raster_smoothing(id, on));
    assert!(state.set_raster_feature_size(id, points));
    assert!(state.set_raster_sea_feature_size(id, points));
    h.step();
}

/// A GPU harness with a greyscale layer of noise with `n` texels on a face,
/// at the zoom of the whole globe, with the smoothing on at 2 points.
fn smooth_harness(n: usize) -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 2.0);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(n);
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(10.0, 20.0);
    set_noise(&mut h, &[0, 1, 2, 3, 4, 5], 0);
    h.run_steps(2);
    h
}

/// The world direction at the middle of a pixel of `canvas_image`.
fn pixel_dir(h: &Harness<'static, AppState>, px: u32, py: u32) -> V3 {
    let min = h.state().globe.rect.min;
    let pos = Pos2::new(
        min.x.ceil() + px as f32 + 0.5,
        min.y.ceil() + py as f32 + 0.5,
    );
    place(h, pos)
}

/// The grey of the field that the globe shows for a layer at a pixel of
/// `canvas_image`.
fn field_grey(h: &Harness<'static, AppState>, id: RasterId, px: u32, py: u32) -> f64 {
    let dir = pixel_dir(h, px, py);
    h.state().globe.shown_field(id, dir).unwrap() * 255.0
}

/// The pixels of a square of 7 by 7 pixels, 3 pixels apart, at the middle of
/// an image.
fn middle_pixels(img: &image::RgbaImage) -> Vec<(u32, u32)> {
    let (cx, cy) = (img.width() / 2, img.height() / 2);
    let mut out = Vec::new();
    for j in -3..=3i32 {
        for i in -3..=3i32 {
            out.push(((cx as i32 + 3 * i) as u32, (cy as i32 + 3 * j) as u32));
        }
    }
    out
}

/// Makes sure that each pixel shows the field of `shown_field`.
fn assert_shows_field(h: &Harness<'static, AppState>, img: &image::RgbaImage, id: RasterId) {
    for (px, py) in middle_pixels(img) {
        let grey = f64::from(img.get_pixel(px, py).0[0]);
        let field = field_grey(h, id, px, py);
        assert!(
            (grey - field).abs() <= 2.0,
            "{grey} and {field} at {px}, {py}"
        );
    }
}

/// The face size of the tests of features smaller than one pixel. A texel
/// is about 0.3 px at the zoom of the whole globe.
const FINE_FACE_SIZE: usize = 1024;

/// A shape of land on the screen, in pixels of the whole frame.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// A corner at `tip`, open toward the angle `toward` in radians, with
    /// half of its angle `half`. Convex: land inside the corner. Concave:
    /// sea inside.
    Corner {
        tip: [f64; 2],
        toward: f64,
        half: f64,
        convex: bool,
    },
    /// A channel of sea of `width` through land along the angle `along`,
    /// or a ridge of land through sea.
    Channel {
        at: [f64; 2],
        along: f64,
        width: f64,
        sea: bool,
    },
    /// A round island.
    Island { at: [f64; 2], radius: f64 },
    /// Land above a coast with bends 2 to 3 px across, about the row `y`.
    Jagged { y: f64 },
}

impl Shape {
    /// A signed distance in pixels, positive on land. It is exact near the
    /// coast on each side.
    fn land(&self, p: [f64; 2]) -> f64 {
        match *self {
            Shape::Corner {
                tip,
                toward,
                half,
                convex,
            } => {
                let q = [p[0] - tip[0], p[1] - tip[1]];
                // The normals of the two sides, toward the inside.
                let (a, b) = (toward + half, toward - half);
                let n1 = [a.sin(), -a.cos()];
                let n2 = [-b.sin(), b.cos()];
                let f = (q[0] * n1[0] + q[1] * n1[1]).min(q[0] * n2[0] + q[1] * n2[1]);
                if convex { f } else { -f }
            }
            Shape::Channel {
                at,
                along,
                width,
                sea,
            } => {
                let n = [-along.sin(), along.cos()];
                let f = ((p[0] - at[0]) * n[0] + (p[1] - at[1]) * n[1]).abs() - width / 2.0;
                if sea { f } else { -f }
            }
            Shape::Island { at, radius } => radius - (p[0] - at[0]).hypot(p[1] - at[1]),
            Shape::Jagged { .. } => self.jagged(p[0])[0] - p[1],
        }
    }

    /// The row of a `Jagged` coast at a column, and its slope.
    fn jagged(&self, x: f64) -> [f64; 2] {
        let Shape::Jagged { y } = *self else {
            unreachable!("only a jagged coast has rows");
        };
        let waves = [(0.8, 12.0, 0.3), (1.2, 19.0, 1.1), (2.0, 31.0, 2.0)];
        let mut out = [y, 0.0];
        for (a, length, phase) in waves {
            let k = std::f64::consts::TAU / length;
            out[0] += a * (k * x + phase).sin();
            out[1] += a * k * (k * x + phase).cos();
        }
        out
    }

    /// The distance in pixels to the coast.
    fn coast(&self, p: [f64; 2]) -> f64 {
        let ray = |o: [f64; 2], e: [f64; 2]| {
            let q = [p[0] - o[0], p[1] - o[1]];
            let t = (q[0] * e[0] + q[1] * e[1]).max(0.0);
            ((q[0] - t * e[0]).powi(2) + (q[1] - t * e[1]).powi(2)).sqrt()
        };
        match *self {
            Shape::Corner {
                tip, toward, half, ..
            } => {
                let (a, b) = (toward + half, toward - half);
                ray(tip, [a.cos(), a.sin()]).min(ray(tip, [b.cos(), b.sin()]))
            }
            Shape::Channel { .. } | Shape::Island { .. } => self.land(p).abs(),
            Shape::Jagged { .. } => (-64..=64)
                .map(|k| {
                    let x = p[0] + f64::from(k) / 16.0;
                    (x - p[0]).hypot(self.jagged(x)[0] - p[1])
                })
                .fold(f64::MAX, f64::min),
        }
    }
}

/// The land and the ink of each pixel of a frame, from 0 to 1.
struct Cover {
    width: u32,
    land: Vec<f64>,
    ink: Vec<f64>,
}

impl Cover {
    /// The value at a place, from the 4 pixel centers around it.
    fn at(values: &[f64], width: u32, p: [f64; 2]) -> f64 {
        let (x, y) = (p[0] - 0.5, p[1] - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (s, t) = (x - i, y - j);
        let v = |a: f64, b: f64| values[(b as u32 * width + a as u32) as usize];
        let top = v(i, j) * (1.0 - s) + v(i + 1.0, j) * s;
        let bottom = v(i, j + 1.0) * (1.0 - s) + v(i + 1.0, j + 1.0) * s;
        top * (1.0 - t) + bottom * t
    }

    /// The places along a line where `values` crosses 0.5, as distances
    /// from `from` along `dir`.
    fn crossings(&self, ink: bool, from: [f64; 2], dir: [f64; 2], reach: f64) -> Vec<f64> {
        let values = if ink { &self.ink } else { &self.land };
        let mut out = Vec::new();
        let mut last: Option<(f64, f64)> = None;
        let mut s = -reach;
        while s <= reach {
            let v = Cover::at(
                values,
                self.width,
                [from[0] + s * dir[0], from[1] + s * dir[1]],
            );
            if let Some((ls, lv)) = last
                && (lv < 0.5) != (v < 0.5)
            {
                out.push(ls + (0.5 - lv) / (v - lv) * (s - ls));
            }
            last = Some((s, v));
            s += 0.01;
        }
        out
    }
}

/// The width of the bump of `hill_harness`, in radians.
const HILL_WIDTH: f64 = 0.035;

/// The height of a bump at the place of longitude 0 and latitude 0, from 0
/// to `top`.
fn hill(d: V3, top: f64) -> f64 {
    let t = angle(d, [1.0, 0.0, 0.0]) / HILL_WIDTH;
    top * (-t * t).exp()
}

/// A GPU harness of a greyscale height layer with a bump of 4000 m at the
/// middle of the view, with no smoothing.
fn hill_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 4.0;
    set_heights(&mut globe.map, |d| hill(d, 4000.0));
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h
}

/// Sets the hillshade of a raster layer.
fn set_hillshade(h: &mut Harness<'static, AppState>, id: RasterId, on: bool, opacity: f32) {
    let state = h.state_mut();
    assert!(state.set_raster_hillshade(id, on));
    assert!(state.set_raster_hillshade_opacity(id, opacity));
    h.step();
}

/// A harness with the crater of `set_crater` in the middle of the view, at
/// `zoom`. The land has one color, and the hillshade is off.
fn crater_harness(face_size: usize, crater: V3, zoom: f64) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    let id = add_height(&mut state);
    show_as(&mut state, RasterDisplay::Bands);
    let globe = &mut state.globe;
    two_bands(globe.bands_mut(id).unwrap(), [40, 40, 40], [150, 140, 120]);
    globe.preview.graticule = false;
    globe.preview.panel = true;
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(crater);
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = zoom;
    set_crater(&mut globe.map, crater, 800.0);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    settle_rivers(&mut h);
    h
}

/// A pixel of the canvas on the globe.
struct LakePixel {
    dir: V3,
    /// The level of the heightmap there.
    level: f64,
    /// The lake level there, or 0 for no lake.
    lake: f64,
    rgb: [u8; 3],
}

impl LakePixel {
    fn blue(&self) -> bool {
        let [r, g, b] = self.rgb.map(i32::from);
        b > r + 60 && b > g + 30
    }
}

/// A project with a height layer of 8,192 texels on a face, in a harness.
fn large_project(dir: &std::path::Path) -> Harness<'static, AppState> {
    let mut state = state();
    state.session = Some(Session::open(&dir.join("project.gpkg"), &mut state.doc).unwrap());
    let spec = RasterSpec {
        name: "Height".to_string(),
        unit: vale_store::HEIGHT_UNIT.to_string(),
        min: -6000.0,
        max: 6000.0,
        face_size: 8192,
        rock_cell: None,
    };
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.save_waiting().unwrap();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    h.state_mut().globe.preview.graticule = false;
    assert_eq!(h.state().globe.raster_map(id).unwrap().face_size(), 8192);
    h
}

/// Adds a height layer with its rivers on.
fn add_height(state: &mut AppState) -> vale_store::RasterId {
    let id = state.add_height();
    state.set_raster_rivers(id, true);
    id
}
