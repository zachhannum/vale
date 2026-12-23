//! The rendering of the UI without a window, for tests and screenshots.

/// The test renderer of egui_kittest, with two changes: the image covers
/// the whole screen, and the render passes split at the backdrop markers.
/// The image of egui_kittest has the size of the safe area, and it starts at
/// the top-left corner of the screen.
pub struct ScreenRenderer {
    inner: egui_kittest::wgpu::WgpuTestRenderer,
    screen: crate::offscreen::Offscreen,
}

impl ScreenRenderer {
    pub fn new(render_state: eframe::egui_wgpu::RenderState) -> ScreenRenderer {
        ScreenRenderer {
            inner: egui_kittest::wgpu::WgpuTestRenderer::from_render_state(render_state.clone()),
            screen: crate::offscreen::Offscreen::new(render_state),
        }
    }
}

impl egui_kittest::TestRenderer for ScreenRenderer {
    fn handle_delta(&mut self, delta: &mut eframe::egui::TexturesDelta) {
        self.inner.handle_delta(delta);
    }

    fn render(
        &mut self,
        ctx: &eframe::egui::Context,
        output: &eframe::egui::FullOutput,
    ) -> Result<image::RgbaImage, String> {
        let ppp = ctx.pixels_per_point();
        let shapes = ctx.tessellate(output.shapes.clone(), ppp);
        self.screen.paint_shapes(ctx, &shapes, ppp);
        let picture = self.screen.read()?;
        image::RgbaImage::from_raw(picture.width, picture.height, picture.pixels)
            .ok_or_else(|| "bad image".to_string())
    }
}
