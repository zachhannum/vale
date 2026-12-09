//! The Select tool of the world workspace: the selection of features, the
//! move of a point, the delete, and the inspector that edits the attributes
//! of the selection.

use std::collections::{BTreeSet, HashSet};

use eframe::egui::{self, Pos2};
use vale_store::{Geometry, GeometryKind, Layer, LayerId, StepSelection, Uuid, Value};
use vale_style::expr::{Context, Expr};

use super::AppState;
use super::atlas::AtlasSelection;
use super::expr_help::PREVIEW_SCALE;
use super::new_feature::{FormField, can_take_focus};
use super::pad::theme;
use super::pad::widgets::{self, Controls};
use super::table::SHOW_IN_TABLE;
use crate::globe::math::{V3, dir_to_lonlat};
use crate::globe::select::{self, FeatureRef, SelectEvent, Shape};

/// The name of the Select tool.
pub const TOOL: &str = "Select";
/// The button that deletes the selected features.
pub const DELETE: &str = "Delete selection";
/// The command that merges the selected features into one feature.
pub const MERGE: &str = "Merge…";
/// The command that cuts the key polygon out of the other selected
/// polygons.
pub const SUBTRACT: &str = "Subtract";
/// The switch that makes each tap and each box add to the selection.
pub const ADD_TO_SELECTION: &str = "Add to selection";
/// The title of the list of Merge.
pub const MERGE_TITLE: &str = "Keep attributes of";
/// The name of the inspector, and of the button that opens it.
pub const ATTRIBUTES: &str = "Attributes";
/// The empty state of the inspector.
pub const NO_SELECTION: &str = "Select a feature to see its attributes.";
/// The text of the inspector for a feature of a layer with no fields.
pub const NO_FIELDS: &str = "The layer has no fields.";
/// The toggle of the inspector that gives a new feature the focus.
pub const FOCUS_NEW: &str = "Focus new features";
/// The command of the desktop View menu that shows the inspector.
pub const SHOW_ATTRIBUTES: &str = "Show attributes";
/// The command of the desktop View menu that hides the inspector.
pub const HIDE_ATTRIBUTES: &str = "Hide attributes";
const INSPECTOR: &str = "attributes";
/// The number of frames that ask for the focus in a new form. At the end of
/// its first frame, the tap that selects the feature takes the focus from
/// the field.
const FOCUS_FRAMES: u8 = 3;
/// The largest number of different values that the list of a field shows.
/// A field with more values has no list.
pub const CHOICES: usize = 50;
/// The radius of the handle at each end of a selected line.
const END: f32 = 5.0;

/// A drag of the Select tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectDrag {
    /// A box from `start` to `end`, in screen points. With `add`, the box
    /// adds to the selection.
    Box { start: Pos2, end: Pos2, add: bool },
    /// A move of one vertex of a point feature to `to`.
    Move {
        feature: FeatureRef,
        vertex: usize,
        to: Option<V3>,
    },
}

/// The fields of the selected features of one layer.
pub struct SelectionForm {
    pub features: Vec<FeatureRef>,
    pub fields: Vec<FormField>,
    /// The values of each field in the features of the layer.
    pub choices: Vec<Vec<String>>,
    /// The field with the open list of values.
    pub open: Option<String>,
    /// The undo count when the fields took their values.
    history: u64,
    /// The field that takes the focus when the form shows, and the number
    /// of frames that can still ask for the focus.
    focus: Option<(String, u8)>,
}

impl SelectionForm {
    /// True if a field of the form waits for the focus.
    pub(super) fn takes_focus(&self) -> bool {
        self.focus.is_some()
    }
}

/// The text of the inspector for a selection of `count` features.
pub fn title(count: usize) -> String {
    format!("{count} features")
}

/// The line of the inspector for the selected features of one layer, in a
/// selection of features of more than one layer.
pub fn layer_count(name: &str, count: usize) -> String {
    match count {
        1 => format!("{name}: 1 feature"),
        _ => format!("{name}: {count} features"),
    }
}

/// The layers that the Select tool selects in.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Selectable {
    /// The active layer.
    #[default]
    Active,
    /// The checked vector layers.
    Layers(BTreeSet<LayerId>),
}

/// The hint of a field whose value differs between the selected features.
pub const MIXED: &str = "Mixed";

impl AppState {
    /// The active layer, if it is a visible vector layer.
    pub(super) fn select_layer(&self) -> Option<&Layer> {
        let id = self.selected_vector()?;
        self.doc.layer(id).filter(|l| l.visible)
    }

    /// The vector layers that the Select tool selects in, top first. The
    /// list has hidden layers too.
    pub fn selectable_layers(&self) -> Vec<LayerId> {
        match &self.selectable {
            Selectable::Active => (self.selected_vector())
                .filter(|&id| self.doc.layer(id).is_some())
                .into_iter()
                .collect(),
            Selectable::Layers(set) => (self.doc.project.layers().iter().rev())
                .filter(|l| l.geometry().is_some() && set.contains(&l.id))
                .map(|l| l.id)
                .collect(),
        }
    }

    /// True if `layer` is a checked layer of the selectable layers.
    pub fn selectable_checked(&self, layer: LayerId) -> bool {
        matches!(&self.selectable, Selectable::Layers(set) if set.contains(&layer))
    }

    /// The Select tool selects in the active layer.
    pub fn set_selectable_active(&mut self) {
        self.selectable = Selectable::Active;
    }

    /// Checks `layer`, or clears its check. A check while the tool selects
    /// in the active layer starts a set with `layer` alone.
    pub fn toggle_selectable(&mut self, layer: LayerId) {
        let mut set = match &self.selectable {
            Selectable::Layers(set) => set.clone(),
            Selectable::Active => BTreeSet::new(),
        };
        if !set.remove(&layer) {
            set.insert(layer);
        }
        self.selectable = Selectable::Layers(set);
    }

    /// Checks each vector layer.
    pub fn select_all_layers(&mut self) {
        let layers = self.doc.project.layers().iter();
        let all = layers.filter(|l| l.geometry().is_some()).map(|l| l.id);
        self.selectable = Selectable::Layers(all.collect());
    }

    /// Clears the check of each layer, so no layer is selectable.
    pub fn deselect_all_layers(&mut self) {
        self.selectable = Selectable::Layers(BTreeSet::new());
    }

    /// The selectable layers that the globe draws, top first in the drawn
    /// order.
    fn select_layers(&self) -> Vec<&Layer> {
        let selectable = self.selectable_layers();
        (self.doc.project.drawn_layers().into_iter().rev())
            .filter(|l| l.visible && selectable.contains(&l.id))
            .collect()
    }

    /// The selected features of each layer, top first.
    pub fn selection_counts(&self) -> Vec<(LayerId, usize)> {
        (self.doc.project.layers().iter().rev())
            .map(|l| {
                let n = self.feature_selection.iter().filter(|f| f.layer == l.id);
                (l.id, n.count())
            })
            .filter(|&(_, n)| n > 0)
            .collect()
    }

    /// The lines of the inspector for a selection of features of more than
    /// one layer, or nothing for a selection in one layer.
    pub fn mixed_lines(&self) -> Vec<String> {
        let counts = self.selection_counts();
        if counts.len() < 2 {
            return Vec::new();
        }
        let name = |id| self.doc.layer(id).map_or("", |l| l.name.as_str());
        (counts.into_iter())
            .map(|(id, n)| layer_count(name(id), n))
            .collect()
    }

    /// Reads the taps and the drags of the Select tool.
    pub fn poll_select(&mut self) {
        let events = std::mem::take(&mut self.globe.select_press.events);
        self.prune_feature_selection();
        if !self.globe.selecting() {
            self.select_drag = None;
            return;
        }
        for event in events {
            match event {
                SelectEvent::Tap { pos, pointer, add } => {
                    let layers = self.select_layers();
                    let hit = select::hit(&self.globe, &layers, pos, pointer.reach());
                    self.select_tap(hit, add || self.select_add);
                }
                SelectEvent::DragStart { pos, pointer, add } => {
                    let reach = pointer.reach();
                    let moving = self.feature_selection.iter().find_map(|f| {
                        let layer = self.doc.layer(f.layer)?;
                        let vertex = select::hit_vertex(&self.globe, layer, f.uuid, pos, reach)?;
                        Some((*f, vertex))
                    });
                    self.select_drag = Some(match moving {
                        Some((feature, vertex)) => SelectDrag::Move {
                            feature,
                            vertex,
                            to: None,
                        },
                        None => SelectDrag::Box {
                            start: pos,
                            end: pos,
                            add: add || self.select_add,
                        },
                    });
                }
                SelectEvent::Drag { pos } => self.select_drag_to(pos),
                SelectEvent::DragEnd { pos } => {
                    self.select_drag_to(pos);
                    match self.select_drag.take() {
                        Some(SelectDrag::Box { start, end, add }) => {
                            let rect = select::drag_rect(start, end);
                            let mut found =
                                select::in_box(&self.globe, &self.select_layers(), rect);
                            if add {
                                let mut all = self.feature_selection.clone();
                                found.retain(|f| !all.contains(f));
                                all.extend(found);
                                found = all;
                            }
                            self.set_feature_selection(found);
                        }
                        Some(SelectDrag::Move {
                            feature,
                            vertex,
                            to: Some(to),
                        }) => self.move_vertex(feature, vertex, to),
                        _ => {}
                    }
                }
                SelectEvent::Cancel => self.select_drag = None,
            }
        }
    }

    /// A tap of the Select tool on `hit`. With `add`, the tap adds the
    /// feature or takes it out. Else a tap on one of two or more selected
    /// features makes it the key, and another tap replaces the selection.
    pub(super) fn select_tap(&mut self, hit: Option<FeatureRef>, add: bool) {
        let selected = hit.filter(|h| self.feature_selection.contains(h));
        match hit {
            Some(h) if add => {
                let mut all = self.feature_selection.clone();
                if selected.is_some() {
                    all.retain(|f| *f != h);
                } else {
                    all.push(h);
                }
                self.set_feature_selection(all);
            }
            Some(h) if selected.is_some() && self.feature_selection.len() > 1 => {
                self.key = Some(h);
            }
            Some(h) => self.set_feature_selection(vec![h]),
            None if add => {}
            None => self.set_feature_selection(Vec::new()),
        }
    }

    /// The key feature: the feature of two or more selected features that
    /// a second tap chose.
    pub fn key_feature(&self) -> Option<FeatureRef> {
        self.key
            .filter(|k| self.feature_selection.len() > 1 && self.feature_selection.contains(k))
    }

    fn select_drag_to(&mut self, pos: Pos2) {
        match &mut self.select_drag {
            Some(SelectDrag::Box { end, .. }) => *end = pos,
            Some(SelectDrag::Move { to, .. }) => *to = self.globe.unproject(pos),
            None => {}
        }
    }

    /// Replaces the selection of the Select tool.
    pub fn set_feature_selection(&mut self, selection: Vec<FeatureRef>) {
        if selection != self.feature_selection {
            self.commit_new_feature();
            self.commit_selection_form();
            if selection.is_empty() {
                self.attribute_focus = None;
            }
            self.feature_selection = selection;
        }
        if self
            .key
            .is_some_and(|k| !self.feature_selection.contains(&k))
        {
            self.key = None;
        }
        // A selection in one layer makes that layer the active layer.
        let mut layers = self.feature_selection.iter().map(|f| f.layer);
        if let Some(first) = layers.next()
            && layers.all(|l| l == first)
        {
            self.select_vector(first);
        }
    }

    /// The selection that an undo step keeps.
    pub(super) fn step_selection(&self) -> StepSelection {
        let pair = |f: &FeatureRef| (f.layer, f.uuid);
        StepSelection {
            features: self.feature_selection.iter().map(pair).collect(),
            key: self.key_feature().as_ref().map(pair),
            frame: self.atlas.frame(),
            item: self.atlas.item(),
        }
    }

    /// Puts back the selection of an undo step. It leaves out each feature
    /// that is not in the project, and a frame or an item that is not on
    /// the open page.
    pub fn restore_selection(&mut self, selection: &StepSelection) {
        let live: HashSet<(LayerId, Uuid)> = (self.doc.project.layers().iter())
            .flat_map(|l| l.features.iter().map(|f| (l.id, f.uuid())))
            .collect();
        let features = (selection.features.iter())
            .filter(|f| live.contains(f))
            .map(|&(layer, uuid)| FeatureRef { layer, uuid })
            .collect();
        self.set_feature_selection(features);
        self.key = (selection.key)
            .map(|(layer, uuid)| FeatureRef { layer, uuid })
            .filter(|k| self.feature_selection.contains(k));

        let page = self.doc.project.atlas.page(self.atlas.page);
        let frame = (selection.frame)
            .filter(|&id| page.is_some_and(|p| p.frames.iter().any(|f| f.id == id)));
        let item = (selection.item)
            .filter(|&id| page.is_some_and(|p| p.furniture.iter().any(|f| f.id == id)));
        let atlas = match (frame, item) {
            (Some(id), _) => AtlasSelection::Frame(id),
            (None, Some(id)) => AtlasSelection::Item(id),
            (None, None) if self.atlas.selection == AtlasSelection::Page => AtlasSelection::Page,
            (None, None) => AtlasSelection::None,
        };
        if atlas != self.atlas.selection {
            self.atlas.selection = atlas;
            self.atlas.vertices.clear();
        }
    }

    /// Keeps only the selected features that still exist in the visible
    /// selectable layers.
    fn prune_feature_selection(&mut self) {
        let layers: Vec<LayerId> = self.select_layers().iter().map(|l| l.id).collect();
        self.prune_feature_selection_to(&layers);
    }

    /// Keeps only the selected features that still exist in `layers`.
    pub(super) fn prune_feature_selection_to(&mut self, layers: &[LayerId]) {
        if self.feature_selection.is_empty() {
            return;
        }
        let live: HashSet<(LayerId, Uuid)> = (layers.iter())
            .filter_map(|&id| self.doc.layer(id))
            .flat_map(|l| l.features.iter().map(|f| (l.id, f.uuid())))
            .collect();
        self.feature_selection
            .retain(|f| live.contains(&(f.layer, f.uuid)));
        if self.feature_selection.is_empty() {
            self.attribute_focus = None;
        }
    }

    /// Moves one vertex of a point feature. The move is one undo step.
    fn move_vertex(&mut self, f: FeatureRef, vertex: usize, to: V3) {
        let Some(layer) = self.doc.layer(f.layer) else {
            return;
        };
        let feature = layer.features.iter().find(|x| x.uuid() == f.uuid);
        let Some(Geometry::Points(mut points)) = feature.map(|x| x.geometry.clone()) else {
            return;
        };
        let Some(point) = points.get_mut(vertex) else {
            return;
        };
        *point = dir_to_lonlat(to).into();
        self.commit_selection_form();
        self.commit_new_feature();
        self.save_edit();
        let geometry = Geometry::Points(points);
        if self.doc.project.set_geometry(f.layer, f.uuid, geometry) {
            self.end_vector_edit(f.layer);
        }
    }

    /// Deletes the selected features of each layer in one undo step.
    pub fn delete_selection(&mut self) {
        if self.feature_selection.is_empty() {
            return;
        }
        self.commit_selection_form();
        self.selection_form = None;
        self.attribute_focus = None;
        self.commit_new_feature();
        self.save_edit();
        let selection = std::mem::take(&mut self.feature_selection);
        let layers: BTreeSet<LayerId> = selection.iter().map(|f| f.layer).collect();
        let mut changed = Vec::new();
        for id in layers {
            let uuids: Vec<Uuid> = (selection.iter())
                .filter(|f| f.layer == id)
                .map(|f| f.uuid)
                .collect();
            if self.doc.project.remove_features(id, &uuids) > 0 {
                changed.push(id);
            }
        }
        let Some((&last, others)) = changed.split_last() else {
            return;
        };
        for &id in others {
            self.pipeline.forget(id);
        }
        self.end_vector_edit(last);
    }

    /// Two or more features of one layer are selected.
    pub fn can_merge(&self) -> bool {
        let mut layers = self.feature_selection.iter().map(|f| f.layer);
        let first = layers.next();
        self.feature_selection.len() >= 2 && layers.all(|l| Some(l) == first)
    }

    /// The selected features that Merge lists, the largest first, each with
    /// its name.
    pub fn merge_choices(&self) -> Vec<(Uuid, String)> {
        if !self.can_merge() {
            return Vec::new();
        }
        let id = self.feature_selection[0].layer;
        let Some(layer) = self.doc.layer(id) else {
            return Vec::new();
        };
        let mut features: Vec<_> = (layer.features.iter().enumerate())
            .filter(|(_, f)| self.feature_selection.iter().any(|s| s.uuid == f.uuid()))
            .map(|(index, f)| (crate::globe::merge::size(&f.geometry), index, f.uuid()))
            .collect();
        features.sort_by(|a, b| b.0.total_cmp(&a.0));
        let indices: Vec<usize> = features.iter().map(|f| f.1).collect();
        let labels = self.feature_labels(id, &indices);
        (features.iter().zip(labels).enumerate())
            .map(|(i, (f, label))| (f.2, label.unwrap_or_else(|| feature_name(i))))
            .collect()
    }

    /// Each feature of a layer in the order of the layer, with its name.
    pub fn feature_names(&self, id: LayerId) -> Vec<(Uuid, String)> {
        let Some(layer) = self.doc.layer(id) else {
            return Vec::new();
        };
        let indices: Vec<usize> = (0..layer.features.len()).collect();
        let labels = self.feature_labels(id, &indices);
        (layer.features.iter().zip(labels).enumerate())
            .map(|(i, (f, label))| (f.uuid(), label.unwrap_or_else(|| feature_name(i))))
            .collect()
    }

    /// The label text of a layer for each feature at `indices` in the layer,
    /// or `None` where the text is empty.
    fn feature_labels(&self, id: LayerId, indices: &[usize]) -> Vec<Option<String>> {
        let Some(layer) = self.doc.layer(id) else {
            return vec![None; indices.len()];
        };
        let text = (self.doc.entry(id)).and_then(|e| Expr::parse(&e.style.label.text).ok());
        let Some(text) = text else {
            return vec![None; indices.len()];
        };
        let geometry = layer.geometry().unwrap_or(GeometryKind::Point);
        let radius_km = self.doc.project.world.radius_km;
        let rasters = self.pipeline.rasters().for_layer(id);
        let label = |index: usize| {
            let f = layer.features.get(index)?;
            let value = text.eval(&Context {
                attributes: &f.attributes,
                scale: PREVIEW_SCALE,
                geometry,
                shape: Some(&f.geometry),
                radius_km,
                page: None,
                rasters: Some(&rasters),
                index,
            });
            value.label().filter(|s| !s.trim().is_empty())
        };
        indices.iter().map(|&i| label(i)).collect()
    }

    /// Starts a merge of the selection. If all the selected features have
    /// the same attributes, the merge keeps the largest feature, and no list
    /// asks. Else the list of Merge opens.
    pub fn start_merge(&mut self) {
        let Some(&(largest, _)) = self.merge_choices().first() else {
            return;
        };
        let same = self
            .doc
            .layer(self.feature_selection[0].layer)
            .is_some_and(|l| {
                let selected = (l.features.iter())
                    .filter(|f| self.feature_selection.iter().any(|s| s.uuid == f.uuid()));
                let mut attributes = selected.map(|f| &f.attributes);
                let first = attributes.next();
                attributes.all(|a| Some(a) == first)
            });
        if same {
            self.merge_selection(largest);
        } else {
            self.merging = true;
        }
    }

    /// Joins the selected features into the feature `keep`, in one undo
    /// step. The feature keeps its UUID, its attributes, and its place in
    /// the draw order, and it becomes the selection.
    pub fn merge_selection(&mut self, keep: Uuid) {
        self.merging = false;
        if !self.can_merge() || !self.feature_selection.iter().any(|f| f.uuid == keep) {
            return;
        }
        let id = self.feature_selection[0].layer;
        let Some(layer) = self.doc.layer(id) else {
            return;
        };
        let selected = |uuid: Uuid| self.feature_selection.iter().any(|f| f.uuid == uuid);
        let geometries: Vec<&Geometry> = (layer.features.iter())
            .filter(|f| selected(f.uuid()))
            .map(|f| &f.geometry)
            .collect();
        let Some(merged) = crate::globe::merge::merge(&geometries) else {
            return;
        };
        self.commit_selection_form();
        self.selection_form = None;
        self.commit_new_feature();
        self.save_edit();
        let others: Vec<Uuid> = (self.feature_selection.iter())
            .map(|f| f.uuid)
            .filter(|&u| u != keep)
            .collect();
        let project = &mut self.doc.project;
        if project.set_geometry(id, keep, merged) {
            project.remove_features(id, &others);
            self.feature_selection = vec![FeatureRef {
                layer: id,
                uuid: keep,
            }];
            self.end_vector_edit(id);
        }
    }

    /// Opens the form of the selected features, or closes it. The form
    /// shows when all of the features are in one layer. `shown`: the
    /// inspector shows.
    pub fn sync_selection_form(&mut self, shown: bool) {
        self.inspector_shown = shown;
        // A change of the tool ends the run of edits.
        let tool = (self.workspace, self.globe.tool, self.atlas.tool);
        if !shown || self.attribute_tool != tool {
            self.attribute_focus = None;
            self.attribute_tool = tool;
        }
        let refs = match self.feature_selection.as_slice() {
            [first, rest @ ..] if shown && rest.iter().all(|f| f.layer == first.layer) => {
                self.feature_selection.clone()
            }
            _ => Vec::new(),
        };
        let fresh = self
            .selection_form
            .as_ref()
            .is_some_and(|form| form.features == refs && form.history == self.history);
        if fresh {
            return;
        }
        if self
            .selection_form
            .as_ref()
            .is_some_and(|form| form.history == self.history)
        {
            self.commit_selection_form();
        }
        self.selection_form = refs.first().and_then(|first| {
            let layer = self.doc.layer(first.layer)?;
            let uuids: HashSet<Uuid> = refs.iter().map(|f| f.uuid).collect();
            let features: Vec<_> = (layer.features.iter())
                .filter(|x| uuids.contains(&x.uuid()))
                .collect();
            if features.is_empty() {
                return None;
            }
            // A field whose value differs between the features is empty,
            // and an edit gives each feature the new value.
            let fields = layer.fields.iter().map(|field| {
                let mut labels = features.iter().map(|x| {
                    (x.attributes.get(&field.name))
                        .and_then(|v| v.label())
                        .unwrap_or_default()
                });
                let text = labels.next().unwrap_or_default();
                let mixed = labels.any(|label| label != text);
                let mut form = FormField::new(field, if mixed { String::new() } else { text });
                form.mixed = mixed;
                form
            });
            // With "Focus new features", a new feature takes the focus in the
            // field that was edited last in its layer, or in the first field.
            // The field that was edited last takes the focus in the form of
            // the next feature of its layer that the Select tool selects.
            let one = match refs.as_slice() {
                [one] => Some(*one),
                _ => None,
            };
            let new =
                one.is_some_and(|f| self.new_feature.as_ref().is_some_and(|n| n.feature == f));
            let known = |name: &String| layer.fields.iter().any(|field| &field.name == name);
            let last =
                (self.last_field.as_ref()).filter(|(id, name)| *id == first.layer && known(name));
            let focus = match (&mut self.attribute_focus, one) {
                _ if new && self.tools.focus_new => last
                    .map(|(_, name)| name.clone())
                    .or_else(|| layer.fields.first().map(|field| field.name.clone()))
                    .map(|name| (name, FOCUS_FRAMES)),
                _ if new => None,
                (Some((last, name)), Some(f)) if last.layer == f.layer && *last != f => {
                    *last = f;
                    Some((name.clone(), FOCUS_FRAMES))
                }
                _ => None,
            };
            let choices = layer.fields.iter().map(|f| choices(layer, &f.name));
            Some(SelectionForm {
                features: refs.clone(),
                fields: fields.collect(),
                choices: choices.collect(),
                open: None,
                history: self.history,
                focus,
            })
        });
    }

    /// Puts each changed value of the form in each selected feature. The
    /// change is one undo step, or a part of the undo step of a new feature.
    /// A mixed field changes nothing.
    pub fn commit_selection_form(&mut self) {
        let Some(form) = &self.selection_form else {
            return;
        };
        let Some(&first) = form.features.first() else {
            return;
        };
        let id = first.layer;
        let Some(layer) = self.doc.layer(id) else {
            return;
        };
        let uuids: HashSet<Uuid> = form.features.iter().map(|f| f.uuid).collect();
        let features: Vec<_> = (layer.features.iter())
            .filter(|x| uuids.contains(&x.uuid()))
            .collect();
        let changed: Vec<_> = form
            .fields
            .iter()
            .filter(|field| field.valid() && !field.mixed)
            .map(|field| (field.name.clone(), field.value()))
            .filter(|(name, value)| {
                features
                    .iter()
                    .any(|x| x.attributes.get(name) != Some(value))
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let new = form.features.len() == 1
            && self
                .new_feature
                .as_ref()
                .is_some_and(|n| n.feature == first);
        if new {
            self.doc.project.set_attributes(id, first.uuid, changed);
            self.pipeline.forget(id);
            self.touch();
            return;
        }
        self.edit_attributes(id, |project| {
            let mut any = false;
            for (name, value) in &changed {
                any |= project.set_attribute_of(id, &uuids, name, value) > 0;
            }
            any
        });
    }
}

/// The values of a field in the features of a layer, each one time and in
/// order. A field with more than `CHOICES` values gives none.
pub fn choices(layer: &Layer, name: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut values = Vec::new();
    for value in layer.features.iter().filter_map(|f| f.attributes.get(name)) {
        let Some(label) = value.label().filter(|l| !l.trim().is_empty()) else {
            continue;
        };
        if seen.insert(label) {
            if seen.len() > CHOICES {
                return Vec::new();
            }
            values.push(value);
        }
    }
    values.sort_by(|a, b| match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => {
            (a.to_lowercase().cmp(&b.to_lowercase())).then_with(|| a.cmp(b))
        }
        _ => a.label().cmp(&b.label()),
    });
    values.iter().filter_map(|v| v.label()).collect()
}

/// The highlight of the selection and of the drag of the Select tool. The
/// selection shows in each tool.
pub fn paint(painter: &egui::Painter, state: &AppState) {
    let globe = &state.globe;
    let ring = egui::Stroke::new(2.0, theme::ACCENT);
    for f in &state.feature_selection {
        let Some(layer) = state.doc.layer(f.layer) else {
            continue;
        };
        let Some(feature) = layer.features.iter().find(|x| x.uuid() == f.uuid) else {
            continue;
        };
        let shape = select::shape(globe, &feature.geometry);
        if state.key_feature() == Some(*f) {
            paint_key(painter, &shape);
        }
        paint_shape(painter, shape);
    }
    match state.select_drag {
        Some(SelectDrag::Box { start, end, .. }) => {
            let rect = select::drag_rect(start, end);
            let (line, fill) = theme::marquee();
            painter.rect(rect, 0.0, fill, line, egui::StrokeKind::Inside);
        }
        Some(SelectDrag::Move { to: Some(to), .. }) => {
            if let Some(pos) = globe.project(to) {
                painter.circle_filled(pos, 4.0, theme::ACCENT);
                painter.circle_stroke(pos, 9.0, ring);
            }
        }
        _ => {}
    }
}

/// Draws the key feature under its selection: a wide gray outline, on
/// white.
pub fn paint_key(painter: &egui::Painter, shape: &Shape) {
    let under = egui::Stroke::new(8.0, egui::Color32::WHITE);
    let over = egui::Stroke::new(5.0, theme::OUTLINE);
    for run in &shape.lines {
        painter.line(run.clone(), under);
        painter.line(run.clone(), over);
    }
    for (_, pos) in &shape.points {
        painter.circle_stroke(*pos, 11.0, under);
        painter.circle_stroke(*pos, 11.0, over);
    }
}

/// Draws a selected feature: a gray ring around each point, a wide gray line
/// on each line and each outline, and a handle in the accent color at each
/// end of a line.
pub fn paint_shape(painter: &egui::Painter, shape: Shape) {
    let ring = egui::Stroke::new(2.0, theme::OUTLINE);
    let line = egui::Stroke::new(3.0, theme::OUTLINE);
    let dark = egui::Stroke::new(1.5, egui::Color32::from_rgb(11, 31, 26));
    for (_, pos) in &shape.points {
        painter.circle_stroke(*pos, 9.0, ring);
    }
    for run in shape.lines {
        painter.line(run, line);
    }
    // The ends of a line show as handles, so that the cut of a split shows
    // between two selected lines.
    for pos in shape.ends {
        painter.circle(pos, END, theme::ACCENT, dark);
    }
}

/// Reads the keys of the Select tool on the desktop: V chooses the tool,
/// Delete and Backspace delete the selection, and Escape clears it.
pub fn keys(ui: &egui::Ui, state: &mut AppState) {
    use egui::{Key, Modifiers};
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if key(Key::V) {
        state.globe.tool = crate::globe::Tool::Select;
    }
    if !state.globe.selecting() {
        return;
    }
    if key(Key::Delete) || key(Key::Backspace) {
        state.delete_selection();
    }
    if key(Key::Escape) {
        state.set_feature_selection(Vec::new());
    }
}

/// Reads a field of the inspector: its edit and its loss of the focus.
/// Return goes to the next field, and on the last field it ends the edit.
/// `next`: the name of the next field.
fn read_field(
    resp: &egui::Response,
    focus: &mut Option<(String, u8)>,
    outcome: &mut Outcome,
    name: &str,
    next: Option<&String>,
) {
    if let Some((field, frames)) = focus
        && field == name
        && can_take_focus(&resp.ctx)
    {
        if *frames == 0 {
            *focus = None;
        } else {
            resp.request_focus();
            *frames -= 1;
        }
    }
    if resp.changed() {
        outcome.edited = Some(name.to_owned());
    }
    if !resp.lost_focus() {
        return;
    }
    outcome.commit = true;
    if resp.ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        match next {
            Some(next) => *focus = Some((next.clone(), FOCUS_FRAMES)),
            None => outcome.end = true,
        }
    }
}

/// Puts a value of the list of a field in the field. The change is one
/// undo step.
fn pick(text: &mut String, choice: &str, outcome: &mut Outcome, name: &str) {
    choice.clone_into(text);
    outcome.commit = true;
    outcome.edited = Some(name.to_owned());
}

/// The menu of the values of a field on the desktop.
fn values_box(
    ui: &mut egui::Ui,
    name: &str,
    text: &mut String,
    choices: &[String],
    outcome: &mut Outcome,
) {
    let label = widgets::choices_name(name);
    let resp = egui::ComboBox::from_id_salt((INSPECTOR, name, "values"))
        .selected_text("")
        .width(0.0)
        .show_ui(ui, |ui| {
            for choice in choices {
                let on = text.trim() == choice;
                if ui.selectable_label(on, choice).clicked() {
                    pick(text, choice, outcome, name);
                }
            }
        })
        .response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &label));
    resp.on_hover_text(label);
}

/// What the inspector does after its frame.
#[derive(Default)]
struct Outcome {
    commit: bool,
    /// Return on the last field ends the edit.
    end: bool,
    show: bool,
    /// The field that the user edited.
    edited: Option<String>,
}

impl AppState {
    fn finish_inspector(&mut self, form: Option<SelectionForm>, outcome: Outcome) {
        if let (Some(name), Some(form)) = (outcome.edited, &form) {
            self.last_field = Some((form.features[0].layer, name.clone()));
            self.attribute_focus = match form.features[..] {
                [one] => Some((one, name)),
                _ => None,
            };
        }
        self.selection_form = form;
        if outcome.commit {
            self.commit_selection_form();
        }
        if outcome.end {
            self.commit_new_feature();
        }
        if outcome.show {
            self.show_in_table();
        }
    }
}

/// The name of a feature with no label text: "Feature" and its place.
pub fn feature_name(index: usize) -> String {
    format!("Feature {}", index + 1)
}

/// The body of the Attributes panel of the iPad layout. It has a field for
/// each attribute of the selected features, and with more than one feature
/// it also shows the count. With features of more than one layer, it shows
/// the count of each layer.
/// The name of the layer of the selected features, if they are in one
/// layer.
pub fn layer_name(state: &AppState) -> Option<String> {
    let first = state.feature_selection.first()?.layer;
    if state.feature_selection.iter().any(|f| f.layer != first) {
        return None;
    }
    state.doc.layer(first).map(|l| l.name.clone())
}

pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    form_body(ui, state, controls, true);
}

/// The fields of the card of a new point on a compact screen. The card has
/// no "Show in table" button.
pub fn new_point_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    form_body(ui, state, controls, false);
}

/// The body of the inspector, with the "Show in table" button if `table`.
fn form_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, table: bool) {
    let count = state.feature_selection.len();
    if count == 0 {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(NO_SELECTION).color(theme::MUTE));
        return;
    }
    let mut form = state.selection_form.take();
    let mut outcome = Outcome::default();
    let mut focused = None;
    match form.as_mut() {
        Some(form) => {
            if count > 1 {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(title(count)).color(theme::MUTE));
            }
            if form.fields.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(NO_FIELDS).color(theme::MUTE));
            }
            let names: Vec<String> = form.fields.iter().map(|f| f.name.clone()).collect();
            let (focus, open) = (&mut form.focus, &mut form.open);
            for (i, field) in form.fields.iter_mut().enumerate() {
                let valid = field.valid();
                let (name, text) = (&field.name, &mut field.text);
                let choices = &form.choices[i];
                let resp = if choices.is_empty() {
                    widgets::text_field(ui, controls, name, name, None, text, valid)
                } else {
                    let mut shown = open.as_ref() == Some(name);
                    let (resp, chosen) =
                        widgets::choice_field(ui, controls, name, text, valid, choices, &mut shown);
                    if let Some(chosen) = chosen {
                        pick(text, &choices[chosen], &mut outcome, name);
                    }
                    if shown {
                        *open = Some(name.clone());
                    } else if open.as_ref() == Some(name) {
                        *open = None;
                    }
                    resp
                };
                if resp.gained_focus() {
                    resp.scroll_to_me(None);
                }
                if resp.has_focus() {
                    focused = Some(resp.rect);
                }
                read_field(&resp, focus, &mut outcome, name, names.get(i + 1));
                field.mixed &= outcome.edited.as_ref() != Some(&field.name);
                if field.mixed && field.text.is_empty() {
                    let at = resp.rect.left_center();
                    let font = theme::body();
                    (ui.painter()).text(at, egui::Align2::LEFT_CENTER, MIXED, font, theme::MUTE);
                }
            }
        }
        None => {
            ui.add_space(4.0);
            let mixed = state.mixed_lines();
            if mixed.is_empty() {
                ui.label(egui::RichText::new(title(count)).color(theme::MUTE));
            }
            for line in mixed {
                ui.label(egui::RichText::new(line).color(theme::MUTE));
            }
        }
    }
    if table {
        ui.add_space(8.0);
        let can_show = state.can_show_in_table();
        outcome.show = widgets::button_row(ui, controls, SHOW_IN_TABLE, can_show).clicked();
    }
    // The field that has the keyboard ends above the keyboard.
    if let Some(rect) = focused {
        let floor = super::new_feature::keyboard_top(ui.ctx().viewport_rect());
        super::pad::label_text::keep_above(ui, rect, floor);
    }
    state.finish_inspector(form, outcome);
}

/// Takes the focus away from the field that has it, after a new feature.
/// The fields of each feature have the same IDs, so the field of the last
/// feature keeps the focus otherwise.
pub fn drop_focus(ctx: &egui::Context, state: &mut AppState) {
    if std::mem::take(&mut state.drop_focus) {
        ctx.memory_mut(|m| m.stop_text_input());
    }
}

/// Shows or hides the inspector of the desktop layout.
pub fn toggle_desktop(state: &mut AppState) {
    state.show_attributes = !state.show_attributes;
}

/// The View menu of the desktop tool bar, and its shortcut: ⌘I shows and
/// hides the inspector.
pub fn view_menu(ui: &mut egui::Ui, state: &mut AppState) {
    let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::I);
    if ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
        toggle_desktop(state);
    }
    ui.menu_button("View", |ui| {
        let name = if state.show_attributes {
            HIDE_ATTRIBUTES
        } else {
            SHOW_ATTRIBUTES
        };
        let button = egui::Button::new(name).shortcut_text(ui.ctx().format_shortcut(&shortcut));
        if ui.add(button).clicked() {
            toggle_desktop(state);
            ui.close();
        }
    });
}

/// The Edit menu of the desktop tool bar: Delete selection, Merge, and
/// Subtract.
/// "Merge…" opens a window with a button for each selected feature, and a
/// click on a button merges the selection into that feature. Features with
/// the same attributes merge with no window.
pub fn edit_menu(ui: &mut egui::Ui, state: &mut AppState) {
    ui.menu_button("Edit", |ui| {
        let any = !state.feature_selection.is_empty();
        if ui.add_enabled(any, egui::Button::new(DELETE)).clicked() {
            state.delete_selection();
            ui.close();
        }
        if ui
            .add_enabled(state.can_merge(), egui::Button::new(MERGE))
            .clicked()
        {
            state.start_merge();
            ui.close();
        }
        if ui
            .add_enabled(state.can_subtract(), egui::Button::new(SUBTRACT))
            .clicked()
        {
            state.subtract_selection();
            ui.close();
        }
    });
    if !state.merging {
        return;
    }
    let choices = state.merge_choices();
    let mut open = !choices.is_empty();
    let mut keep = None;
    egui::Window::new("Merge")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
        .show(ui.ctx(), |ui| {
            ui.label(MERGE_TITLE);
            for (uuid, name) in &choices {
                if ui.button(name).clicked() {
                    keep = Some(*uuid);
                }
            }
        });
    state.merging = open;
    if let Some(uuid) = keep {
        state.merge_selection(uuid);
    }
}

/// The Selectable menu of the desktop tool bar, with the rows of the
/// Selectable list of the iPad. The menu stays open while you check layers.
pub fn selectable_menu(ui: &mut egui::Ui, state: &mut AppState) {
    use super::pad::selectable::{
        ACTIVE_LAYER, DESELECT_ALL, NO_LAYER, SELECT_ALL, SELECTABLE, layer_row_name,
    };
    let stay = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu = egui::containers::menu::MenuButton::new(SELECTABLE).config(stay);
    menu.ui(ui, |ui| {
        let active = (state.selected_vector())
            .and_then(|id| state.doc.layer(id))
            .map_or(NO_LAYER, |l| l.name.as_str())
            .to_owned();
        let on = matches!(state.selectable, Selectable::Active);
        let row = ui.selectable_label(on, format!("{ACTIVE_LAYER}: {active}"));
        row.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, ACTIVE_LAYER)
        });
        if row.clicked() {
            state.set_selectable_active();
        }
        if ui.button(SELECT_ALL).clicked() {
            state.select_all_layers();
        }
        if ui.button(DESELECT_ALL).clicked() {
            state.deselect_all_layers();
        }
        ui.separator();
        let layers: Vec<_> = (state.doc.project.layers().iter().rev())
            .filter(|l| l.geometry().is_some())
            .map(|l| (l.id, l.name.clone()))
            .collect();
        for (id, name) in layers {
            let mut checked = state.selectable_checked(id);
            let row = ui.checkbox(&mut checked, &name);
            let row_name = layer_row_name(&name);
            row.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, checked, &row_name)
            });
            if row.clicked() {
                state.toggle_selectable(id);
            }
        }
    });
}

/// The inspector of the desktop layout: a panel at the right.
pub fn desktop(ui: &mut egui::Ui, state: &mut AppState) {
    state.sync_selection_form(state.show_attributes);
    drop_focus(ui.ctx(), state);
    if !state.show_attributes {
        return;
    }
    let mut focus_new = state.tools.focus_new;
    egui::Panel::right(INSPECTOR)
        .default_size(260.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(ATTRIBUTES);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.toggle_value(&mut focus_new, FOCUS_NEW);
                });
            });
            ui.separator();
            desktop_body(ui, state);
        });
    state.tools.focus_new = focus_new;
}

/// The fields of the desktop inspector, and "Show in table".
pub fn desktop_body(ui: &mut egui::Ui, state: &mut AppState) {
    let count = state.feature_selection.len();
    if count == 0 {
        ui.weak(NO_SELECTION);
        return;
    }
    let mut form = state.selection_form.take();
    let mut outcome = Outcome::default();
    match form.as_mut() {
        Some(form) => {
            if count > 1 {
                ui.label(title(count));
            }
            if form.fields.is_empty() {
                ui.weak(NO_FIELDS);
            }
            let names: Vec<String> = form.fields.iter().map(|f| f.name.clone()).collect();
            let focus = &mut form.focus;
            egui::Grid::new("attribute-fields")
                .num_columns(2)
                .show(ui, |ui| {
                    for (i, field) in form.fields.iter_mut().enumerate() {
                        ui.label(&field.name);
                        let color = (!field.valid()).then(|| ui.visuals().warn_fg_color);
                        let choices = &form.choices[i];
                        let resp = ui
                            .horizontal(|ui| {
                                let (name, text) = (&field.name, &mut field.text);
                                let hint = if field.mixed { MIXED } else { "" };
                                let edit = egui::TextEdit::singleline(text)
                                    .id(egui::Id::new((INSPECTOR, name)))
                                    .hint_text(hint)
                                    .text_color_opt(color);
                                let resp = ui.add(edit);
                                if choices.is_empty() {
                                    return resp;
                                }
                                values_box(ui, name, text, choices, &mut outcome);
                                resp
                            })
                            .inner;
                        let (name, next) = (&field.name, names.get(i + 1));
                        read_field(&resp, focus, &mut outcome, name, next);
                        field.mixed &= outcome.edited.as_ref() != Some(name);
                        ui.end_row();
                    }
                });
        }
        None => {
            let mixed = state.mixed_lines();
            if mixed.is_empty() {
                ui.label(title(count));
            }
            for line in mixed {
                ui.label(line);
            }
        }
    }
    let can_show = state.can_show_in_table();
    outcome.show = ui
        .add_enabled(can_show, egui::Button::new(SHOW_IN_TABLE))
        .clicked();
    state.finish_inspector(form, outcome);
}
