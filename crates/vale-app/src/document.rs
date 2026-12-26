//! The document: project, map frame, and layer entries.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use vale_import::ImportError;
use vale_import::geojson::{self, Imported};
use vale_render::{Symbol, Symbols};
use vale_sphere::ProjectionSpec;
use vale_store::{
    Field, FieldType, GeometryKind, Layer, LayerId, LayerKind, MapId, MapRecord, MapStyleId,
    MapStyleRecord, Project, ProjectionPreset, Units, World,
};
use vale_style::{Color, LabelClass, LayerStyle, MapStyle, Stroke, Weights};

use crate::view::View;
use crate::world;

/// One layer in the drawing order.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerEntry {
    pub layer: LayerId,
    pub style: LayerStyle,
}

/// How the map looks: view, layer styles, and map style. The projection is
/// on the map of the atlas.
#[derive(Clone, Debug, PartialEq)]
pub struct MapFrame {
    /// `None` means fit the world at the next compose.
    pub view: Option<View>,
    /// One entry for each vector layer of the project, in the order of the
    /// project. The first entry is at the bottom.
    pub entries: Vec<LayerEntry>,
    pub graticule: bool,
    pub labels: bool,
    pub style: MapStyle,
}

/// The source of the revisions of all projects. Two states of a project
/// never get the same revision.
static REVISIONS: AtomicU64 = AtomicU64::new(1);

/// A project with a revision. Each mutable borrow gives it a new revision,
/// so a project with the same revision has no change.
#[derive(Clone, Debug)]
pub struct Tracked {
    project: Project,
    revision: u64,
}

impl Tracked {
    pub fn new(project: Project) -> Tracked {
        Tracked {
            project,
            revision: REVISIONS.fetch_add(1, Ordering::Relaxed),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

impl Deref for Tracked {
    type Target = Project;

    fn deref(&self) -> &Project {
        &self.project
    }
}

impl DerefMut for Tracked {
    fn deref_mut(&mut self) -> &mut Project {
        self.revision = REVISIONS.fetch_add(1, Ordering::Relaxed);
        &mut self.project
    }
}

impl PartialEq for Tracked {
    fn eq(&self, other: &Tracked) -> bool {
        self.project == other.project
    }
}

impl PartialEq<Project> for Tracked {
    fn eq(&self, other: &Project) -> bool {
        self.project == *other
    }
}

impl PartialEq<Tracked> for Project {
    fn eq(&self, other: &Tracked) -> bool {
        *self == other.project
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub project: Tracked,
    pub frame: MapFrame,
    symbols: SymbolLibrary,
}

/// The symbols that the styles can use: the symbols of the project.
#[derive(Clone, Debug)]
struct SymbolLibrary {
    symbols: Arc<Symbols>,
    /// The names of the project symbols that the library holds.
    names: Vec<String>,
}

impl PartialEq for SymbolLibrary {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names
    }
}

impl SymbolLibrary {
    fn of(project: &Project) -> SymbolLibrary {
        let mut symbols = Symbols::default();
        for record in project.symbols() {
            match Symbol::from_svg(&record.svg) {
                Ok(symbol) => symbols.insert(&record.name, symbol),
                Err(e) => eprintln!("The symbol {:?} is not valid: {e}", record.name),
            }
        }
        SymbolLibrary {
            symbols: Arc::new(symbols),
            names: project.symbols().iter().map(|r| r.name.clone()).collect(),
        }
    }
}

/// The largest SVG file that a project takes as a symbol, in bytes.
pub const MAX_SYMBOL_BYTES: u64 = 1 << 20;

/// The style that a layer holds. A style that does not parse is the default style.
fn stored_style(layer: &Layer) -> Option<LayerStyle> {
    let text = layer.style.as_deref()?;
    LayerStyle::from_json(text)
        .inspect_err(|e| eprintln!("The style of layer {:?} is not valid: {e}", layer.name))
        .ok()
}

fn rank(kind: GeometryKind) -> u8 {
    match kind {
        GeometryKind::Polygon => 0,
        GeometryKind::Line => 1,
        GeometryKind::Point => 2,
    }
}

/// The rank of a layer in the order of an import. A raster layer draws
/// below each imported layer.
fn layer_rank(layer: &Layer) -> u8 {
    layer.geometry().map_or(0, rank)
}

impl Document {
    pub fn empty() -> Self {
        let project = Project::new(World::default());
        Document {
            symbols: SymbolLibrary::of(&project),
            project: Tracked::new(project),
            frame: MapFrame {
                view: None,
                entries: Vec::new(),
                graticule: true,
                labels: true,
                style: MapStyle::default(),
            },
        }
    }

    /// The bundled Natural Earth 110m world.
    pub fn sample() -> Self {
        let mut doc = Document::empty();
        doc.project.world = World {
            name: "Earth (sample)".to_string(),
            radius_km: 6371.0,
            units: Units::Metric,
            ..World::default()
        };
        let sources: [(&str, &str); 3] = [
            (
                "Land",
                include_str!("../../../data/natural-earth/110m/ne_110m_land.geojson"),
            ),
            (
                "Rivers",
                include_str!(
                    "../../../data/natural-earth/110m/ne_110m_rivers_lake_centerlines.geojson"
                ),
            ),
            (
                "Places",
                include_str!(
                    "../../../data/natural-earth/110m/ne_110m_populated_places_simple.geojson"
                ),
            ),
        ];
        let mut ids = Vec::new();
        for (name, text) in sources {
            let imported = geojson::read_str(name, text).expect("bundled sample data is valid");
            ids.extend(doc.add_imported(imported));
        }
        let (land, rivers, places) = (ids[0], ids[1], ids[2]);

        let s = &mut doc.entry_mut(land).unwrap().style;
        s.set_fill(Some(Color::rgb(244, 241, 232)));
        s.set_stroke(Some(Stroke::solid(Color::rgb(150, 160, 165), 0.6)));

        let s = &mut doc.entry_mut(rivers).unwrap().style;
        s.set_stroke(Some(Stroke::solid(Color::rgb(90, 150, 200), 1.2)));
        s.label.enabled = true;
        s.label.text = "name".to_string();
        s.label.size = 11.0;
        s.label.italic = true;
        s.label.color = Color::rgb(40, 100, 160);

        let s = &mut doc.entry_mut(places).unwrap().style;
        s.set_fill(Some(Color::rgb(60, 60, 60)));
        s.set_stroke(Some(Stroke::solid(Color::rgb(255, 255, 255), 1.0)));
        s.set_point_radius(2.5);
        s.label.enabled = true;
        s.label.text = "name".to_string();
        s.label.priority_field = Some("pop_max".to_string());
        s.label.size = 11.0;
        s.label.italic = false;
        s.label.color = Color::rgb(30, 30, 30);
        doc
    }

    /// Adds each layer above the layers of its kind and of the kinds that
    /// draw below it, in the layer records and in the collection that it
    /// joins. Polygons draw below lines, and lines draw below points.
    pub fn add_imported(&mut self, imported: Imported) -> Vec<LayerId> {
        let mut ids = Vec::new();
        for l in imported.layers {
            let new_rank = rank(l.kind);
            let to = self
                .project
                .layers()
                .iter()
                .rposition(|x| layer_rank(x) <= new_rank)
                .map_or(0, |i| i + 1);
            let id = self.project.add_layer(l.name, l.kind, l.features);
            self.project.move_layer(id, to);
            let into = self.project.new_layer_collection();
            let mut members = self
                .project
                .collection(into)
                .map_or(vec![], |c| c.layers.clone());
            members.retain(|m| *m != id);
            let below = |m: &LayerId| {
                self.project
                    .layer(*m)
                    .is_some_and(|x| layer_rank(x) <= new_rank)
            };
            let at = members.iter().rposition(below).map_or(0, |i| i + 1);
            self.project.move_in_collection(into, id, at);
            self.sync_entries();
            ids.push(id);
        }
        ids
    }

    /// Adds an empty layer on top. Its name is the kind and the first number
    /// that no layer of the project has, for example "Lines 2". A point
    /// layer gets a `name` text field, and its points get labels from it.
    pub fn add_layer(&mut self, kind: GeometryKind) -> LayerId {
        let noun = match kind {
            GeometryKind::Point => "Points",
            GeometryKind::Line => "Lines",
            GeometryKind::Polygon => "Polygons",
        };
        let name = (1..)
            .map(|n| format!("{noun} {n}"))
            .find(|name| self.project.layers().iter().all(|l| &l.name != name))
            .expect("a free number");
        let id = self.project.add_layer(name, kind, Vec::new());
        if kind == GeometryKind::Point {
            self.project
                .add_field(id, Field::new("name", FieldType::Text));
        }
        self.sync_entries();
        id
    }

    /// Puts the entries in the order of the vector layers of the project. A
    /// vector layer with no entry gets one with the default style. A raster
    /// layer has no entry.
    fn sync_entries(&mut self) {
        let mut old = std::mem::take(&mut self.frame.entries);
        let mut counts = [0; 3];
        for layer in self.project.layers() {
            let Some(kind) = layer.geometry() else {
                continue;
            };
            let ordinal = &mut counts[rank(kind) as usize];
            let entry = match old.iter().position(|e| e.layer == layer.id) {
                Some(i) => old.swap_remove(i),
                None => LayerEntry {
                    layer: layer.id,
                    style: stored_style(layer).unwrap_or_else(|| {
                        LayerStyle::default_for(kind, *ordinal, &layer.field_names())
                    }),
                },
            };
            *ordinal += 1;
            self.frame.entries.push(entry);
        }
    }

    /// Replaces the project. An entry stays if the new project has a layer
    /// with its ID and its kind. Each other layer gets a new entry.
    pub fn set_project(&mut self, project: Project) {
        let projection = self.projection(self.first_map());
        let old = std::mem::replace(&mut *self.project, project);
        if old.world.radius_km != self.project.world.radius_km
            || projection != self.projection(self.first_map())
        {
            self.frame.view = None;
        }
        let kind = |p: &Project, id| p.layer(id).map(|l| l.kind);
        let new = &self.project;
        self.frame
            .entries
            .retain(|e| kind(new, e.layer).is_some() && kind(new, e.layer) == kind(&old, e.layer));
        for entry in &mut self.frame.entries {
            let Some(layer) = new.layer(entry.layer) else {
                continue;
            };
            if layer
                .style
                .as_ref()
                .is_some_and(|t| *t != entry.style.to_json())
                && let Some(style) = stored_style(layer)
            {
                entry.style = style;
            }
        }
        self.sync_entries();
        self.sync_symbols();
    }

    /// The symbols that the styles can use: the symbols of the project.
    pub fn symbols(&self) -> &Arc<Symbols> {
        &self.symbols.symbols
    }

    /// Reads the symbols of the project again, if they changed.
    pub fn sync_symbols(&mut self) {
        let same = self.symbols.names.iter().map(String::as_str).eq(self
            .project
            .symbols()
            .iter()
            .map(|r| r.name.as_str()));
        if !same {
            self.symbols = SymbolLibrary::of(&self.project);
        }
    }

    /// Adds an SVG file to the symbols of the project, and returns its name.
    /// The name comes from `name`, and it is not the name of another symbol of
    /// the project.
    pub fn add_symbol(&mut self, name: &str, svg: String) -> Result<String, String> {
        if svg.len() as u64 > MAX_SYMBOL_BYTES {
            return Err("The file is larger than 1 MB".to_string());
        }
        Symbol::from_svg(&svg).map_err(|e| {
            let mut text = e.to_string();
            if let Some(first) = text.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            text
        })?;
        let name = self.project.add_symbol(name, svg, &[]);
        self.sync_symbols();
        Ok(name)
    }

    /// The layers whose label font is missing, with the warning of each.
    /// The fonts are the fonts of the label styles and of the label classes
    /// of each map and each map style. `families` are the families that the
    /// labels can use.
    pub fn missing_fonts(&self, families: &[String]) -> Vec<(LayerId, String)> {
        let atlas = &self.project.atlas;
        (self.frame.entries.iter())
            .filter_map(|e| {
                let maps = atlas.maps.iter().map(|m| &m.labels);
                let stored = (maps.chain(atlas.map_styles.iter().map(|s| &s.labels)))
                    .filter_map(|labels| labels.get(&e.layer))
                    .filter_map(|t| vale_style::classes_from_json(t).ok())
                    .flatten()
                    .map(|c| c.font);
                let warning = std::iter::once(e.style.label.font.clone())
                    .chain(stored)
                    .find_map(|font| crate::fonts::missing(font.as_deref(), families))?;
                Some((e.layer, warning))
            })
            .collect()
    }

    /// The font families that the labels and the furniture of the project
    /// name, sorted and without duplicates.
    pub fn used_fonts(&self) -> Vec<String> {
        use crate::ui::atlas::{EdgeSet, TextPart};
        let atlas = &self.project.atlas;
        let mut fonts: Vec<Option<String>> = (self.frame.entries.iter())
            .map(|e| e.style.label.font.clone())
            .collect();
        let maps = atlas.maps.iter().map(|m| &m.labels);
        for labels in maps.chain(atlas.map_styles.iter().map(|s| &s.labels)) {
            let classes = labels
                .values()
                .filter_map(|text| vale_style::classes_from_json(text).ok());
            fonts.extend(classes.flatten().map(|class| class.font));
        }
        for frame in atlas.pages.iter().flat_map(|page| &page.frames) {
            let edges = EdgeSet::ALL.map(|set| set.of(&frame.graticule).font.clone());
            fonts.extend(edges);
            fonts.push(frame.border.grid_text.font.clone());
        }
        for item in atlas.pages.iter().flat_map(|page| &page.furniture) {
            let parts = TextPart::ALL.into_iter();
            fonts.extend(parts.filter_map(|part| Some(part.of(&item.item)?.font.clone())));
        }
        let mut fonts: Vec<String> = fonts.into_iter().flatten().collect();
        fonts.sort();
        fonts.dedup();
        fonts
    }

    /// The style of each vector layer whose project layer does not hold it, as JSON.
    pub fn changed_styles(&self) -> Vec<(LayerId, String)> {
        self.frame
            .entries
            .iter()
            .filter_map(|e| {
                let stored = self.project.layer(e.layer)?.style.as_deref();
                let json = e.style.to_json();
                (stored != Some(json.as_str())).then_some((e.layer, json))
            })
            .collect()
    }

    /// Writes each changed style into the project.
    pub fn store_styles(&mut self) {
        for (id, json) in self.changed_styles() {
            self.project.set_layer_style(id, Some(json));
        }
    }

    pub fn open_geojson(&mut self, path: &Path) -> Result<Vec<LayerId>, ImportError> {
        let imported = geojson::read_file(path)?;
        Ok(self.add_imported(imported))
    }

    /// Removes the entry and the layer, and each mask of the layer.
    pub fn remove_layer(&mut self, id: LayerId) -> bool {
        self.frame.entries.retain(|e| e.layer != id);
        for entry in &mut self.frame.entries {
            if entry.style.style.mask.is_some_and(|m| m.layer() == id) {
                entry.style.style.mask = None;
            }
        }
        let atlas = &mut self.project.atlas;
        let maps = atlas.maps.iter_mut().map(|m| &mut m.styles);
        for styles in maps.chain(atlas.map_styles.iter_mut().map(|s| &mut s.styles)) {
            for text in styles.values_mut() {
                let Ok(mut style) = LayerStyle::from_json(text) else {
                    continue;
                };
                if style.style.mask.is_some_and(|m| m.layer() == id) {
                    style.style.mask = None;
                    *text = style.to_json();
                }
            }
        }
        self.project.remove_layer(id).is_some()
    }

    /// Moves a layer of the map past the next layer of the map. `up` moves
    /// toward the top of the drawing. Returns false at the end.
    pub fn move_entry(&mut self, id: LayerId, up: bool) -> bool {
        let entries = &self.frame.entries;
        let Some(i) = entries.iter().position(|e| e.layer == id) else {
            return false;
        };
        let next = if up {
            i.checked_add(1)
        } else {
            i.checked_sub(1)
        };
        let Some(next) = next.and_then(|i| entries.get(i)).map(|e| e.layer) else {
            return false;
        };
        let layers = self.project.layers();
        let to = layers.iter().position(|l| l.id == next);
        to.is_some_and(|to| self.move_layer(id, to))
    }

    /// Moves a layer one place in the draw order of the layers of each kind.
    /// `up` moves toward the top of the drawing. Returns false at the end.
    pub fn move_by_one(&mut self, id: LayerId, up: bool) -> bool {
        let layers = self.project.layers();
        let Some(i) = layers.iter().position(|l| l.id == id) else {
            return false;
        };
        if (up && i + 1 >= layers.len()) || (!up && i == 0) {
            return false;
        }
        self.move_layer(id, if up { i + 1 } else { i - 1 })
    }

    /// Moves a layer to index `to` of the list `shown`, a part of the order
    /// of the layer records that holds the layer. Index 0 is the bottom.
    /// Each layer that is not in `shown` keeps its place.
    pub fn move_in(&mut self, id: LayerId, shown: &[LayerId], to: usize) -> bool {
        let rest: Vec<LayerId> = shown.iter().copied().filter(|l| *l != id).collect();
        let order: Vec<LayerId> = self.project.layers().iter().map(|l| l.id).collect();
        let others: Vec<LayerId> = order.iter().copied().filter(|l| *l != id).collect();
        let at = |l: LayerId| others.iter().position(|o| *o == l);
        let index = match to.min(rest.len()).checked_sub(1) {
            Some(below) => at(rest[below]).map(|i| i + 1),
            None => rest.first().and_then(|l| at(*l)),
        };
        match index {
            Some(index) => self.move_layer(id, index),
            None => false,
        }
    }

    /// Moves a layer to this index of the order of the layer records. Index
    /// 0 is the bottom.
    pub fn move_layer(&mut self, id: LayerId, to: usize) -> bool {
        let moved = self.project.move_layer(id, to);
        self.sync_entries();
        moved
    }

    /// Gives a layer a new name. A blank name changes nothing.
    /// Gives a layer a new name. The expressions that read a raster layer
    /// by its name keep the layer, if no other raster layer has the old
    /// name or the new name.
    pub fn rename_layer(&mut self, id: LayerId, name: &str) -> bool {
        let name = name.trim();
        let Some(layer) = self.project.layer(id) else {
            return false;
        };
        let old = layer.name.clone();
        let raster = layer.raster().is_some();
        if name.is_empty() || !self.project.rename_layer(id, name.to_string()) {
            return false;
        }
        let other = |n: &str| {
            (self.project.layers().iter())
                .any(|l| l.id != id && l.raster().is_some() && l.name == n)
        };
        if raster && old != name && !other(&old) && !other(name) {
            self.rewrite_styles(
                None,
                |s| s.rename_raster(&old, name),
                |c| c.rename_raster(&old, name),
            );
        }
        true
    }

    /// Gives a field of a vector layer a new name. Each expression of the
    /// layer keeps the field: in the globe style, and in the styles and the
    /// label classes of the maps and the map styles.
    pub fn rename_field(&mut self, id: LayerId, old: &str, new: &str) -> bool {
        if !self.project.rename_field(id, old, new) {
            return false;
        }
        self.rewrite_styles(
            Some(id),
            |s| s.rename_field(old, new),
            |c| c.rename_field(old, new),
        );
        true
    }

    /// Changes the styles and the label classes of layer `only`, or of each
    /// layer if `None`: in the globe style, and in the maps and the map
    /// styles.
    fn rewrite_styles(
        &mut self,
        only: Option<LayerId>,
        style: impl Fn(&mut LayerStyle),
        class: impl Fn(&mut LabelClass),
    ) {
        let wanted = |id: &LayerId| only.is_none_or(|o| o == *id);
        (self.frame.entries.iter_mut())
            .filter(|e| wanted(&e.layer))
            .for_each(|e| style(&mut e.style));
        let atlas = &mut self.project.atlas;
        let maps = atlas
            .maps
            .iter_mut()
            .map(|m| (&mut m.styles, &mut m.labels));
        let shared = (atlas.map_styles.iter_mut()).map(|s| (&mut s.styles, &mut s.labels));
        for (styles, labels) in maps.chain(shared) {
            for (_, text) in styles.iter_mut().filter(|(id, _)| wanted(id)) {
                if let Ok(mut s) = LayerStyle::from_json(text) {
                    let before = s.to_json();
                    style(&mut s);
                    let after = s.to_json();
                    if after != before {
                        *text = after;
                    }
                }
            }
            for (_, text) in labels.iter_mut().filter(|(id, _)| wanted(id)) {
                if let Ok(mut classes) = vale_style::classes_from_json(text) {
                    let before = vale_style::classes_to_json(&classes);
                    classes.iter_mut().for_each(&class);
                    let after = vale_style::classes_to_json(&classes);
                    if after != before {
                        *text = after;
                    }
                }
            }
        }
    }

    pub fn set_visible(&mut self, id: LayerId, visible: bool) -> bool {
        self.project.set_layer_visible(id, visible)
    }

    pub fn visible(&self, id: LayerId) -> bool {
        self.project.layer(id).is_some_and(|l| l.visible)
    }

    pub fn entry(&self, id: LayerId) -> Option<&LayerEntry> {
        self.frame.entries.iter().find(|e| e.layer == id)
    }

    pub fn entry_mut(&mut self, id: LayerId) -> Option<&mut LayerEntry> {
        self.frame.entries.iter_mut().find(|e| e.layer == id)
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.project.layer(id)
    }

    /// Clamps to `world::RADIUS_KM` and rescales the view so the map looks the same.
    pub fn set_radius_km(&mut self, km: f64) {
        let new = km.clamp(*world::RADIUS_KM.start(), *world::RADIUS_KM.end());
        let old = self.project.world.radius_km;
        if let Some(v) = &mut self.frame.view {
            v.center = kurbo::Point::new(v.center.x * new / old, v.center.y * new / old);
            v.scale *= old / new;
        }
        self.project.world.radius_km = new;
    }

    /// The first map of the atlas. The single map view draws it.
    pub fn first_map(&self) -> MapId {
        self.project.atlas.maps[0].id
    }

    /// The projection of a map. An unknown map, or a string that the app
    /// cannot read, is the default projection.
    pub fn projection(&self, map: MapId) -> ProjectionSpec {
        self.project
            .atlas
            .map(map)
            .and_then(|m| ProjectionSpec::from_proj(&m.projection))
            .unwrap_or_default()
    }

    pub fn set_projection(&mut self, map: MapId, spec: ProjectionSpec) {
        let text = spec.to_proj();
        let first = self.first_map();
        let Some(record) = self.project.atlas.map_mut(map) else {
            return;
        };
        if record.projection == text {
            return;
        }
        record.projection = text;
        if map == first {
            self.frame.view = None;
        }
    }

    /// The custom projections of the project.
    pub fn presets(&self) -> &[ProjectionPreset] {
        &self.project.atlas.presets
    }

    /// Saves the projection of a map as a custom projection. The name must
    /// not be empty. A custom projection with that name changes.
    pub fn save_preset(&mut self, map: MapId, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let text = self.projection(map).to_proj();
        self.project.atlas.save_preset(name, &text);
        true
    }

    /// Removes a custom projection. A map that uses it keeps its projection.
    pub fn remove_preset(&mut self, name: &str) -> bool {
        self.project.atlas.remove_preset(name)
    }

    /// Gives a map the projection of a custom projection. Returns false if
    /// the project has none with that name, or if the string is not one of the app.
    pub fn apply_preset(&mut self, map: MapId, name: &str) -> bool {
        let spec = self
            .presets()
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| ProjectionSpec::from_proj(&p.projection));
        let Some(spec) = spec else {
            return false;
        };
        self.set_projection(map, spec);
        true
    }

    /// Gives each map with no map style and each map style a copy of the
    /// globe style of each layer that it has no style for, and turns the
    /// style overrides of an older file into styles. Returns `true` if the
    /// project changed.
    pub fn fill_map_styles(&mut self) -> bool {
        let layers = crate::map_styles::needed(&self.project);
        if layers.is_empty() {
            return false;
        }
        let globe: Vec<_> = (layers.into_iter())
            .filter_map(|id| Some((id, self.layer_style(id)?.to_json())))
            .collect();
        crate::map_styles::fill_with(&mut self.project, &globe)
    }

    /// The stored style of a layer in a target, as JSON. A map with no entry
    /// gives the entry of its map style.
    fn style_text(&self, target: Target, layer: LayerId) -> Option<&String> {
        let atlas = &self.project.atlas;
        match target {
            Target::Map(m) => atlas.style_text(m, layer),
            Target::Style(s) => atlas.map_style(s)?.styles.get(&layer),
        }
    }

    /// True if a map links to a map style and holds its own style for a
    /// layer.
    pub fn own_style(&self, map: MapId, layer: LayerId) -> bool {
        let record = self.project.atlas.map(map);
        record.is_some_and(|m| m.style.is_some() && m.styles.contains_key(&layer))
    }

    /// The label classes of a layer in a map. A map with no classes for the
    /// layer, a map whose classes do not read, and `None` give the class of
    /// the label style of the layer. The priority of that class is the place
    /// of the layer in the draw order.
    pub fn label_classes(&self, map: Option<MapId>, layer: LayerId) -> Vec<LabelClass> {
        match map {
            Some(map) => self.label_classes_in(Target::Map(map), layer),
            None => self.default_classes(layer, self.layer_style(layer)),
        }
    }

    /// The label classes of a layer in a target. A map gives the classes
    /// that it draws. A target with no classes for the layer gives the class
    /// of the label style of the layer in the target.
    pub fn label_classes_in(&self, target: impl Into<Target>, layer: LayerId) -> Vec<LabelClass> {
        let target = target.into();
        let stored = self
            .label_text(target, layer)
            .and_then(|t| vale_style::classes_from_json(t).ok());
        if let Some(classes) = stored {
            return classes;
        }
        self.default_classes(layer, self.map_style(target, layer))
    }

    /// The stored label classes of a layer in a target, as JSON. A map
    /// with no entry gives the entry of its map style.
    fn label_text(&self, target: Target, layer: LayerId) -> Option<&String> {
        let atlas = &self.project.atlas;
        match target {
            Target::Map(m) => atlas.label_text(m, layer),
            Target::Style(s) => atlas.map_style(s)?.labels.get(&layer),
        }
    }

    /// The class of a label style, with the place of the layer in the draw
    /// order as its priority.
    fn default_classes(&self, layer: LayerId, style: Option<LayerStyle>) -> Vec<LabelClass> {
        let Some(position) = self.frame.entries.iter().position(|e| e.layer == layer) else {
            return Vec::new();
        };
        let (Some(l), Some(style)) = (self.layer(layer), style) else {
            return Vec::new();
        };
        let Some(kind) = l.geometry() else {
            return Vec::new();
        };
        LabelClass::from_style(&l.name, &style.label, kind, position as i32)
            .into_iter()
            .collect()
    }

    /// Stores the label classes of a layer in a target. In a map that links
    /// to a map style, the classes become the own classes of the map, unless
    /// they are the classes of the map style. Returns false if nothing
    /// changed.
    pub fn set_label_classes(
        &mut self,
        target: impl Into<Target>,
        layer: LayerId,
        classes: &[LabelClass],
    ) -> bool {
        let target = target.into();
        let shared = self.linked_style(target);
        let same = shared.is_some_and(|s| self.label_classes_in(s, layer) == classes);
        let Some((_, _, labels)) = self.parts_mut(target) else {
            return false;
        };
        put_own(labels, layer, vale_style::classes_to_json(classes), same)
    }

    /// The map style of a map, as a target. `None` for a map style, and for
    /// a map with no map style.
    fn linked_style(&self, target: Target) -> Option<Target> {
        let Target::Map(map) = target else {
            return None;
        };
        Some(Target::Style(self.project.atlas.map(map)?.style?))
    }

    /// The hidden layers, the layer styles, and the label classes of a
    /// target.
    fn parts_mut(&mut self, target: Target) -> Option<Parts<'_>> {
        let atlas = &mut self.project.atlas;
        match target {
            Target::Map(m) => {
                let m = atlas.map_mut(m)?;
                Some((&mut m.hidden, &mut m.styles, &mut m.labels))
            }
            Target::Style(s) => {
                let s = atlas.map_style_mut(s)?;
                Some((&mut s.hidden, &mut s.styles, &mut s.labels))
            }
        }
    }

    /// The layer with the style of a map. `None` is the globe style.
    pub fn map_entry(&self, map: Option<MapId>, layer: LayerId) -> Option<Cow<'_, LayerEntry>> {
        let entry = self.entry(layer)?;
        let style = map.and_then(|m| self.parsed_style(Target::Map(m), layer));
        Some(match style {
            Some(style) => Cow::Owned(LayerEntry { layer, style }),
            None => Cow::Borrowed(entry),
        })
    }

    /// The stored style of a layer in a target, if it parses.
    fn parsed_style(&self, target: Target, layer: LayerId) -> Option<LayerStyle> {
        let text = self.style_text(target, layer)?;
        LayerStyle::from_json(text)
            .inspect_err(|e| eprintln!("The style of layer {layer:?} in a map is not valid: {e}"))
            .ok()
    }

    /// The style of a layer: the style of its entry, or the stored style of
    /// a raster layer or an image layer.
    pub fn layer_style(&self, layer: LayerId) -> Option<LayerStyle> {
        match self.entry(layer) {
            Some(entry) => Some(entry.style.clone()),
            None => stored_style(self.project.layer(layer)?),
        }
    }

    /// The style of a layer in a target. A map gives the style that it
    /// draws. A target with no style for the layer gives the globe style.
    pub fn map_style(&self, target: impl Into<Target>, layer: LayerId) -> Option<LayerStyle> {
        self.layer(layer)?;
        (self.parsed_style(target.into(), layer)).or_else(|| self.layer_style(layer))
    }

    /// Makes `edited` the style of a layer in a target. In a map that links
    /// to a map style, the style becomes the own style of the map, unless it
    /// is the style of the map style. Returns false if nothing changed.
    pub fn set_map_style(
        &mut self,
        target: impl Into<Target>,
        layer: LayerId,
        edited: &LayerStyle,
    ) -> bool {
        if self.layer(layer).is_none() {
            return false;
        }
        let target = target.into();
        let text = edited.to_json();
        let shared = self.linked_style(target);
        let same = shared.is_some_and(|s| self.style_text(s, layer) == Some(&text));
        let Some((_, styles, _)) = self.parts_mut(target) else {
            return false;
        };
        put_own(styles, layer, text, same)
    }

    /// The label weights of a layer in a target. They are part of the style of
    /// the layer in the target.
    pub fn weights(&self, target: impl Into<Target>, layer: LayerId) -> Weights {
        (self.map_style(target, layer)).map_or_else(Weights::default, |s| s.weights)
    }

    /// Sets the label weights of a layer in a target. Returns false if nothing
    /// changed.
    pub fn set_weights(
        &mut self,
        target: impl Into<Target>,
        layer: LayerId,
        weights: Weights,
    ) -> bool {
        let target = target.into();
        let Some(mut style) = self.map_style(target, layer) else {
            return false;
        };
        if style.weights == weights {
            return false;
        }
        style.weights = weights;
        self.set_map_style(target, layer, &style)
    }

    /// True if `map` links to a map style, and class `i` of `layer` in the map
    /// differs from class `i` of the layer in the map style, or the map style
    /// has no such class.
    pub fn label_class_edited(&self, map: MapId, layer: LayerId, i: usize) -> bool {
        let Some(shared) = self.linked_style(Target::Map(map)) else {
            return false;
        };
        let own = self.label_classes_in(map, layer);
        own.get(i) != self.label_classes_in(shared, layer).get(i)
    }

    /// True if `map` links to a map style, and the label weights of a vector
    /// layer differ from the weights in the map style.
    pub fn weights_edited(&self, map: MapId) -> bool {
        let Some(shared) = self.linked_style(Target::Map(map)) else {
            return false;
        };
        (self.project.layers().iter())
            .filter(|l| l.geometry().is_some())
            .any(|l| self.weights(map, l.id) != self.weights(shared, l.id))
    }

    /// Removes the own style, switch, and label classes of a layer in a map
    /// that links to a map style, so that the layer looks as in the map
    /// style. Returns false if nothing changed.
    pub fn reset_layer_to_map_style(&mut self, map: MapId, layer: LayerId) -> bool {
        let record = self.project.atlas.map_mut(map);
        let Some(record) = record.filter(|m| m.style.is_some()) else {
            return false;
        };
        let style = record.styles.remove(&layer).is_some();
        let labels = record.labels.remove(&layer).is_some();
        let hidden = record.hidden.remove(&layer);
        let shown = record.shown.remove(&layer);
        style || labels || hidden || shown
    }

    /// Makes a copy of the globe style the style of a layer in a target.
    /// Returns false if nothing changed.
    pub fn copy_globe_style(&mut self, target: impl Into<Target>, layer: LayerId) -> bool {
        let target = target.into();
        let Some(globe) = self.layer_style(layer) else {
            return false;
        };
        self.set_map_style(target, layer, &globe)
    }

    /// Makes a copy of the style of a layer in a target the globe style of
    /// the layer. The record of a raster layer or an image layer takes the
    /// colors and the look of the style. Returns false if nothing changed.
    pub fn copy_to_globe_style(&mut self, target: impl Into<Target>, layer: LayerId) -> bool {
        let Some(style) = self.map_style(target, layer) else {
            return false;
        };
        if self.layer_style(layer).as_ref() == Some(&style) {
            return false;
        }
        if let Some(entry) = self.entry_mut(layer) {
            entry.style = style.clone();
        }
        let Some(kind) = self.project.layer(layer).map(|l| l.kind) else {
            return false;
        };
        match kind {
            LayerKind::Raster(id) => {
                let record = self.project.raster_mut(id);
                if let (Some(record), Some(s)) = (record, style.raster_symbolizer()) {
                    crate::raster_style::apply_symbolizer(record, s, true);
                }
            }
            LayerKind::Image(id) => {
                if let Some(&look) = style.image_symbolizer() {
                    self.project.set_image_opacity(id, look.opacity);
                    self.project.set_image_blend(id, look.blend);
                }
            }
            LayerKind::Vector(_) => {}
        }
        self.project.set_layer_style(layer, Some(style.to_json()));
        true
    }

    /// True if a target shows a layer. A map shows a layer that one of its
    /// collections holds and that its layer switch shows.
    pub fn shown(&self, target: impl Into<Target>, layer: LayerId) -> bool {
        let atlas = &self.project.atlas;
        match target.into() {
            Target::Map(m) => self.switch_on(m, layer) && self.in_map(m, layer),
            Target::Style(s) => atlas
                .map_style(s)
                .is_some_and(|s| !s.hidden.contains(&layer)),
        }
    }

    /// True if the layer switch of a map is on.
    pub fn switch_on(&self, map: MapId, layer: LayerId) -> bool {
        let atlas = &self.project.atlas;
        atlas.map(map).is_some() && atlas.shows(map, layer)
    }

    /// True if a collection of the map holds the layer.
    pub fn in_map(&self, map: MapId, layer: LayerId) -> bool {
        (self.project.map_stack(map).iter())
            .filter_map(|c| self.project.collection(*c))
            .any(|c| c.layers.contains(&layer))
    }

    /// The layers that a map draws, from the bottom to the top: the layers
    /// of its collections in the order of its stack, with the switch on.
    pub fn map_layers(&self, map: MapId) -> Vec<LayerId> {
        (self.project.map_layer_ids(map).into_iter())
            .filter(|l| self.switch_on(map, *l))
            .collect()
    }

    /// Shows or hides a layer in a target. A map with a map style holds
    /// only the switches that differ from its map style. Returns false if
    /// nothing changed.
    pub fn set_shown(&mut self, target: impl Into<Target>, layer: LayerId, on: bool) -> bool {
        match target.into() {
            Target::Style(s) => {
                let Some(style) = self.project.atlas.map_style_mut(s) else {
                    return false;
                };
                set_member(&mut style.hidden, layer, !on)
            }
            Target::Map(m) => {
                let atlas = &mut self.project.atlas;
                let style_on = (atlas.style_of(m)).is_none_or(|s| !s.hidden.contains(&layer));
                let Some(map) = atlas.map_mut(m) else {
                    return false;
                };
                let own = on != style_on;
                let hidden = set_member(&mut map.hidden, layer, own && !on);
                let shown = set_member(&mut map.shown, layer, own && on);
                hidden || shown
            }
        }
    }

    /// A map with the settings that it draws as its own settings, and with
    /// no map style.
    pub fn resolved_map(&self, map: MapId) -> Option<MapRecord> {
        let atlas = &self.project.atlas;
        let record = atlas.map(map)?;
        let mut out = record.clone();
        out.style = None;
        out.shown.clear();
        out.styles = (self.project.layers().iter())
            .filter_map(|l| {
                let text = match atlas.style_text(map, l.id) {
                    Some(text) => text.clone(),
                    None => self.layer_style(l.id)?.to_json(),
                };
                Some((l.id, text))
            })
            .collect();
        let Some(style) = atlas.style_of(map) else {
            return Some(out);
        };
        let switches = (record.hidden.iter())
            .chain(&record.shown)
            .chain(&style.hidden);
        out.hidden = switches
            .copied()
            .filter(|&l| !atlas.shows(map, l))
            .collect();
        out.labels = (record.labels.keys())
            .chain(style.labels.keys())
            .filter_map(|&l| Some((l, atlas.label_text(map, l)?.clone())))
            .collect();
        Some(out)
    }

    /// Moves the settings that a map draws into a new map style with a
    /// free name, and links the map to it. The map keeps no settings of its
    /// own.
    pub fn save_as_map_style(&mut self, map: MapId) -> Option<MapStyleId> {
        let resolved = self.resolved_map(map)?;
        let atlas = &mut self.project.atlas;
        let id = atlas.add_map_style(MapStyleRecord {
            id: MapStyleId(0),
            name: String::new(),
            hidden: resolved.hidden,
            styles: resolved.styles,
            labels: resolved.labels,
        });
        let record = atlas.map_mut(map)?;
        record.style = Some(id);
        record.hidden.clear();
        record.shown.clear();
        record.styles.clear();
        record.labels.clear();
        Some(id)
    }

    /// Links a map to a map style, and the map drops its own switches,
    /// styles, and label classes. `None` unlinks the map, and the map keeps
    /// the settings that it draws. Returns false if nothing changed.
    pub fn link_map_style(&mut self, map: MapId, style: Option<MapStyleId>) -> bool {
        let atlas = &self.project.atlas;
        let Some(record) = atlas.map(map) else {
            return false;
        };
        if record.style == style || style.is_some_and(|s| atlas.map_style(s).is_none()) {
            return false;
        }
        let new = match style {
            Some(s) => MapRecord {
                style: Some(s),
                hidden: BTreeSet::new(),
                shown: BTreeSet::new(),
                styles: BTreeMap::new(),
                labels: BTreeMap::new(),
                ..record.clone()
            },
            None => match self.resolved_map(map) {
                Some(resolved) => resolved,
                None => return false,
            },
        };
        if let Some(record) = self.project.atlas.map_mut(map) {
            *record = new;
        }
        true
    }

    /// Deletes a map style. Each map with the map style keeps the settings
    /// that it draws. Returns false if the project has no such map style.
    pub fn delete_map_style(&mut self, id: MapStyleId) -> bool {
        if self.project.atlas.map_style(id).is_none() {
            return false;
        }
        let linked: Vec<MapId> = (self.project.atlas.maps.iter())
            .filter(|m| m.style == Some(id))
            .map(|m| m.id)
            .collect();
        for map in linked {
            self.link_map_style(map, None);
        }
        self.project.atlas.remove_map_style(id);
        true
    }

    /// The layers for which a map that links to a map style has its own
    /// style, switch, or label classes. A map with no map style has none.
    pub fn local_changes(&self, map: MapId) -> BTreeSet<LayerId> {
        let Some(m) = self.project.atlas.map(map).filter(|m| m.style.is_some()) else {
            return BTreeSet::new();
        };
        (m.styles.keys().chain(m.labels.keys()))
            .chain(m.hidden.iter().chain(&m.shown))
            .copied()
            .collect()
    }

    /// Moves the own styles, switches, and label classes of a map into its
    /// map style, so that each map with the map style gets them. Returns
    /// false if nothing changed.
    pub fn update_map_style(&mut self, map: MapId) -> bool {
        if self.local_changes(map).is_empty() {
            return false;
        }
        let atlas = &mut self.project.atlas;
        let Some(record) = atlas.map_mut(map) else {
            return false;
        };
        let linked = record.style;
        let (hidden, shown) = (take(&mut record.hidden), take(&mut record.shown));
        let (styles, labels) = (take(&mut record.styles), take(&mut record.labels));
        let Some(style) = linked.and_then(|s| atlas.map_style_mut(s)) else {
            return false;
        };
        style.hidden.extend(hidden);
        style.hidden.retain(|l| !shown.contains(l));
        style.styles.extend(styles);
        style.labels.extend(labels);
        true
    }

    /// Removes the own styles, switches, and label classes of a map that
    /// links to a map style. Returns false if nothing changed.
    pub fn reset_to_map_style(&mut self, map: MapId) -> bool {
        if self.local_changes(map).is_empty() {
            return false;
        }
        let Some(record) = self.project.atlas.map_mut(map) else {
            return false;
        };
        record.hidden.clear();
        record.shown.clear();
        record.styles.clear();
        record.labels.clear();
        true
    }

    /// Renames a map style. The name has no spaces at its ends, and it is
    /// not empty and not the name of another map style. Returns false if
    /// nothing changed.
    pub fn rename_map_style(&mut self, id: MapStyleId, name: &str) -> bool {
        let name = name.trim();
        let atlas = &mut self.project.atlas;
        if name.is_empty() || atlas.map_styles.iter().any(|s| s.name == name) {
            return false;
        }
        let Some(style) = atlas.map_style_mut(id) else {
            return false;
        };
        style.name = name.to_string();
        true
    }
}

/// The settings of a map or a map style that a map can change.
type Parts<'a> = (
    &'a mut BTreeSet<LayerId>,
    &'a mut BTreeMap<LayerId, String>,
    &'a mut BTreeMap<LayerId, String>,
);

/// Stores `text` as the own entry of a layer. With `shared`, the text is
/// the entry of the map style, and the own entry goes. Returns false if
/// nothing changed.
fn put_own(
    own: &mut BTreeMap<LayerId, String>,
    layer: LayerId,
    text: String,
    shared: bool,
) -> bool {
    if shared {
        return own.remove(&layer).is_some();
    }
    if own.get(&layer) == Some(&text) {
        return false;
    }
    own.insert(layer, text);
    true
}

/// Puts `item` in `set` or takes it out. Returns false if nothing changed.
fn set_member(set: &mut BTreeSet<LayerId>, item: LayerId, member: bool) -> bool {
    if member {
        set.insert(item)
    } else {
        set.remove(&item)
    }
}

/// The map or the map style whose settings an edit changes. A read of a map
/// gives the settings that the map draws.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Map(MapId),
    Style(MapStyleId),
}

impl From<MapId> for Target {
    fn from(map: MapId) -> Target {
        Target::Map(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_map_agrees_with_the_settings_that_the_map_draws() {
        let mut doc = Document::sample();
        let map = doc.project.atlas.maps[0].id;
        let layers: Vec<LayerId> = doc.frame.entries.iter().map(|e| e.layer).collect();
        let (a, b, c) = (layers[0], layers[1], layers[2]);
        let style = doc.save_as_map_style(map).unwrap();
        let s = Target::Style(style);
        assert!(doc.set_shown(s, a, false));
        assert!(doc.set_shown(s, b, false));
        assert!(doc.set_shown(map, b, true));
        assert!(doc.set_shown(map, c, false));
        let mut wide = doc.map_style(s, a).unwrap();
        wide.label.size = 31.0;
        assert!(doc.set_map_style(s, a, &wide));
        let mut wider = doc.map_style(map, b).unwrap();
        wider.label.size = 41.0;
        assert!(doc.set_map_style(map, b, &wider));
        let mut classes = doc.label_classes(Some(map), c);
        classes.clear();
        assert!(doc.set_label_classes(s, c, &classes));

        let resolved = doc.resolved_map(map).unwrap();
        assert_eq!(resolved.style, None);
        assert!(resolved.shown.is_empty());
        let before: Vec<_> = (layers.iter())
            .map(|&l| {
                let classes = doc.label_classes(Some(map), l);
                (doc.shown(map, l), doc.map_style(map, l), classes)
            })
            .collect();
        doc.project.atlas.maps[0] = resolved;
        let after: Vec<_> = (layers.iter())
            .map(|&l| {
                let classes = doc.label_classes(Some(map), l);
                (doc.shown(map, l), doc.map_style(map, l), classes)
            })
            .collect();
        assert_eq!(before, after);
        assert!(!after[0].0 && after[1].0 && !after[2].0);
        assert!(after[2].2.is_empty());
    }

    /// A sample with a second map, both maps linked to one map style.
    fn two_linked() -> (Document, MapId, MapId, MapStyleId, Vec<LayerId>) {
        let mut doc = Document::sample();
        let a = doc.project.atlas.maps[0].id;
        let b = doc.project.atlas.add_map();
        doc.fill_map_styles();
        let style = doc.save_as_map_style(a).unwrap();
        assert!(doc.link_map_style(b, Some(style)));
        let layers = doc.frame.entries.iter().map(|e| e.layer).collect();
        (doc, a, b, style, layers)
    }

    #[test]
    fn update_map_style_moves_the_local_changes_into_the_map_style() {
        let (mut doc, a, b, style, layers) = two_linked();
        let (l0, l1) = (layers[0], layers[1]);
        assert!(doc.local_changes(a).is_empty());
        assert!(!doc.update_map_style(a));
        let mut wide = doc.map_style(a, l0).unwrap();
        wide.label.size = 33.0;
        assert!(doc.set_map_style(a, l0, &wide));
        assert!(doc.set_shown(a, l1, false));
        let mut classes = doc.label_classes(Some(a), l1);
        classes.clear();
        assert!(doc.set_label_classes(a, l1, &classes));
        assert_eq!(doc.local_changes(a), BTreeSet::from([l0, l1]));
        assert!(doc.local_changes(b).is_empty());
        assert_ne!(doc.map_style(b, l0), Some(wide.clone()));

        assert!(doc.update_map_style(a));
        assert!(doc.local_changes(a).is_empty());
        for map in [a, b] {
            assert_eq!(doc.map_style(map, l0), Some(wide.clone()));
            assert!(!doc.shown(map, l1));
            assert!(doc.label_classes(Some(map), l1).is_empty());
        }
        assert_eq!(doc.map_style(Target::Style(style), l0), Some(wide));

        // A switch back on moves too.
        assert!(doc.set_shown(b, l1, true));
        assert!(doc.update_map_style(b));
        assert!(doc.shown(a, l1));
        assert!(doc.local_changes(b).is_empty());
    }

    #[test]
    fn reset_to_map_style_drops_the_local_changes() {
        let (mut doc, a, _, style, layers) = two_linked();
        let l0 = layers[0];
        let before = doc.map_style(a, l0);
        assert!(!doc.reset_to_map_style(a));
        let mut wide = before.clone().unwrap();
        wide.label.size = 33.0;
        assert!(doc.set_map_style(a, l0, &wide));
        assert!(doc.set_shown(a, l0, false));
        assert!(doc.reset_to_map_style(a));
        assert!(doc.local_changes(a).is_empty());
        assert_eq!(doc.map_style(a, l0), before);
        assert!(doc.shown(a, l0));
        assert_eq!(doc.map_style(Target::Style(style), l0), before);

        // A reset of one layer keeps the local changes of the others.
        let l1 = layers[1];
        assert!(doc.set_map_style(a, l0, &wide));
        assert!(doc.set_shown(a, l0, false));
        assert!(doc.set_shown(a, l1, false));
        assert!(doc.reset_layer_to_map_style(a, l0));
        assert!(!doc.reset_layer_to_map_style(a, l0));
        assert_eq!(doc.local_changes(a), BTreeSet::from([l1]));
        assert_eq!(doc.map_style(a, l0), before);
        assert!(doc.shown(a, l0));
    }

    #[test]
    fn a_style_equal_to_the_map_style_is_no_local_change() {
        let (mut doc, a, _, _, layers) = two_linked();
        let l0 = layers[0];
        let shared = doc.map_style(a, l0).unwrap();
        assert!(!doc.set_map_style(a, l0, &shared));
        let mut wide = shared.clone();
        wide.label.size = 33.0;
        assert!(doc.set_map_style(a, l0, &wide));
        assert!(doc.set_map_style(a, l0, &shared));
        assert!(doc.local_changes(a).is_empty());
        let classes = doc.label_classes(Some(a), l0);
        assert!(!doc.set_label_classes(a, l0, &classes));
        assert!(doc.local_changes(a).is_empty());
    }

    #[test]
    fn the_label_weights_of_a_layer_follow_the_map_style() {
        let (mut doc, a, b, style, layers) = two_linked();
        let l0 = layers[0];
        let defaults = Weights::default();
        assert_eq!(doc.weights(a, l0), defaults);
        assert!(!doc.weights_edited(a));
        let w = Weights {
            point: 40.0,
            line: 100.0,
            fill: 15.0,
            outline: 60.0,
        };
        assert!(doc.set_weights(a, l0, w));
        assert!(!doc.set_weights(a, l0, w));
        assert!(doc.weights_edited(a) && !doc.weights_edited(b));
        assert_eq!(doc.local_changes(a), BTreeSet::from([l0]));
        assert_eq!(doc.weights(b, l0), defaults);

        // The weights of the map style are no local change.
        assert!(doc.set_weights(a, l0, defaults));
        assert!(doc.local_changes(a).is_empty());

        assert!(doc.set_weights(a, l0, w));
        assert!(doc.reset_to_map_style(a));
        assert_eq!(doc.weights(a, l0), defaults);
        assert!(!doc.weights_edited(a));

        assert!(doc.set_weights(a, l0, w));
        assert!(doc.update_map_style(a));
        assert!(!doc.weights_edited(a));
        assert_eq!(doc.weights(b, l0), w);
        assert_eq!(doc.weights(Target::Style(style), l0), w);

        // "Save as map style" takes the weights that the map draws.
        let w2 = Weights { line: 0.0, ..w };
        assert!(doc.set_weights(b, l0, w2));
        let other = doc.save_as_map_style(b).unwrap();
        assert_eq!(doc.weights(Target::Style(other), l0), w2);
        assert_eq!(doc.weights(b, l0), w2);
        assert!(!doc.weights_edited(b));

        // The None link and a deleted map style keep the weights of the map.
        assert!(doc.link_map_style(a, None));
        assert_eq!(doc.weights(a, l0), w);
        assert!(!doc.weights_edited(a));
        assert!(doc.delete_map_style(other));
        assert_eq!(doc.weights(b, l0), w2);
    }
}
