//! The toolbox operation "Lines to polygons" in the app: its inputs, its
//! run, and the out-of-date mark of its output layer.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use vale_store::{Feature, GeometryKind, LayerId, RasterId};
use vale_terrain::Heightmap;

use super::AppState;
use super::collection_choice::CollectionChoice;
use crate::globe::enclose::{LimitChoice, Params, run_project};
use crate::globe::snap::LayerTargets;

/// The name of the operation in the toolbox.
pub const LINES_TO_POLYGONS: &str = "Lines to polygons";
/// What the operation does, below its name on its page.
pub const LINES_TO_POLYGONS_ABOUT: &str = "Makes a polygon for each area that the lines close.";
pub const POINTS: &str = "Points";
pub const LIMIT: &str = "Limit";
pub const COLOR_STOP: &str = "Color stop";
pub const GAP: &str = "Gap";
/// The note of the page when the output layer is out of date.
pub const STALE: &str = "An input changed after the last run. A new run replaces the layer.";
/// The default gap, in kilometers.
pub const DEFAULT_GAP_KM: f64 = 5.0;
/// The largest gap, in kilometers.
pub const MAX_GAP_KM: f64 = 500.0;

/// The inputs that the user chose, and the last run.
pub struct EncloseState {
    /// The chosen line layers. Empty, or only layers that are gone, gives
    /// the default layer.
    pub lines: Vec<LayerId>,
    pub points: Option<LayerId>,
    pub limit: LimitChoice,
    pub gap_km: f64,
    pub collection: Option<CollectionChoice>,
    pub last: Option<Run>,
}

impl Default for EncloseState {
    fn default() -> Self {
        EncloseState {
            lines: Vec::new(),
            points: None,
            limit: LimitChoice::None,
            gap_km: DEFAULT_GAP_KM,
            collection: None,
            last: None,
        }
    }
}

/// A run, for the out-of-date mark and for the next run to replace.
pub struct Run {
    pub params: Params,
    /// The inputs at the run.
    inputs: u64,
    /// The heightmap of the limit at the run.
    levels: Option<Heightmap>,
    pub output: LayerId,
}

impl AppState {
    /// The layers of the world of one geometry kind, with their names.
    pub fn layers_of(&self, kind: GeometryKind) -> Vec<(LayerId, String)> {
        (self.doc.project.layers().iter())
            .filter(|l| l.geometry() == Some(kind))
            .map(|l| (l.id, l.name.clone()))
            .collect()
    }

    /// The raster layers of the world, with their names.
    pub fn raster_layers(&self) -> Vec<(RasterId, String)> {
        (self.doc.project.layers().iter())
            .filter_map(|l| Some((l.raster()?, l.name.clone())))
            .collect()
    }

    /// The line layers of the operation: the chosen layers that exist, else
    /// the selected layer if it is a line layer, else the first line layer.
    pub fn enclose_lines(&self) -> Vec<LayerId> {
        let lines = self.layers_of(GeometryKind::Line);
        let has = |id: &LayerId| lines.iter().any(|(l, _)| l == id);
        let chosen: Vec<LayerId> = self
            .enclose
            .lines
            .iter()
            .filter(|id| has(id))
            .copied()
            .collect();
        if !chosen.is_empty() {
            return chosen;
        }
        (self.selected_vector().filter(has))
            .or_else(|| lines.first().map(|(id, _)| *id))
            .into_iter()
            .collect()
    }

    /// The point layer of the operation, if it still exists.
    pub fn enclose_points(&self) -> Option<LayerId> {
        let id = self.enclose.points?;
        let layer = self.doc.layer(id)?;
        (layer.geometry() == Some(GeometryKind::Point)).then_some(id)
    }

    /// The limit of the operation. A layer that is gone gives no limit.
    pub fn enclose_limit(&self) -> LimitChoice {
        let project = &self.doc.project;
        match &self.enclose.limit {
            LimitChoice::Polygons(id)
                if project.layer(*id).and_then(|l| l.geometry()) == Some(GeometryKind::Polygon) =>
            {
                LimitChoice::Polygons(*id)
            }
            LimitChoice::Raster { raster, value } if project.raster(*raster).is_some() => {
                LimitChoice::Raster {
                    raster: *raster,
                    value: *value,
                }
            }
            _ => LimitChoice::None,
        }
    }

    /// The parameters of a run on the inputs of the page.
    pub fn enclose_params(&self) -> Params {
        Params {
            lines: self.enclose_lines(),
            points: self.enclose_points(),
            limit: self.enclose_limit(),
            gap_km: self.enclose.gap_km,
        }
    }

    /// The color stops of a raster layer between its ends, by value.
    pub fn inner_stops(&self, raster: RasterId) -> Vec<f64> {
        let Some(r) = self.doc.project.raster(raster) else {
            return Vec::new();
        };
        let n = r.stops.len();
        (r.stops.iter().enumerate())
            .filter(|(i, _)| *i > 0 && *i + 1 < n)
            .map(|(_, s)| s.value)
            .collect()
    }

    /// The limit of a raster layer with its default stop: sea level if the
    /// layer has one, else its lowest inner stop, else the middle of its
    /// range.
    pub fn raster_limit(&self, raster: RasterId) -> LimitChoice {
        let stops = self.inner_stops(raster);
        let value = match self.doc.project.raster(raster) {
            Some(r) if super::is_height(r) && r.value_min < 0.0 && r.value_max > 0.0 => 0.0,
            Some(_) if !stops.is_empty() => stops[0],
            Some(r) => (r.value_min + r.value_max) / 2.0,
            None => return LimitChoice::None,
        };
        LimitChoice::Raster { raster, value }
    }

    /// True if the operation can run on the inputs of the page.
    pub fn can_enclose(&self) -> bool {
        let named = self.collection_choice_is_valid(self.enclose.collection.as_ref());
        named && !self.enclose_lines().is_empty() && !self.globe.busy()
    }

    /// The whole heightmap of the raster layer of a limit: the one that the
    /// globe holds, else the one in the project file.
    fn limit_map(&mut self, limit: &LimitChoice) -> Option<Heightmap> {
        let LimitChoice::Raster { raster, .. } = limit else {
            return None;
        };
        if let Some(map) = self.globe.raster_map(*raster) {
            return Some(map.snapshot());
        }
        self.save_edit();
        let record = self.doc.project.raster(*raster)?.clone();
        self.session.as_ref()?.load_map(&record).ok()
    }

    /// The heightmap that the globe holds for the raster layer of a limit,
    /// whole or reduced, to compare later.
    fn held_levels(&self, limit: &LimitChoice) -> Option<Heightmap> {
        let LimitChoice::Raster { raster, .. } = limit else {
            return None;
        };
        let held = self
            .globe
            .raster_map(*raster)
            .or(self.globe.value_map(*raster));
        held.map(Heightmap::snapshot)
    }

    /// A hash of the vector inputs and the color stops of a run.
    fn inputs_hash(&self, params: &Params) -> u64 {
        let mut h = DefaultHasher::new();
        let project = &self.doc.project;
        let mut layers = params.lines.clone();
        layers.extend(params.points);
        if let LimitChoice::Polygons(id) = params.limit {
            layers.push(id);
        }
        for id in layers {
            let Some(layer) = project.layer(id) else {
                continue;
            };
            LayerTargets::fingerprint(layer).hash(&mut h);
            if Some(id) == params.points {
                for f in &layer.features {
                    format!("{:?}", f.attributes).hash(&mut h);
                }
            }
        }
        if let LimitChoice::Raster { raster, .. } = params.limit
            && let Some(r) = project.raster(raster)
        {
            r.value_min.to_bits().hash(&mut h);
            r.value_max.to_bits().hash(&mut h);
        }
        h.finish()
    }

    /// The output layer of the last run, if the project still has it.
    pub fn enclose_output(&self) -> Option<LayerId> {
        let id = self.enclose.last.as_ref()?.output;
        self.doc.layer(id).map(|_| id)
    }

    /// True if an input of the last run changed after the run, and the
    /// project still has its output.
    fn enclose_last_stale(&self) -> bool {
        let Some(run) = &self.enclose.last else {
            return false;
        };
        if self.enclose_output().is_none() {
            return false;
        }
        let levels_changed = match (&run.levels, &run.params.limit) {
            (Some(levels), LimitChoice::Raster { raster, .. }) => {
                let maps = [
                    self.globe.raster_map(*raster),
                    self.globe.value_map(*raster),
                ];
                !maps.iter().flatten().any(|m| m.same_tiles(levels))
            }
            _ => false,
        };
        levels_changed || self.inputs_hash(&run.params) != run.inputs
    }

    /// True if the output of the last run is out of date and the last run
    /// has the line layers of the page.
    pub fn enclose_stale(&self) -> bool {
        let same =
            (self.enclose.last.as_ref()).is_some_and(|r| r.params.lines == self.enclose_lines());
        same && self.enclose_last_stale()
    }

    /// True if layer `id` is the output of the last run, and an input of the
    /// run changed after it.
    pub fn is_stale_enclose_output(&self, id: LayerId) -> bool {
        self.enclose_output() == Some(id) && self.enclose_last_stale()
    }

    /// Runs the operation from the toolbox, and keeps the result for the
    /// note of the toolbox.
    pub fn run_enclose(&mut self) {
        let params = self.enclose_params();
        self.toolbox_note = Some(match self.enclose(params) {
            None => "The inputs are not ready.".to_string(),
            Some((_, 0)) => "The lines close no area.".to_string(),
            Some((_, 1)) => "Made 1 polygon.".to_string(),
            Some((_, n)) => format!("Made {n} polygons."),
        });
    }

    /// Runs the operation again with the inputs of the last run. The new
    /// layer replaces the old output.
    pub fn run_enclose_again(&mut self) {
        let Some(run) = &self.enclose.last else {
            return;
        };
        let params = run.params.clone();
        self.enclose.lines = params.lines.clone();
        self.enclose.points = params.points;
        self.enclose.limit = params.limit.clone();
        self.enclose.gap_km = params.gap_km;
        self.run_enclose();
    }

    /// Runs the operation and adds its output layer, as one undo step. The
    /// layer replaces the output of the last run on the same line layers.
    /// Returns the new layer and its number of polygons.
    pub fn enclose(&mut self, params: Params) -> Option<(LayerId, usize)> {
        if params.lines.is_empty() || self.globe.busy() {
            return None;
        }
        let map = self.limit_map(&params.limit);
        let features: Vec<Feature> = run_project(&self.doc.project, map.as_ref(), &params)?;
        let count = features.len();
        let replaced = match &self.enclose.last {
            Some(run) if run.params.lines == params.lines => self.enclose_output(),
            _ => None,
        };
        let place =
            replaced.and_then(|id| self.doc.project.layers().iter().position(|l| l.id == id));
        let name = match replaced.and_then(|id| self.doc.layer(id)) {
            Some(layer) => layer.name.clone(),
            None => {
                let first = self.doc.layer(params.lines[0]).map_or("Lines", |l| &l.name);
                format!("{first} polygons")
            }
        };
        self.commit_selection_form();
        self.commit_new_feature();
        self.save_edit();
        if let Some(id) = replaced {
            self.drop_layer(id);
        }
        let choice = self.enclose.collection.take();
        let into = self.begin_new_layer(choice.as_ref());
        self.enclose.collection = choice.map(|_| CollectionChoice::Existing(into));
        let imported = vale_import::Imported {
            layers: vec![vale_import::ImportedLayer {
                name,
                kind: GeometryKind::Polygon,
                features,
            }],
            skipped: 0,
        };
        let id = self.doc.add_imported(imported, None).first().copied();
        if let (Some(id), Some(place)) = (id, place) {
            self.doc.move_layer(id, place);
        }
        self.end_new_layer();
        self.sync_globe();
        self.touch();
        self.save_edit();
        let id = id?;
        self.enclose.last = Some(Run {
            inputs: self.inputs_hash(&params),
            levels: self.held_levels(&params.limit),
            params,
            output: id,
        });
        Some((id, count))
    }
}
