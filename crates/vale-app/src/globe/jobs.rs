//! The import, the fit, the export, and the stroke and zoom tests of the globe.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use vale_globe::{flat, view};
use vale_store::RasterId;
use vale_terrain::{Elevation, FACES, Heightmap};

use super::export::{ExportError, ExportResult, RasterExport};
use super::import::{ImportResult, Job, Source, Step};
use super::stroke_test::StrokeTest;
use super::zoom_test::ZoomTest;
use super::{Globe, WorldView, export, import, import_rows, level_fit, stroke_test};
use crate::color_export::{Band, write_bands};

impl Globe {
    /// Starts the import of an equirectangular image on a worker thread. The
    /// image replaces the heightmap. One import runs at a time.
    pub fn start_import(&mut self, path: PathBuf) {
        // The import is for the raster layer that the brush paints after
        // the stroke that runs.
        let target = self.pending.unwrap_or(self.raster);
        self.start_import_into(target, Source::Path(path));
    }

    /// Starts the import of an image into a raster layer. The faces wait
    /// until the brush paints that layer.
    pub fn start_import_into(&mut self, target: Option<RasterId>, source: Source) {
        if let Some(job) = &self.import {
            let name = match &source {
                Source::Path(path) => import::file_name(path),
                Source::Image { name, .. } => name.clone(),
            };
            let text = format!("Cannot import {name}: {} is still importing", job.name);
            self.import_result = Some(Err(text));
            return;
        }
        self.import_result = None;
        let layer = target.and_then(|id| self.layer(id));
        let face_size = layer.map_or(self.map.face_size(), |layer| layer.face_size);
        self.import = Some(Job::start(source, face_size));
        self.import_target = target;
        self.import_fit = false;
    }

    /// Starts the import of an image file into a raster layer, with a fit at
    /// its end. The levels of the image stay in an open stroke until
    /// `finish_fit` or `cancel_fit`.
    pub fn start_fit_import(&mut self, target: Option<RasterId>, path: PathBuf) {
        if self.fitting.is_some() {
            let name = import::file_name(&path);
            self.import_result = Some(Err(format!("Cannot import {name}: a fit is open")));
            return;
        }
        let running = self.import.is_some();
        self.start_import_into(target, Source::Path(path));
        self.import_fit = !running;
    }

    /// The raster layer of the fit that is open.
    pub fn fitting(&self) -> Option<RasterId> {
        self.fitting.as_ref().map(|(id, _)| *id)
    }

    /// The fit that the shader applies to the layer under fit.
    pub fn fit_uniform(&self) -> Option<level_fit::FitUniform> {
        self.fit_uniform
    }

    /// Shows the layer under fit with `uniform`, from `LevelFit::uniform`,
    /// in the elevation range `range`, with the bands of
    /// `level_fit::preview_bands`. An invalid range keeps the range.
    pub fn set_fit(&mut self, uniform: level_fit::FitUniform, range: Elevation) {
        if self.fitting.is_none() {
            return;
        }
        if range.min.is_finite() && range.max.is_finite() && range.min < range.max {
            self.map.bands = level_fit::preview_bands(range);
        }
        self.fit_uniform = Some(uniform);
    }

    /// Ends the fit that is open. Each level of the image becomes the level
    /// at its index in `table`, the layer gets the elevation range `range`,
    /// and the import with its fit becomes one undo step. Returns `false`
    /// with no fit or an invalid range.
    pub fn finish_fit(&mut self, table: &[u16], range: Elevation) -> bool {
        let Some((_, old)) = &self.fitting else {
            return false;
        };
        let Some(bands) = old.with_range_kept(range.min, range.max) else {
            return false;
        };
        let new_range = (old.min(), old.max()) != (range.min, range.max);
        self.map.map_levels(table);
        self.map.bands = bands;
        self.map.clear_rock();
        self.map.end_stroke();
        if new_range && self.memory_undo {
            // The undo steps in memory hold levels of the old range.
            self.map.set_undo_steps(false);
            self.map.set_undo_steps(true);
        }
        self.edits += 1;
        self.fitting = None;
        self.fit_uniform = None;
        self.request_rivers();
        true
    }

    /// Closes the fit that is open, and puts back the heightmap and the
    /// bands from before the import. The undo and redo steps stay as they
    /// are.
    pub fn cancel_fit(&mut self) {
        let Some((_, bands)) = self.fitting.take() else {
            return;
        };
        self.fit_uniform = None;
        self.map.cancel_stroke();
        self.map.bands = bands;
        // The import started after a save.
        self.map.clear_changes();
        self.map.mark_reset();
    }

    pub fn importing(&self) -> bool {
        self.import.is_some()
    }

    /// The text that tells how far the import is, or `None` with no import.
    pub fn import_progress(&self) -> Option<String> {
        self.import.as_ref().map(Job::progress)
    }

    /// How far the import is, from 0 to 1: the part of the faces that it
    /// stored. `None` with no import.
    pub fn import_fraction(&self) -> Option<f32> {
        (self.import.as_ref()).map(|job| {
            let part = job.part.as_ref().map_or(0.0, import::Part::fraction);
            (job.faces as f32 + part) / FACES as f32
        })
    }

    /// Waits for the end of the import. If a stroke is not complete, the call
    /// returns before the first face, and `advance` continues the import.
    pub fn wait_import(&mut self) {
        self.pump_import(true);
    }

    /// Takes the result of the last import.
    pub fn take_import_result(&mut self) -> Option<ImportResult> {
        self.import_result.take()
    }

    /// Moves the faces that the worker made into the heightmap. Without
    /// `block`, one call takes one face at most.
    pub(super) fn pump_import(&mut self, block: bool) {
        loop {
            self.switch_if_idle();
            if self.import.is_some() && self.import_target != self.raster {
                return;
            }
            // A stroke that is open owns the undo entry of the heightmap, and
            // its texels come back from the GPU later. The first face waits
            // for the end of each stroke.
            let idle = self.stroke.is_none() && self.inputs.is_empty() && self.test.is_none();
            let Some(job) = &mut self.import else {
                return;
            };
            // Before the worker has the file, it sends no face.
            if job.info.is_some() && !job.started && !idle {
                return;
            }
            let mut part = match job.part.take() {
                Some(part) => part,
                None => match job.next(block) {
                    Step::Wait => return,
                    Step::Read => continue,
                    Step::Face(face, levels) => import::Part {
                        face,
                        levels,
                        row: 0,
                    },
                    Step::Failed(text) => {
                        // The faces that arrived go back out of the heightmap.
                        if job.started {
                            self.map.cancel_stroke();
                        }
                        self.import = None;
                        self.import_result = Some(Err(text));
                        continue;
                    }
                },
            };
            if !job.started {
                self.map.begin_stroke();
                job.started = true;
            }
            // One frame takes a band of rows, so that the frame stays short.
            let n = self.map.face_size();
            let end = (part.row + import_rows(n, self.map.tile_size())).min(n);
            let rows = &part.levels[part.row * n..end * n];
            self.map.store_rows(part.face, part.row, rows);
            part.row = end;
            if end < n {
                job.part = Some(part);
            } else {
                job.faces += 1;
            }
            if job.faces == FACES {
                let fit = std::mem::take(&mut self.import_fit);
                match self.import_target.or(self.raster).filter(|_| fit) {
                    Some(id) => self.fitting = Some((id, self.map.bands.clone())),
                    None => {
                        self.map.clear_rock();
                        self.edits += u64::from(self.map.end_stroke());
                    }
                }
                self.import_result = self.import.take().and_then(|job| job.info).map(Ok);
            }
            if !block {
                return;
            }
        }
    }

    /// Starts the export of a heightmap to a GeoTIFF file on a worker
    /// thread. The file gets the heightmap of this moment, and painting
    /// continues. `raster` is the record of the raster layer in the project.
    /// With no record, the file gets the heightmap that the brush paints.
    /// One export runs at a time. Returns `false` with an error result if
    /// the globe is busy or an export runs.
    pub fn start_export(
        &mut self,
        path: PathBuf,
        world: &vale_store::World,
        raster: Option<&vale_store::Raster>,
    ) -> bool {
        self.start_export_of(path, world, raster, RasterExport::default(), None)
    }

    /// The same as `start_export`. `loaded` is the whole heightmap of the
    /// layer from the project file, for a layer that has only its reduced
    /// heightmap here.
    pub fn start_export_of(
        &mut self,
        path: PathBuf,
        world: &vale_store::World,
        raster: Option<&vale_store::Raster>,
        options: RasterExport,
        loaded: Option<Heightmap>,
    ) -> bool {
        if !self.can_start_export(&path) {
            return false;
        }
        let map = raster.and_then(|raster| self.raster_map(raster.id));
        let map = match (map, loaded) {
            (Some(map), _) => map.snapshot(),
            (None, Some(loaded)) => loaded,
            (None, None) => self.map.snapshot(),
        };
        let job = export::Job::start(map, world.clone(), raster.cloned(), options, path);
        self.export = Some(job);
        true
    }

    /// Clears the last result. Returns `false` with an error result if the
    /// globe is busy or an export runs.
    fn can_start_export(&mut self, path: &Path) -> bool {
        let name = import::file_name(path);
        let refusal = match &self.export {
            Some(job) => Some(format!("{} is still exporting", job.name)),
            // The heightmap is behind the GPU during a stroke.
            None if self.busy() => Some("an edit is still in progress".to_string()),
            None => None,
        };
        self.export_result = refusal.map(|why| {
            let text = format!("Cannot export {name}: {why}");
            Err(ExportError::Failed(text))
        });
        self.export_result.is_none()
    }

    /// Starts the worker that writes the bands of an export in colors of
    /// `size` pixels. Returns `false` with an error result if the globe is
    /// busy or an export runs.
    pub fn start_color_export(
        &mut self,
        path: PathBuf,
        world: vale_store::World,
        options: RasterExport,
        size: (usize, usize),
        bands: mpsc::Receiver<Band>,
    ) -> bool {
        if !self.can_start_export(&path) {
            return false;
        }
        let job = export::Job::spawn(&path.clone(), size.1 as u32, move |progress| {
            write_bands(&world, &options, size, &path, &bands, progress)
        });
        self.export = Some(job);
        true
    }

    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    /// The text that tells how far the export is, or `None` with no export.
    pub fn export_progress(&self) -> Option<String> {
        self.export.as_ref().map(export::Job::progress)
    }

    /// The share of the export that is done, from 0 to 1, or `None` with no
    /// export.
    pub fn export_fraction(&self) -> Option<f32> {
        self.export.as_ref().map(export::Job::fraction)
    }

    /// Stops the export. The result is a cancel after the worker stops.
    pub fn cancel_export(&mut self) {
        if let Some(job) = &self.export {
            job.cancel();
        }
    }

    /// Waits for the end of the export.
    pub fn wait_export(&mut self) {
        self.pump_export(true);
    }

    /// Takes the result of the last export.
    pub fn take_export_result(&mut self) -> Option<ExportResult> {
        self.export_result.take()
    }

    /// Gives the export that did not start its error text.
    pub fn fail_export(&mut self, text: String) {
        self.export_result = Some(Err(ExportError::Failed(text)));
    }

    /// Moves the result of the worker to `export_result`.
    pub(super) fn pump_export(&mut self, block: bool) {
        let result = self.export.as_mut().and_then(|job| job.result(block));
        if result.is_some() {
            self.export = None;
            self.export_result = result;
        }
    }

    /// Starts the stroke test or the ridge test.
    pub fn start_stroke_test(&mut self, kind: stroke_test::Kind) {
        // The test paints the raster layer that waits for the brush.
        if self.pending.is_some() {
            self.test_wanted = Some(kind);
            return;
        }
        // The first stroke waits for the texels that go to the GPU.
        let free = !self.switch_blocked() && self.import.is_none();
        if self.format.is_some() && free {
            self.test = Some(StrokeTest::new(self.brush, kind));
            self.test_report = None;
        }
    }

    /// Starts the zoom test in the current view. It takes `seconds`.
    pub fn start_zoom_test(&mut self, seconds: f64) {
        self.zoom_test = Some(ZoomTest::new(self.zoom(), seconds));
        self.zoom_report = None;
    }

    /// True while the stroke test or the ridge test runs.
    pub fn stroke_testing(&self) -> bool {
        self.test.is_some()
    }

    /// True while the zoom test runs.
    pub fn zoom_testing(&self) -> bool {
        self.zoom_test.is_some()
    }

    /// The zoom of the current view.
    pub fn zoom(&self) -> f64 {
        match self.world_view {
            WorldView::Globe => self.view.zoom,
            WorldView::Flat => self.flat.zoom,
        }
    }

    pub fn set_zoom(&mut self, zoom: f64) {
        match self.world_view {
            WorldView::Globe => self.view.zoom = zoom.clamp(view::ZOOM_MIN, view::ZOOM_MAX),
            WorldView::Flat => self.flat.zoom = zoom.clamp(flat::ZOOM_MIN, flat::ZOOM_MAX),
        }
    }

    /// Sets the zoom of the frame that starts at `now`. Returns `true`
    /// while the zoom test runs.
    pub(super) fn run_zoom_test(&mut self, now: Instant) -> bool {
        let Some(mut test) = self.zoom_test.take() else {
            return false;
        };
        match test.zoom(now) {
            Some(zoom) => {
                self.set_zoom(zoom);
                self.zoom_test = Some(test);
                true
            }
            None => {
                self.set_zoom(test.saved);
                self.zoom_report = Some(test.report());
                false
            }
        }
    }
}
