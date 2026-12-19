//! The fit of an imported heightmap: the state of the fit that is open,
//! and the steps that open, change, finish, and cancel it.

use std::path::PathBuf;
use std::sync::Arc;

use vale_store::RasterId;
use vale_terrain::Elevation;

use super::collection_choice::CollectionChoice;
use super::{AppState, LayerRef, RasterSpec, is_height, range_error};
use crate::globe::level_fit::{FitInput, LevelFit, first_guess};
use crate::globe::math::V3;
use crate::{raster_style, session};

/// The fit that is open. The layer holds the levels of the image until
/// the fit ends.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightFit {
    pub raster: RasterId,
    pub fit: LevelFit,
    /// A press on the globe picks the grey of sea level.
    pub picking: bool,
    /// The import made the layer, and a cancel removes it.
    pub new_layer: bool,
}

impl AppState {
    /// Imports a heightmap file into a height layer, with a fit. `new`:
    /// the import makes a new height layer, named from the file, in the
    /// collection of `choice`. Else it goes into the height layer of
    /// `select_height_in`. While another import runs or a fit is open, the
    /// import is refused.
    pub(super) fn start_height_fit(
        &mut self,
        path: PathBuf,
        new: bool,
        choice: Option<&CollectionChoice>,
    ) {
        if self.globe.importing() || self.globe.fitting().is_some() {
            // The globe gives the refusal.
            self.globe.start_fit_import(self.globe.raster(), path);
            self.poll_import();
            return;
        }
        self.save_edit();
        let (id, new_layer) = if new {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let stem = match stem.trim() {
                "" => super::HEIGHT_NAME,
                stem => stem,
            };
            let name = self.raster_name(stem);
            let spec = RasterSpec::height(&name, self.globe.new_face_size());
            let id = self
                .new_raster_in(spec, choice)
                .expect("the range of a height");
            (id, true)
        } else {
            let height = |r: &&vale_store::Raster| is_height(r) && self.globe.holds(r.id);
            let new = !self.doc.project.rasters().iter().any(|r| height(&r));
            (self.select_height_in(choice), new)
        };
        if new_layer {
            // The panel of the new layer shows the fit.
            self.pad.layer = Some(LayerRef::Raster(id));
        }
        self.import_layer = Some(id);
        self.fit_import = Some((id, new_layer));
        if self.headless {
            // The layer of the import has its whole heightmap.
            self.pump_layers(true);
        }
        self.globe.start_fit_import(Some(id), path);
        if self.headless {
            self.globe.wait_import();
        }
        self.poll_import();
    }

    /// Opens the fit of the import that ended with the fit open in the
    /// globe. The fit starts with `first_guess` and the range of the layer.
    pub(super) fn open_height_fit(&mut self, histogram: Arc<[u32]>) {
        let Some((id, new_layer)) = self.fit_import.take() else {
            return;
        };
        if self.globe.fitting() != Some(id) {
            return;
        }
        let range = self
            .doc
            .project
            .raster(id)
            .and_then(|r| Elevation::new(r.value_min, r.value_max));
        let fit = LevelFit {
            input: first_guess(&histogram),
            range: range.unwrap_or_default(),
            histogram,
        };
        self.height_fit = Some(HeightFit {
            raster: id,
            fit,
            picking: false,
            new_layer,
        });
        self.push_fit();
        // The panel of the layer shows the fit.
        match self.layout {
            super::Layout::Pad => self.pad.open(super::pad::Panel::Layers),
            super::Layout::Desktop => {
                super::desk::docks::open(self, super::desk::docks::PanelId::Layers);
            }
            super::Layout::Plain => {}
        }
    }

    /// Gives the globe the fit, for the preview.
    fn push_fit(&mut self) {
        if let Some(fit) = &self.height_fit {
            self.globe.set_fit(fit.fit.uniform(), fit.fit.range);
        }
    }

    /// Changes the input of the open fit, and the preview follows.
    pub fn set_fit_input(&mut self, input: FitInput) {
        let finite = input.black_m.is_finite() && input.white_m.is_finite();
        if let Some(fit) = self.height_fit.as_mut().filter(|_| finite) {
            fit.fit.input = input;
            self.push_fit();
        }
    }

    /// Sets the grey of sea level of the open fit.
    pub fn set_fit_sea(&mut self, grey: u16) {
        if let Some(fit) = &self.height_fit {
            let input = FitInput {
                sea: grey,
                ..fit.fit.input
            };
            self.set_fit_input(input);
        }
    }

    /// Sets the elevation of black (grey 0) of the open fit, in meters.
    pub fn set_fit_black(&mut self, m: f64) {
        if let Some(fit) = &self.height_fit {
            let input = FitInput {
                black_m: m,
                ..fit.fit.input
            };
            self.set_fit_input(input);
        }
    }

    /// Sets the elevation of white (grey 65,535) of the open fit, in meters.
    pub fn set_fit_white(&mut self, m: f64) {
        if let Some(fit) = &self.height_fit {
            let input = FitInput {
                white_m: m,
                ..fit.fit.input
            };
            self.set_fit_input(input);
        }
    }

    /// Sets the elevation range that the layer gets from the open fit. An
    /// invalid range changes nothing and gives the text of its error.
    pub fn set_fit_range(&mut self, min: f64, max: f64) -> Result<(), &'static str> {
        if let Some(error) = range_error(min, max) {
            return Err(error);
        }
        if let Some(fit) = &mut self.height_fit {
            fit.fit.range = Elevation { min, max };
            self.push_fit();
        }
        Ok(())
    }

    /// Turns the pick of the grey of sea level on or off.
    pub fn set_fit_picking(&mut self, on: bool) {
        if let Some(fit) = &mut self.height_fit {
            fit.picking = on;
        }
    }

    /// Makes the grey at a direction on the globe the grey of sea level, and
    /// ends the pick. Returns `false` with no fit open.
    pub fn fit_pick(&mut self, dir: V3) -> bool {
        let Some(fit) = &self.height_fit else {
            return false;
        };
        // The heightmap holds the greys of the image.
        let Some(grey) = (self.globe.raster_map(fit.raster)).map(|map| map.sample(dir)) else {
            return false;
        };
        self.set_fit_sea(grey);
        self.set_fit_picking(false);
        true
    }

    /// Writes the levels of the open fit and its range into the layer. The
    /// import with its fit is one undo step. Returns the text of an error.
    pub fn finish_height_fit(&mut self) -> Result<(), String> {
        let Some(fit) = &self.height_fit else {
            return Err("No fit is open.".into());
        };
        let LevelFit { range, .. } = fit.fit;
        if let Some(error) = range_error(range.min, range.max) {
            return Err(error.into());
        }
        let (id, table) = (fit.raster, fit.fit.table());
        if !self.globe.finish_fit(&table, range) {
            return Err("No fit is open.".into());
        }
        self.height_fit = None;
        let project = &mut self.doc.project;
        if let Some((record, map)) = project.raster_mut(id).zip(self.globe.raster_map(id)) {
            session::sync_record(record, map);
            raster_style::store_raster_styles(project);
        }
        self.save_edit();
        self.sync_globe();
        self.touch();
        Ok(())
    }

    /// Closes the open fit and puts back the heightmap from before the
    /// import. A layer that the import made goes. The undo and redo steps
    /// stay as they are.
    pub fn cancel_height_fit(&mut self) {
        let Some(fit) = self.height_fit.take() else {
            return;
        };
        self.globe.cancel_fit();
        if fit.new_layer {
            self.drop_raster(fit.raster);
            self.sync_globe();
        }
    }
}
