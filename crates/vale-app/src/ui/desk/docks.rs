//! The docks: surfaces of Liquid Glass that hold the panels. The left dock and the
//! right dock hold stacks of panels, one under the other, and the bottom dock
//! between them holds stacks side by side. Each stack shows its panels as
//! tabs. A stack can also float over the canvas.

use eframe::egui::{self, Align2, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::geometry::{GROUP_INSET, GROUP_RADIUS, Rects, SURFACE_RADIUS};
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

    /// The icon of the panel on a drop target.
    pub fn icon(self) -> Icon {
        match self {
            PanelId::Layers => Icon::Layers,
            PanelId::Pages => Icon::Pages,
            PanelId::Tool => Icon::Brush,
            PanelId::Attributes => Icon::Attributes,
            PanelId::Table => Icon::Grid,
            PanelId::Frame => Icon::Frame,
            PanelId::Toolbox => Icon::Toolbox,
            PanelId::Snap => Icon::Magnet,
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

/// Panels that show as the tabs of one group. One tab is active.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub tabs: Vec<PanelId>,
    pub active: usize,
}

impl Stack {
    pub fn new(tabs: &[PanelId]) -> Stack {
        Stack {
            tabs: tabs.to_vec(),
            active: 0,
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

/// The places of the panels.
#[derive(Clone, Debug, PartialEq)]
pub struct DockModel {
    pub left: Vec<Stack>,
    pub right: Vec<Stack>,
    pub bottom: Vec<Stack>,
    pub floats: Vec<Float>,
}

impl Default for DockModel {
    fn default() -> DockModel {
        use PanelId::*;
        DockModel {
            left: vec![Stack::new(&[Layers, Pages])],
            right: vec![Stack::new(&[Tool]), Stack::new(&[Attributes, Frame])],
            bottom: vec![Stack::new(&[Table])],
            floats: Vec::new(),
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
        let mut model = self.clone();
        let take = |stack: &mut Stack| {
            if let Some(i) = stack.tabs.iter().position(|p| *p == panel) {
                stack.tabs.remove(i);
                if stack.active > i || stack.active >= stack.tabs.len() {
                    stack.active = stack.active.saturating_sub(1);
                }
            }
            !stack.tabs.is_empty()
        };
        for side in [Side::Left, Side::Right, Side::Bottom] {
            model.side_mut(side).retain_mut(take);
        }
        model.floats.retain_mut(|f| take(&mut f.stack));
        model
    }

    /// Moves `panel` to the place of `drop`. The indices of `drop` are
    /// those of the model without the panel.
    pub fn drop(&mut self, panel: PanelId, drop: docking::Drop) {
        use docking::Drop;
        let mut model = self.without(panel);
        let alone = Stack::new(&[panel]);
        match drop {
            Drop::Dock(side) => model.side_mut(side).push(alone),
            Drop::Tabs(side, i) => {
                let stacks = model.side_mut(side);
                match stacks.get_mut(i) {
                    Some(stack) => {
                        stack.tabs.push(panel);
                        stack.active = stack.tabs.len() - 1;
                    }
                    None => stacks.push(alone),
                }
            }
            Drop::FloatTabs(i) => match model.floats.get_mut(i) {
                Some(f) => {
                    f.stack.tabs.push(panel);
                    f.stack.active = f.stack.tabs.len() - 1;
                }
                None => return,
            },
            Drop::Split(side, i) => {
                let stacks = model.side_mut(side);
                stacks.insert(i.min(stacks.len()), alone);
            }
            Drop::Float(rect) => model.floats.push(Float { stack: alone, rect }),
        }
        *self = model;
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
        let held = |s: &Stack| s.tabs.contains(&panel);
        if self.find(panel).is_some() || self.floats.iter().any(|f| held(&f.stack)) {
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
/// active tab, and opens its dock. The Toolbox goes beside Layers, and Snap
/// beside the Tool panel.
pub fn open(state: &mut AppState, panel: PanelId) {
    let near = match panel {
        PanelId::Toolbox => PanelId::Layers,
        _ => PanelId::Tool,
    };
    let docks = &mut state.desk.docks;
    docks.model.insert(panel, near);
    docks.model.activate(panel);
    match docks.model.find(panel) {
        Some((Side::Left, _)) => docks.left_open = true,
        Some((Side::Right, _)) => docks.right_open = true,
        _ => {}
    }
}

/// The state of the docks.
pub struct DocksState {
    pub left_open: bool,
    pub right_open: bool,
    pub model: DockModel,
    /// The Atlas workspace was open in the last frame.
    atlas: Option<bool>,
}

impl Default for DocksState {
    fn default() -> DocksState {
        DocksState {
            left_open: true,
            right_open: true,
            model: DockModel::default(),
            atlas: None,
        }
    }
}

impl DocksState {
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
    /// panel.
    pub fn shown_model(&self, dragged: Option<PanelId>) -> DockModel {
        match dragged {
            Some(panel) => self.model.without(panel),
            None => self.model.clone(),
        }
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

/// The places of the stacks of a dock in its rectangle. A folded stack is
/// as long as its tab strip, and the other stacks share the rest. During a
/// drag, `split` keeps a room for a new stack at [`split_at`].
pub fn stack_rects(side: Side, rect: Rect, folded: &[bool], split: bool) -> Vec<Rect> {
    let mut folded = folded.to_vec();
    if split {
        folded.insert(split_at(&folded), false);
    }
    let n = folded.len();
    if n == 0 {
        return Vec::new();
    }
    let gap = GROUP_INSET / 2.0;
    let axis = match side {
        Side::Bottom => rect.x_range(),
        _ => rect.y_range(),
    };
    let shut = folded.iter().filter(|f| **f).count();
    let open = n - shut;
    let free = axis.span() - 2.0 * gap * (n - 1) as f32 - TAB_STRIP * shut as f32;
    let open_len = if open > 0 { free / open as f32 } else { 0.0 };
    let mut at = axis.min;
    folded
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let len = if f { TAB_STRIP } else { open_len };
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

/// The place of the room for a new stack among the stacks of a dock: after
/// the last stack that does not fold, so the folded stacks stay at the end.
pub fn split_at(folded: &[bool]) -> usize {
    folded.iter().rposition(|f| !f).map_or(0, |i| i + 1)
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
    /// The room for a new stack at the end of each open dock.
    pub splits: Vec<(Side, usize, Rect)>,
}

/// Draws the docks, their stacks, and the floating stacks.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let dragged = state.desk.docking.panel();
    let model = state.desk.docks.shown_model(dragged);
    let show = show(state);
    let mut placed = Placed::default();
    let sides = [
        (Side::Left, rects.left_dock, "desk_left_dock"),
        (Side::Right, rects.right_dock, "desk_right_dock"),
        (Side::Bottom, rects.bottom_dock, "desk_bottom_dock"),
    ];
    for (side, rect, id) in sides {
        let Some(rect) = rect else { continue };
        let stacks = model.shown(side, &show);
        // A dock that the drag empties keeps its room until the drop.
        if stacks.is_empty() {
            continue;
        }
        part(ctx, id, rect, |ui| {
            // A bottom dock that holds only the table is the table dock.
            let table_only = side == Side::Bottom
                && stacks.len() == 1
                && model.bottom[stacks[0]].shown(&show) == [PanelId::Table];
            if table_only && dragged.is_none() {
                table_dock::draw(ui, state, rect);
                return;
            }
            surface(ui, state, rect);
            let folded: Vec<bool> = stacks
                .iter()
                .map(|&i| folds(state, &model.side(side)[i], &show))
                .collect();
            let split = dragged.map(|_| split_at(&folded));
            let room = stack_rects(side, rect, &folded, split.is_some());
            for (k, r) in room.iter().enumerate() {
                let k = match split {
                    Some(at) if k == at => {
                        let i = stacks.get(at).map_or(model.side(side).len(), |&i| i);
                        placed.splits.push((side, i, *r));
                        continue;
                    }
                    Some(at) if k > at => k - 1,
                    _ => k,
                };
                let i = stacks[k];
                let after = draw_stack(ui, state, &model.side(side)[i], *r, &show);
                placed.stacks.push((side, i, *r, after));
            }
        });
    }
    for (i, float) in model.floats.iter().enumerate() {
        let rect = float.rect;
        let mut after = rect.min;
        let id = egui::Id::new(("desk_float", i));
        egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    paint_surface(ui.painter(), rect);
                    ui.allocate_rect(rect, Sense::click_and_drag());
                    after = draw_stack(ui, state, &float.stack, rect, &show);
                });
            });
        placed.floats.push((i, rect, after));
    }
    state.desk.docking.placed = placed;
}

/// True if `stack` folds to its tab strip: its active panel folds.
fn folds(state: &AppState, stack: &Stack, show: &Show) -> bool {
    stack.active(show).is_some_and(|p| panels::folds(state, p))
}

/// Draws a stack: its tab strip and the body of its active panel. Returns
/// the place after the last tab.
fn draw_stack(
    ui: &mut egui::Ui,
    state: &mut AppState,
    stack: &Stack,
    rect: Rect,
    show: &Show,
) -> Pos2 {
    let tabs = stack.shown(show);
    let active = stack.active(show);
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP));
    // The Frame panel alone in its stack has its sections as the tabs.
    let sections = tabs == [PanelId::Frame] && state.atlas.frame().is_some();
    state.desk.atlas.sections_in_strip = sections;
    if sections {
        let after = super::atlas::section_tabs(ui, state, strip);
        draw_body(ui, state, active, rect, strip);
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
        paint_tab(ui.painter(), *r, name, Some(*panel) == active);
        if response.clicked() {
            state.desk.docks.model.activate(*panel);
        }
        if response.drag_started() {
            state.desk.docking.start(*panel);
        }
    }
    draw_body(ui, state, active, rect, strip);
    after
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
    ui.allocate_rect(rect, Sense::click_and_drag());
}

/// Paints a dock or a floating stack: its shadow, its glass, and its rim.
pub fn paint_surface(painter: &egui::Painter, rect: Rect) {
    super::glass::paint(painter, rect, SURFACE_RADIUS);
}

/// Paints a target of a drag: a dashed outline, or the accent when the
/// pointer is over it.
pub fn paint_target(painter: &egui::Painter, rect: Rect, radius: f32, lit: bool) {
    if lit {
        painter.rect(
            rect,
            radius,
            theme::accent().gamma_multiply(0.15),
            Stroke::new(1.5, theme::accent()),
            StrokeKind::Inside,
        );
    } else {
        dashed(
            painter,
            rect.shrink(0.75),
            radius,
            Stroke::new(1.5, theme::mute()),
        );
    }
}

/// The radius of a target inside a dock.
pub const TARGET_RADIUS: f32 = GROUP_RADIUS;

/// Paints a dashed rounded rectangle.
pub fn dashed(painter: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut points = Vec::new();
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    for (c, start) in corners {
        for k in 0..=8 {
            let a = (start + 90.0 * k as f32 / 8.0).to_radians();
            points.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    points.push(points[0]);
    painter.extend(egui::Shape::dashed_line(&points, stroke, 5.0, 4.0));
}

/// Paints an icon in the middle of `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: egui::Color32) {
    let r = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    icons::paint(painter, r, icon, 18.0, color);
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
    fn stack_rects_split_the_dock() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 400.0));
        let r = stack_rects(Side::Right, rect, &[false, false], true);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].top(), 0.0);
        assert_eq!(r[2].bottom(), 400.0);
        assert!(r[0].bottom() < r[1].top());
    }

    #[test]
    fn a_folded_stack_is_its_tab_strip() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 400.0));
        let r = stack_rects(Side::Right, rect, &[false, true], false);
        assert_eq!(r[1].height(), TAB_STRIP);
        assert_eq!(r[1].bottom(), 400.0);
        assert!(r[0].height() > 300.0);
        assert!(r[0].bottom() < r[1].top());
    }
}
