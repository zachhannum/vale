//! The rail at an edge of the canvas: the tool cells, the control cells of
//! the active tool, the pinned sliders, undo, and redo.

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use vale_terrain::Mode;

use super::Platform;
use super::geometry::{MARGIN, RAIL, Rects, SURFACE_RADIUS};
use crate::globe::Tool;
use crate::ui::atlas::AtlasTool;
use crate::ui::pad::icons::Icon;
use crate::ui::pad::widgets::{self, CellStyle, Controls};
use crate::ui::pad::{self, Slide, VECTOR_TOOLS};
use crate::ui::{AppState, Workspace, select};
use vale_shell::pad::metrics::DESK_TOUCH;
use vale_shell::pad::theme;
use vale_store::GeometryKind;

/// The cell that chooses the brush and opens the mode list.
pub const BRUSH: &str = "Brush";
pub const UNDO: &str = "Undo";
pub const REDO: &str = "Redo";
/// The cell of the Atlas workspace that fits the map to the selected frame.
pub const FIT_MAP: &str = pad::atlas::FIT_MAP_TO_FRAME;

/// The space between the edge of the rail and its cells.
const INSET: f32 = (RAIL - DESK_TOUCH) / 2.0;
/// The length of the track of a pinned slider that stands up.
const TRACK: f32 = 96.0;
/// The pitch of a flat pinned slider: it is two pitches and a cell long.
const FLAT_PITCH: f32 = 48.0;
/// The space of a divider across the rail.
const DIVIDER: f32 = 9.0;

/// The edge of the canvas that holds the rail.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Edge {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];

    /// At the top and the bottom, the rail is a row.
    pub fn horizontal(self) -> bool {
        matches!(self, Edge::Top | Edge::Bottom)
    }

    /// The edge of `free` that is nearest to `p`.
    pub fn nearest(free: Rect, p: Pos2) -> Edge {
        let distances = [
            (p.x - free.left()).abs(),
            (free.right() - p.x).abs(),
            (p.y - free.top()).abs(),
            (free.bottom() - p.y).abs(),
        ];
        let i = (0..4)
            .min_by(|&a, &b| distances[a].total_cmp(&distances[b]))
            .unwrap_or(0);
        Edge::ALL[i]
    }
}

/// The state of the rail.
#[derive(Default)]
pub struct RailState {
    pub edge: Edge,
    /// The place of the rail in the last frame.
    pub rect: Option<Rect>,
    /// The place of the brush cell in the last frame.
    pub brush_cell: Option<Rect>,
}

/// The key of a World tool.
pub fn tool_key(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::Line => Some("L"),
        Tool::Point => Some("P"),
        Tool::Select => Some("V"),
        Tool::Vertex => Some("A"),
        Tool::Pan => Some("H"),
        Tool::Measure => Some("M"),
        _ => None,
    }
}

/// The key of a brush mode.
pub fn mode_key(mode: Mode) -> Option<&'static str> {
    match mode {
        Mode::Raise => Some("R"),
        Mode::Lower => Some("F"),
        Mode::Smooth => Some("S"),
        Mode::Flatten => Some("E"),
        _ => None,
    }
}

/// The key of an Atlas tool.
pub fn atlas_key(tool: AtlasTool) -> Option<&'static str> {
    match tool {
        AtlasTool::Frame => Some("F"),
        AtlasTool::Select => Some("V"),
        AtlasTool::Vertex => Some("A"),
        AtlasTool::Pan => Some("H"),
        AtlasTool::Measure => Some("M"),
        _ => None,
    }
}

/// The text of the tooltip of the rail cell `name`: its name and its key.
/// The brush cell shows the current mode.
pub fn tooltip(state: &AppState, name: &str) -> String {
    let mac = state.desk.platform == Platform::Mac;
    let (name, key): (&str, Option<String>) = match name {
        BRUSH => {
            let mode = state.globe.brush.mode;
            (pad::mode_face(mode).0, mode_key(mode).map(str::to_owned))
        }
        UNDO => (UNDO, Some(if mac { "⌘Z" } else { "Ctrl+Z" }.to_owned())),
        REDO => (
            REDO,
            Some(if mac { "⇧⌘Z" } else { "Ctrl+Shift+Z" }.to_owned()),
        ),
        _ => (name, cell_key(state, name).map(str::to_owned)),
    };
    match key {
        Some(key) => format!("{name} ({key})"),
        None => name.to_owned(),
    }
}

/// The key of a tool cell, from its name.
fn cell_key(state: &AppState, name: &str) -> Option<&'static str> {
    let tool = match (state.workspace, name) {
        (_, pad::PAN) => Tool::Pan,
        (_, select::TOOL) => Tool::Select,
        (_, pad::MEASURE) => Tool::Measure,
        (_, pad::VERTEX) => Tool::Vertex,
        (Workspace::Atlas, pad::atlas::FRAME_TOOL) => return atlas_key(AtlasTool::Frame),
        (Workspace::Globe, _) => VECTOR_TOOLS.iter().find(|t| t.name == name)?.tool,
        _ => return None,
    };
    tool_key(tool)
}

/// The room of the rail at `edge`: a band as thick as the rail along that
/// edge of the free part of the canvas.
pub fn room(edge: Edge, rects: &Rects) -> Rect {
    let free = rects.free;
    let bottom = rects.view_control.bottom();
    match edge {
        Edge::Left => rects.rail,
        Edge::Right => Rect::from_min_max(
            pos2(free.right() - RAIL, free.top()),
            pos2(free.right(), free.bottom() - MARGIN),
        ),
        Edge::Top => Rect::from_min_size(free.min, vec2(free.width(), RAIL)),
        Edge::Bottom => {
            Rect::from_min_max(pos2(free.left(), bottom - RAIL), pos2(free.right(), bottom))
        }
    }
}

/// Draws the rail in `room`, from its start. The rail is as long as its
/// cells. A drag of the rail moves it to the edge nearest to the pointer.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, room: Rect) -> Rect {
    let horizontal = state.desk.rail.edge.horizontal();
    // The drag sits below the cells, so a click goes to a cell and a drag
    // from a cell moves the rail.
    let grip = state.desk.rail.rect.unwrap_or(room);
    let drag = ui.interact(grip, egui::Id::new("desk-rail-drag"), egui::Sense::drag());
    let background = ui.painter().add(egui::Shape::Noop);
    let layout = if horizontal {
        egui::Layout::left_to_right(egui::Align::Center)
    } else {
        egui::Layout::top_down(egui::Align::Center)
    };
    let inner = room.shrink(INSET);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    child.spacing_mut().item_spacing = Vec2::splat(2.0);
    let mut controls = Controls::new();
    widgets::with_cell_style(&mut child, CellStyle::Icon, |ui| {
        contents(ui, state, &mut controls, horizontal)
    });
    let rect = child.min_rect().expand(INSET);
    let shape = egui::Shape::rect_filled(rect, SURFACE_RADIUS, theme::glass_tone());
    ui.painter().set(background, shape);
    for control in &controls {
        let id = egui::Id::new(("desk-rail-tip", &control.name));
        let tip = tooltip(state, &control.name);
        ui.interact(control.rect, id, egui::Sense::hover())
            .on_hover_text(tip);
    }
    if drag.drag_stopped() {
        let free = state.desk.rects.map(|r| r.free);
        if let (Some(free), Some(p)) = (free, drag.interact_pointer_pos()) {
            set_edge(state, Edge::nearest(free, p));
        }
    }
    state.desk.rail.rect = Some(rect);
    rect
}

/// Moves the rail to `edge`.
pub fn set_edge(state: &mut AppState, edge: Edge) {
    let rail = &mut state.desk.rail;
    if rail.edge != edge {
        rail.edge = edge;
        rail.rect = None;
        rail.brush_cell = None;
    }
}

/// The cells of the rail, from its start.
fn contents(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, horizontal: bool) {
    match state.workspace {
        Workspace::Globe => {
            world_tools(ui, state, controls, horizontal);
            divider(ui, horizontal);
            world_controls(ui, state, controls, horizontal);
        }
        Workspace::Atlas => {
            pad::atlas::tool_cells(ui, state, controls);
            divider(ui, horizontal);
            atlas_controls(ui, state, controls);
        }
    }
    divider(ui, horizontal);
    let can_undo = state.can_undo();
    if widgets::tool_cell(ui, controls, UNDO, UNDO, Icon::Undo, false, can_undo).clicked() {
        state.undo();
    }
    let can_redo = state.can_redo();
    if widgets::tool_cell(ui, controls, REDO, REDO, Icon::Redo, false, can_redo).clicked() {
        state.redo();
    }
}

/// The kind of the selected vector layer, if the globe can edit it.
fn vector_kind(globe: &crate::globe::Globe) -> Option<GeometryKind> {
    if globe.lineable {
        Some(GeometryKind::Line)
    } else if globe.fillable {
        Some(GeometryKind::Polygon)
    } else if globe.pointable {
        Some(GeometryKind::Point)
    } else {
        None
    }
}

/// The tool cells of the World workspace: Pan, the brush, the tools that
/// draw, the tools that edit, and Measure.
fn world_tools(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, horizontal: bool) {
    let globe = &mut state.globe;
    let pan = !globe.brushing() && !globe.editing() && !globe.measuring() && !globe.selecting();
    if widgets::tool_cell(ui, controls, pad::PAN, pad::PAN, Icon::Hand, pan, true).clicked() {
        globe.tool = Tool::Pan;
    }
    divider(ui, horizontal);
    brush_cell(ui, state, controls);
    divider(ui, horizontal);
    for tool in VECTOR_TOOLS.iter().filter(|t| t.draws) {
        vector_cell(ui, state, controls, tool);
    }
    divider(ui, horizontal);
    let selecting = state.globe.selecting();
    let name = select::TOOL;
    if widgets::tool_cell(ui, controls, name, name, Icon::Select, selecting, true).clicked() {
        state.globe.tool = Tool::Select;
    }
    for tool in VECTOR_TOOLS.iter().filter(|t| !t.draws) {
        vector_cell(ui, state, controls, tool);
    }
    divider(ui, horizontal);
    let measuring = state.globe.measuring();
    let name = pad::MEASURE;
    if widgets::tool_cell(ui, controls, name, name, Icon::Measure, measuring, true).clicked() {
        state.globe.tool = Tool::Measure;
    }
}

/// The cell of a vector tool. It acts in a layer of the kinds of the tool.
fn vector_cell(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    tool: &pad::VectorTool,
) {
    let globe = &mut state.globe;
    let enabled = vector_kind(globe).is_some_and(|k| tool.kinds.contains(&k));
    let active = globe.tool == tool.tool && enabled;
    let (name, icon) = (tool.name, tool.icon);
    if widgets::tool_cell(ui, controls, name, name, icon, active, enabled).clicked() {
        globe.tool = tool.tool;
    }
}

/// The brush cell: the profile of the current mode. A click chooses the
/// brush and opens or closes the mode list.
fn brush_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let globe = &mut state.globe;
    let (label, icon) = pad::mode_face(globe.brush.mode);
    let active = globe.brushing();
    let enabled = globe.paintable;
    let resp = widgets::tool_cell(ui, controls, BRUSH, label, icon, active, enabled);
    state.desk.rail.brush_cell = Some(resp.rect);
    if resp.clicked() {
        globe.tool = Tool::Brush;
        let modes = &mut state.desk.modes;
        modes.open = !modes.open;
    }
}

/// The control cells and the pinned sliders of the active World tool.
fn world_controls(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    horizontal: bool,
) {
    if state.globe.vertexing() {
        pad::vertex_cells(ui, state, controls);
    } else if state.globe.selecting() {
        pad::select_cells(ui, state, controls);
    } else if state.globe.measuring() {
        pad::measure_cells(ui, state, controls);
    } else if pad::has_strip(&state.globe) {
        let slide = if horizontal {
            Slide::Row {
                pitch: FLAT_PITCH,
                spans: [3, 3],
            }
        } else {
            Slide::Column(TRACK)
        };
        pad::strip_controls(ui, state, controls, slide);
    }
    pad::deselect_cell(ui, state, controls);
}

/// The control cells of the active Atlas tool, and Fit map.
fn atlas_controls(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    if state.atlas.tool == AtlasTool::Measure {
        pad::measure_cells(ui, state, controls);
    } else {
        pad::atlas::frame_cells(ui, state, controls);
    }
    let frame = state.atlas.frame();
    let fit = widgets::tool_cell(
        ui,
        controls,
        FIT_MAP,
        FIT_MAP,
        Icon::Center,
        false,
        frame.is_some(),
    );
    if let (true, Some(id)) = (fit.clicked(), frame) {
        crate::ui::atlas::fit_map(state, id);
    }
}

/// A line across the rail between two groups of cells.
fn divider(ui: &mut egui::Ui, horizontal: bool) {
    let size = if horizontal {
        vec2(DIVIDER, ui.available_height())
    } else {
        vec2(ui.available_width(), DIVIDER)
    };
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let line = if horizontal {
        Rect::from_center_size(rect.center(), vec2(1.0, DESK_TOUCH - 10.0))
    } else {
        Rect::from_center_size(rect.center(), vec2(DESK_TOUCH - 10.0, 1.0))
    };
    ui.painter().rect_filled(line, 0.0, theme::divider());
}
