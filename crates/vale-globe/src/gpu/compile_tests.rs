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
        let draw = Draw {
            pass: Pass::Ground,
            source: None,
            image: None,
            rivers: false,
            lines: true,
            clip: [0.0, 0.0, 8.0, 8.0],
            uniforms: Uniforms::zeroed(),
        };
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
            vector_tiles: Vec::new(),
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
fn gated<T: Send + Sync + 'static>(
    device: &wgpu::Device,
    value: T,
) -> (Compiled<T>, mpsc::Sender<()>) {
    let (go, gate) = mpsc::channel();
    let make = move || {
        gate.recv().unwrap();
        value
    };
    (Compiled::lazy(device, make), go)
}

/// Sets that share the pipelines of `sets`, whose layer pipeline of the
/// globe and edge pipelines wait for the test.
fn gated_sets(device: &wgpu::Device, sets: &Sets) -> (Sets, [mpsc::Sender<()>; 2]) {
    let core = sets.core.wait().unwrap();
    let core = Core {
        composite: core.composite.clone(),
        clear: core.clear.clone(),
        plain: core.plain.clone(),
        pyramid: core.pyramid.clone(),
    };
    let flat = sets.layers[1].wait().unwrap().clone();
    let flat_edges = sets.edges[1].wait().unwrap().clone();
    let (layer, go_layer) = gated(device, sets.layers[0].wait().unwrap().clone());
    let (edges, go_edges) = gated(device, sets.edges[0].wait().unwrap().clone());
    let gated = Sets {
        core: Compiled::start(device, move || core),
        layers: [layer, Compiled::lazy(device, move || flat)],
        edges: [edges, Compiled::lazy(device, move || flat_edges)],
    };
    gated.core.wait();
    (gated, [go_layer, go_edges])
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
    let (sets, [go, go_edges]) = gated_sets(&renderer.device.clone(), &renderer.res().sets);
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
    let (sets, [go, go_edges]) = gated_sets(&renderer.device.clone(), &renderer.res().sets);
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
