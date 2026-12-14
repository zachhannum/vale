//! The round corners of the window on Linux. A paint callback at the end of
//! the frame erases the four corners outside the arc, so the transparent
//! window shows the desktop there.

use eframe::egui::{self, Rect};
use eframe::egui_wgpu::{self, wgpu};

/// The pipeline and the parameters of the mask.
struct Mask {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Makes the pipeline of the mask for the target of `render_state`.
pub fn attach(render_state: &egui_wgpu::RenderState) {
    let mask = Mask::new(&render_state.device, render_state.target_format);
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(mask);
}

impl Mask {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Mask {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("frame mask"),
            source: wgpu::ShaderSource::Wgsl(include_str!("frame_mask.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame mask"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frame mask"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The frame keeps one less the coverage of its color and its alpha.
        let erase = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frame mask"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: erase,
                        alpha: erase,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame mask"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame mask"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        Mask {
            pipeline,
            params,
            bind_group,
        }
    }
}

/// The callback of the mask, with the radius of the corners in points.
struct MaskCallback {
    radius: f32,
}

impl egui_wgpu::CallbackTrait for MaskCallback {
    fn timing_name(&self) -> std::borrow::Cow<'static, str> {
        "frame mask".into()
    }

    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(mask) = resources.get::<Mask>() {
            let [width, height] = screen.size_in_pixels;
            let radius = self.radius * screen.pixels_per_point;
            let params = [width as f32, height as f32, radius, 0.0];
            let bytes: Vec<u8> = params.iter().flat_map(|v| v.to_ne_bytes()).collect();
            queue.write_buffer(&mask.params, 0, &bytes);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(mask) = resources.get::<Mask>() else {
            return;
        };
        let [width, height] = info.screen_size_px;
        pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
        pass.set_scissor_rect(0, 0, width, height);
        pass.set_pipeline(&mask.pipeline);
        pass.set_bind_group(0, &mask.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Erases the corners of `screen` outside the arc of `radius` points, after
/// all other shapes of the frame.
pub fn paint(ctx: &egui::Context, screen: Rect, radius: f32) {
    if radius <= 0.0 {
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::new("desk_frame_mask"));
    let callback = egui_wgpu::Callback::new_paint_callback(screen, MaskCallback { radius });
    ctx.layer_painter(layer).add(callback);
}
