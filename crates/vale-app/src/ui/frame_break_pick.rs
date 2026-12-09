//! The choice of the features of a frame break on the globe. The globe
//! shows the map of the frame, and the Select tool selects in the layer of
//! the frame break. Done stores the selection as the chosen features.

use std::collections::BTreeSet;

use eframe::egui;
use vale_store::{FrameId, LayerId, Uuid};

use super::atlas::{self, AtlasSelection, FrameBreakPage, FrameTab};
use super::pad::Panel;
use super::select::Selectable;
use super::{AppState, LayerRef, Layout, Workspace};
use crate::globe::Tool;
use crate::globe::select::FeatureRef;

pub const CANCEL: &str = "Cancel";
pub const DONE: &str = "Done";

/// The choice while the globe shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBreakPick {
    pub frame: FrameId,
    pub layer: LayerId,
    saved: Saved,
}

/// The state of the Select tool before the choice.
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    tool: Tool,
    selectable: Selectable,
    select_add: bool,
    feature_selection: Vec<FeatureRef>,
    key: Option<FeatureRef>,
    selected_layer: Option<LayerRef>,
}

/// The layer of the frame break of a frame, if a choice can start: the
/// layer is a visible layer of the project.
pub fn pick_layer(state: &AppState, frame: FrameId) -> Option<LayerId> {
    let f = state.doc.project.atlas.frame(frame)?;
    let layer = state.doc.project.layer(f.frame_break.layer?)?;
    layer.visible.then_some(layer.id)
}

/// Starts the choice: the globe opens with the map of the frame, and the
/// chosen features are the selection.
pub fn start(state: &mut AppState, frame: FrameId) {
    let Some(layer) = pick_layer(state, frame) else {
        return;
    };
    let Some(f) = state.doc.project.atlas.frame(frame).cloned() else {
        return;
    };
    if state.frame_break_pick.is_none() {
        state.frame_break_pick = Some(FrameBreakPick {
            frame,
            layer,
            saved: Saved {
                tool: state.globe.tool,
                selectable: state.selectable.clone(),
                select_add: state.select_add,
                feature_selection: state.feature_selection.clone(),
                key: state.key,
                selected_layer: state.selected_layer,
            },
        });
    }
    state.selectable = Selectable::Layers([layer].into());
    state.globe.tool = Tool::Select;
    state.select_add = true;
    let features = state.doc.project.layer(layer).map_or_else(Vec::new, |l| {
        (l.features.iter())
            .filter(|x| f.frame_break.features.contains(&x.uuid()))
            .map(|x| FeatureRef {
                layer,
                uuid: x.uuid(),
            })
            .collect()
    });
    state.set_feature_selection(features);
    state.show_map_on_globe(f.map);
}

/// The count of the selected features, for the card of the map.
pub fn count_text(state: &AppState) -> Option<String> {
    let pick = state.frame_break_pick.as_ref()?;
    let name = state.doc.layer(pick.layer).map_or("", |l| l.name.as_str());
    let n = state
        .feature_selection
        .iter()
        .filter(|f| f.layer == pick.layer);
    Some(super::select::layer_count(name, n.count()))
}

/// Stores the selection as the chosen features of the frame break, in one
/// undo step, and goes back to the Frame break page.
pub fn done(state: &mut AppState) {
    let Some(pick) = state.frame_break_pick.clone() else {
        return;
    };
    let features: BTreeSet<Uuid> = (state.feature_selection.iter())
        .filter(|f| f.layer == pick.layer)
        .map(|f| f.uuid)
        .collect();
    end(state, true);
    atlas::set_frame_break_features(state, pick.frame, features);
}

/// Ends the choice with no change, and goes back to the Frame break page.
pub fn cancel(state: &mut AppState) {
    end(state, true);
}

/// Ends the choice and puts back the Select tool. With `back`, the atlas
/// opens with the frame selected and the Frame break page open.
fn end(state: &mut AppState, back: bool) {
    let Some(pick) = state.frame_break_pick.take() else {
        return;
    };
    let saved = pick.saved;
    // A tool that the user chose stays.
    if state.globe.tool == Tool::Select {
        state.globe.tool = saved.tool;
    }
    state.selectable = saved.selectable;
    state.select_add = saved.select_add;
    state.set_feature_selection(saved.feature_selection);
    state.key = saved.key;
    state.select(saved.selected_layer);
    state.close_map_on_globe();
    if !back || state.doc.project.atlas.frame(pick.frame).is_none() {
        return;
    }
    state.workspace = Workspace::Atlas;
    state.pad.workspace = Workspace::Atlas;
    state.atlas.selection = AtlasSelection::Frame(pick.frame);
    state.atlas.tab = FrameTab::Frame;
    state.atlas.frame_break = Some((pick.frame, FrameBreakPage::Main));
    if state.layout == Layout::Pad {
        state.pad.open(Panel::Properties);
    }
}

impl AppState {
    /// Ends the choice of the features of a frame break when the globe
    /// closes, the tool changes, or the frame or the layer is gone.
    pub fn poll_frame_break_pick(&mut self) {
        let Some(pick) = &self.frame_break_pick else {
            return;
        };
        let gone = self.doc.project.atlas.frame(pick.frame).is_none()
            || self.doc.project.layer(pick.layer).is_none();
        if gone || self.workspace != Workspace::Globe || self.globe.tool != Tool::Select {
            end(self, false);
        }
    }
}

/// Return chooses Done and Escape chooses Cancel, on the desktop.
pub fn desktop_keys(ctx: &egui::Context, state: &mut AppState) {
    if state.frame_break_pick.is_none() || ctx.egui_wants_keyboard_input() {
        return;
    }
    let key = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    if key(egui::Key::Enter) {
        done(state);
    } else if key(egui::Key::Escape) {
        cancel(state);
    }
}
