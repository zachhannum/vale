//! The docks: surfaces of Liquid Glass that hold the panels. The left dock and the
//! right dock hold stacks of panels, one under the other, and the bottom dock
//! between them holds stacks side by side. Each stack shows its panels as
//! tabs. A stack can also float over the canvas.

use eframe::egui::{self, Align2, Pos2, Rect, Sense, pos2, vec2};

use super::geometry::{GROUP_INSET, Rects, SURFACE_RADIUS};
use super::{docking, panels, part, table_dock};
use crate::ui::{AppState, Workspace};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;

/// A panel that a dock can hold.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum PanelId {
    Layers,
    Pages,
    Tool,
    Attributes,
    Table,
    Frame,
    Toolbox,
    Snap,
}

impl PanelId {
    /// The name on the tab of the panel.
    pub fn name(self) -> &'static str {
        match self {
            PanelId::Layers => "Layers",
            PanelId::Pages => "Pages",
            PanelId::Tool => "Tool",
            PanelId::Attributes => "Attributes",
            PanelId::Table => "Table",
            PanelId::Frame => "Frame",
            PanelId::Toolbox => "Toolbox",
            PanelId::Snap => "Snap",
        }
    }

    /// The panels in the order of the Panels menu.
    pub const ALL: [PanelId; 8] = [
        PanelId::Layers,
        PanelId::Pages,
        PanelId::Toolbox,
        PanelId::Frame,
        PanelId::Tool,
        PanelId::Attributes,
        PanelId::Snap,
        PanelId::Table,
    ];

    /// The name of the panel in the file of the docks.
    fn key(self) -> &'static str {
        match self {
            PanelId::Layers => "layers",
            PanelId::Pages => "pages",
            PanelId::Tool => "tool",
            PanelId::Attributes => "attributes",
            PanelId::Table => "table",
            PanelId::Frame => "frame",
            PanelId::Toolbox => "toolbox",
            PanelId::Snap => "snap",
        }
    }

    fn from_key(key: &str) -> Option<PanelId> {
        PanelId::ALL.into_iter().find(|p| p.key() == key)
    }

    /// True if the panel is a panel of `workspace`.
    pub fn of(self, workspace: Workspace) -> bool {
        match self {
            PanelId::Pages | PanelId::Frame => workspace == Workspace::Atlas,
            PanelId::Layers | PanelId::Toolbox => workspace == Workspace::Globe,
            _ => true,
        }
    }
}

/// A dock at an edge of the window.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

impl Side {
    const ALL: [Side; 3] = [Side::Left, Side::Right, Side::Bottom];

    fn key(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Bottom => "bottom",
        }
    }

    fn from_key(key: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// Panels that show as the tabs of one group. One tab is active.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub tabs: Vec<PanelId>,
    pub active: usize,
    /// The user folded the group to its tab strip.
    pub folded: bool,
    /// The share of the group in the length of its dock, against the other
    /// groups that do not fold.
    pub size: f32,
}

impl Stack {
    pub fn new(tabs: &[PanelId]) -> Stack {
        Stack {
            tabs: tabs.to_vec(),
            active: 0,
            folded: false,
            size: 1.0,
        }
    }

    /// The active panel among the panels that `show` lets show.
    pub fn active(&self, show: &Show) -> Option<PanelId> {
        let tab = self.tabs.get(self.active).copied();
        tab.filter(|p| show.panel(*p))
            .or_else(|| self.tabs.iter().copied().find(|p| show.panel(*p)))
    }

    /// The panels that `show` lets show.
    pub fn shown(&self, show: &Show) -> Vec<PanelId> {
        self.tabs
            .iter()
            .copied()
            .filter(|p| show.panel(*p))
            .collect()
    }
}

/// A stack that floats over the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Float {
    pub stack: Stack,
    pub rect: Rect,
}

/// The size of a floating stack.
pub const FLOAT_SIZE: egui::Vec2 = vec2(300.0, 360.0);
/// The height of the tab strip of a stack.
pub const TAB_STRIP: f32 = 40.0;
/// The height of a tab.
pub const TAB: f32 = 26.0;

/// The panels that can show now.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Show {
    /// The Atlas workspace is open. Pages and Frame show only there, and
    /// Layers and the Toolbox only in the World workspace.
    pub atlas: bool,
    /// The active tool has a Tool panel: each tool of the World workspace,
    /// and Measure of the Atlas workspace.
    pub tool: bool,
    /// The attribute table is open.
    pub table: bool,
    /// Features are selected. In the Atlas workspace, Attributes shows
    /// only then.
    pub selection: bool,
}

impl Show {
    pub fn panel(&self, panel: PanelId) -> bool {
        match panel {
            PanelId::Pages | PanelId::Frame => self.atlas,
            PanelId::Layers | PanelId::Toolbox => !self.atlas,
            PanelId::Tool => self.tool,
            PanelId::Snap => true,
            PanelId::Attributes => !self.atlas || self.selection,
            PanelId::Table => self.table,
        }
    }
}

/// The place of a stack.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The stack at this index of a dock.
    Dock(Side, usize),
    /// The floating stack at this index.
    Float(usize),
}

/// The places of the panels.
#[derive(Clone, Debug, PartialEq)]
pub struct DockModel {
    pub left: Vec<Stack>,
    pub right: Vec<Stack>,
    pub bottom: Vec<Stack>,
    pub floats: Vec<Float>,
    /// The closed panels, each with the dock that held it last.
    pub closed: Vec<(PanelId, Side)>,
}

impl Default for DockModel {
    fn default() -> DockModel {
        use PanelId::*;
        DockModel {
            left: vec![Stack::new(&[Layers, Pages])],
            right: vec![Stack::new(&[Tool]), Stack::new(&[Attributes, Frame])],
            bottom: vec![Stack::new(&[Table])],
            floats: Vec::new(),
            closed: Vec::new(),
        }
    }
}

impl DockModel {
    pub fn side(&self, side: Side) -> &Vec<Stack> {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
        }
    }

    pub fn side_mut(&mut self, side: Side) -> &mut Vec<Stack> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
        }
    }

    /// The stacks of a dock that have a panel to show.
    pub fn shown(&self, side: Side, show: &Show) -> Vec<usize> {
        let stacks = self.side(side).iter().enumerate();
        stacks
            .filter(|(_, s)| s.active(show).is_some())
            .map(|(i, _)| i)
            .collect()
    }

    /// The dock and the stack that hold `panel`, or `None` if it floats or
    /// no dock holds it.
    pub fn find(&self, panel: PanelId) -> Option<(Side, usize)> {
        [Side::Left, Side::Right, Side::Bottom]
            .into_iter()
            .find_map(|side| {
                let i = self.side(side).iter().position(|s| s.tabs.contains(&panel));
                i.map(|i| (side, i))
            })
    }

    /// The model with `panel` taken out. A stack with no panels left goes
    /// away.
    pub fn without(&self, panel: PanelId) -> DockModel {
        self.without_all(&[panel])
    }

    /// The model with `panels` taken out. A stack with no panels left goes
    /// away.
    pub fn without_all(&self, panels: &[PanelId]) -> DockModel {
        let mut model = self.clone();
        let take = |stack: &mut Stack| {
            for panel in panels {
                if let Some(i) = stack.tabs.iter().position(|p| p == panel) {
                    stack.tabs.remove(i);
                    if stack.active > i || stack.active >= stack.tabs.len() {
                        stack.active = stack.active.saturating_sub(1);
                    }
                }
            }
            !stack.tabs.is_empty()
        };
        for side in Side::ALL {
            model.side_mut(side).retain_mut(take);
        }
        model.floats.retain_mut(|f| take(&mut f.stack));
        model
    }

    /// Moves `panel` to the place of `drop`. The indices of `drop` are
    /// those of the model without the panel.
    pub fn drop(&mut self, panel: PanelId, drop: docking::Drop) {
        self.drop_stack(Stack::new(&[panel]), drop);
    }

    /// Moves the panels of `stack` to the place of `drop`, as one group. The
    /// indices of `drop` are those of the model without the panels.
    pub fn drop_stack(&mut self, stack: Stack, drop: docking::Drop) {
        use docking::Drop;
        let mut model = self.without_all(&stack.tabs);
        let join = |into: &mut Stack, stack: Stack| {
            into.active = into.tabs.len() + stack.active;
            into.tabs.extend(stack.tabs);
            into.folded = false;
        };
        let alone = Stack {
            size: 1.0,
            ..stack.clone()
        };
        match drop {
            Drop::Dock(side) => model.side_mut(side).push(alone),
            Drop::Tabs(side, i) => {
                let stacks = model.side_mut(side);
                match stacks.get_mut(i) {
                    Some(into) => join(into, stack),
                    None => stacks.push(alone),
                }
            }
            Drop::FloatTabs(i) => match model.floats.get_mut(i) {
                Some(f) => join(&mut f.stack, stack),
                None => return,
            },
            Drop::Split(side, i) => {
                let stacks = model.side_mut(side);
                stacks.insert(i.min(stacks.len()), alone);
            }
            Drop::Float(rect) => model.floats.push(Float { stack, rect }),
        }
        *self = model;
    }

    /// The stack at `place`.
    pub fn stack_mut(&mut self, place: Place) -> Option<&mut Stack> {
        match place {
            Place::Dock(side, i) => self.side_mut(side).get_mut(i),
            Place::Float(i) => self.floats.get_mut(i).map(|f| &mut f.stack),
        }
    }

    /// True if a dock or a float holds `panel`.
    pub fn holds(&self, panel: PanelId) -> bool {
        self.find(panel).is_some() || self.floats.iter().any(|f| f.stack.tabs.contains(&panel))
    }

    /// Closes `panel`, and keeps its dock for [`DockModel::reopen`].
    pub fn close(&mut self, panel: PanelId) {
        if !self.holds(panel) {
            return;
        }
        let side = self.find(panel).map_or(Side::Right, |(side, _)| side);
        *self = self.without(panel);
        self.closed.retain(|(p, _)| *p != panel);
        self.closed.push((panel, side));
    }

    /// Opens a closed `panel` again, as a new stack at the end of the dock
    /// that held it last. Returns false if `panel` was not closed.
    pub fn reopen(&mut self, panel: PanelId) -> bool {
        let Some(at) = self.closed.iter().position(|(p, _)| *p == panel) else {
            return false;
        };
        let (_, side) = self.closed.remove(at);
        if !self.holds(panel) {
            self.side_mut(side).push(Stack::new(&[panel]));
        }
        true
    }

    /// Adds `panel` as a tab of the first stack of the dock at `side`, or as
    /// a new stack there.
    fn insert_at(&mut self, panel: PanelId, side: Side) {
        let stacks = self.side_mut(side);
        match stacks.first_mut() {
            Some(stack) => stack.tabs.push(panel),
            None => stacks.push(Stack::new(&[panel])),
        }
    }

    /// Makes `panel` the active tab of its stack.
    pub fn activate(&mut self, panel: PanelId) {
        let stacks = self
            .left
            .iter_mut()
            .chain(&mut self.right)
            .chain(&mut self.bottom)
            .chain(self.floats.iter_mut().map(|f| &mut f.stack));
        for stack in stacks {
            if let Some(i) = stack.tabs.iter().position(|p| *p == panel) {
                stack.active = i;
            }
        }
    }

    /// Adds `panel` as a tab of the stack that holds `near`, or as a new
    /// stack of the right dock, if no stack holds it.
    pub fn insert(&mut self, panel: PanelId, near: PanelId) {
        if self.holds(panel) {
            return;
        }
        let stack = match self.find(near) {
            Some((side, i)) => &mut self.side_mut(side)[i],
            None => {
                self.right.push(Stack::new(&[]));
                self.right.last_mut().unwrap()
            }
        };
        stack.tabs.push(panel);
    }
}

/// Shows `panel`: adds it to the docks if no stack holds it, makes it the
/// active tab, unfolds its stack, and opens its dock. A closed panel goes
/// back to its dock. The Toolbox goes beside Layers, and Snap beside the
/// Tool panel.
pub fn open(state: &mut AppState, panel: PanelId) {
    let near = match panel {
        PanelId::Toolbox => PanelId::Layers,
        _ => PanelId::Tool,
    };
    let docks = &mut state.desk.docks;
    if !docks.model.reopen(panel) {
        docks.model.insert(panel, near);
    }
    docks.model.activate(panel);
    let place = match docks.model.find(panel) {
        Some((side, i)) => Some(Place::Dock(side, i)),
        None => (docks.model.floats.iter())
            .position(|f| f.stack.tabs.contains(&panel))
            .map(Place::Float),
    };
    if let Some(stack) = place.and_then(|p| docks.model.stack_mut(p)) {
        stack.folded = false;
    }
    match docks.model.find(panel) {
        Some((Side::Left, _)) => docks.left_open = true,
        Some((Side::Right, _)) => docks.right_open = true,
        _ => {}
    }
}

/// True if the panel is open: a dock or a float holds it. The table is open
/// while the app has a table.
pub fn is_open(state: &AppState, panel: PanelId) -> bool {
    match panel {
        PanelId::Table => state.table.is_some(),
        _ => state.desk.docks.model.holds(panel),
    }
}

/// Closes `panel`. The close of the table closes the table of the layer.
pub fn close(state: &mut AppState, panel: PanelId) {
    match panel {
        PanelId::Table => {
            state.close_table();
            super::table_dock::sync(state);
        }
        _ => state.desk.docks.model.close(panel),
    }
}

/// Opens `panel` if it is closed, and closes it if it is open. The table
/// opens at the layer of the selection, or at the active layer.
pub fn toggle(state: &mut AppState, panel: PanelId) {
    if is_open(state, panel) {
        close(state, panel);
    } else if panel == PanelId::Table {
        if let Some(layer) = table_layer(state) {
            table_dock::open(state, layer);
        }
    } else {
        open(state, panel);
    }
}

/// True if the Panels menu can open or close `panel` now: the table opens
/// only if a layer has features, and the Tool panel only while the tool
/// has one.
pub fn can_toggle(state: &AppState, panel: PanelId) -> bool {
    match panel {
        PanelId::Table => state.table.is_some() || table_layer(state).is_some(),
        PanelId::Tool => show(state).tool,
        _ => true,
    }
}

/// Puts each panel back at its default place and the docks at their
/// default widths, and opens the side docks.
pub fn reset(state: &mut AppState) {
    let docks = &mut state.desk.docks;
    docks.model = DockModel::default();
    docks.left_width = super::geometry::LEFT_DOCK;
    docks.right_width = super::geometry::RIGHT_DOCK;
    docks.left_open = true;
    docks.right_open = true;
}

/// The layer of a new table: the active layer if it has features, or the
/// first layer with features.
fn table_layer(state: &AppState) -> Option<vale_store::LayerId> {
    let layers = state.doc.project.layers();
    let vector = |l: &&vale_store::Layer| l.geometry().is_some();
    let active = match state.pad.layer {
        Some(crate::ui::pad::LayerRef::Vector(id)) => layers.iter().find(|l| l.id == id),
        _ => None,
    };
    active
        .filter(vector)
        .or_else(|| layers.iter().find(vector))
        .map(|l| l.id)
}

/// The narrowest width of a side dock.
pub const MIN_WIDTH: f32 = 220.0;
/// The widest width of a side dock.
pub const MAX_WIDTH: f32 = 520.0;
/// The shortest length of a stack that does not fold.
pub const MIN_STACK: f32 = TAB_STRIP + 80.0;

/// The state of the docks.
pub struct DocksState {
    pub left_open: bool,
    pub right_open: bool,
    /// The widths of the left dock and the right dock.
    pub left_width: f32,
    pub right_width: f32,
    pub model: DockModel,
    /// The part of the left dock and of the right dock inside the window in
    /// this frame, from 0 to 1. A dock slides while it shows and hides.
    pub shown: [f32; 2],
    /// The opacity of the left dock and of the right dock in this frame. A
    /// dock fades while it shows and hides.
    pub fade: [f32; 2],
    /// The Atlas workspace was open in the last frame.
    atlas: Option<bool>,
}

impl Default for DocksState {
    fn default() -> DocksState {
        DocksState {
            left_open: true,
            right_open: true,
            left_width: super::geometry::LEFT_DOCK,
            right_width: super::geometry::RIGHT_DOCK,
            model: DockModel::default(),
            shown: [1.0; 2],
            fade: [1.0; 2],
            atlas: None,
        }
    }
}

impl DocksState {
    /// The text of the file of the docks: the width and the state of each
    /// side dock, the stacks of the docks, the floats, and the closed
    /// panels. Each line is one item.
    pub fn text(&self) -> String {
        let tabs = |s: &Stack| {
            let keys: Vec<&str> = s.tabs.iter().map(|p| p.key()).collect();
            format!(
                "{} {} {} {}",
                s.active,
                s.size,
                u8::from(s.folded),
                keys.join(",")
            )
        };
        let mut out = format!(
            "dock left {} {}\ndock right {} {}\n",
            self.left_width,
            u8::from(self.left_open),
            self.right_width,
            u8::from(self.right_open)
        );
        for side in Side::ALL {
            for stack in self.model.side(side) {
                out += &format!("stack {} {}\n", side.key(), tabs(stack));
            }
        }
        for f in &self.model.floats {
            let r = f.rect;
            let (x, y, w, h) = (r.min.x, r.min.y, r.width(), r.height());
            out += &format!("float {x} {y} {w} {h} {}\n", tabs(&f.stack));
        }
        for (panel, side) in &self.model.closed {
            out += &format!("closed {} {}\n", panel.key(), side.key());
        }
        out
    }

    /// Loads the docks from the text of [`DocksState::text`]. A bad line
    /// has no effect. A panel of the default docks that the text does not
    /// hold, open or closed, stays at its default place.
    pub fn load(&mut self, text: &str) {
        let mut model = DockModel {
            left: Vec::new(),
            right: Vec::new(),
            bottom: Vec::new(),
            floats: Vec::new(),
            closed: Vec::new(),
        };
        let mut seen: Vec<PanelId> = Vec::new();
        let stack = |words: &[&str], seen: &mut Vec<PanelId>| -> Option<Stack> {
            let [active, size, folded, tabs] = words else {
                return None;
            };
            let tabs: Vec<PanelId> = (tabs.split(','))
                .filter_map(PanelId::from_key)
                .filter(|p| !seen.contains(p))
                .collect();
            let size: f32 = size
                .parse()
                .ok()
                .filter(|s: &f32| s.is_finite() && *s > 0.0)?;
            let active = active.parse::<usize>().ok()?;
            if tabs.is_empty() {
                return None;
            }
            seen.extend(&tabs);
            Some(Stack {
                active: active.min(tabs.len() - 1),
                tabs,
                folded: *folded == "1",
                size,
            })
        };
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["dock", side, width, open] => {
                    let width = width.parse::<f32>().ok().filter(|w| w.is_finite());
                    let width = width.map(|w| w.clamp(MIN_WIDTH, MAX_WIDTH));
                    let open = *open == "1";
                    match (*side, width) {
                        ("left", Some(w)) => (self.left_width, self.left_open) = (w, open),
                        ("right", Some(w)) => (self.right_width, self.right_open) = (w, open),
                        _ => {}
                    }
                }
                ["stack", side, rest @ ..] => {
                    if let Some(side) = Side::from_key(side)
                        && let Some(s) = stack(rest, &mut seen)
                    {
                        model.side_mut(side).push(s);
                    }
                }
                ["float", x, y, w, h, rest @ ..] => {
                    let n: Option<Vec<f32>> = [x, y, w, h].iter().map(|v| v.parse().ok()).collect();
                    let Some([x, y, w, h]) = n.as_deref().map(|n| [n[0], n[1], n[2], n[3]]) else {
                        continue;
                    };
                    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
                        continue;
                    }
                    if let Some(s) = stack(rest, &mut seen) {
                        let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
                        model.floats.push(Float { stack: s, rect });
                    }
                }
                ["closed", panel, side] => {
                    if let (Some(p), Some(side)) = (PanelId::from_key(panel), Side::from_key(side))
                        && !seen.contains(&p)
                    {
                        seen.push(p);
                        model.closed.push((p, side));
                    }
                }
                _ => {}
            }
        }
        let default = DockModel::default();
        for side in Side::ALL {
            for s in default.side(side) {
                for p in s.tabs.iter().filter(|p| !seen.contains(p)) {
                    model.insert_at(*p, side);
                }
            }
        }
        self.model = model;
    }

    /// Shows Pages and Frame when the Atlas workspace opens. In the World
    /// workspace, their stacks show their first tab, Layers and Attributes.
    pub fn sync_workspace(&mut self, atlas: bool) {
        if self.atlas != Some(atlas) && atlas {
            self.model.activate(PanelId::Pages);
            self.model.activate(PanelId::Frame);
        }
        self.atlas = Some(atlas);
    }

    /// The model that the docks show: during a drag, it lacks the dragged
    /// panels.
    pub fn shown_model(&self, dragged: &[PanelId]) -> DockModel {
        self.model.without_all(dragged)
    }
}

/// The file of the desktop docks in the state folder.
const FILE: &str = "desk-panels.txt";

/// The text of the file of the desktop docks in `dir`.
pub fn read(dir: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(dir.join(FILE)).ok()
}

/// Writes the file of the desktop docks to `dir`. A stop of the app during
/// the write leaves the old file.
pub fn write(dir: &std::path::Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{FILE}.partial"));
    std::fs::write(&partial, text)?;
    std::fs::rename(partial, dir.join(FILE))
}

/// The time of the slide and the fade of a dock that shows or hides.
pub const SLIDE_TIME: f32 = 0.2;

/// Moves the side docks toward their places for this frame. A dock that
/// shows or hides slides and fades in [`SLIDE_TIME`]. With Reduce Motion,
/// it only fades, and in a headless render it moves at once.
pub fn animate(ctx: &egui::Context, state: &mut AppState) {
    let show = show(state);
    let docks = &mut state.desk.docks;
    let has = |side| !docks.model.shown(side, &show).is_empty();
    let want = [
        docks.left_open && has(Side::Left),
        docks.right_open && has(Side::Right),
    ];
    let time = if state.headless { 0.0 } else { SLIDE_TIME };
    for (k, want) in want.into_iter().enumerate() {
        let id = egui::Id::new(("desk_dock_shown", k));
        let t =
            ctx.animate_bool_with_time_and_easing(id, want, time, egui::emath::easing::cubic_out);
        docks.fade[k] = t;
        docks.shown[k] = match state.reduce_motion {
            true if t > 0.0 => 1.0,
            true => 0.0,
            false => t,
        };
    }
}

/// The width of the band at the inner edge of a side dock that the pointer
/// drags to set the width of the dock.
const EDGE_GRIP: f32 = 8.0;

/// The inner edges of the side docks. A drag of an edge sets the width of
/// its dock, from [`MIN_WIDTH`] to [`MAX_WIDTH`].
pub fn edges(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    if state.desk.docking.drag.is_some() {
        return;
    }
    let show = show(state);
    let edges = [
        (Side::Left, rects.left_dock.map(|r| r.right()), 1.0),
        (Side::Right, rects.right_dock.map(|r| r.left()), -1.0),
    ];
    for (side, x, sign) in edges {
        let Some(x) = x else { continue };
        if state.desk.docks.model.shown(side, &show).is_empty() {
            continue;
        }
        let top = rects.title_bar.bottom() + SURFACE_RADIUS;
        let bottom = rects.canvas.bottom() - SURFACE_RADIUS;
        let grip = Rect::from_min_max(
            pos2(x - EDGE_GRIP / 2.0, top),
            pos2(x + EDGE_GRIP / 2.0, bottom),
        );
        let id = match side {
            Side::Left => "desk_left_edge",
            _ => "desk_right_edge",
        };
        part(ctx, id, grip, |ui| {
            block(ui, grip);
            let resp = ui.interact(grip, ui.id().with("grip"), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let dx = resp.drag_delta().x * sign;
            if dx != 0.0 {
                let docks = &mut state.desk.docks;
                let width = match side {
                    Side::Left => &mut docks.left_width,
                    _ => &mut docks.right_width,
                };
                *width = (*width + dx).clamp(MIN_WIDTH, MAX_WIDTH);
            }
        });
    }
}

/// The panels that can show in the state.
pub fn show(state: &AppState) -> Show {
    Show {
        atlas: state.workspace == Workspace::Atlas,
        tool: state.workspace == Workspace::Globe || state.measuring(),
        table: state.desk.table.open,
        selection: !state.feature_selection.is_empty(),
    }
}

/// True if `panel` is the active tab of a stack that shows now.
pub fn visible(state: &AppState, panel: PanelId) -> bool {
    let show = show(state);
    let docks = &state.desk.docks;
    let open = |side| match side {
        Side::Left => docks.left_open,
        Side::Right => docks.right_open,
        Side::Bottom => true,
    };
    let docked = [Side::Left, Side::Right, Side::Bottom]
        .into_iter()
        .filter(|side| open(*side))
        .flat_map(|side| docks.model.side(side));
    let floats = docks.model.floats.iter().map(|f| &f.stack);
    docked.chain(floats).any(|s| s.active(&show) == Some(panel))
}

/// The places of the stacks of a dock in its rectangle. Each item of
/// `stacks` is the fold and the size of a stack. A folded stack is as long
/// as its tab strip, and the other stacks share the rest by their sizes.
pub fn stack_rects(side: Side, rect: Rect, stacks: &[(bool, f32)]) -> Vec<Rect> {
    let n = stacks.len();
    if n == 0 {
        return Vec::new();
    }
    let gap = GROUP_INSET / 2.0;
    let axis = match side {
        Side::Bottom => rect.x_range(),
        _ => rect.y_range(),
    };
    let shut = stacks.iter().filter(|s| s.0).count();
    let free = axis.span() - 2.0 * gap * (n - 1) as f32 - TAB_STRIP * shut as f32;
    let total: f32 = stacks.iter().filter(|s| !s.0).map(|s| s.1).sum();
    let mut at = axis.min;
    stacks
        .iter()
        .enumerate()
        .map(|(i, &(folded, size))| {
            let len = if folded {
                TAB_STRIP
            } else {
                free * size / total.max(f32::EPSILON)
            };
            let end = if i == n - 1 { axis.max } else { at + len };
            let range = at..=end;
            at += len + 2.0 * gap;
            match side {
                Side::Bottom => Rect::from_x_y_ranges(range, rect.y_range()),
                _ => Rect::from_x_y_ranges(rect.x_range(), range),
            }
        })
        .collect()
}

/// The sizes of two neighbor stacks after a drag of the line between them
/// by `delta` points. `lens` are their lengths, and `sizes` their sizes.
/// Each stays at least [`MIN_STACK`] long, and the sum of the sizes stays.
pub fn resize_pair(lens: [f32; 2], sizes: [f32; 2], delta: f32) -> [f32; 2] {
    let sum = lens[0] + lens[1];
    if sum <= 2.0 * MIN_STACK {
        return sizes;
    }
    let first = (lens[0] + delta).clamp(MIN_STACK, sum - MIN_STACK);
    let per = (sizes[0] + sizes[1]) / sum;
    [first * per, (sum - first) * per]
}

/// The rectangles of the tabs of a stack in its strip, and the place after
/// the last tab.
pub fn tab_rects(ui: &egui::Ui, strip: Rect, names: &[&str]) -> (Vec<Rect>, Pos2) {
    let mut x = strip.left() + GROUP_INSET;
    let y = strip.center().y;
    let rects = names
        .iter()
        .map(|name| {
            let w = text_width(ui, name) + 2.0 * TAB_PAD;
            let r = Rect::from_min_size(pos2(x, y - TAB / 2.0), vec2(w, TAB));
            x += w + 2.0;
            r
        })
        .collect();
    (rects, pos2(x, y))
}

/// The space at each side of the name of a tab.
const TAB_PAD: f32 = 11.0;

/// The font of the active tab. Each tab has the width of this font, so a tab
/// keeps its width when it becomes active.
fn tab_font(ctx: &egui::Context) -> egui::FontId {
    theme::semibold(ctx, 12.0)
}

fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), tab_font(ui.ctx()), theme::text_color())
        .size()
        .x
}

/// The name of the tab of a panel. The Tool panel has the name of the
/// tool, or of the brush mode while the brush is on.
pub fn tab_name(state: &AppState, panel: PanelId) -> &'static str {
    let globe = &state.globe;
    match panel {
        PanelId::Tool if state.workspace == Workspace::Atlas => crate::ui::pad::MEASURE,
        PanelId::Tool if globe.brushing() => crate::ui::pad::mode_face(globe.brush.mode).0,
        PanelId::Tool if state.workspace == Workspace::Globe => {
            super::command::Tool::of_globe(globe.tool, globe.brush.mode)
                .map_or(panel.name(), |t| t.name())
        }
        _ => panel.name(),
    }
}

/// Paints a tab. The active tab has the fill of a field.
pub fn paint_tab(painter: &egui::Painter, rect: Rect, name: &str, on: bool) {
    let (color, font) = if on {
        painter.rect_filled(rect, theme::capsule(rect), theme::field());
        (theme::text_color(), tab_font(painter.ctx()))
    } else {
        (theme::faint(), theme::medium(painter.ctx(), 12.0))
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, name, font, color);
}

/// The places of the stacks of the docks in the last frame, for the targets
/// of a drag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    /// The dock, the index of the stack in the dock, the rectangle of the
    /// stack, and the place after its last tab.
    pub stacks: Vec<(Side, usize, Rect, Pos2)>,
    /// The index of the floating stack, its rectangle, and the place after
    /// its last tab.
    pub floats: Vec<(usize, Rect, Pos2)>,
}

/// The size of the close button in a tab strip.
const CLOSE: f32 = 24.0;
/// The thickness of the line between two stacks that the pointer drags.
const SPLIT_GRIP: f32 = 8.0;
/// The opacity of a dragged panel.
const DRAGGED_OPACITY: f32 = 0.8;

/// Draws the docks, their stacks, and the floating stacks. During a drag,
/// the dragged panels follow the pointer.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let drag = state.desk.docking.drag.clone();
    let dragged = drag.as_ref().map_or(Vec::new(), |d| d.stack.tabs.clone());
    let model = state.desk.docks.shown_model(&dragged);
    let show = show(state);
    let mut placed = Placed::default();
    let fade = state.desk.docks.fade;
    let sides = [
        (Side::Left, rects.left_dock, "desk_left_dock", fade[0]),
        (Side::Right, rects.right_dock, "desk_right_dock", fade[1]),
        (Side::Bottom, rects.bottom_dock, "desk_bottom_dock", 1.0),
    ];
    for (side, rect, id, opacity) in sides {
        let Some(rect) = rect else { continue };
        let stacks = model.shown(side, &show);
        // A dock that the drag empties keeps its room until the drop.
        if stacks.is_empty() {
            continue;
        }
        part(ctx, id, rect, |ui| {
            ui.set_opacity(opacity);
            // A bottom dock that holds only the table is the table dock.
            let table_only = side == Side::Bottom
                && stacks.len() == 1
                && model.bottom[stacks[0]].shown(&show) == [PanelId::Table];
            if table_only && drag.is_none() {
                table_dock::draw(ui, state, rect);
                return;
            }
            surface(ui, state, rect);
            let fold: Vec<(bool, f32)> = (stacks.iter())
                .map(|&i| {
                    let stack = &model.side(side)[i];
                    (folds(state, stack, &show), stack.size)
                })
                .collect();
            let room = stack_rects(side, rect, &fold);
            for (k, r) in room.iter().enumerate() {
                let i = stacks[k];
                let place = Place::Dock(side, i);
                let after = draw_stack(ui, state, &model.side(side)[i], place, *r, &show);
                placed.stacks.push((side, i, *r, after));
            }
            if drag.is_none() {
                split_grips(ui, state, side, &stacks, &room, &fold);
            }
        });
    }
    for (i, float) in model.floats.iter().enumerate() {
        let rect = float_rect(state, &float.stack, float.rect, &show);
        let mut after = rect.min;
        let id = egui::Id::new(("desk_float", i));
        egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    paint_surface(ui.painter(), rect);
                    block(ui, rect);
                    ui.allocate_rect(rect, Sense::click_and_drag());
                    after = draw_stack(ui, state, &float.stack, Place::Float(i), rect, &show);
                    if drag.is_none() {
                        let folded = rect.height() < float.rect.height();
                        float_grips(ui, state, i, float.rect, folded);
                    }
                });
            });
        placed.floats.push((i, rect, after));
    }
    state.desk.docking.placed = placed;
    if let Some(drag) = &drag
        && let Some(rect) = docking::drag_rect(ctx, state, rects)
    {
        egui::Area::new(egui::Id::new("desk_dragged"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .interactable(false)
            .show(ctx, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.set_opacity(DRAGGED_OPACITY);
                    paint_surface(ui.painter(), rect);
                    draw_stack(
                        ui,
                        state,
                        &drag.stack,
                        Place::Float(usize::MAX),
                        rect,
                        &show,
                    );
                });
            });
    }
}

/// The rectangle of a floating stack: a folded stack is its tab strip.
fn float_rect(state: &AppState, stack: &Stack, rect: Rect, show: &Show) -> Rect {
    match folds(state, stack, show) {
        true => Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP)),
        false => rect,
    }
}

/// The width of the band inside the edge of a float that the pointer drags
/// to resize the float.
const FLOAT_GRIP: f32 = 6.0;
/// The size of the corner of a float that resizes both ways.
const FLOAT_CORNER: f32 = 14.0;

/// The edges and the lower corners of the float at index `i`. A drag of an
/// edge or a corner resizes the float, down to [`MIN_WIDTH`] and
/// [`MIN_STACK`]. A folded float resizes only its width.
fn float_grips(ui: &mut egui::Ui, state: &mut AppState, i: usize, rect: Rect, folded: bool) {
    use egui::CursorIcon as C;
    let shown = match folded {
        true => Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP)),
        false => rect,
    };
    let (g, c) = (FLOAT_GRIP, FLOAT_CORNER);
    // Each grip: its rectangle, its cursor, and the sides that it moves:
    // left, right, and bottom.
    let mut grips = vec![
        (
            Rect::from_min_max(shown.left_top(), pos2(shown.left() + g, shown.bottom())),
            C::ResizeHorizontal,
            (true, false, false),
        ),
        (
            Rect::from_min_max(pos2(shown.right() - g, shown.top()), shown.right_bottom()),
            C::ResizeHorizontal,
            (false, true, false),
        ),
    ];
    if !folded {
        grips.extend([
            (
                Rect::from_min_max(pos2(rect.left(), rect.bottom() - g), rect.right_bottom()),
                C::ResizeVertical,
                (false, false, true),
            ),
            (
                Rect::from_min_max(
                    pos2(rect.left(), rect.bottom() - c),
                    pos2(rect.left() + c, rect.bottom()),
                ),
                C::ResizeNeSw,
                (true, false, true),
            ),
            (
                Rect::from_min_max(rect.right_bottom() - vec2(c, c), rect.right_bottom()),
                C::ResizeNwSe,
                (false, true, true),
            ),
        ]);
    }
    for (k, (grip, cursor, (left, right, bottom))) in grips.into_iter().enumerate() {
        let id = egui::Id::new(("desk_float_grip", i, k));
        let resp = ui.interact(grip, id, Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        let d = resp.drag_delta();
        if d == egui::Vec2::ZERO {
            continue;
        }
        let Some(float) = state.desk.docks.model.floats.get_mut(i) else {
            return;
        };
        float.rect = resize_float(float.rect, d, left, right, bottom);
    }
}

/// The rectangle of a float after a drag of `d` that moves its left side,
/// its right side, or its bottom.
pub fn resize_float(r: Rect, d: egui::Vec2, left: bool, right: bool, bottom: bool) -> Rect {
    let mut r = r;
    if left {
        let x = (r.left() + d.x).clamp(r.right() - MAX_WIDTH, r.right() - MIN_WIDTH);
        r.min.x = x;
    }
    if right {
        let x = (r.right() + d.x).clamp(r.left() + MIN_WIDTH, r.left() + MAX_WIDTH);
        r.max.x = x;
    }
    if bottom {
        r.max.y = (r.bottom() + d.y).max(r.top() + MIN_STACK);
    }
    r
}

/// The lines between the stacks of a dock that do not fold. A drag of a
/// line moves the room from one stack to the other.
fn split_grips(
    ui: &mut egui::Ui,
    state: &mut AppState,
    side: Side,
    stacks: &[usize],
    room: &[Rect],
    fold: &[(bool, f32)],
) {
    for k in 1..room.len() {
        if fold[k - 1].0 || fold[k].0 {
            continue;
        }
        let (a, b) = (room[k - 1], room[k]);
        let (grip, cursor, lens) = match side {
            Side::Bottom => (
                Rect::from_x_y_ranges(a.right()..=b.left(), a.y_range()),
                egui::CursorIcon::ResizeHorizontal,
                [a.width(), b.width()],
            ),
            _ => (
                Rect::from_x_y_ranges(a.x_range(), a.bottom()..=b.top()),
                egui::CursorIcon::ResizeVertical,
                [a.height(), b.height()],
            ),
        };
        let grip = Rect::from_center_size(
            grip.center(),
            match side {
                Side::Bottom => vec2(SPLIT_GRIP, grip.height()),
                _ => vec2(grip.width(), SPLIT_GRIP),
            },
        );
        let id = egui::Id::new(("desk_split", side, k));
        let resp = ui.interact(grip, id, Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        let delta = match side {
            Side::Bottom => resp.drag_delta().x,
            _ => resp.drag_delta().y,
        };
        if delta != 0.0 {
            let (i, j) = (stacks[k - 1], stacks[k]);
            let model = &mut state.desk.docks.model;
            let sizes = [model.side(side)[i].size, model.side(side)[j].size];
            let [x, y] = resize_pair(lens, sizes, delta);
            model.side_mut(side)[i].size = x;
            model.side_mut(side)[j].size = y;
        }
    }
}

/// True if `stack` folds to its tab strip: the user folded it, or its
/// active panel folds.
fn folds(state: &AppState, stack: &Stack, show: &Show) -> bool {
    stack.folded || stack.active(show).is_some_and(|p| panels::folds(state, p))
}

/// Draws a stack at `place`: its tab strip, its close button, and the body
/// of its active panel. A click on the strip or on the active tab folds the
/// stack, and a drag of the strip moves the whole stack. Returns the place
/// after the last tab.
fn draw_stack(
    ui: &mut egui::Ui,
    state: &mut AppState,
    stack: &Stack,
    place: Place,
    rect: Rect,
    show: &Show,
) -> Pos2 {
    let tabs = stack.shown(show);
    let active = stack.active(show);
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP));
    let dragged = place == Place::Float(usize::MAX);
    let head = ui.interact(
        strip,
        egui::Id::new(("desk_strip", place)),
        Sense::click_and_drag(),
    );
    if !dragged {
        if head.clicked() {
            toggle_fold(state, place);
        }
        if head.drag_started() {
            let pointer = ui
                .ctx()
                .input(|i| i.pointer.press_origin())
                .unwrap_or(strip.center());
            state.desk.docking.start(stack.clone(), rect, pointer);
        }
    }
    // The close button closes the active panel.
    let close = Rect::from_center_size(
        pos2(strip.right() - 6.0 - CLOSE / 2.0, strip.center().y),
        vec2(CLOSE, CLOSE),
    );
    if let Some(panel) = active
        && close_button(ui, close, tab_name(state, panel)).clicked()
        && !dragged
    {
        super::docks::close(state, panel);
    }
    let strip_left = strip.with_max_x(close.left());
    // The Frame panel alone in its stack has its sections as the tabs.
    let sections = tabs == [PanelId::Frame] && state.atlas.frame().is_some();
    state.desk.atlas.sections_in_strip = sections;
    if sections {
        let after = super::atlas::section_tabs(ui, state, strip_left, rect);
        if !stack.folded {
            draw_body(ui, state, active, rect, strip_left);
        }
        return after;
    }
    let names: Vec<&str> = tabs.iter().map(|&p| tab_name(state, p)).collect();
    let (tab_rects, after) = tab_rects(ui, strip, &names);
    for ((panel, r), name) in tabs.iter().zip(&tab_rects).zip(&names) {
        let response = ui.interact(
            *r,
            egui::Id::new(("desk_tab", *panel)),
            Sense::click_and_drag(),
        );
        let on = Some(*panel) == active;
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, *name));
        paint_tab(ui.painter(), *r, name, on);
        if dragged {
            continue;
        }
        if response.clicked() {
            if on {
                toggle_fold(state, place);
            } else {
                state.desk.docks.model.activate(*panel);
                if let Some(s) = state.desk.docks.model.stack_mut(place) {
                    s.folded = false;
                }
            }
        }
        if response.drag_started() {
            let pointer = ui
                .ctx()
                .input(|i| i.pointer.press_origin())
                .unwrap_or(r.center());
            // A tab of a float with one tab moves the float.
            state
                .desk
                .docking
                .start(Stack::new(&[*panel]), rect, pointer);
        }
    }
    if !stack.folded {
        draw_body(ui, state, active, rect, strip_left);
    }
    after
}

/// Folds the stack at `place`, or opens it while it folds.
fn toggle_fold(state: &mut AppState, place: Place) {
    if let Some(stack) = state.desk.docks.model.stack_mut(place) {
        stack.folded = !stack.folded;
    }
}

/// The close button of a stack in `rect`. Its name is "Close" and the name
/// of the panel.
pub fn close_button(ui: &mut egui::Ui, rect: Rect, panel: &str) -> egui::Response {
    let name = format!("Close {panel}");
    let resp = ui.interact(
        rect,
        egui::Id::new(("desk_close", rect.min.x as i32, rect.min.y as i32)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::track());
    }
    let icon = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
    let color = if resp.hovered() {
        theme::text_color()
    } else {
        theme::mute()
    };
    icons::paint(ui.painter(), icon, Icon::Close, 12.0, color);
    resp.on_hover_text(name)
}

/// Draws the body of the active panel of a stack below its tab strip.
fn draw_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    active: Option<PanelId>,
    rect: Rect,
    strip: Rect,
) {
    let body = Rect::from_min_max(pos2(rect.left(), strip.bottom()), rect.max);
    if let Some(panel) = active {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        if panel == PanelId::Table {
            table_dock::draw(&mut child, state, body);
        } else {
            panels::body(&mut child, state, panel, body, strip);
        }
    }
}

/// Paints the surface of a dock, and keeps the pointer off the canvas below.
pub fn surface(ui: &mut egui::Ui, _state: &AppState, rect: Rect) {
    paint_surface(ui.painter(), rect);
    block(ui, rect);
    ui.allocate_rect(rect, Sense::click_and_drag());
}

/// Keeps a press at the edge of `rect` off the canvas below. egui also
/// gives a press to the layers below a widget that does not cover the
/// circle of its search radius around the pointer, so this widget is
/// larger than `rect` by that radius.
pub fn block(ui: &mut egui::Ui, rect: Rect) {
    let radius = ui.style().interaction.interact_radius;
    ui.interact(rect.expand(radius), ui.id().with("block"), Sense::hover());
}

/// Paints a dock or a floating stack: its shadow, its glass, and its rim.
pub fn paint_surface(painter: &egui::Painter, rect: Rect) {
    super::glass::paint(painter, rect, SURFACE_RADIUS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use PanelId::*;

    #[test]
    fn defaults() {
        let m = DockModel::default();
        let world = Show {
            atlas: false,
            tool: true,
            table: false,
            selection: false,
        };
        let atlas = Show {
            atlas: true,
            tool: false,
            table: false,
            selection: false,
        };
        assert_eq!(m.left[0].shown(&world), [Layers]);
        assert_eq!(m.left[0].shown(&atlas), [Pages]);
        assert_eq!(m.right[0].tabs, [Tool]);
        assert!(m.right[0].shown(&atlas).is_empty());
        assert_eq!(m.right[1].shown(&world), [Attributes]);
        assert_eq!(m.right[1].shown(&atlas), [Frame]);
        assert!(m.shown(Side::Bottom, &world).is_empty());
        let open = Show {
            atlas: false,
            tool: true,
            table: true,
            selection: false,
        };
        assert_eq!(m.shown(Side::Bottom, &open), [0]);
    }

    #[test]
    fn insert_adds_a_tab_beside_a_panel_once() {
        let mut m = DockModel::default();
        m.insert(Snap, Tool);
        m.insert(Snap, Tool);
        assert_eq!(m.right[0].tabs, [Tool, Snap]);
        m.insert(Toolbox, Layers);
        assert_eq!(m.left[0].tabs, [Layers, Pages, Toolbox]);
    }

    #[test]
    fn without_drops_an_empty_stack() {
        let m = DockModel::default().without(Tool);
        assert_eq!(m.right.len(), 1);
        assert_eq!(m.find(Tool), None);
        assert_eq!(m.find(Attributes), Some((Side::Right, 0)));
    }

    #[test]
    fn activate_picks_the_tab() {
        let mut m = DockModel::default();
        m.activate(Attributes);
        assert_eq!(m.right[1].tabs[m.right[1].active], Attributes);
    }

    #[test]
    fn stack_rects_share_the_dock_by_size() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 400.0));
        let r = stack_rects(Side::Right, rect, &[(false, 1.0), (false, 3.0)]);
        assert_eq!(r[0].top(), 0.0);
        assert_eq!(r[1].bottom(), 400.0);
        assert!(r[0].bottom() < r[1].top());
        assert!((r[1].height() - 3.0 * r[0].height()).abs() < 0.01);
    }

    #[test]
    fn a_folded_stack_is_its_tab_strip() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 400.0));
        let r = stack_rects(Side::Right, rect, &[(false, 1.0), (true, 5.0)]);
        assert_eq!(r[1].height(), TAB_STRIP);
        assert_eq!(r[1].bottom(), 400.0);
        assert!(r[0].height() > 300.0);
        assert!(r[0].bottom() < r[1].top());
    }

    #[test]
    fn a_resize_moves_room_between_two_stacks_down_to_a_minimum() {
        let [a, b] = resize_pair([200.0, 200.0], [1.0, 1.0], 50.0);
        assert!((a / (a + b) - 0.625).abs() < 1e-4);
        assert!((a + b - 2.0).abs() < 1e-4);
        let [a, b] = resize_pair([200.0, 200.0], [1.0, 1.0], 1000.0);
        assert!((b / (a + b) * 400.0 - MIN_STACK).abs() < 1e-3);
    }

    #[test]
    fn a_float_resizes_between_its_limits() {
        let r = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 360.0));
        let wider = resize_float(r, vec2(40.0, 20.0), false, true, true);
        assert_eq!(wider, Rect::from_min_size(r.min, vec2(340.0, 380.0)));
        let left = resize_float(r, vec2(-30.0, 0.0), true, false, false);
        assert_eq!((left.left(), left.right()), (70.0, 400.0));
        let small = resize_float(r, vec2(-900.0, -900.0), false, true, true);
        assert_eq!(small.size(), vec2(MIN_WIDTH, MIN_STACK));
        let wide = resize_float(r, vec2(900.0, 0.0), false, true, false);
        assert_eq!(wide.width(), MAX_WIDTH);
    }

    #[test]
    fn a_closed_panel_opens_again_in_its_dock() {
        let mut m = DockModel::default();
        m.close(Layers);
        assert!(!m.holds(Layers));
        assert_eq!(m.closed, [(Layers, Side::Left)]);
        assert!(m.reopen(Layers));
        assert!(m.closed.is_empty());
        assert_eq!(m.find(Layers), Some((Side::Left, 1)));
        assert!(!m.reopen(Layers));
    }

    #[test]
    fn a_group_drops_as_one_stack() {
        let mut m = DockModel::default();
        let mut group = m.left[0].clone();
        group.active = 1;
        m.drop_stack(group.clone(), docking::Drop::Split(Side::Right, 1));
        assert!(m.left.is_empty());
        assert_eq!(m.right[1].tabs, [Layers, Pages]);
        assert_eq!(m.right[1].active, 1);
        m.drop_stack(group, docking::Drop::Tabs(Side::Right, 0));
        assert_eq!(m.right[0].tabs, [Tool, Layers, Pages]);
        assert_eq!(m.right[0].active, 2);
    }

    #[test]
    fn the_text_keeps_the_widths_the_sizes_the_folds_and_the_places() {
        let mut docks = DocksState {
            left_width: 333.0,
            right_open: false,
            ..DocksState::default()
        };
        docks.model.right[0].size = 2.5;
        docks.model.right[1].folded = true;
        docks.model.close(Layers);
        let rect = Rect::from_min_size(pos2(500.0, 200.0), vec2(300.0, 360.0));
        docks.model.drop(Snap, docking::Drop::Float(rect));
        let text = docks.text();
        let mut back = DocksState::default();
        back.load(&text);
        assert_eq!(back.left_width, 333.0);
        assert!(!back.right_open);
        assert_eq!(back.model, docks.model);
        assert_eq!(back.text(), text);
    }

    #[test]
    fn a_bad_text_keeps_the_default_panels() {
        let mut docks = DocksState::default();
        docks.load(
            "dock left wide 1\nstack left x 1 0 layers\nstack nowhere 0 1 0 tool\nfloat 1 2\n",
        );
        assert_eq!(docks.left_width, crate::ui::desk::geometry::LEFT_DOCK);
        for p in [Layers, Pages, Tool, Attributes, Frame, Table] {
            assert!(docks.model.holds(p), "{p:?}");
        }
        docks.load("dock left 9999 1\n");
        assert_eq!(docks.left_width, MAX_WIDTH);
    }
}
