//! The glass of the cards of the iPad layout.
//!
//! A card puts a marker in the paint jobs. At the marker, egui ends its
//! render pass, and the hook makes a copy of the frame drawn so far at half
//! the size, and gives it a light blur. Then each card draws the blurred
//! copy through its glass. If the frame has clear glass, the hook also
//! copies the frame at the full size, and clear glass draws that sharp copy.
//!
//! The body of a scrolled pane is a layer: it draws into a texture of its
//! own. At the end of the layer, the hook blurs the band of the layer at
//! the top of the pane across, more toward the top. Then the veil draws the
//! layer into the pane. In the band, it blurs the layer down, and fades it
//! out toward the top edge, so the glass of the card shows through.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use crate::compile::{Compiled, render_pipeline};

/// The standard deviation of the blur of the copy, in points.
pub const BLUR_POINTS: f32 = 3.0;
/// The largest number of cards in one frame.
const MAX_CARDS: usize = 64;
/// The largest number of veils in one frame.
const MAX_VEILS: usize = 16;
/// The tag of the layer of the body of the pane `key`.
pub fn layer_tag(key: &str) -> u32 {
    egui::Id::new(("pane-layer", key)).value() as u32
}
/// The standard deviation of the blur of a veil at the top edge of a pane,
/// in points.
pub const VEIL_BLUR_POINTS: f32 = 4.0;
/// The height of the band below the rows of a pane where the blur and the
/// fade start, in points.
pub const VEIL_BAND: f32 = 32.0;

/// The band of grey of the glass: its floor and its range. A dark theme
/// uses it.
pub const DARK_TONE: [f32; 2] = [0.16, 0.19];
/// The band of grey of the glass in a light theme.
pub const LIGHT_TONE: [f32; 2] = [0.82, 0.14];

/// The band of the glass, as the bits of two `f32` values.
static TONE: AtomicU64 = AtomicU64::new(tone_bits(DARK_TONE));

const fn tone_bits(tone: [f32; 2]) -> u64 {
    ((tone[0].to_bits() as u64) << 32) | tone[1].to_bits() as u64
}

/// Sets the band of grey that the glass maps the canvas into.
pub fn set_tone(tone: [f32; 2]) {
    TONE.store(tone_bits(tone), Ordering::Relaxed);
}

/// The band of grey that the glass maps the canvas into.
pub fn tone() -> [f32; 2] {
    let bits = TONE.load(Ordering::Relaxed);
    [
        f32::from_bits((bits >> 32) as u32),
        f32::from_bits(bits as u32),
    ]
}

/// The values that the shader reads. The layout matches `backdrop.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    canvas: [f32; 4],
    copy: [f32; 4],
    blur: [f32; 4],
    band: [f32; 4],
}

/// The place of one card. The layout matches `backdrop.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    rect: [f32; 4],
    radii: [f32; 4],
    /// The pixels per point, the radius of the curve of the rim in pixels,
    /// and 1 for clear glass or 0 for the glass of a card.
    glass: [f32; 4],
    /// The capsule that joins the card: its center, then half of its size,
    /// in pixels. A width of 0: no capsule.
    blob: [f32; 4],
}

/// The textures of one screen size.
struct Targets {
    size: [u32; 2],
    /// The sharp copy of the frame.
    sharp: wgpu::TextureView,
    /// The copies at half the size: the small copy and then the blurred
    /// copy, and the target of the first blur pass.
    copy: [wgpu::TextureView; 2],
    /// The two blur passes. The first reads the small copy.
    passes: [wgpu::BindGroup; 2],
    /// Reads the blurred copy and the sharp copy.
    from_blur: wgpu::BindGroup,
}

/// The textures of the layers, at the size of the frame: the layer, and
/// its band blurred across. The layers of a frame use them in turn.
struct LayerTargets {
    size: [u32; 2],
    layer: wgpu::TextureView,
    across: wgpu::TextureView,
}

/// The pipelines of the backdrop.
struct Pipelines {
    copy: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    card: wgpu::RenderPipeline,
    layer_blur: wgpu::RenderPipeline,
    veil: wgpu::RenderPipeline,
}

/// What the hook changes in a frame.
struct State {
    pixels_per_point: f32,
    tone: [f32; 2],
    targets: Option<Targets>,
    /// True when the copies hold this frame.
    captured: bool,
    /// True when a card of this frame is clear glass, which reads the
    /// sharp copy.
    clear: bool,
    layers: Option<LayerTargets>,
    /// The number of layers that ended in this frame.
    layer_count: usize,
    /// The bind group of the veil after the last layer.
    veil: Option<wgpu::BindGroup>,
}

/// The size of the copies that the blur passes work on: half the size of
/// the frame, rounded up.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|s| s.div_ceil(2).max(1))
}

/// The part of the backdrop that the hook and the cards share.
struct Shared {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// A worker compiles them when a card first needs them. Until then,
    /// the cards show no glass.
    pipelines: Compiled<Pipelines>,
    /// The values for the cards and the copy, and for each of the two blur
    /// passes.
    globals: [wgpu::Buffer; 3],
    /// The values of each layer of a frame.
    layer_globals: Vec<wgpu::Buffer>,
    state: Mutex<State>,
}

pub struct Backdrop {
    shared: Arc<Shared>,
    /// The cards of this frame that wait for the upload.
    cards: Vec<Instance>,
    card_buffer: wgpu::Buffer,
}

/// Blurs the frame at a marker.
struct Hook(Arc<Shared>);

/// The marker that a card of this order puts before its shapes. The cards
/// of a higher order show the cards of a lower order through their glass.
pub fn marker(order: egui::Order, rect: egui::Rect) -> egui::Shape {
    let level = match order {
        egui::Order::Background => 0,
        egui::Order::Middle => 1,
        egui::Order::Foreground => 2,
        egui::Order::Tooltip => 3,
        egui::Order::Debug => 4,
    };
    egui_wgpu::BackdropLevel(level).shape(rect)
}

impl Pipelines {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> Pipelines {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        let instance = wgpu::VertexBufferLayout {
            array_stride: size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x4,
                1 => Float32x4,
                2 => Float32x4,
                3 => Float32x4
            ],
        };
        let pipeline =
            |label, vertex, fragment, blend, buffers: &[Option<wgpu::VertexBufferLayout>]| {
                render_pipeline(
                    device,
                    &wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some(vertex),
                            buffers,
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some(fragment),
                            targets: &[Some(wgpu::ColorTargetState {
                                format,
                                blend,
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: None,
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask: None,
                        cache: None,
                    },
                )
            };
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        Pipelines {
            copy: pipeline("backdrop copy", "vs_full", "fs_copy", None, &[]),
            blur: pipeline("backdrop blur", "vs_full", "fs_blur", None, &[]),
            card: pipeline(
                "backdrop card",
                "vs_card",
                "fs_card",
                over,
                &[Some(instance.clone())],
            ),
            layer_blur: pipeline("backdrop layer blur", "vs_full", "fs_layer_blur", None, &[]),
            veil: pipeline(
                "backdrop veil",
                "vs_card",
                "fs_veil",
                over,
                &[Some(instance)],
            ),
        }
    }
}

impl Backdrop {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Backdrop {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let buffer = |_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("backdrop globals"),
                size: size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = [0; 3].map(buffer);
        let layer_globals = (0..MAX_VEILS).map(buffer).collect();
        let (worker_device, worker_layout) = (device.clone(), layout.clone());
        let pipelines = Compiled::lazy(device, move || {
            Pipelines::new(&worker_device, &worker_layout, format)
        });
        let shared = Shared {
            format,
            layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("backdrop"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            pipelines,
            globals,
            layer_globals,
            state: Mutex::new(State {
                pixels_per_point: 1.0,
                tone: DARK_TONE,
                targets: None,
                captured: false,
                clear: false,
                layers: None,
                layer_count: 0,
                veil: None,
            }),
        };
        Backdrop {
            shared: Arc::new(shared),
            cards: Vec::new(),
            card_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("backdrop cards"),
                size: (MAX_CARDS * size_of::<Instance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }

    /// The hook that blurs the frame for this backdrop.
    pub fn hook(&self) -> egui_wgpu::BackdropHooks {
        egui_wgpu::BackdropHooks(Box::new(Hook(self.shared.clone())))
    }
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The bind group of the values `globals`, the texture `view` that a
    /// pass reads, and the sharp copy `sharp`.
    fn bind(
        &self,
        device: &wgpu::Device,
        globals: usize,
        view: &wgpu::TextureView,
        sharp: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals[globals].as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(sharp),
                },
            ],
        })
    }

    fn texture(&self, device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::TextureView {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop blur"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// The bind group of the values `globals`, the texture `view`, and the
    /// texture `second`.
    fn bind_layer(
        &self,
        device: &wgpu::Device,
        globals: &wgpu::Buffer,
        view: &wgpu::TextureView,
        second: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop veil"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(second),
                },
            ],
        })
    }

    fn targets(&self, device: &wgpu::Device, size: [u32; 2]) -> Targets {
        let view = |size| self.texture(device, size);
        let sharp = view(size);
        let copy = [view(half(size)), view(half(size))];
        Targets {
            size,
            passes: [
                self.bind(device, 1, &copy[0], &sharp),
                self.bind(device, 2, &copy[1], &sharp),
            ],
            from_blur: self.bind(device, 0, &copy[0], &sharp),
            sharp,
            copy,
        }
    }

    /// Makes the textures for a frame of this size, and writes the values of
    /// the shader, unless the state has them.
    fn resize(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        state: &mut State,
        size: [u32; 2],
        pixels_per_point: f32,
    ) {
        let size = size.map(|s| s.max(1));
        let same = state.targets.as_ref().is_some_and(|t| t.size == size);
        let tone = tone();
        if same && state.pixels_per_point == pixels_per_point && state.tone == tone {
            return;
        }
        state.pixels_per_point = pixels_per_point;
        state.tone = tone;
        if !same {
            state.targets = Some(self.targets(device, size));
        }
        // The blur passes work on the copies at half the size.
        let sigma = BLUR_POINTS * state.pixels_per_point;
        let [width, height] = size.map(|s| s as f32);
        let [small_width, small_height] = half(size).map(|s| s as f32);
        for (i, (buffer, direction)) in self
            .globals
            .iter()
            .zip([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]])
            .enumerate()
        {
            let (copy, sigma) = if i == 0 {
                ([width, height], sigma)
            } else {
                ([small_width, small_height], sigma * 0.5)
            };
            let globals = Globals {
                canvas: [0.0, 0.0, width, height],
                copy: [copy[0], copy[1], direction[0], direction[1]],
                blur: [sigma, tone[0], tone[1], 0.0],
                ..bytemuck::Zeroable::zeroed()
            };
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&globals));
        }
    }
}

impl egui_wgpu::BackdropHook for Hook {
    fn capture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        let shared = &*self.0;
        let Some(pipelines) = shared.pipelines.get() else {
            return;
        };
        let mut state = shared.state();
        let pixels_per_point = state.pixels_per_point;
        shared.resize(device, queue, &mut state, size, pixels_per_point);
        let targets = state.targets.as_ref().expect("set above");
        let from_frame = shared.bind(device, 0, frame, frame);
        // The values of the first blur pass give the size of the small copy.
        let small_from_frame = shared.bind(device, 1, frame, frame);
        let sharp = (
            "backdrop copy",
            &pipelines.copy,
            &from_frame,
            &targets.sharp,
        );
        let steps = [
            (
                "backdrop small copy",
                &pipelines.copy,
                &small_from_frame,
                &targets.copy[0],
            ),
            (
                "backdrop blur",
                &pipelines.blur,
                &targets.passes[0],
                &targets.copy[1],
            ),
            (
                "backdrop blur",
                &pipelines.blur,
                &targets.passes[1],
                &targets.copy[0],
            ),
        ];
        let sharp = state.clear.then_some(sharp);
        for (name, pipeline, bind_group, view) in sharp.into_iter().chain(steps) {
            let time = vale_gpu_time::pass(device, name);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: time.as_ref().map(|t| t.render()),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        state.captured = true;
    }

    fn layer_target(
        &self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        size: [u32; 2],
        _tag: u32,
    ) -> Option<wgpu::TextureView> {
        let shared = &*self.0;
        // Without the pipelines, no veil draws the layer, so the layer
        // draws into the frame.
        shared.pipelines.get()?;
        let mut state = shared.state();
        if state.layer_count >= MAX_VEILS {
            return None;
        }
        if state.layers.as_ref().is_none_or(|l| l.size != size) {
            state.layers = Some(LayerTargets {
                size,
                layer: shared.texture(device, size),
                across: shared.texture(device, size),
            });
        }
        state.layers.as_ref().map(|l| l.layer.clone())
    }

    fn layer_done(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        _tag: u32,
        rect: [f32; 4],
    ) {
        let shared = &*self.0;
        let Some(pipelines) = shared.pipelines.get() else {
            return;
        };
        let mut state = shared.state();
        state.veil = None;
        let index = state.layer_count;
        state.layer_count += 1;
        let Some(layers) = state.layers.as_ref().filter(|_| index < MAX_VEILS) else {
            return;
        };
        let buffer = &shared.layer_globals[index];
        let globals = Globals {
            canvas: [0.0, 0.0, size[0] as f32, size[1] as f32],
            copy: [size[0] as f32, size[1] as f32, 1.0, 0.0],
            blur: [0.0; 4],
            band: [
                rect[1],
                rect[3],
                VEIL_BLUR_POINTS * state.pixels_per_point,
                0.0,
            ],
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&globals));
        // The blur across, in the band only.
        let top = rect[1].max(0.0).floor() as u32;
        let bottom = (rect[3].ceil() as u32).min(size[1]);
        if bottom > top {
            let time = vale_gpu_time::pass(device, "veil blur");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop veil"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &layers.across,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: time.as_ref().map(|t| t.render()),
                ..Default::default()
            });
            pass.set_scissor_rect(0, top, size[0], bottom - top);
            pass.set_pipeline(&pipelines.layer_blur);
            let blur = shared.bind_layer(device, buffer, &layers.layer, &layers.layer);
            pass.set_bind_group(0, &blur, &[]);
            pass.draw(0..3, 0..1);
        }
        state.veil = Some(shared.bind_layer(device, buffer, &layers.layer, &layers.across));
    }
}

/// The glass of one card. egui calls it inside its own render pass.
pub struct CardCallback {
    format: wgpu::TextureFormat,
    place: Instance,
    /// True for a veil, which draws the layer that ended last.
    veil: bool,
    /// The index of the card in the buffer of this frame.
    index: AtomicU32,
}

/// The radius of the curve of the rim of clear glass with a flat middle, as
/// a part of the radius of its corners. The content below the middle stays
/// easy to read.
pub const FLAT_RIM: f32 = 0.4;
/// The rim of clear glass that is curved across its whole face.
pub const DOME_RIM: f32 = 1.0;

/// The distance in points over which a card and its capsule join.
/// It is `JOIN` in `backdrop.wgsl`.
pub const JOIN: f32 = 10.0;

/// The shape that draws the glass in the rounded rectangle of a card.
/// `blob`: a capsule that joins the card with a smooth outline.
pub fn card_shape(
    format: wgpu::TextureFormat,
    rect: egui::Rect,
    radius: egui::CornerRadius,
    pixels_per_point: f32,
    blob: Option<egui::Rect>,
) -> egui::PaintCallback {
    glass_shape(format, rect, radius, pixels_per_point, blob, None)
}

/// The shape that draws clear glass in the rounded rectangle of a small
/// control, such as the knob of a slider. It keeps the colors below it.
/// `rim` is the radius of the curve of its rim, as a part of the radius of
/// its corners: `FLAT_RIM` or `DOME_RIM`.
pub fn clear_shape(
    format: wgpu::TextureFormat,
    rect: egui::Rect,
    radius: egui::CornerRadius,
    pixels_per_point: f32,
    rim: f32,
) -> egui::PaintCallback {
    glass_shape(format, rect, radius, pixels_per_point, None, Some(rim))
}

fn glass_shape(
    format: wgpu::TextureFormat,
    rect: egui::Rect,
    radius: egui::CornerRadius,
    pixels_per_point: f32,
    blob: Option<egui::Rect>,
    // The rim of clear glass, or none for the glass of a card.
    rim: Option<f32>,
) -> egui::PaintCallback {
    let center = rect.center() * pixels_per_point;
    let half = rect.size() * 0.5 * pixels_per_point;
    let clear = rim.is_some();
    let rim = rim.unwrap_or(1.0);
    let radii = [radius.nw, radius.ne, radius.sw, radius.se];
    let callback = CardCallback {
        format,
        place: Instance {
            rect: [center.x, center.y, half.x, half.y],
            radii: radii.map(|r| f32::from(r) * pixels_per_point),
            glass: [
                pixels_per_point,
                f32::from(radii.into_iter().max().unwrap_or(0)) * pixels_per_point * rim,
                f32::from(u8::from(clear)),
                0.0,
            ],
            blob: blob.map_or([0.0; 4], |b| {
                let center = b.center() * pixels_per_point;
                let half = b.size() * 0.5 * pixels_per_point;
                [center.x, center.y, half.x, half.y]
            }),
        },
        index: AtomicU32::new(u32::MAX),
        veil: false,
    };
    egui_wgpu::Callback::new_paint_callback(paint_rect(rect, blob), callback)
}

/// The marker that starts the layer `tag` of the body of a pane at `rect`,
/// before the body.
pub fn layer_start_shape(tag: u32, rect: egui::Rect) -> egui::Shape {
    egui_wgpu::BackdropLayer::start(tag).shape(rect)
}

/// The shapes that end the layer `tag` of the body of a pane at `rect`, and
/// draw it with its veil: the marker and the veil. In `band`, at the top of
/// the pane, the body blurs and fades out more toward the top. `fade` from 0
/// to 1 shows the veil, and `dim` is how much of the body goes at the top
/// edge: 0 for none of it, 1 for all of it. `card`: the rounded rectangle
/// of the card of the pane, outside which the body does not show.
#[allow(clippy::too_many_arguments)]
pub fn veil_shapes(
    format: wgpu::TextureFormat,
    tag: u32,
    rect: egui::Rect,
    band: egui::Rect,
    pixels_per_point: f32,
    fade: f32,
    dim: f32,
    card: Option<(egui::Rect, egui::CornerRadius)>,
) -> [egui::Shape; 2] {
    let center = rect.center() * pixels_per_point;
    let half = rect.size() * 0.5 * pixels_per_point;
    let (radii, blob) = card.map_or(([0.0; 4], [0.0; 4]), |(card, radius)| {
        let center = card.center() * pixels_per_point;
        let half = card.size() * 0.5 * pixels_per_point;
        let radii = [radius.nw, radius.ne, radius.sw, radius.se];
        (
            radii.map(|r| f32::from(r) * pixels_per_point),
            [center.x, center.y, half.x, half.y],
        )
    });
    let callback = CardCallback {
        format,
        place: Instance {
            rect: [center.x, center.y, half.x, half.y],
            radii,
            glass: [pixels_per_point, fade, dim, 0.0],
            blob,
        },
        index: AtomicU32::new(u32::MAX),
        veil: true,
    };
    [
        egui_wgpu::BackdropLayer::end(tag).shape(band),
        egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(rect, callback)),
    ]
}

/// The rect that the shape of a card and its capsule covers.
pub fn paint_rect(rect: egui::Rect, blob: Option<egui::Rect>) -> egui::Rect {
    blob.map_or(rect, |b| rect.union(b.expand(JOIN)))
}

impl egui_wgpu::CallbackTrait for CardCallback {
    fn timing_name(&self) -> std::borrow::Cow<'static, str> {
        if self.veil {
            "veil".into()
        } else if self.place.glass[2] > 0.5 {
            "glass clear".into()
        } else {
            "glass card".into()
        }
    }

    /// The first card of a frame sets up the backdrop and its hook, and
    /// makes the textures for the size of the screen.
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let stale = resources
            .get::<Backdrop>()
            .is_none_or(|b| b.shared.format != self.format);
        if stale {
            let backdrop = Backdrop::new(device, self.format);
            resources.insert(backdrop.hook());
            resources.insert(backdrop);
        }
        let backdrop: &mut Backdrop = resources.get_mut().expect("inserted above");
        if backdrop.cards.is_empty() {
            let shared = &backdrop.shared;
            let mut state = shared.state();
            let (size, pixels_per_point) = (
                screen_descriptor.size_in_pixels,
                screen_descriptor.pixels_per_point,
            );
            shared.resize(device, queue, &mut state, size, pixels_per_point);
            state.captured = false;
            state.clear = false;
            state.layer_count = 0;
            state.veil = None;
        }
        if !self.veil && self.place.glass[2] > 0.5 {
            backdrop.shared.state().clear = true;
        }
        let index = backdrop.cards.len();
        if index < MAX_CARDS {
            backdrop.cards.push(self.place);
            self.index.store(index as u32, Ordering::Relaxed);
        }
        Vec::new()
    }

    /// The first card of a frame uploads the places of all cards.
    fn finish_prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(backdrop) = resources.get_mut::<Backdrop>()
            && !backdrop.cards.is_empty()
        {
            let bytes = bytemuck::cast_slice(&backdrop.cards);
            queue.write_buffer(&backdrop.card_buffer, 0, bytes);
            backdrop.cards.clear();
        }
        Vec::new()
    }

    /// egui calls it after the hook copied the frame below the card.
    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let index = self.index.load(Ordering::Relaxed);
        let Some(backdrop) = resources.get::<Backdrop>().filter(|_| index != u32::MAX) else {
            return;
        };
        let shared = &backdrop.shared;
        let Some(pipelines) = shared.pipelines.get() else {
            return;
        };
        let state = shared.state();
        let Some(targets) = state.targets.as_ref().filter(|_| state.captured) else {
            return;
        };
        if self.veil {
            let Some(veil) = state.veil.as_ref() else {
                return;
            };
            pass.set_pipeline(&pipelines.veil);
            pass.set_bind_group(0, veil, &[]);
        } else {
            pass.set_pipeline(&pipelines.card);
            pass.set_bind_group(0, &targets.from_blur, &[]);
        }
        pass.set_vertex_buffer(0, backdrop.card_buffer.slice(..));
        pass.draw(0..3, index..index + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_copies_have_half_the_size() {
        assert_eq!(half([2732, 2048]), [1366, 1024]);
        assert_eq!(half([1179, 2556]), [590, 1278]);
        assert_eq!(half([1, 1]), [1, 1]);
    }

    #[test]
    fn the_band_of_the_glass_keeps_its_values() {
        assert_eq!(DARK_TONE, [0.16, 0.19]);
        assert_eq!(LIGHT_TONE, [0.82, 0.14]);
        let bits = tone_bits(LIGHT_TONE);
        assert_eq!(f32::from_bits((bits >> 32) as u32), 0.82);
        assert_eq!(f32::from_bits(bits as u32), 0.14);
    }

    #[test]
    fn the_shader_reads_the_band_from_the_globals() {
        let shader = include_str!("backdrop.wgsl");
        assert!(shader.contains("g.blur.y + g.blur.z * color"));
        assert!(!shader.contains("const FLOOR"));
    }
}
