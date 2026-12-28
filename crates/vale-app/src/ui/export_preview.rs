//! The picture of an export in colors for the form "Export layer". The GPU
//! draws it as it draws the image of the export.

use eframe::egui;
use vale_store::RasterId;

use super::raster_export_form::RasterExportSpec;
use super::{AppState, CaptureResult};
use crate::atlas_export::MAX_SIDE;
use crate::color_export::{ColorExport, ColorStep};
use crate::globe::export::{Content, RasterExport};

/// The most pixels along the width and the height of the picture.
const SIZE: (f64, f64) = (1024.0, 512.0);

/// What a picture shows.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    id: RasterId,
    export: RasterExport,
    size: (usize, usize),
    edits: Option<u64>,
}

/// The picture of the open form.
#[derive(Default)]
pub struct ExportPreview {
    picture: Option<(Key, egui::TextureHandle)>,
    job: Option<(Key, ColorExport)>,
    /// The picture that the GPU did not draw.
    failed: Option<Key>,
}

impl ExportPreview {
    /// The picture of `export`. After a change of the colors or of the size,
    /// it is the old picture until the new one is ready.
    pub fn texture(&self, id: RasterId, export: &RasterExport) -> Option<egui::TextureId> {
        let (key, texture) = self.picture.as_ref()?;
        let place = |e: &RasterExport| (e.projection.normalized(), e.bounds);
        (key.id == id && place(&key.export) == place(export)).then(|| texture.id())
    }
}

fn wanted(state: &AppState) -> Option<Key> {
    let form = state.raster_export_form.as_ref()?;
    let RasterExportSpec { id, export, .. } = form.spec();
    let ready = export.content == Content::Colors
        && export.check().is_ok()
        && state.globe.format.is_some()
        && state.globe.holds(id);
    ready.then(|| Key {
        id,
        export,
        size: form.size(),
        edits: state.globe.raster_edits(id),
    })
}

/// True if the form waits for its picture.
pub fn pending(state: &AppState) -> bool {
    let preview = &state.export_preview;
    let has = |key: &Key| {
        let picture = preview.picture.as_ref().map(|(k, _)| k);
        picture == Some(key) || preview.failed.as_ref() == Some(key)
    };
    wanted(state).is_some_and(|key| !has(&key))
}

/// Draws the next tile of the picture of the open form. An export of the
/// image or of the atlas comes first.
pub fn poll(ui: &egui::Ui, state: &mut AppState) {
    if state.color_export.is_some() || state.atlas_export.is_some() {
        state.export_preview.job = None;
        return;
    }
    let key = wanted(state).filter(|_| pending(state));
    if state.raster_export_form.is_none() {
        state.export_preview.picture = None;
        state.export_preview.failed = None;
    }
    let old = state.export_preview.job.take();
    let Some(key) = key else {
        if old.is_some() {
            state.end_export_frame();
        }
        return;
    };
    ui.ctx().request_repaint();
    let (width, height) = (key.size.0 as f64, key.size.1 as f64);
    let shrink = (width / SIZE.0).max(height / SIZE.1).max(1.0);
    let side = |v: f64| ((v / shrink).round() as usize).max(1);
    let size = (side(width), side(height));
    let job = match old.filter(|(of, _)| *of == key) {
        Some((_, job)) => Ok(job),
        None => {
            // The size of the export is not the size of the picture.
            let options = RasterExport {
                size: None,
                ..key.export
            };
            ColorExport::picture(&state.doc, key.id, &options, size, shrink, MAX_SIDE)
        }
    };
    let result = job.and_then(|mut job| match job.step() {
        ColorStep::More => Ok(Some(job)),
        ColorStep::Capture(draw) => match state.serve_capture(&mut job, draw, Some(ui)) {
            CaptureResult::NoGpu => Err("no GPU".to_string()),
            CaptureResult::Failed(error) => Err(error),
            _ => Ok(Some(job)),
        },
        ColorStep::Done(pixels) => {
            let pixels = pixels.unwrap_or_default();
            let image = egui::ColorImage::from_rgba_premultiplied([size.0, size.1], &pixels);
            let options = egui::TextureOptions::LINEAR;
            let texture = ui.ctx().load_texture("export-preview", image, options);
            state.export_preview.picture = Some((key.clone(), texture));
            state.end_export_frame();
            Ok(None)
        }
        ColorStep::Failed(error) => Err(error),
    });
    match result {
        Ok(job) => state.export_preview.job = job.map(|job| (key, job)),
        Err(error) => {
            log::warn!("export preview: {error}");
            state.export_preview.failed = Some(key);
            state.end_export_frame();
        }
    }
}
