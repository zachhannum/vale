//! A hook that times the render passes of egui with timestamp queries.

/// Gives the timestamp queries of the render passes of egui.
pub trait PassTimer: Send + Sync {
    /// A query set and the index of the begin timestamp of the pass `name`, or `None` to not
    /// time the pass. The end timestamp has the index `begin + 1`.
    fn pass(&self, device: &wgpu::Device, name: &str) -> Option<(wgpu::QuerySet, u32)>;

    /// True to split the main pass of this frame at each paint callback, so that each callback
    /// and each run of meshes between them is a pass of its own. It is called once in a frame,
    /// before the main pass.
    fn split_frame(&self) -> bool {
        false
    }

    /// Records the commands that end the frame, for example the resolve of the queries. It is
    /// called once in each frame after the last pass, on the encoder that is submitted last.
    fn end_frame(&self, encoder: &mut wgpu::CommandEncoder);
}

/// The timer of the passes, in [`crate::Renderer::callback_resources`]. Without it, the passes
/// are not timed.
pub struct PassTimers(pub Box<dyn PassTimer>);

impl PassTimers {
    /// The timestamp queries of the pass `name`.
    pub(crate) fn pass(&self, device: &wgpu::Device, name: &str) -> Option<TimedPass> {
        self.0
            .pass(device, name)
            .map(|(query_set, begin)| TimedPass { query_set, begin })
    }
}

/// The queries of one pass.
pub(crate) struct TimedPass {
    query_set: wgpu::QuerySet,
    begin: u32,
}

impl TimedPass {
    pub(crate) fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(self.begin),
            end_of_pass_write_index: Some(self.begin + 1),
        }
    }
}
