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

/// A marker in the paint jobs that starts or ends a layer: a run of paint jobs that draws into
/// a texture of its own. Use it as the callback of an [`epaint::PaintCallback`].
///
/// The jobs between a start marker and the next end marker with the same tag draw into the
/// texture that [`BackdropHook::layer_target`] gives, which starts transparent. After the end
/// marker, [`BackdropHook::layer_done`] is called, and the frame continues in a new pass. A
/// paint callback after the end marker can draw the texture into the frame.
///
/// Without a texture, and in a frame with MSAA or a depth buffer, the jobs draw into the
/// frame. A start marker with no end marker after it does nothing, and so do level markers
/// inside a layer. A marker draws nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackdropLayer {
    /// The tag that pairs a start marker with its end marker.
    pub tag: u32,
    /// True for the end marker.
    pub end: bool,
}

impl BackdropLayer {
    /// The marker that starts the layer `tag`.
    pub fn start(tag: u32) -> Self {
        Self { tag, end: false }
    }

    /// The marker that ends the layer `tag`.
    pub fn end(tag: u32) -> Self {
        Self { tag, end: true }
    }

    /// A shape that holds this marker. The rect of the end marker goes to
    /// [`BackdropHook::layer_done`].
    pub fn shape(self, rect: epaint::Rect) -> epaint::Shape {
        epaint::Shape::Callback(epaint::PaintCallback {
            rect,
            callback: std::sync::Arc::new(self),
        })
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

    /// The texture that the layer `tag` draws into, or none to draw the layer into the frame.
    /// The texture has the size `size` and the format of the frame, and the usage
    /// `RENDER_ATTACHMENT`.
    fn layer_target(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        tag: u32,
    ) -> Option<wgpu::TextureView> {
        let _ = (device, queue, size, tag);
        None
    }

    /// Records commands after the layer `tag` drew into its texture. `rect` is the rect of the
    /// end marker in pixels: the left, the top, the right, and the bottom.
    #[allow(clippy::too_many_arguments)]
    fn layer_done(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        tag: u32,
        rect: [f32; 4],
    ) {
        let _ = (device, queue, encoder, size, tag, rect);
    }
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
        // A layer draws with the pipeline of the frame, so it needs a frame with no MSAA and
        // no depth buffer.
        let layers = target.resolve_target.is_none() && target.depth_stencil.is_none();
        let splits = if hook.is_some() {
            backdrop_splits(paint_jobs, layers)
        } else {
            Vec::new()
        };
        let split = timers.is_some_and(|timers| timers.0.split_frame());
        let parts = parts(paint_jobs, &splits, split);

        let frame = target.resolve_target.unwrap_or(target.view);
        let size = screen_descriptor.size_in_pixels;
        let mut cursor = self.buffer_cursor();
        let mut frame_started = false;
        // The tag and the texture of the open layer.
        let mut layer: Option<(u32, Option<wgpu::TextureView>)> = None;
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let timed = timers.and_then(|timers| timers.pass(device, &part.name));
            let mut layer_start = false;
            if let Some(tag) = part.layer
                && layer.as_ref().is_none_or(|(open, _)| *open != tag)
            {
                let view = hook.and_then(|hook| hook.0.layer_target(device, queue, size, tag));
                layer = Some((tag, view));
                layer_start = true;
            }
            let view = part
                .layer
                .and_then(|_| layer.as_ref().and_then(|(_, view)| view.clone()));
            let render_pass = match &view {
                Some(view) => begin_layer_pass(encoder, view, layer_start, timed.as_ref()),
                None => {
                    let first = !frame_started;
                    frame_started = true;
                    begin_pass(encoder, target, first, last, timed.as_ref())
                }
            };
            self.render_jobs(
                &mut render_pass.forget_lifetime(),
                &paint_jobs[part.start..part.end],
                screen_descriptor,
                &mut cursor,
            );
            match (part.then, hook) {
                (Some(Then::Capture), Some(hook)) => {
                    hook.0.capture(device, queue, encoder, frame, size);
                }
                (Some(Then::LayerDone(tag, rect)), Some(hook)) => {
                    if view.is_some() {
                        let ppp = screen_descriptor.pixels_per_point;
                        let rect = [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|v| v * ppp);
                        hook.0.layer_done(device, queue, encoder, size, tag, rect);
                    }
                    layer = None;
                }
                _ => {}
            }
        }
    }
}

/// A marker that splits the passes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Split {
    /// A [`BackdropLevel`] marker: the hook captures the frame.
    Capture,
    /// The start of a layer.
    LayerStart(u32),
    /// The end of a layer, with the rect of its marker in points.
    LayerEnd(u32, epaint::Rect),
}

/// What happens after a pass.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    /// The hook captures the frame.
    Capture,
    /// A layer ends, with the rect of its end marker in points.
    LayerDone(u32, epaint::Rect),
}

/// One render pass of a frame: the paint jobs `start..end`, its name in a trace, the layer
/// that it draws into, and what happens after it.
#[derive(Debug, PartialEq)]
struct Part {
    start: usize,
    end: usize,
    name: std::borrow::Cow<'static, str>,
    layer: Option<u32>,
    then: Option<Then>,
}

/// The render passes of a frame. The passes end at the markers in `splits`, which they skip.
/// With `split`, each paint callback is also a pass of its own, with the name of the
/// callback, and each run of other jobs between them is a pass named "egui ui".
fn parts(
    paint_jobs: &[epaint::ClippedPrimitive],
    splits: &[(usize, Split)],
    split: bool,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut layer = None;
    for pass in 0..=splits.len() {
        let end = splits.get(pass).map_or(paint_jobs.len(), |s| s.0);
        let then = match splits.get(pass).map(|s| s.1) {
            Some(Split::Capture) => Some(Then::Capture),
            Some(Split::LayerEnd(tag, rect)) => Some(Then::LayerDone(tag, rect)),
            Some(Split::LayerStart(_)) | None => None,
        };
        let mut runs: Vec<(usize, usize, std::borrow::Cow<'static, str>)> = Vec::new();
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
                    runs.push((run, i, "egui ui".into()));
                }
                runs.push((i, i + 1, callback.timing_name()));
                run = i + 1;
            }
            if run < end {
                runs.push((run, end, "egui ui".into()));
            }
        }
        if runs.is_empty() {
            runs.push((start, end, "egui".into()));
        }
        parts.extend(runs.into_iter().map(|(start, end, name)| Part {
            start,
            end,
            name,
            layer,
            then: None,
        }));
        if let Some(part) = parts.last_mut() {
            part.then = then;
        }
        layer = match splits.get(pass).map(|s| s.1) {
            Some(Split::LayerStart(tag)) => Some(tag),
            Some(Split::LayerEnd(..)) => None,
            _ => layer,
        };
        // Skip the marker.
        start = end + 1;
    }
    parts
}

/// Whether the paint jobs hold a [`BackdropLevel`] or a [`BackdropLayer`] marker.
pub(crate) fn has_marker(paint_jobs: &[epaint::ClippedPrimitive]) -> bool {
    paint_jobs.iter().any(|job| {
        matches!(&job.primitive, epaint::Primitive::Callback(callback)
            if callback.callback.is::<BackdropLevel>() || callback.callback.is::<BackdropLayer>())
    })
}

/// The indices of the markers that split the passes, and what each does. `layers`: the frame
/// can have layers.
fn backdrop_splits(paint_jobs: &[epaint::ClippedPrimitive], layers: bool) -> Vec<(usize, Split)> {
    let marker = |job: &epaint::ClippedPrimitive| match &job.primitive {
        epaint::Primitive::Callback(callback) => Some(callback.clone()),
        epaint::Primitive::Mesh(_) => None,
    };
    let mut splits = Vec::new();
    let mut captured: Option<u32> = None;
    let mut open: Option<u32> = None;
    for (i, job) in paint_jobs.iter().enumerate() {
        let Some(callback) = marker(job) else {
            continue;
        };
        if let Some(layer) = callback.callback.downcast_ref::<BackdropLayer>() {
            match (open, layer.end) {
                (None, false) if layers => {
                    // A layer starts only if its end marker follows.
                    let end = BackdropLayer::end(layer.tag);
                    let ends = paint_jobs[i + 1..]
                        .iter()
                        .filter_map(marker)
                        .any(|c| c.callback.downcast_ref::<BackdropLayer>() == Some(&end));
                    if ends {
                        open = Some(layer.tag);
                        splits.push((i, Split::LayerStart(layer.tag)));
                    }
                }
                (Some(tag), true) if tag == layer.tag => {
                    open = None;
                    let rect = callback.rect.intersect(job.clip_rect);
                    splits.push((i, Split::LayerEnd(tag, rect)));
                }
                _ => {}
            }
            continue;
        }
        let Some(BackdropLevel(level)) = callback.callback.downcast_ref::<BackdropLevel>() else {
            continue;
        };
        if open.is_none() && captured.is_none_or(|c| *level > c) {
            captured = Some(*level);
            splits.push((i, Split::Capture));
        }
    }
    splits
}

/// A pass that draws a layer into its texture `view`. The first pass of a layer clears it.
fn begin_layer_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    first: bool,
    timed: Option<&crate::pass_timer::TimedPass>,
) -> wgpu::RenderPass<'e> {
    let load = if first {
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
    } else {
        wgpu::LoadOp::Load
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("egui_layer"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes: timed.map(crate::pass_timer::TimedPass::writes),
        occlusion_query_set: None,
        multiview_mask: None,
    })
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

    fn layer(marker: BackdropLayer) -> epaint::ClippedPrimitive {
        job(epaint::Primitive::Callback(epaint::PaintCallback {
            rect: epaint::Rect::EVERYTHING,
            callback: std::sync::Arc::new(marker),
        }))
    }

    fn summary(parts: &[Part]) -> Vec<(usize, usize, &str, bool)> {
        parts
            .iter()
            .map(|p| (p.start, p.end, p.name.as_ref(), p.then.is_some()))
            .collect()
    }

    #[test]
    fn a_layer_draws_its_jobs_in_passes_of_its_own() {
        let jobs = [
            marker(),
            mesh(),
            layer(BackdropLayer::start(3)),
            mesh(),
            marker(),
            mesh(),
            layer(BackdropLayer::end(3)),
            callback("veil"),
        ];
        let splits = backdrop_splits(&jobs, true);
        // The level marker inside the layer does not split.
        let at: Vec<_> = splits.iter().map(|s| s.0).collect();
        assert_eq!(at, [0, 2, 6]);
        let parts = parts(&jobs, &splits, false);
        let layers: Vec<_> = parts.iter().map(|p| (p.start, p.end, p.layer)).collect();
        assert_eq!(
            layers,
            [(0, 0, None), (1, 2, None), (3, 6, Some(3)), (7, 8, None)]
        );
        assert!(matches!(parts[2].then, Some(Then::LayerDone(3, _))));
    }

    #[test]
    fn a_layer_with_no_end_and_a_frame_with_no_layers_draw_into_the_frame() {
        let jobs = [
            layer(BackdropLayer::start(3)),
            mesh(),
            layer(BackdropLayer::end(4)),
        ];
        assert!(backdrop_splits(&jobs, true).is_empty());
        let jobs = [
            layer(BackdropLayer::start(3)),
            mesh(),
            layer(BackdropLayer::end(3)),
        ];
        assert!(backdrop_splits(&jobs, false).is_empty());
    }

    #[test]
    fn a_frame_that_does_not_split_has_one_pass_for_each_marker() {
        let jobs = [mesh(), callback("globe"), marker(), mesh()];
        let parts = parts(&jobs, &backdrop_splits(&jobs, true), false);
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
        let parts = parts(&jobs, &backdrop_splits(&jobs, true), true);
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
        let parts = parts(&jobs, &backdrop_splits(&jobs, true), true);
        assert_eq!(
            summary(&parts),
            [(0, 0, "egui", true), (1, 2, "egui ui", false)]
        );
    }
}
