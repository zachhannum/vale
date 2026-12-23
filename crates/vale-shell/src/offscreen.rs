//! The rendering of the UI into an image, without a window and without a
//! test harness.

use std::time::Duration;

use eframe::egui::{ClippedPrimitive, Context, FullOutput, TexturesDelta};
use eframe::egui_wgpu::{
    BackdropTarget, PassTimers, RenderState, Renderer, ScreenDescriptor, wgpu,
};

/// The longest wait for the GPU.
const WAIT: Duration = Duration::from_secs(120);

/// The pixels of one frame, in RGBA, row by row.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Gives the textures of a frame to the renderer.
fn set_textures(state: &RenderState, renderer: &mut Renderer, delta: &mut TexturesDelta) {
    for (id, images) in delta.set.drain() {
        for image in images {
            renderer.update_texture(&state.device, &state.queue, id, &image);
        }
    }
}

/// Renders frames of the UI as the window does. The render passes split at
/// the backdrop markers, and the pass timers time them.
pub struct Offscreen {
    state: RenderState,
    /// The target of the frames.
    target: Option<wgpu::Texture>,
}

impl Offscreen {
    pub fn new(state: RenderState) -> Offscreen {
        Offscreen {
            state,
            target: None,
        }
    }

    /// Renders a frame with its changes of the textures, and does not wait
    /// for the GPU.
    pub fn paint(&mut self, ctx: &Context, output: FullOutput) {
        let FullOutput {
            shapes,
            mut textures_delta,
            pixels_per_point,
            ..
        } = output;
        let shapes = ctx.tessellate(shapes, pixels_per_point);
        set_textures(
            &self.state,
            &mut self.state.renderer.write(),
            &mut textures_delta,
        );
        self.paint_shapes(ctx, &shapes, pixels_per_point);
        let mut renderer = self.state.renderer.write();
        for id in textures_delta.free.drain() {
            renderer.free_texture(&id);
        }
    }

    /// Renders the shapes of a frame. The renderer holds their textures.
    pub fn paint_shapes(&mut self, ctx: &Context, shapes: &[ClippedPrimitive], ppp: f32) {
        let RenderState { device, queue, .. } = &self.state;
        let size = ctx.viewport_rect().size() * ppp;
        let (width, height) = (size.x.round() as u32, size.y.round() as u32);
        let screen = ScreenDescriptor {
            pixels_per_point: ppp,
            size_in_pixels: [width, height],
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut renderer = self.state.renderer.write();
        let buffers = renderer.update_buffers(device, queue, &mut encoder, shapes, &screen);
        let old = self.target.take();
        let same = old.filter(|t| (t.width(), t.height()) == (width, height));
        let texture = same.unwrap_or_else(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("screen"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.state.target_format,
                // The hook of the backdrop reads the texture.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let view = texture.create_view(&Default::default());
        let target = BackdropTarget {
            view: &view,
            resolve_target: None,
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            depth_stencil: None,
        };
        renderer.render_with_backdrops(device, queue, &mut encoder, &target, shapes, &screen);
        if let Some(timers) = renderer.callback_resources.get::<PassTimers>() {
            timers.0.end_frame(&mut encoder);
        }
        drop(renderer);
        queue.submit(buffers.into_iter().chain([encoder.finish()]));
        self.target = Some(texture);
    }

    /// Reads the last frame. It waits for the GPU.
    pub fn read(&self) -> Result<Picture, String> {
        let RenderState { device, queue, .. } = &self.state;
        let texture = self.target.as_ref().ok_or("no frame")?;
        let (width, height) = (texture.width(), texture.height());
        // Each row of the copy is a multiple of 256 bytes.
        let row = 4 * width;
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen"),
            size: u64::from(padded * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        let index = queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| drop(sender.send(r)));
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(WAIT),
            })
            .map_err(|e| format!("PollError: {e}"))?;
        receiver
            .recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let rows = data.chunks_exact(padded as usize);
        Ok(Picture {
            width,
            height,
            pixels: rows.flat_map(|r| &r[..row as usize]).copied().collect(),
        })
    }
}
