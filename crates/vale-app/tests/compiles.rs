//! The compiles of the shaders on a real GPU, with frames that do not wait
//! for them, as in the window. No test here calls `wait_in_frames`, which
//! holds for the whole process.

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui::{Vec2, vec2};
use eframe::egui_wgpu::{RenderState, RendererOptions, wgpu};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_app::document::Document;
use vale_app::globe::brush::Sample;
use vale_app::globe::gpu::CompileState;
use vale_app::globe::math::lonlat_to_dir;
use vale_app::globe::{Tool, compile};
use vale_app::pipeline_cache;
use vale_app::session::Session;
use vale_app::settings::GraphicsBackend;
use vale_app::ui::{Action, AppState, Layout, RasterSpec, Screen, Workspace, atlas, draw, panels};
use vale_store::RasterDisplay;
use vale_terrain::Mode;

type App = Harness<'static, AppState>;

const SIZE: Vec2 = vec2(1194.0, 834.0);
const LIMIT: Duration = Duration::from_secs(300);

/// One test at a time makes a wgpu device.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A new device with the options of the window. All devices come from one
/// instance, because devices of two instances can be equal, and then one
/// gets the pipeline cache of the other.
fn render_state() -> RenderState {
    static INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
    let config = vale_app::trace::wgpu_options(GraphicsBackend::default());
    let instance = INSTANCE.get_or_init(|| pollster::block_on(config.wgpu_setup.new_instance()));
    pollster::block_on(async {
        let options = RendererOptions::default();
        RenderState::create(&config, instance, None, options).await
    })
    .unwrap()
}

/// The app on a new device, before its first frame.
fn app(state: AppState) -> App {
    app_on(state, render_state())
}

fn app_on(mut state: AppState, render_state: RenderState) -> App {
    state.globe.set_rivers_sync(true);
    state.globe.attach(&render_state);
    let mut h = Harness::builder()
        .with_size(SIZE)
        .renderer(vale_shell::headless::ScreenRenderer::new(render_state))
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.set_render_every_step(true);
    h
}

fn state() -> AppState {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.set_layout(Layout::Pad);
    state.globe.set_face_size(128);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state
}

fn run_until(h: &mut App, what: &str, done: impl Fn(&AppState) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < LIMIT, "{what}");
        h.step();
    }
}

fn stroke(h: &mut App) {
    h.state_mut().globe.pen_down();
    for i in 0..10 {
        let sample = Sample {
            dir: Some(lonlat_to_dir(f64::from(i), 0.0)),
            flow: 0.5,
            radius: 0.1,
        };
        h.state_mut().globe.pen_sample(sample, Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
}

#[test]
#[ignore = "gpu"]
fn the_globe_is_ready_before_the_brushes_and_a_press_paints_only_after_its_brush() {
    let _gpu = one_gpu_test();
    let mut h = app(state());
    let compiles = |s: &AppState, mode| {
        let state = s.globe.brush_shaders(mode);
        matches!(state, CompileState::Compiling { .. })
    };
    run_until(&mut h, "the globe", |s| {
        s.globe.link_for_test().view_state() == CompileState::Ready
    });
    let modes = [Mode::Uplift, Mode::Trench, Mode::Hotspot, Mode::Scarp];
    let waits = modes.into_iter().find(|&mode| compiles(h.state(), mode));
    let Some(mode) = waits else {
        println!("skipped: the driver has all the shaders in its cache");
        return;
    };
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    let edits = h.state().globe.edits();
    stroke(&mut h);
    assert!(!h.state().globe.busy());
    run_until(&mut h, "the brush", |s| !compiles(s, mode));
    assert_eq!(h.state().globe.brush_shaders(mode), CompileState::Ready);
    h.run_steps(5);
    assert_eq!(h.state().globe.edits(), edits);

    stroke(&mut h);
    run_until(&mut h, "the stroke", |s| !s.globe.busy());
    assert_eq!(h.state().globe.edits(), edits + 1);
}

#[test]
#[ignore = "gpu"]
fn an_export_waits_for_the_shaders_and_has_the_raster_layer() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page.png");
    let mut state = state();
    state.globe.map.fill(40000);
    state.workspace = Workspace::Atlas;
    atlas::add_frame(&mut state).expect("a page takes a frame");
    let mut h = app(state);
    // The shaders are not ready for some frames, on each device.
    let hold = |h: &App, on: bool| {
        let state = CompileState::Compiling {
            since: Instant::now(),
        };
        let link = h.state().globe.link_for_test();
        link.set_view_state_for_test(on.then_some(state));
    };
    hold(&h, true);
    h.state_mut().run_action(Action::Export(path.clone()));
    h.run_steps(20);
    assert!(h.state().atlas_export.is_some());
    assert_eq!(h.state().export_strips, 0);
    hold(&h, false);
    run_until(&mut h, "the export", |s| s.atlas_export.is_none());
    let status = &h.state().status;
    assert!(status.starts_with("Exported"), "{status}");
    assert!(h.state().export_waits > 0);
    let image = image::open(&path).unwrap().to_rgba8();
    let grey = (40000.0 / 65535.0 * 255.0_f32).round() as u8;
    let is_grey = |p: &image::Rgba<u8>| p.0[..3].iter().all(|c| c.abs_diff(grey) <= 3);
    let count = image.pixels().filter(|p| is_grey(p)).count();
    assert!(count > 1000, "{count} pixels show the raster layer");
}

/// The panels and the layers of a world show while the shaders compile, and
/// the texels wait in the main memory.
#[test]
#[ignore = "gpu"]
fn a_world_opens_while_the_shaders_compile() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let mut made = AppState::new(Document::empty()).unwrap();
    made.headless = true;
    made.session = Some(Session::open(&path, &mut made.doc).unwrap());
    let id = made.add_raster(RasterSpec::height("Height", 1024)).unwrap();
    made.globe.raster_map_mut(id).unwrap().fill(40000);
    made.save_waiting().unwrap();
    drop(made);

    let mut state = AppState::new(Document::empty()).unwrap();
    state.set_layout(Layout::Pad);
    let mut h = app(state);
    let link = h.state().globe.link_for_test().clone();
    link.set_view_state_for_test(Some(CompileState::Compiling {
        since: Instant::now() - Duration::from_secs(1),
    }));
    h.state_mut().run_action(Action::OpenWorld(path));
    run_until(&mut h, "the open", |s| s.session.is_some());
    run_until(&mut h, "the read of the layers", |s| !s.globe.streaming());
    h.run_steps(10);
    assert_eq!(h.state().screen, Screen::Editor);
    assert!(h.query_by_label(panels::COMPILING_GLOBE).is_some());
    assert!(!h.state().globe.shown() && h.state().globe.loading());

    link.set_view_state_for_test(None);
    run_until(&mut h, "the texels", |s| !s.globe.loading());
    run_until(&mut h, "the globe", |s| {
        s.globe.link_for_test().view_state() == CompileState::Ready
    });
    h.run_steps(5);
    assert!(h.state().globe.shown());
    assert!(h.query_by_label(panels::COMPILING_GLOBE).is_none());
}

/// Prints the time of each compile, and the times of the first picture of a
/// layer in bands and of the first picture with its band edges. Set
/// `__GL_SHADER_DISK_CACHE=0` to turn the cache of the NVIDIA driver off.
#[test]
#[ignore = "manual"]
fn manual_times_to_the_first_pictures_of_a_layer_in_bands() {
    let _gpu = one_gpu_test();
    compile::install(compile::Hooks {
        log: |text| println!("{text}"),
        checkpoint: || {},
    });
    let mut state = state();
    let id = state.globe.raster().unwrap();
    state.set_raster_display(id, RasterDisplay::Bands);
    state.globe.view.zoom = 8.0;
    let start = Instant::now();
    let gpu = render_state();
    let mut h = app_on(state, gpu.clone());
    run_until(&mut h, "the globe", |s| {
        s.globe.link_for_test().view_state() == CompileState::Ready
    });
    println!("the first picture: {} ms", start.elapsed().as_millis());
    let edges = |_: &AppState| {
        let stats = vale_app::globe::gpu::cache_stats(&gpu);
        stats.cached > 0 && stats.missing == 0
    };
    run_until(&mut h, "the band edges", edges);
    println!("the band edges: {} ms", start.elapsed().as_millis());
    run_until(&mut h, "the brushes", |_| {
        start.elapsed() > Duration::from_secs(20)
    });
}

/// Compiles a pipeline with the cache of the file, and returns the data of
/// the cache and the length that the file gave.
fn compile_with(path: &Path) -> Option<(Vec<u8>, usize, String)> {
    let render_state = render_state();
    let device = &render_state.device;
    let identity = pipeline_cache::identity(&render_state.adapter.get_info());
    let (cache, len) = pipeline_cache::load(device, &identity, path)?;
    compile::set_cache(device, cache.clone());
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cache test"),
        source: wgpu::ShaderSource::Wgsl(
            "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                return vec4f(f32(i & 1u), f32(i >> 1u), 0.0, 1.0);
            }
            @fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
                return vec4f(sin(p.xy), 0.0, 1.0);
            }"
            .into(),
        ),
    });
    let error = device.push_error_scope(wgpu::ErrorFilter::Validation);
    compile::render_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("cache test"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        },
    );
    assert!(pollster::block_on(error.pop()).is_none());
    Some((cache.get_data().unwrap(), len, identity))
}

#[test]
#[ignore = "gpu"]
fn the_next_device_loads_the_pipeline_file_and_ignores_a_damaged_one() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(pipeline_cache::FILE_NAME);
    let Some((data, len, identity)) = compile_with(&path) else {
        println!("skipped: the adapter has no PIPELINE_CACHE");
        return;
    };
    assert_eq!(len, 0, "no file");
    let mut file = pipeline_cache::encode(&identity, &data);
    std::fs::write(&path, &file).unwrap();
    let (_, len, _) = compile_with(&path).unwrap();
    assert!(len > 0 && len == data.len(), "{len}");

    let last = file.len() - 1;
    file[last] ^= 1;
    std::fs::write(&path, &file).unwrap();
    assert_eq!(compile_with(&path).unwrap().1, 0, "a damaged file");
    let other = pipeline_cache::encode(&format!("{identity} 2"), &data);
    std::fs::write(&path, other).unwrap();
    assert_eq!(compile_with(&path).unwrap().1, 0, "another driver");
}
