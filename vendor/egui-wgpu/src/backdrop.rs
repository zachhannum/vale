//! Backdrop markers: points in the paint jobs where the frame is split into render passes,
//! so that a hook can read the image drawn so far.

use crate::{Renderer, ScreenDescriptor};

/// A marker in the paint jobs. Use it as the callback of an [`epaint::PaintCallback`].
///
/// [`Renderer::render_with_backdrops`] ends the render pass at a marker, calls the
/// [`BackdropHook`], and starts a new pass. It ignores a marker whose level is at or below the
/// level of the last capture in the frame. A marker draws nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackdropLevel(pub u32);

impl BackdropLevel {
    /// A paint callback that holds this marker.
    pub fn paint_callback(self, rect: epaint::Rect) -> epaint::PaintCallback {
        epaint::PaintCallback {
            rect,
            callback: std::sync::Arc::new(self),
        }
    }

    /// A shape that holds this marker.
    pub fn shape(self, rect: epaint::Rect) -> epaint::Shape {
        epaint::Shape::Callback(self.paint_callback(rect))
    }
}

/// Reads the image that the frame drew up to a [`BackdropLevel`] marker.
pub trait BackdropHook: Send + Sync {
    /// Records commands that read `frame`. `frame` has the usage `TEXTURE_BINDING`, and
    /// `size` is its size in pixels. The frame continues in a new render pass after this call.
    fn capture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        size: [u32; 2],
    );
}

/// The hook of the markers, in [`Renderer::callback_resources`]. Without it, markers are
/// ignored.
pub struct BackdropHooks(pub Box<dyn BackdropHook>);

/// The target of [`Renderer::render_with_backdrops`].
pub struct BackdropTarget<'a> {
    /// The view that the passes draw into. With MSAA, this is the multisampled view.
    pub view: &'a wgpu::TextureView,

    /// With MSAA, the single-sample view that each pass resolves into.
    ///
    /// The hook reads this view, or `view` if there is none. That view needs the usage
    /// `TEXTURE_BINDING` if a hook is registered.
    pub resolve_target: Option<&'a wgpu::TextureView>,

    /// The load operation of the color in the first pass. Later passes load.
    pub load: wgpu::LoadOp<wgpu::Color>,

    /// The depth-stencil view and its format. The first pass clears it.
    pub depth_stencil: Option<(&'a wgpu::TextureView, wgpu::TextureFormat)>,
}

impl Renderer {
    /// Draws `paint_jobs` in order in one or more render passes on `target`, and splits the
    /// passes at [`BackdropLevel`] markers.
    ///
    /// At a marker with a level above the level of the last capture in this frame, the pass
    /// ends, the [`BackdropHook`] in [`BackdropHooks`] is called, and a new pass starts with
    /// [`wgpu::LoadOp::Load`].
    ///
    /// # Panic
    /// Always ensure that [`Renderer::update_buffers`] has been called before.
    pub fn render_with_backdrops(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &BackdropTarget<'_>,
        paint_jobs: &[epaint::ClippedPrimitive],
        screen_descriptor: &ScreenDescriptor,
    ) {
        profiling::function_scope!();

        let hook = self.callback_resources.get::<BackdropHooks>();
        let timers = self.callback_resources.get::<crate::PassTimers>();
        let splits = if hook.is_some() {
            backdrop_splits(paint_jobs)
        } else {
            Vec::new()
        };
        let split = timers.is_some_and(|timers| timers.0.split_frame());
        let parts = parts(paint_jobs, &splits, split);

        let frame = target.resolve_target.unwrap_or(target.view);
        let mut cursor = self.buffer_cursor();
        for (i, part) in parts.iter().enumerate() {
            let first = i == 0;
            let last = i + 1 == parts.len();
            let timed = timers.and_then(|timers| timers.pass(device, &part.name));
            let render_pass = begin_pass(encoder, target, first, last, timed.as_ref());
            self.render_jobs(
                &mut render_pass.forget_lifetime(),
                &paint_jobs[part.start..part.end],
                screen_descriptor,
                &mut cursor,
            );
            if let (true, Some(hook)) = (part.capture, hook) {
                hook.0.capture(
                    device,
                    queue,
                    encoder,
                    frame,
                    screen_descriptor.size_in_pixels,
                );
            }
        }
    }
}

/// One render pass of a frame: the paint jobs `start..end`, its name in a trace, and whether
/// the hook captures the frame after it.
#[derive(Debug, PartialEq)]
struct Part {
    start: usize,
    end: usize,
    name: std::borrow::Cow<'static, str>,
    capture: bool,
}

/// The render passes of a frame. The passes end at the markers in `splits`, which they skip.
/// With `split`, each paint callback is also a pass of its own, with the name of the
/// callback, and each run of other jobs between them is a pass named "egui ui".
fn parts(paint_jobs: &[epaint::ClippedPrimitive], splits: &[usize], split: bool) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut start = 0;
    for pass in 0..=splits.len() {
        let end = splits.get(pass).copied().unwrap_or(paint_jobs.len());
        let capture = pass < splits.len();
        let first = parts.len();
        if split {
            let mut run = start;
            for i in start..end {
                let epaint::Primitive::Callback(callback) = &paint_jobs[i].primitive else {
                    continue;
                };
                let Some(callback) = callback.callback.downcast_ref::<crate::Callback>() else {
                    continue;
                };
                if run < i {
                    parts.push(Part {
                        start: run,
                        end: i,
                        name: "egui ui".into(),
                        capture: false,
                    });
                }
                parts.push(Part {
                    start: i,
                    end: i + 1,
                    name: callback.timing_name(),
                    capture: false,
                });
                run = i + 1;
            }
            if run < end {
                parts.push(Part {
                    start: run,
                    end,
                    name: "egui ui".into(),
                    capture: false,
                });
            }
        }
        if parts.len() == first {
            parts.push(Part {
                start,
                end,
                name: "egui".into(),
                capture: false,
            });
        }
        if let Some(part) = parts.last_mut() {
            part.capture = capture;
        }
        // Skip the marker.
        start = end + 1;
    }
    parts
}

/// Whether the paint jobs hold a [`BackdropLevel`] marker.
pub(crate) fn has_marker(paint_jobs: &[epaint::ClippedPrimitive]) -> bool {
    paint_jobs.iter().any(|job| {
        matches!(&job.primitive, epaint::Primitive::Callback(callback)
            if callback.callback.is::<BackdropLevel>())
    })
}

/// The indices of the markers that split the passes.
fn backdrop_splits(paint_jobs: &[epaint::ClippedPrimitive]) -> Vec<usize> {
    let mut splits = Vec::new();
    let mut captured: Option<u32> = None;
    for (i, job) in paint_jobs.iter().enumerate() {
        let epaint::Primitive::Callback(callback) = &job.primitive else {
            continue;
        };
        let Some(BackdropLevel(level)) = callback.callback.downcast_ref::<BackdropLevel>() else {
            continue;
        };
        if captured.is_none_or(|c| *level > c) {
            captured = Some(*level);
            splits.push(i);
        }
    }
    splits
}

fn begin_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    target: &BackdropTarget<'_>,
    first: bool,
    last: bool,
    timed: Option<&crate::pass_timer::TimedPass>,
) -> wgpu::RenderPass<'e> {
    let color_load = if first {
        target.load
    } else {
        wgpu::LoadOp::Load
    };
    // The depth buffer is not needed after the last pass. (Discarding it can improve
    // performance on tiling GPUs.)
    let depth_store = if last {
        wgpu::StoreOp::Discard
    } else {
        wgpu::StoreOp::Store
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("egui_render"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target.view,
            resolve_target: target.resolve_target,
            ops: wgpu::Operations {
                load: color_load,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: target.depth_stencil.map(|(view, format)| {
            wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: format.has_depth_aspect().then_some(wgpu::Operations {
                    load: if first {
                        wgpu::LoadOp::Clear(1.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: depth_store,
                }),
                stencil_ops: format.has_stencil_aspect().then_some(wgpu::Operations {
                    load: if first {
                        wgpu::LoadOp::Clear(0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: depth_store,
                }),
            }
        }),
        timestamp_writes: timed.map(crate::pass_timer::TimedPass::writes),
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str);

    impl crate::CallbackTrait for Named {
        fn timing_name(&self) -> std::borrow::Cow<'static, str> {
            self.0.into()
        }

        fn paint(
            &self,
            _info: epaint::PaintCallbackInfo,
            _render_pass: &mut wgpu::RenderPass<'static>,
            _callback_resources: &crate::CallbackResources,
        ) {
        }
    }

    fn job(primitive: epaint::Primitive) -> epaint::ClippedPrimitive {
        epaint::ClippedPrimitive {
            clip_rect: epaint::Rect::EVERYTHING,
            primitive,
        }
    }

    fn mesh() -> epaint::ClippedPrimitive {
        job(epaint::Primitive::Mesh(epaint::Mesh::default()))
    }

    fn callback(name: &'static str) -> epaint::ClippedPrimitive {
        let rect = epaint::Rect::EVERYTHING;
        job(epaint::Primitive::Callback(
            crate::Callback::new_paint_callback(rect, Named(name)),
        ))
    }

    fn marker() -> epaint::ClippedPrimitive {
        job(epaint::Primitive::Callback(
            BackdropLevel(1).paint_callback(epaint::Rect::EVERYTHING),
        ))
    }

    fn summary(parts: &[Part]) -> Vec<(usize, usize, &str, bool)> {
        parts
            .iter()
            .map(|p| (p.start, p.end, p.name.as_ref(), p.capture))
            .collect()
    }

    #[test]
    fn a_frame_that_does_not_split_has_one_pass_for_each_marker() {
        let jobs = [mesh(), callback("globe"), marker(), mesh()];
        let parts = parts(&jobs, &backdrop_splits(&jobs), false);
        assert_eq!(
            summary(&parts),
            [(0, 2, "egui", true), (3, 4, "egui", false)]
        );
    }

    #[test]
    fn a_split_frame_has_one_pass_for_each_callback_and_each_run_between() {
        let jobs = [
            mesh(),
            callback("ground"),
            callback("layer"),
            mesh(),
            marker(),
            callback("card"),
        ];
        let parts = parts(&jobs, &backdrop_splits(&jobs), true);
        assert_eq!(
            summary(&parts),
            [
                (0, 1, "egui ui", false),
                (1, 2, "ground", false),
                (2, 3, "layer", false),
                (3, 4, "egui ui", true),
                (5, 6, "card", false),
            ]
        );
    }

    #[test]
    fn an_empty_part_before_a_marker_keeps_its_capture() {
        let jobs = [marker(), mesh()];
        let parts = parts(&jobs, &backdrop_splits(&jobs), true);
        assert_eq!(
            summary(&parts),
            [(0, 0, "egui", true), (1, 2, "egui ui", false)]
        );
    }
}
