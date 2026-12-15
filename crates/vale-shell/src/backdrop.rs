//! The glass of the cards of the iPad layout.
//!
//! A card puts a marker in the paint jobs. At the marker, egui ends its
//! render pass, and the hook makes a copy of the frame drawn so far at half
//! the size, and gives it a light blur. Then each card draws the blurred
//! copy through its glass. If the frame has clear glass, the hook also
//! copies the frame at the full size, and clear glass draws that sharp copy.
//!
//! A veil blurs and fades the content of a pane where it goes under the
//! header. It puts a region marker in the paint jobs. At the marker, the hook
//! copies only that region at half the size, and blurs it more toward its
//! top. Then the veil draws the blurred region and fades it to the glass.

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
/// The standard deviation of the blur of a veil over the rows of a pane, in
/// points.
pub const VEIL_BLUR_POINTS: f32 = 8.0;
/// The height of the band below the rows of a pane, where the veil fades
/// out, in points.
pub const VEIL_BAND: f32 = 20.0;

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
    region: [f32; 4],
    band: [f32; 4],
    limit: [f32; 4],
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

/// The two textures that a veil blurs its region in, at half the size of
/// the region or larger.
struct RegionTargets {
    size: [u32; 2],
    views: [wgpu::TextureView; 2],
}

/// The pipelines of the backdrop.
struct Pipelines {
    copy: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    card: wgpu::RenderPipeline,
    region_copy: wgpu::RenderPipeline,
    region_blur: wgpu::RenderPipeline,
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
    region: Option<RegionTargets>,
    /// The number of regions that the hook captured in this frame.
    regions: usize,
    /// The bind group of the veil after the last region capture.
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
    /// The values of each region of a frame: for the copy and the veil, and
    /// for each of the two blur passes.
    region_globals: Vec<[wgpu::Buffer; 3]>,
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
            region_copy: pipeline(
                "backdrop region copy",
                "vs_full",
                "fs_region_copy",
                None,
                &[],
            ),
            region_blur: pipeline(
                "backdrop region blur",
                "vs_full",
                "fs_region_blur",
                None,
                &[],
            ),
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
        let region_globals = (0..MAX_VEILS).map(|_| [0; 3].map(buffer)).collect();
        let (worker_device, worker_layout) = (device.clone(), layout.clone());
        let pipelines =
            Compiled::lazy(move || Pipelines::new(&worker_device, &worker_layout, format));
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
            region_globals,
            state: Mutex::new(State {
                pixels_per_point: 1.0,
                tone: DARK_TONE,
                targets: None,
                captured: false,
                clear: false,
                region: None,
                regions: 0,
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
    fn bind_region(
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

    fn capture_region(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        size: [u32; 2],
        rect: [f32; 4],
    ) {
        let shared = &*self.0;
        let Some(pipelines) = shared.pipelines.get() else {
            return;
        };
        let mut state = shared.state();
        state.veil = None;
        let index = state.regions;
        if !state.captured || index >= MAX_VEILS {
            return;
        }
        state.regions += 1;
        let Some(place) = region_place(rect, size) else {
            return;
        };
        let grow = state
            .region
            .as_ref()
            .is_none_or(|r| r.size[0] < place.size[0] || r.size[1] < place.size[1]);
        if grow {
            // The textures grow in steps, so that a pane that changes its
            // size does not make new textures in each frame.
            let old = state.region.as_ref().map_or([0, 0], |r| r.size);
            let size = [0, 1].map(|i| place.size[i].max(old[i]).next_multiple_of(64));
            state.region = Some(RegionTargets {
                size,
                views: [shared.texture(device, size), shared.texture(device, size)],
            });
        }
        let region = state.region.as_ref().expect("set above");
        let tone = state.tone;
        let sigma = VEIL_BLUR_POINTS * state.pixels_per_point * 0.5;
        // The blur is full down to the rows, and it fades out below them.
        let fade_top =
            place.limit[1].max(place.limit[3] - VEIL_BAND * state.pixels_per_point * 0.5);
        let buffers = &shared.region_globals[index];
        for (buffer, direction) in buffers.iter().zip([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]) {
            let globals = Globals {
                canvas: [0.0, 0.0, size[0] as f32, size[1] as f32],
                copy: [
                    region.size[0] as f32,
                    region.size[1] as f32,
                    direction[0],
                    direction[1],
                ],
                blur: [0.0, tone[0], tone[1], 0.0],
                region: [
                    place.origin[0],
                    place.origin[1],
                    half(size)[0] as f32,
                    half(size)[1] as f32,
                ],
                band: [fade_top, place.limit[3], sigma, 0.0],
                limit: place.limit,
            };
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&globals));
        }
        let Some(targets) = state.targets.as_ref() else {
            return;
        };
        let [a, b] = &region.views;
        let steps = [
            (
                "veil copy",
                &pipelines.region_copy,
                shared.bind_region(device, &buffers[0], frame, frame),
                a,
            ),
            (
                "veil blur",
                &pipelines.region_blur,
                shared.bind_region(device, &buffers[1], a, a),
                b,
            ),
            (
                "veil blur",
                &pipelines.region_blur,
                shared.bind_region(device, &buffers[2], b, b),
                a,
            ),
        ];
        for (name, pipeline, bind_group, view) in &steps {
            let time = vale_gpu_time::pass(device, name);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop veil"),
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
            let [width, height] = place.size;
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, width, height);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        state.veil = Some(shared.bind_region(device, &buffers[0], a, &targets.copy[0]));
    }
}

/// Where a region of the frame goes in the textures of a veil, in the
/// pixels of the copy at half the size.
#[derive(Debug, PartialEq)]
struct RegionPlace {
    /// The place in the copy of the top left pixel of the textures.
    origin: [f32; 2],
    /// The part of the textures that the region covers, in pixels.
    size: [u32; 2],
    /// The region in the textures: left, top, right, bottom.
    limit: [f32; 4],
}

/// The place of the region `rect` of a frame of the size `size`, both in
/// pixels. None if the region is empty.
fn region_place(rect: [f32; 4], size: [u32; 2]) -> Option<RegionPlace> {
    let small = half(size).map(|s| s as f32);
    let low = [rect[0], rect[1]].map(|v| (v * 0.5).floor().max(0.0));
    let high = [
        (rect[2] * 0.5).ceil().min(small[0]),
        (rect[3] * 0.5).ceil().min(small[1]),
    ];
    if high[0] <= low[0] || high[1] <= low[1] {
        return None;
    }
    Some(RegionPlace {
        origin: low,
        size: [(high[0] - low[0]) as u32, (high[1] - low[1]) as u32],
        limit: [
            rect[0] * 0.5 - low[0],
            rect[1] * 0.5 - low[1],
            rect[2].min(size[0] as f32) * 0.5 - low[0],
            rect[3].min(size[1] as f32) * 0.5 - low[1],
        ],
    })
}

/// The glass of one card. egui calls it inside its own render pass.
pub struct CardCallback {
    format: wgpu::TextureFormat,
    place: Instance,
    /// True for a veil, which draws the region of the last region marker.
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

/// The shapes of a veil over the band `rect` at the top of a pane: the
/// region marker and the veil. The content blurs and fades in full over
/// the rows of the pane, and less over the `VEIL_BAND` at the bottom. `fade` from 0 to 1 shows the veil, and
/// `dim` is how much of the content goes at the top: 0 for none of it, 1
/// for all of it. `card`: the rounded rectangle of the card of the pane,
/// outside which the veil draws nothing.
pub fn veil_shapes(
    format: wgpu::TextureFormat,
    rect: egui::Rect,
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
            glass: [pixels_per_point, fade, dim, VEIL_BAND * pixels_per_point],
            blob,
        },
        index: AtomicU32::new(u32::MAX),
        veil: true,
    };
    [
        egui_wgpu::BackdropRegion::shape(rect),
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
            state.regions = 0;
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
    fn a_region_takes_the_pixels_of_the_copy_that_it_touches() {
        let place = region_place([11.0, 20.0, 31.0, 60.0], [100, 50]).unwrap();
        assert_eq!(place.origin, [5.0, 10.0]);
        // The bottom is cut at the bottom of the frame.
        assert_eq!(place.size, [11, 15]);
        assert_eq!(place.limit, [0.5, 0.0, 10.5, 15.0]);
        assert_eq!(region_place([10.0, 10.0, 10.0, 20.0], [100, 50]), None);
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
