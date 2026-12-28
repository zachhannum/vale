//! The compiles of the renderer on a device that does nothing.

use std::sync::atomic::AtomicUsize;

use bytemuck::Zeroable;
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

use super::*;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const MAP: MapKey = MapKey {
    layer: LayerKey::Solo,
    generation: 1,
    kind: MapKind::Copy,
    face_size: 64,
};

struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    resources: CallbackResources,
    link: Link,
}

impl Renderer {
    fn new(flat: bool) -> Renderer {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let (link, _) = Link::new();
        let mut resources = CallbackResources::default();
        resources.insert(Resources::new(&device, FORMAT, &link, flat));
        Renderer {
            device,
            queue,
            resources,
            link,
        }
    }

    fn res(&mut self) -> &mut Resources {
        self.resources.get_mut().unwrap()
    }

    /// Runs `prepare` of a group with one ground pass that has lines.
    fn prepare(&mut self) {
        self.prepare_draw(Draw {
            pass: Pass::Ground,
            source: None,
            image: None,
            rivers: false,
            lines: true,
            clip: [0.0, 0.0, 8.0, 8.0],
            uniforms: Uniforms::zeroed(),
        });
    }

    /// Runs `prepare` of a group with one layer pass that has band edges.
    fn prepare_bands(&mut self) {
        let mut uniforms = Uniforms::zeroed();
        uniforms.edge_info[0] = 1.0;
        self.prepare_draw(Draw {
            pass: Pass::Layer(MAP.layer),
            source: Some(MAP),
            image: None,
            rivers: false,
            lines: false,
            clip: [0.0, 0.0, 8.0, 8.0],
            uniforms,
        });
    }

    fn prepare_draw(&mut self, draw: Draw) {
        let group = Group {
            target: 1,
            place: None,
            mesh: None,
            mask: None,
            draws: vec![draw],
            capture: None,
            vector: None,
            cover: None,
            cover_offset: 0.0,
            holes: None,
            pixel_grid: [0.0; 3],
            opacity: 1.0,
            cache: true,
        };
        let frame = Frame {
            format: FORMAT,
            link: self.link.clone(),
            full: None,
            copies: vec![MAP],
            details: Vec::new(),
            smooth_full: false,
            rivers: Vec::new(),
            images: Vec::new(),
            tile_layers: Vec::new(),
            extent: None,
            flat: None,
            epoch: 0,
            line_layers: Vec::new(),
        };
        let callback = GlobeCallback {
            frame: Arc::new(frame),
            job: Job::Group(Box::new(group)),
        };
        let screen = ScreenDescriptor {
            size_in_pixels: [8, 8],
            pixels_per_point: 1.0,
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let (device, queue) = (&self.device, &self.queue);
        callback.prepare(device, queue, &screen, &mut encoder, &mut self.resources);
        self.queue.submit([encoder.finish()]);
    }
}

/// A value that comes when the test sends to the channel.
fn gated<T: Send + Sync + 'static>(value: T) -> (Compiled<T>, mpsc::Sender<()>) {
    let (go, gate) = mpsc::channel();
    let make = move || {
        gate.recv().unwrap();
        value
    };
    (Compiled::lazy(make), go)
}

/// Sets that share the pipelines of `sets`. The layer pipeline of the globe,
/// the edge pipelines, the exact pipelines, and those of the cache wait for
/// the test.
fn gated_sets(sets: &Sets) -> (Sets, [mpsc::Sender<()>; 4]) {
    let core = sets.core.wait().unwrap();
    let core = Core {
        composite: core.composite.clone(),
        clear: core.clear.clone(),
        plain: core.plain.clone(),
        pyramid: core.pyramid.clone(),
    };
    let [exact, flat_exact] = [0, 1].map(|flat| {
        let exact = sets.exact[flat].wait().unwrap();
        Exact {
            layer: exact.layer.clone(),
            heights: exact.heights.clone(),
        }
    });
    let (exact, go_exact) = gated(exact);
    let (cache, go_cache) = gated(sets.cache.wait().unwrap().clone());
    let flat = sets.layers[1].wait().unwrap().clone();
    let flat_edges = sets.edges[1].wait().unwrap().clone();
    let (layer, go_layer) = gated(sets.layers[0].wait().unwrap().clone());
    let (edges, go_edges) = gated(sets.edges[0].wait().unwrap().clone());
    let gated = Sets {
        core: Compiled::start(move || core),
        layers: [layer, Compiled::lazy(move || flat)],
        edges: [edges, Compiled::lazy(move || flat_edges)],
        exact: [exact, Compiled::lazy(move || flat_exact)],
        cache,
    };
    gated.core.wait();
    (gated, [go_layer, go_edges, go_exact, go_cache])
}

#[test]
fn each_view_is_ready_after_its_sets() {
    for flat in [false, true] {
        let mut renderer = Renderer::new(flat);
        let sets = renderer.res().sets.clone();
        assert!(sets.core.wait().is_some());
        assert!(sets.layers[usize::from(flat)].wait().is_some());
        assert_eq!(renderer.link.view_state(), CompileState::Ready);
    }
}

#[test]
fn the_background_compiles_all_sets_and_brushes() {
    let mut renderer = Renderer::new(false);
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    renderer.link.set_wake(Box::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    renderer.link.request_brush(Mode::Uplift);
    let start = Instant::now();
    while StampKind::ALL
        .iter()
        .any(|k| !renderer.res().stamps.ready(*k))
    {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
    }
    let sets = renderer.res().sets.clone();
    assert!(sets.layers.iter().all(|set| set.done()));
    assert!(sets.edges.iter().all(|set| set.done()));
    assert!(sets.exact.iter().all(|set| set.done()) && sets.cache.done());
    assert!(wakes.load(Ordering::Relaxed) > 0);
    assert_eq!(renderer.link.view_state(), CompileState::Ready);
    assert!(renderer.link.takes_changes() && renderer.link.captures_ready());
    assert_eq!(renderer.link.brush_state(Mode::Uplift), CompileState::Ready);
    // With no renderer, there is no brush.
    renderer.resources.remove::<Resources>();
    assert_eq!(renderer.link.brush_state(Mode::Uplift), CompileState::Off);
}

#[test]
fn the_changes_run_before_the_layer_pipeline_and_nothing_draws() {
    let mut renderer = Renderer::new(false);
    let (sets, [go, go_edges, ..]) = gated_sets(&renderer.res().sets);
    let sets = Arc::new(sets);
    renderer.res().sets = sets.clone();
    renderer.link.push(MAP, Op::Reset(7));
    renderer.prepare();
    assert!(renderer.link.ops.lock().unwrap().is_empty());
    assert!(renderer.res().copies.contains_key(&MAP));
    assert!(renderer.res().targets.is_empty());
    assert_eq!(renderer.res().drawn, [Some(false), None]);
    go.send(()).unwrap();
    sets.layers[0].wait();
    renderer.prepare();
    assert_eq!(renderer.res().drawn, [Some(true), None]);
    assert_eq!(renderer.res().kept_stats.full, 1);
    go_edges.send(()).unwrap();
}

#[test]
fn a_kept_picture_with_no_lines_draws_again_when_their_pipelines_are_ready() {
    let mut renderer = Renderer::new(false);
    let (sets, [go, go_edges, ..]) = gated_sets(&renderer.res().sets);
    let sets = Arc::new(sets);
    renderer.res().sets = sets.clone();
    go.send(()).unwrap();
    sets.layers[0].wait();
    renderer.prepare();
    renderer.prepare();
    let stats = |r: &mut Renderer| (r.res().kept_stats.full, r.res().kept_stats.skipped);
    assert_eq!(stats(&mut renderer), (1, 1));
    // The frames go on while the lines are missing.
    assert!(compile::compiling());
    go_edges.send(()).unwrap();
    sets.edges[0].wait();
    renderer.prepare();
    renderer.prepare();
    assert_eq!(stats(&mut renderer), (2, 2));
}

#[test]
fn a_layer_with_bands_draws_before_the_large_shaders_and_again_after_the_cache() {
    let mut renderer = Renderer::new(false);
    let (sets, [go, go_edges, go_exact, go_cache]) = gated_sets(&renderer.res().sets);
    let sets = Arc::new(sets);
    renderer.res().sets = sets.clone();
    go.send(()).unwrap();
    sets.layers[0].wait();
    let misses = GROUP_MISSES.load(Ordering::Relaxed);
    renderer.prepare_bands();
    renderer.prepare_bands();
    let stats = |r: &mut Renderer| (r.res().kept_stats.full, r.res().kept_stats.skipped);
    // The picture has no edges, so the next frame draws it again.
    assert_eq!(stats(&mut renderer), (2, 0));
    assert_eq!(GROUP_MISSES.load(Ordering::Relaxed), misses);
    assert!(renderer.link.take_edges_pending() && !sets.exact[0].done());
    go_cache.send(()).unwrap();
    sets.cache.wait();
    renderer.prepare_bands();
    renderer.prepare_bands();
    assert_eq!(stats(&mut renderer), (3, 1));
    assert!(!sets.exact[0].done());
    assert_eq!(renderer.res().edge_cache.stats.cached, 2);
    go_exact.send(()).unwrap();
    go_edges.send(()).unwrap();
}
