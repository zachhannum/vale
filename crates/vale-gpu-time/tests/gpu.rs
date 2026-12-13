//! The timer on a GPU with timestamp queries.

use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing_subscriber::layer::SubscriberExt;

type Log = Vec<(String, Option<String>)>;

/// The message and the `pass` field of each event.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Log>>);

#[derive(Default)]
struct Fields {
    message: String,
    pass: Option<String>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_owned(),
            "pass" => self.pass = Some(value.to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "pass" => self.pass = Some(format!("{value:?}")),
            _ => {}
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Events {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        self.0.lock().unwrap().push((fields.message, fields.pass));
    }
}

fn device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("the GPU tests need a wgpu adapter");
    assert!(
        adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY),
        "the adapter has no timestamp queries"
    );
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    }))
    .expect("the adapter gives a device")
}

fn frame(device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView) {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    for name in ["first", "second"] {
        let time = vale_gpu_time::pass(device, name).expect("a trace runs");
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(name),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLUE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(time.render()),
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    vale_gpu_time::end_frame(&mut encoder);
    queue.submit([encoder.finish()]);
}

#[test]
#[ignore = "gpu"]
fn passes_give_events() {
    let events = Events::default();
    let _trace =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(events.clone()));
    let (device, queue) = device();
    vale_gpu_time::install(&device, &queue);
    assert!(vale_gpu_time::supported());
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    frame(&device, &queue, &view);
    // The second frame maps the timestamps of the first frame.
    frame(&device, &queue, &view);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

    let events = events.0.lock().unwrap();
    for name in ["first", "second"] {
        assert!(
            events
                .iter()
                .any(|(message, pass)| message == "gpu.pass" && pass.as_deref() == Some(name)),
            "no gpu.pass event for {name}: {events:?}"
        );
    }
    assert!(events.iter().any(|(message, _)| message == "gpu.frame"));
}
