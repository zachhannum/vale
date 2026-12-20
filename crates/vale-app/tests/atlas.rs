//! The Atlas workspace in the iPad layout: pages, map frames, and their
//! panels. Each part of the workspace has its own file in `tests/atlas`.

mod screenshot;
mod striped;

use std::time::Instant;

use eframe::egui::{self, Modifiers, Pos2, Rect, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kurbo::Point;
use vale_app::atlas::{Handle, anchor, fit_box, frame_transform, shape_bbox};
use vale_app::atlas_export::{ExportOptions, PdfExport};
use vale_app::document::{Document, Target};
use vale_app::furniture::rect_of;
use vale_app::projects::Locations;
use vale_app::session::{Session, new_project_path};
use vale_app::ui::atlas::measure::measure_lines;
use vale_app::ui::atlas::{self as atlas, BarPage, BarPick, ItemKind, ItemPage, TextPart};
use vale_app::ui::atlas::{AtlasSelection, AtlasTool, FrameTab};
use vale_app::ui::export_form::{self, ExportForm, PagesMode, page_name};
use vale_app::ui::map_texture::MapRenderer;
use vale_app::ui::pad::atlas::{
    ADD_HOLE, ADD_PAGE, AUTO_INTERVAL, BORDER, BORDER_DISTANCE, BORDER_STROKE, BORDER_STYLES,
    BORDER_WIDTH, CENTER_ON_FRAME, COPY_GLOBE_STYLE, DELETE_PAGE, DELETE_PROJECTION,
    FIRST_PARALLEL, FRAME_TABS, FRAME_TOOL, GRATICULE_COLOR, GRATICULE_WIDTH, HEIGHT, INTERVAL,
    LABEL_FORMATS, MAP_NAME, NEATLINE, NEATLINE_COLOR, NEATLINE_WIDTH, NEXT_PAGE, OBLIQUE,
    PAPER_COLOR, POLYGON, PREVIOUS_PAGE, PROJECTION, REFERENCE_GRID, SAVE_PROJECTION, SCALE,
    SECOND_COLOR, SIZE, STROKE_COLOR, STROKE_WIDTH as BORDER_STROKE_WIDTH, VERTEX, WIDTH,
    custom_row, page_title, readout_text,
};
use vale_app::ui::pad::atlas::{
    BORDER_GAP, DISTANCE_BY_SIDE, FURNITURE, GRID_COLUMN_NAMES, PROPERTIES, SIDE_DISTANCES,
};
use vale_app::ui::pad::atlas::{
    CENTER_LONGITUDE, EXIT_FRAME, GRID, GRID_COLOR, GRID_SPACING, LAYOUT_GRID, SECOND_PARALLEL,
    SNAP_TO_LAYOUT, TISSOT_CIRCLES,
};
use vale_app::ui::pad::atlas::{CENTER_MAP, FIT_FRAME_TO_MAP, FIT_MAP_TO_FRAME};
use vale_app::ui::pad::atlas::{
    CUSTOM_PROJECTION_NAME, DELETE_MAP_STYLES, EDITED, MAP_STYLE, MAP_STYLE_NAME, NO_MAP_STYLE,
    NO_MAP_STYLE_ROW, RESET_TO_MAP_STYLE, SAVE_AS_MAP_STYLE, UPDATE_MAP_STYLE, map_style_row,
};
use vale_app::ui::pad::atlas::{PIXEL_PREVIEW, RESOLUTION};
use vale_app::ui::pad::atlas::{WORLD_OUTLINE, WORLD_OUTLINE_COLOR, WORLD_OUTLINE_WIDTH};
use vale_app::ui::pad::dock_ui::tab_name;
use vale_app::ui::pad::edge_labels::{
    EDGE_LABELS, HALO as EDGE_HALO, HALO_WIDTH as EDGE_HALO_WIDTH, OFFSET as EDGE_OFFSET,
    ORIENTATIONS, PLACES, SETS, SHOW_LABELS, SIDES, SIZE as EDGE_SIZE, STYLE as EDGE_STYLE,
};
use vale_app::ui::pad::furniture::{
    self as item, ALIGNMENTS, COLOR as ITEM_COLOR, ENTRIES, ENTRY_NAME, ITEM_TEXT,
    MAP_FRAME as ITEM_MAP_FRAME, RESET_ENTRIES, STYLE as ITEM_STYLE, entry_names,
};
use vale_app::ui::pad::labels::{
    ABBREVIATION, ABBREVIATIONS, ADD_ABBREVIATION, BREAK_AT_SPACES, DELETE_ABBREVIATION, FALLBACKS,
    LEADER_DISTANCE, LINE_FALLBACKS, MAX_LINE_CHARS, MAX_LINES, MIN_LINE_CHARS, MIN_SIZE,
    MIN_WIDTH, OTHER_SEPARATORS, SEPARATORS_HINT, SHORT_FORM, SIZE_STEP, TRUNCATION_MARKER,
    WIDTH_STEP, WORD,
};
use vale_app::ui::pad::labels::{
    ADD_CLASS, BUFFER, CASE, COLOR, CURVE_LIMIT, DELETE_CLASS, DUPLICATE_DISTANCE,
    FOLLOW_PARALLELS, HALO, HALO_COLOR, HALO_WIDTH, LABEL_SIZE, LAYER, MOVE_DOWN, MOVE_UP, OFFSET,
    PLACEMENT, POSITIONS, REMOVE_DUPLICATES, REPEAT, REPEAT_INTERVAL, SEGMENTS, SMOOTHING, SPREAD,
    STYLE, TEXT, UPSIDE_DOWN,
};
use vale_app::ui::pad::labels::{
    AMBIGUOUS, ANGLE_FIELD, CENTER_SHIFT, MAX_OFFSET, NO_ANGLE_FIELD, OUTLINE_OFFSET,
};
use vale_app::ui::pad::labels::{
    ANCHOR_DISTANCE, ANCHOR_PERCENT, ANCHOR_TOLERANCE, BY_DIRECTION, FOLLOW_DIRECTION,
    LINE_POSITION, MERGE_LINES, MIN_LENGTH, ORIENTATION, SPREAD_FILL,
};
use vale_app::ui::pad::labels::{
    ANCHOR_GAP, AVOID_POLYGONS, DASH, DASH_GAP, DASHED, END_SIZE, LABEL_GAP, LARGEST_PART,
    LEADER_LINE, LINE_WIDTH, MATCH_HALO, MATCH_TEXT, MIN_AREA, OVER_HOLES, OVERRUN,
    REPEAT_DISTANCE, REPEAT_LABEL, SHOW_LINE, ZONES, zone_name,
};
use vale_app::ui::pad::labels::{
    BACKGROUND, FILL_WEIGHT, HARD_BUFFER, LINE_WEIGHT, NEVER_REMOVE, NO_VECTOR_LAYERS,
    OUTLINE_WEIGHT, SYMBOL_WEIGHT, WEIGHTS, weight_name,
};
use vale_app::ui::pad::rules::STROKE_WIDTH;
use vale_app::ui::pad::widgets::{PANEL_ROW, eye_name};
use vale_app::ui::pad::{
    CLEAR_PATH, DELETE_VERTEX, DESELECT, GRATICULE, MAP_SNAP, MEASURE, PAN, Panel, SNAP,
    SNAP_DISTANCE, SNAP_HINT, SNAPPING, readout_line,
};
use vale_app::ui::select::{DELETE as DELETE_SELECTION, TOOL as SELECT_TOOL};
use vale_app::ui::{Action, AppState, ExportFormat, Layout, Screen, Workspace, draw};
use vale_labeler::{Placement, PolygonMode};
use vale_render::Item;
use vale_sphere::measure::{path_length, ring_area};
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{
    CoordFormat, EdgeOrientation, Feature, FrameId, FrameRecord, FrameShape, Furniture,
    FurnitureRecord, Geometry, GeometryKind, LayerId, MapId, PageUnits, Project, ProjectFile,
    TextAlign, World,
};

use vale_app::globe::select::FeatureRef;

#[path = "atlas"]
mod parts {
    mod clipboard;
    mod collections;
    mod export;
    mod frame_break;
    mod frames;
    mod furniture;
    mod labels;
    mod lines;
    mod map_styles;
    mod measure;
    mod navigation;
    mod pages;
    mod panels;
    mod projection;
    mod regions;
    mod rules;
    mod select;
    mod snap;
    mod stops;
    mod tiles;
    mod vertex;
}

type Pad = Harness<'static, AppState>;

/// The boards of the mockup: landscape, portrait, half split view, and
/// narrow split view.
const BOARDS: [(f32, f32); 4] = [
    (1194.0, 834.0),
    (834.0, 1194.0),
    (597.0, 834.0),
    (375.0, 834.0),
];

/// The bands that the system uses at the top and at the bottom.
const BANDS: (f32, f32) = (24.0, 20.0);

/// The ways to touch the screen: a finger, a pen, and the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Finger,
    Pen,
    Mouse,
}

const INPUTS: [Input; 3] = [Input::Finger, Input::Pen, Input::Mouse];

/// The state of the Atlas workspace, with the Frame tool.
fn state() -> AppState {
    let mut state = default_state();
    state.atlas.tool = AtlasTool::Frame;
    state
}

/// The state of the Atlas workspace, with the Frame tool and the labels of
/// the frames.
fn labeled_state() -> AppState {
    let mut state = state();
    state.doc.frame.labels = true;
    state
}

/// The state of the Atlas workspace, with the default tool. The frames have
/// no labels, because the labels make each compose of a frame slow.
fn default_state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.workspace = Workspace::Atlas;
    state.doc.frame.labels = false;
    state
}

fn pad_with(state: AppState, (width, height): (f32, f32)) -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(width, height))
        .with_pixels_per_point(1.0)
        .with_step_dt(0.05)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h
}

fn pad() -> Pad {
    pad_with(state(), BOARDS[0])
}

fn control(h: &Pad, name: &str) -> Option<Rect> {
    let controls = &h.state().pad.controls;
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

/// The center of the row `name`, `dy` points lower.
fn below(h: &Pad, name: &str, dy: f32) -> Pos2 {
    control(h, name)
        .unwrap_or_else(|| panic!("no row `{name}`"))
        .center()
        + vec2(0.0, dy)
}

/// One touch. The touch with id 1 is also the pointer. A touch with a force
/// is a pen.
fn touch(h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2, force: Option<f32>) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force,
    });
    if id != 1 {
        return;
    }
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

fn button(h: &mut Pad, pos: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// A tap at a place.
fn tap_with(h: &mut Pad, pos: Pos2, input: Input) {
    match input {
        Input::Mouse => {
            h.event(egui::Event::PointerMoved(pos));
            h.step();
            button(h, pos, true);
            h.step();
            button(h, pos, false);
        }
        _ => {
            let force = matches!(input, Input::Pen).then_some(0.5);
            touch(h, 1, egui::TouchPhase::Start, pos, force);
            h.step();
            touch(h, 1, egui::TouchPhase::End, pos, force);
        }
    }
    h.run_steps(3);
}

/// Two quick taps at a place. The second tap starts in the frame of the
/// end of the first tap.
fn double_tap(h: &mut Pad, pos: Pos2, input: Input) {
    let force = matches!(input, Input::Pen).then_some(0.5);
    let press = |h: &mut Pad, pressed: bool| match input {
        Input::Mouse => button(h, pos, pressed),
        _ => {
            let phase = if pressed {
                egui::TouchPhase::Start
            } else {
                egui::TouchPhase::End
            };
            touch(h, 1, phase, pos, force);
        }
    };
    if matches!(input, Input::Mouse) {
        h.event(egui::Event::PointerMoved(pos));
        h.step();
    }
    press(h, true);
    h.step();
    press(h, false);
    press(h, true);
    h.step();
    press(h, false);
    h.run_steps(3);
}

/// Pulls an open sheet of a compact screen up to its full height, so more
/// of its panel shows.
fn raise_sheet(h: &mut Pad) {
    let rects = h.state().pad.rects.unwrap();
    if rects.top_overlay() && rects.sheet.is_some() {
        h.state_mut().pad.sheet.offset = -rects.sheet_rise;
        h.run_steps(2);
    }
}

/// Opens or closes a panel with its tile in the Panels menu.
fn open_panel(h: &mut Pad, name: &str) {
    tap(h, vale_app::ui::pad::PANELS);
    tap(h, name);
}

/// A tap of a finger on the middle of a control. If the control is below
/// an open sheet, the sheet goes up to its full height first, as a user
/// pulls it.
fn tap(h: &mut Pad, name: &str) {
    if control(h, name).is_none() {
        raise_sheet(h);
    }
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    tap_with(h, rect.center(), Input::Finger);
}

/// A tap of a finger on the middle of a control, with each half of the
/// touch in one frame. A `tap` lasts as long as a long press on a tab.
fn quick_tap(h: &mut Pad, name: &str) {
    if control(h, name).is_none() {
        raise_sheet(h);
    }
    let pos = control(h, name)
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    quick_tap_at(h, pos);
}

/// Shows the tab of a frame panel with a tap. If the panel is not a tab,
/// the frame panels first become the tabs of one pane, as a user can merge
/// them.
fn show_tab(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::panes::FRAME_PANELS;
    let i = FRAME_TABS.iter().position(|t| *t == name);
    let panel = FRAME_PANELS[i.unwrap_or_else(|| panic!("no frame tab `{name}`"))];
    // The Frame tab of the desktop is the Properties tab of the iPad.
    let name = if i == Some(0) { PROPERTIES } else { name };
    // The sheet of a compact screen shows the panels of the dock as tabs,
    // and a tile opens a panel that is not open.
    if h.state().pad.rects.is_some_and(|r| r.top_overlay()) {
        if h.state().pad.shows(panel) {
            return;
        }
        match h.state().pad.is_open(panel) {
            true => quick_tap(h, &tab_name(name)),
            false => open_panel(h, name),
        }
        return;
    }
    let dock = h.state().pad.dock();
    let tab = dock
        .find(panel)
        .is_some_and(|(p, _)| dock.panes[p].tabs.len() > 1);
    if !tab {
        merge_frame_tabs(h);
    }
    // A tap on the open tab folds its pane, so the tap is only on a tab
    // behind another.
    if h.state().pad.dock().shows(panel) {
        return;
    }
    quick_tap(h, &tab_name(name));
}

/// Opens the frame panels as the tabs of one pane.
fn merge_frame_tabs(h: &mut Pad) {
    use vale_app::ui::pad::panes::FRAME_PANELS;
    h.state_mut().pad.dock_mut().open_tabs(&FRAME_PANELS);
    h.run_steps(2);
}

/// A tap of a finger at `pos`, with each half of the touch in one frame.
fn quick_tap_at(h: &mut Pad, pos: Pos2) {
    for pressed in [true, false] {
        let phase = if pressed {
            egui::TouchPhase::Start
        } else {
            egui::TouchPhase::End
        };
        let events = &mut h.input_mut().events;
        events.push(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        });
        events.push(egui::Event::PointerMoved(pos));
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        if !pressed {
            events.push(egui::Event::PointerGone);
        }
        h.step();
    }
    h.run_steps(3);
}

/// The name of the value field of a slider or a stepper.
fn field(name: &str) -> String {
    format!("{name} value")
}

/// Types `text` in the value field of the slider or the stepper `name`
/// with its keypad, and closes the keypad.
#[allow(dead_code)]
fn type_value(h: &mut Pad, name: &str, text: &str) {
    let field = format!("{name} value");
    tap(h, &field);
    for c in text.chars() {
        tap(h, &format!("{field} {c}"));
    }
    tap(h, &format!("{field} Done"));
}

/// A tap on the plus button (`up`) or the minus button of the stepper
/// `name`. A `tap` lasts long enough for the button to repeat, and a click
/// of the mouse does not.
#[allow(dead_code)]
fn step(h: &mut Pad, name: &str, up: bool) {
    let button = if up { "Increase" } else { "Decrease" };
    let name = format!("{button} {name}");
    let rect = control(h, &name).unwrap_or_else(|| panic!("no control `{name}`"));
    tap_with(h, rect.center(), Input::Mouse);
}

/// A drag from one place to another in `steps` steps. The release is in a
/// later frame.
fn drag_steps(h: &mut Pad, from: Pos2, to: Pos2, input: Input, steps: usize) {
    let force = matches!(input, Input::Pen).then_some(0.5);
    match input {
        Input::Mouse => {
            h.event(egui::Event::PointerMoved(from));
            h.step();
            button(h, from, true);
        }
        _ => touch(h, 1, egui::TouchPhase::Start, from, force),
    }
    h.step();
    for i in 1..=steps {
        let at = from.lerp(to, i as f32 / steps as f32);
        match input {
            Input::Mouse => h.event(egui::Event::PointerMoved(at)),
            _ => touch(h, 1, egui::TouchPhase::Move, at, force),
        }
        h.step();
    }
}

fn release(h: &mut Pad, at: Pos2, input: Input) {
    let force = matches!(input, Input::Pen).then_some(0.5);
    match input {
        Input::Mouse => button(h, at, false),
        _ => touch(h, 1, egui::TouchPhase::End, at, force),
    }
    h.run_steps(3);
}

fn drag(h: &mut Pad, from: Pos2, to: Pos2, input: Input) {
    drag_steps(h, from, to, input, 6);
    release(h, to, input);
}

/// Scrolls the tool column of a short screen until it shows the control
/// `name`. A drag of a finger on the column scrolls it.
fn scroll_column_to(h: &mut Pad, name: &str) {
    for i in 0..10 {
        let rects = h.state().pad.rects.unwrap();
        let column = rects.tools;
        if rects.row || control(h, name).is_some_and(|r| column.contains_rect(r)) {
            return;
        }
        let d = if i < 5 { -120.0 } else { 120.0 };
        // The column holds its cells to the right of the band of the system.
        let from = pos2(column.right() - 28.0, column.center().y - d / 2.0);
        drag(h, from, from + vec2(0.0, d), Input::Finger);
    }
}

/// Two fingers about `center`: they start `from` points apart on a
/// horizontal line, and they end `to` points apart, turned clockwise by
/// `turn` degrees, with the middle moved by `shift`.
fn pinch(h: &mut Pad, center: Pos2, from: f32, to: f32, turn: f32, shift: Vec2) {
    let fingers = |t: f32| {
        let half = (from + (to - from) * t) / 2.0;
        let angle = (turn * t).to_radians();
        let d = vec2(angle.cos(), angle.sin()) * half;
        let middle = center + shift * t;
        (middle - d, middle + d)
    };
    let (a, b) = fingers(0.0);
    touch(h, 1, egui::TouchPhase::Start, a, None);
    h.step();
    touch(h, 2, egui::TouchPhase::Start, b, None);
    h.step();
    for i in 1..=8 {
        let (a, b) = fingers(i as f32 / 8.0);
        touch(h, 1, egui::TouchPhase::Move, a, None);
        touch(h, 2, egui::TouchPhase::Move, b, None);
        h.step();
    }
    let (a, b) = fingers(1.0);
    touch(h, 2, egui::TouchPhase::End, b, None);
    h.step();
    touch(h, 1, egui::TouchPhase::End, a, None);
    h.run_steps(8);
}

/// The projection of the map of the selected frame.
fn selected_projection(h: &Pad) -> ProjectionSpec {
    let doc = &h.state().doc;
    doc.projection(vale_app::ui::atlas::selected_map(h.state()))
}

fn open_page(h: &Pad) -> vale_store::PageRecord {
    vale_app::ui::atlas::open_page(h.state()).clone()
}

fn frame(h: &Pad, index: usize) -> FrameRecord {
    open_page(h).frames[index].clone()
}

/// A page point in millimeters on the screen.
fn screen(h: &Pad, p: Point) -> Pos2 {
    h.state().atlas.place.unwrap().to_screen(p)
}

/// The middle of a frame on the screen.
fn middle(h: &Pad, index: usize) -> Pos2 {
    screen(h, anchor(&frame(h, index).shape))
}

/// Adds a frame at the default place of a new frame.
fn add_frame(h: &mut Pad) {
    atlas::add_frame(h.state_mut());
    h.run_steps(3);
}

/// Holds a finger on a cell of the tools until its list opens, and lifts
/// it.
fn hold_cell(h: &mut Pad, name: &str) {
    let pos = control(h, name)
        .unwrap_or_else(|| panic!("no cell `{name}`"))
        .center();
    touch(h, 1, egui::TouchPhase::Start, pos, None);
    for _ in 0..40 {
        h.step();
        if h.state().pad.flyouts.open.is_some() {
            break;
        }
    }
    touch(h, 1, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

/// Chooses a row of the list of a cell of the tools. A hold on the cell
/// opens the list.
fn choose(h: &mut Pad, cell: &str, row: &str) {
    hold_cell(h, cell);
    assert!(h.state().pad.flyouts.rect.is_some(), "{cell}");
    tap(h, row);
}

/// A page with a main frame and an inset frame. The inset is selected.
fn inset_pad(size: (f32, f32)) -> Pad {
    inset_pad_with(state(), size)
}

fn inset_pad_with(state: AppState, size: (f32, f32)) -> Pad {
    let mut h = pad_with(state, size);
    add_frame(&mut h);
    add_frame(&mut h);
    h
}

/// Opens the page of a line feature of the selected frame with a tap on
/// its row in the Lines and grids section. The switch of the page has the
/// name of the row.
fn open_feature(h: &mut Pad, name: &str) {
    scroll_to(h, name);
    tap(h, name);
    assert!(h.state().atlas.feature.is_some(), "{name}");
}

/// An inset pad with the page of a line feature of the inset open.
fn feature_pad(size: (f32, f32), name: &str) -> Pad {
    let mut h = inset_pad(size);
    open_feature(&mut h, name);
    h
}

fn handle(h: &Pad, which: Handle) -> Pos2 {
    let handles = &h.state().atlas.handles;
    let found = handles.iter().find(|(handle, _)| *handle == which);
    found
        .unwrap_or_else(|| panic!("no handle {which:?}"))
        .1
        .center()
}

/// The place of a screen position in a frame, and the screen position of a
/// place in a frame.
fn place_at(h: &mut Pad, index: usize, pos: Pos2) -> [f64; 2] {
    let f = frame(h, index);
    let target = h.state().atlas.place.unwrap().target();
    let s = h.state_mut();
    let projection = s.pipeline.projection(&s.doc, f.map).unwrap();
    let vt = frame_transform(projection, &f, target);
    let q = Point::new(f64::from(pos.x), f64::from(pos.y));
    projection.inverse(vt.from_page(q)).unwrap()
}

fn pos_of(h: &mut Pad, index: usize, lonlat: [f64; 2]) -> Pos2 {
    let f = frame(h, index);
    let target = h.state().atlas.place.unwrap().target();
    let s = h.state_mut();
    let projection = s.pipeline.projection(&s.doc, f.map).unwrap();
    let vt = frame_transform(projection, &f, target);
    let p = vt.to_page(projection.forward(lonlat).unwrap());
    pos2(p.x as f32, p.y as f32)
}

/// Scrolls the panel of the selection until a control is inside the card,
/// with a drag up of a finger on the margin at the left of the rows. A
/// sheet goes up to its full height first, as a user pulls it.
fn scroll_to(h: &mut Pad, name: &str) {
    raise_sheet(h);
    for _ in 0..16 {
        let card = h.state().atlas.panel_rect.unwrap();
        let inside = |rect: Rect| visible(card).contains_rect(rect);
        if control(h, name).is_some_and(|r| inside(r) || in_popover(h, r)) {
            return;
        }
        // A short sheet scrolls by less than its height, so no row skips
        // past it.
        let d = (visible(card).height() / 2.0).min(200.0);
        let from = pos2(card.left() + 6.0, card.bottom() - 60.0);
        drag(h, from, from - vec2(0.0, d), Input::Finger);
    }
}

/// True if `rect` is inside the open popover, for example the picker of a
/// color beside the dock, which does not scroll with the panel.
fn in_popover(h: &Pad, rect: Rect) -> bool {
    use vale_app::ui::pad::popover;
    popover::rect(&h.ctx).is_some_and(|card| card.contains_rect(rect))
}

/// The part of a panel that shows its rows: below its header, and above
/// the bottom band of the screen.
fn visible(card: Rect) -> Rect {
    Rect::from_min_max(card.min + vec2(0.0, 40.0), card.max - vec2(0.0, BANDS.1))
}

/// Scrolls the panel up in small steps until a control is inside the
/// card.
fn nudge_up_to(h: &mut Pad, name: &str) {
    for _ in 0..12 {
        let card = h.state().atlas.panel_rect.unwrap();
        let inside = |rect: Rect| visible(card).contains_rect(rect);
        if control(h, name).is_some_and(|r| inside(r) || in_popover(h, r)) {
            return;
        }
        let from = pos2(card.left() + 6.0, card.bottom() - 120.0);
        drag(h, from, from + vec2(0.0, 60.0), Input::Finger);
    }
}

/// Scrolls the panel up until a control shows. A sheet goes up to its
/// full height first.
fn scroll_up_to(h: &mut Pad, name: &str) {
    raise_sheet(h);
    for _ in 0..8 {
        let card = h.state().atlas.panel_rect.unwrap();
        let inside = |rect: Rect| card.shrink2(vec2(0.0, 40.0)).contains_rect(rect);
        if control(h, name).is_some_and(|r| inside(r) || in_popover(h, r)) {
            return;
        }
        // Below the header, the back row, and the rows that do not scroll,
        // and in the upper half of a short sheet.
        let from = pos2(card.left() + 6.0, (card.top() + 280.0).min(card.center().y));
        let to = pos2(from.x, card.bottom() - 20.0);
        drag(h, from, to, Input::Finger);
    }
}

/// Makes sure that a finger can hit each control of the frame.
fn check_controls(h: &Pad, what: &str) {
    let screen = h.state().pad.rects.unwrap().screen;
    let controls = &h.state().pad.controls;
    assert!(controls.len() >= 4, "{what}: {} controls", controls.len());
    for (i, a) in controls.iter().enumerate() {
        let (name, rect) = (&a.name, a.rect);
        assert!(
            rect.width() >= 44.0 && rect.height() >= 44.0,
            "{what}: {name} is {rect:?}"
        );
        assert!(rect.top() >= BANDS.0, "{what}: {name} is in the top band");
        assert!(
            rect.bottom() <= screen.bottom() - BANDS.1,
            "{what}: {name} is in the bottom band"
        );
        assert!(
            rect.left() >= 0.0 && rect.right() <= screen.right(),
            "{what}: {name}"
        );
        for b in &controls[i + 1..] {
            assert_ne!(a.name, b.name, "{what}");
        }
    }
    // The handles are 44 points wide, up to the rounding of a float.
    for (handle, rect) in &h.state().atlas.handles {
        assert!(rect.width() > 43.99 && rect.height() > 43.99, "{handle:?}");
    }
}

/// The Atlas workspace with `count` pages, with page `open` open, and the
/// export form open.
fn export_pad(count: usize, open: usize) -> Pad {
    let mut s = default_state();
    while s.doc.project.atlas.pages.len() < count {
        atlas::add_page(&mut s);
    }
    s.atlas.page = s.doc.project.atlas.pages[open].id;
    s.atlas.selection = AtlasSelection::None;
    s.export_form = Some(ExportForm::new(&s));
    pad_with(s, BOARDS[0])
}

fn export_form(h: &Pad) -> &ExportForm {
    h.state()
        .export_form
        .as_ref()
        .expect("the export form is open")
}

fn ring_len(h: &Pad, ring: usize) -> usize {
    match &frame(h, 1).shape {
        FrameShape::Polygon(rings) => rings.get(ring).map_or(0, Vec::len),
        FrameShape::Rectangle(_) => 0,
    }
}

fn rings(h: &Pad) -> Vec<Vec<[f64; 2]>> {
    match frame(h, 1).shape {
        FrameShape::Polygon(rings) => rings,
        FrameShape::Rectangle(_) => panic!("not a polygon"),
    }
}

/// Runs the UI until no tile renders in two passes in a row.
fn settle(h: &mut Pad) {
    let mut still = 0;
    for _ in 0..100 {
        let renders = h.state().atlas.tile_renders();
        h.step();
        still = if h.state().atlas.tile_renders() == renders {
            still + 1
        } else {
            0
        };
        if still == 2 {
            return;
        }
    }
    panic!("the tiles do not settle");
}

/// The atlas with a main frame and an inset frame at 2 pixels in each
/// point, as on an iPad, and the page zoomed in about its margin.
fn zoomed_pad(zoom: f32) -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(2.0)
        .with_step_dt(0.05)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    add_frame(&mut h);
    add_frame(&mut h);
    let at = margin(&h);
    pinch(&mut h, at, 100.0, 100.0 * zoom, 0.0, Vec2::ZERO);
    settle(&mut h);
    h
}

/// The center, the scale, the rotation, and the shape of each frame of the
/// open page.
fn maps(h: &Pad) -> Vec<String> {
    let frames = open_page(h).frames;
    let map = |f: &FrameRecord| format!("{:?}", (f.center, f.scale, f.rotation, &f.shape));
    frames.iter().map(map).collect()
}

fn place(h: &Pad) -> vale_app::ui::atlas::PagePlace {
    h.state().atlas.place.unwrap()
}

/// A place on the paper in the margin of the page.
fn margin(h: &Pad) -> Pos2 {
    screen(h, Point::new(4.0, 50.0))
}

/// One test at a time makes a wgpu device.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Types a text in place of the text of a field.
fn type_text(h: &mut Pad, name: &str, text: &str) {
    tap(h, name);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(text.to_owned()));
    h.run_steps(2);
}

/// The ID of a layer by its name.
fn layer_id(h: &Pad, name: &str) -> LayerId {
    let layers = h.state().doc.project.layers();
    layers.iter().find(|l| l.name == name).unwrap().id
}

/// True if a map shows a layer.
fn shows(h: &Pad, map: MapId, layer: &str) -> bool {
    h.state().doc.shown(map, layer_id(h, layer))
}

/// A hold of a finger on a control for half a second, and then a drag of
/// two rows down.
fn hold_and_drag(h: &mut Pad, name: &str) {
    let from = control(h, name)
        .unwrap_or_else(|| panic!("no row {name}"))
        .center();
    touch(h, 1, egui::TouchPhase::Start, from, None);
    h.run_steps(10);
    let to = from + vec2(0.0, 2.0 * PANEL_ROW);
    for i in 1..=6 {
        let at = from.lerp(to, i as f32 / 6.0);
        touch(h, 1, egui::TouchPhase::Move, at, None);
        h.step();
    }
    release(h, to, Input::Finger);
}

/// The strokes of a frame of the open page with a color and a width.
fn strokes(h: &mut Pad, index: usize, rgba: [u8; 4], line: f64) -> usize {
    use vale_app::atlas::{FrameTarget, PT_PER_MM};
    use vale_app::pipeline::{Quality, fonts};
    let page = open_page(h);
    let f = page.frames[index].clone();
    let target = FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: PT_PER_MM,
    };
    let mut fonts = fonts().unwrap();
    let s = h.state_mut();
    let composed = s
        .pipeline
        .compose_frame(&s.doc, &page, &f, target, &mut fonts, Quality::Final)
        .unwrap();
    let [r, g, b, a] = rgba;
    let color = vale_render::Color::rgba(r, g, b, a);
    (composed.list.items.iter())
        .filter(
            |i| matches!(i, Item::Stroke { color: c, width, .. } if *c == color && *width == line),
        )
        .count()
}

/// A quick tap of `count` fingers side by side about `center`.
fn fingers_tap(h: &mut Pad, count: u64, center: Pos2) {
    let at = |id: u64| center + vec2(40.0 * id as f32, 0.0);
    for id in 1..=count {
        touch(h, id, egui::TouchPhase::Start, at(id), None);
    }
    h.step();
    for id in (1..=count).rev() {
        touch(h, id, egui::TouchPhase::End, at(id), None);
    }
    // A tap of two fingers waits until it cannot be the first tap of a
    // double tap.
    let end = h.ctx.input(|i| i.time) + vale_app::globe::nav::DOUBLE_TAP + 0.05;
    while h.ctx.input(|i| i.time) < end {
        h.step();
    }
}

/// The red values of a row of pixels near the bottom of a card, inside its
/// round corners.
fn card_row(image: &image::RgbaImage, card: Rect) -> Vec<i32> {
    let y = card.bottom() as u32 - 3;
    let (left, right) = (card.left() as u32 + 16, card.right() as u32 - 16);
    (left..right)
        .map(|x| i32::from(image.get_pixel(x, y).0[0]))
        .collect()
}

/// A swipe of a finger to the right on the row `name`.
fn swipe_right(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.left_center() + vec2(40.0, 0.0);
    drag(h, from, from + vec2(120.0, 0.0), Input::Finger);
}

/// The width of the stroke of the first rule of Rivers: in the style of the
/// layer, or in the style of a map.
fn rivers_width(h: &Pad, map: Option<MapId>) -> f64 {
    let rivers = layer_id(h, "Rivers");
    let doc = &h.state().doc;
    let style = match map {
        Some(map) => doc.map_style(map, rivers).unwrap(),
        None => doc.entry(rivers).unwrap().style.clone(),
    };
    style.style.rules[0].stroke().unwrap().width
}

fn rivers_rgb(h: &Pad) -> [u8; 4] {
    let rivers = layer_id(h, "Rivers");
    let style = &h.state().doc.entry(rivers).unwrap().style;
    let c = style.style.rules[0].stroke().unwrap().color;
    [c.r, c.g, c.b, c.a]
}

/// The style of a layer that a target holds itself, as JSON.
fn own_text(h: &Pad, target: Target, layer: LayerId) -> Option<String> {
    let atlas = &h.state().doc.project.atlas;
    let styles = match target {
        Target::Map(m) => &atlas.map(m)?.styles,
        Target::Style(s) => &atlas.map_style(s)?.styles,
    };
    styles.get(&layer).cloned()
}

/// The style of Rivers that a target holds itself, as JSON.
fn own_rivers(h: &Pad, target: Target) -> Option<String> {
    own_text(h, target, layer_id(h, "Rivers"))
}

/// Opens the page of the first rule of Rivers in the Layers tab of the
/// selected frame.
fn open_rivers_rule(h: &mut Pad) {
    show_tab(h, FRAME_TABS[2]);
    scroll_to(h, "Open Rivers");
    tap(h, "Open Rivers");
    scroll_to(h, "Default");
    quick_tap(h, "Default");
    scroll_to(h, &format!("{STROKE_WIDTH} value"));
}

/// A tap on the plus button of the width stepper.
fn widen(h: &mut Pad) {
    step(h, STROKE_WIDTH, true);
}

/// The strokes of the flat view with a color and a width.
fn flat_strokes(h: &mut Pad, rgba: [u8; 4], line: f64) -> usize {
    use vale_app::pipeline::{Quality, fonts};
    let mut fonts = fonts().unwrap();
    let s = h.state_mut();
    let composed = s
        .pipeline
        .compose(&s.doc, (1200.0, 800.0), &mut fonts, Quality::Final)
        .unwrap();
    let [r, g, b, a] = rgba;
    let color = vale_render::Color::rgba(r, g, b, a);
    (composed.list.items.iter())
        .filter(
            |i| matches!(i, Item::Stroke { color: c, width, .. } if *c == color && *width == line),
        )
        .count()
}

/// The raster symbolizer of the style of a raster layer, in the style of the
/// layer or in the style of a map.
fn raster_style(h: &Pad, map: Option<MapId>, layer: LayerId) -> vale_style::RasterSymbolizer {
    let doc = &h.state().doc;
    let style = match map {
        Some(map) => doc.map_style(map, layer).unwrap(),
        None => doc.layer_style(layer).unwrap(),
    };
    style.raster_symbolizer().unwrap().clone()
}

/// A page with one frame, or with a main frame and an inset frame, and the
/// Measure tool, with no snap.
fn measure_pad(frames: usize) -> Pad {
    let mut h = pad();
    for _ in 0..frames {
        add_frame(&mut h);
    }
    h.state_mut().globe.snap.on = false;
    tap(&mut h, MEASURE);
    assert!(h.state().measuring());
    h
}

/// A screen position in a frame, as fractions of the box of its shape.
fn in_box(h: &Pad, index: usize, x: f64, y: f64) -> Pos2 {
    let b = shape_bbox(&frame(h, index).shape);
    screen(h, Point::new(b.x0 + x * b.width(), b.y0 + y * b.height()))
}

fn toggled(h: &Pad, name: &str) -> Option<bool> {
    use egui_kittest::kittest::NodeT;
    let node = h.query_by_label(name)?;
    Some(node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
}

/// The Snap panel of the Atlas has the Snapping switch, the distance, and
/// a hint, and no rows of the snap targets.
fn check_atlas_snap_panel(h: &Pad, what: &str) {
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(control(h, name).is_some(), "{what}: {name}");
    }
    assert!(h.query_by_label(MAP_SNAP).is_some(), "{what}");
    let controls = &h.state().pad.controls;
    let targets = controls.iter().filter(|c| c.name.contains(" of "));
    assert_eq!(targets.count(), 0, "{what}");
    check_controls(h, what);
}

/// The label classes of a layer in a map.
fn classes(h: &Pad, map: MapId, layer: &str) -> Vec<vale_style::LabelClass> {
    h.state().doc.label_classes(Some(map), layer_id(h, layer))
}

/// The items of a frame of the open page.
fn frame_items(h: &mut Pad, index: usize) -> Vec<Item> {
    use vale_app::atlas::{FrameTarget, PT_PER_MM};
    use vale_app::pipeline::{Quality, fonts};
    let page = open_page(h);
    let f = page.frames[index].clone();
    let target = FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: PT_PER_MM,
    };
    let mut fonts = fonts().unwrap();
    let s = h.state_mut();
    let composed = s
        .pipeline
        .compose_frame(&s.doc, &page, &f, target, &mut fonts, Quality::Final)
        .unwrap();
    composed.list.items
}

/// A pad with one frame, its Labels tab, and its labels.
fn labeled_pad(size: (f32, f32)) -> Pad {
    labels_pad_with(labeled_state(), size)
}

fn labels_pad_with(state: AppState, size: (f32, f32)) -> Pad {
    let mut h = pad_with(state, size);
    add_frame(&mut h);
    show_tab(&mut h, FRAME_TABS[3]);
    h
}

/// The name of the value field of the number `name`.
fn value_of(name: &str) -> String {
    format!("{name} value")
}

/// Scrolls to the number `name` and types `text` on its keypad.
fn set_number(h: &mut Pad, name: &str, text: &str) {
    scroll_to(h, &value_of(name));
    type_value(h, name, text);
}

/// A pad with the Labels tab of a frame, its labels, and a polygon class "Land" with the text
/// "Land".
fn land_pad(size: (f32, f32)) -> (Pad, MapId) {
    let mut h = labeled_pad(size);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let mut class = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    class.text = "'Land'".into();
    h.state_mut().doc.set_label_classes(map, land, &[class]);
    h.state_mut().touch();
    h.run_steps(2);
    (h, map)
}

/// Opens the Placement segment of the class "Land".
fn open_land_placement(h: &mut Pad) {
    tap(h, "Land");
    tap(h, SEGMENTS[1].0);
}

/// Opens the Leader line page of the class "Land", with one outside zone on.
fn open_leader_page(h: &mut Pad) {
    open_land_placement(h);
    scroll_to(h, ZONES);
    tap(h, ZONES);
    scroll_to(h, "Outside right");
    tap(h, "Outside right");
    tap(h, "Back to Land");
    scroll_to(h, LEADER_LINE);
    tap(h, LEADER_LINE);
}

/// Closes the picker of a color: the card beside the dock with a second
/// tap on its row, which does not move, and a page with its back button.
fn close_picker(h: &mut Pad) {
    let page = h.state().pad.color_page.open.as_ref().expect("no picker");
    if page.beside {
        let row = page.name.clone();
        tap(h, &row);
        assert!(h.state().pad.color_page.open.is_none(), "{row}");
        return;
    }
    let back = (h.state().pad.controls.iter())
        .find(|c| c.name.starts_with("Back to "))
        .map(|c| c.name.clone())
        .expect("no back button");
    tap(h, &back);
}

/// Scrolls to the control `name` and taps it.
fn scroll_tap(h: &mut Pad, name: &str) {
    scroll_up_to(h, name);
    scroll_to(h, name);
    tap(h, name);
}

fn item(h: &Pad, index: usize) -> FurnitureRecord {
    open_page(h).furniture[index].clone()
}

/// The middle of an item of furniture on the screen.
fn item_middle(h: &Pad, index: usize) -> Pos2 {
    screen(h, rect_of(&item(h, index)).center())
}

/// Adds an item of furniture at its default place.
fn add_item(h: &mut Pad, kind: ItemKind) {
    atlas::add_item(h.state_mut(), kind);
    h.run_steps(3);
}

/// The template of the text item `index`.
fn template(h: &Pad, index: usize) -> String {
    match &item(h, index).item {
        Furniture::Text(t) => t.template.clone(),
        _ => panic!("not text"),
    }
}

/// Scrolls the bar above the keyboard until its control `name` shows, and
/// taps it.
fn tap_bar(h: &mut Pad, name: &str) {
    use vale_app::ui::new_feature::keyboard_top;
    use vale_app::ui::pad::label_text::BAR;
    for i in 0..16 {
        if control(h, name).is_some_and(|r| r.width() >= 40.0) {
            break;
        }
        let screen = h.state().pad.rects.unwrap().screen;
        let y = keyboard_top(screen) - BAR / 2.0;
        let by = vec2(screen.width() * 0.5, 0.0);
        let right = pos2(screen.right() - 30.0, y);
        let (from, to) = if i < 8 {
            (right, right - by)
        } else {
            (right - by, right)
        };
        drag_steps(h, from, to, Input::Finger, 6);
        release(h, to, Input::Finger);
    }
    tap(h, name);
}

/// Taps the chip at `path` of the text field of a text item with the
/// template `text`.
fn tap_item_chip(h: &mut Pad, text: &str, path: &[usize]) {
    use vale_app::ui::expr_help::ExprHelp;
    use vale_app::ui::token_field::{Metrics, layout, template};
    use vale_style::expr::editor::Template;
    let rect = control(h, ITEM_TEXT).unwrap();
    let m = Metrics::pad();
    let field = template::field_of(&Template::from_text(text), &ExprHelp::empty());
    let mut measure = |s: &str, font: &egui::FontId| {
        h.ctx
            .fonts_mut(|f| s.chars().map(|c| f.glyph_width(font, c)).sum::<f32>())
    };
    let mut lay = layout(&field.nodes, &m, rect.width() - 2.0 * m.pad.x, &mut measure);
    lay.translate((rect.min + m.pad).to_vec2());
    let at = lay.rect_of(path).unwrap().center();
    touch(h, 1, egui::TouchPhase::Start, at, None);
    h.step();
    touch(h, 1, egui::TouchPhase::End, at, None);
    h.run_steps(3);
}

/// Takes the focus from the text field, so that the keyboard goes.
fn hide_keyboard(h: &mut Pad) {
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.run_steps(2);
}

/// A pad with a frame and a selected text item.
fn text_item_pad() -> Pad {
    let mut h = pad();
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Text);
    let at = item_middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(
        h.state().atlas.selection,
        AtlasSelection::Item(item(&h, 0).id)
    );
    h
}

fn bar(h: &Pad, index: usize) -> vale_store::ScaleBarItem {
    match item(h, index).item {
        Furniture::ScaleBar(b) => b,
        other => panic!("not a scale bar: {other:?}"),
    }
}

/// Scrolls to a control and taps it.
fn tap_row(h: &mut Pad, name: &str) {
    scroll_to(h, name);
    if control(h, name).is_none() {
        scroll_up_to(h, name);
    }
    tap(h, name);
}

/// The text of the labels in the panel of the selection. A panel of
/// controls has none.
fn panel_labels(h: &Pad) -> Vec<String> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    // The pane of the panel that opened last.
    let focus = h.state().pad.dock().focus;
    let pane = (h.state().pad.panels.iter())
        .find(|(p, _)| Some(*p) == focus)
        .map(|(_, r)| *r);
    let card = pane.or(h.state().atlas.panel_rect).unwrap();
    h.query_all_by_role(Role::Label)
        .filter(|n| card.intersects(n.rect()))
        .map(|n| format!("{:?} {:?}", n.accesskit_node().label(), n.value()))
        .collect()
}

/// Checks the controls and the labels of a page of a panel, and saves its
/// picture if `picture` is not empty.
fn check_page(h: &mut Pad, what: &str, picture: &str) {
    check_controls(h, what);
    assert_eq!(panel_labels(h), Vec::<String>::new(), "{what}");
    if !picture.is_empty() {
        screenshot::save(h, picture);
    }
}

/// The page center, the page size, and the points per millimeter.
fn page_metrics(h: &Pad) -> (Point, f64, f64, f64) {
    let page = open_page(h);
    let (w, hh) = (page.width_mm, page.height_mm);
    let ppm = h.state().atlas.place.unwrap().pts_per_mm;
    (Point::new(w / 2.0, hh / 2.0), w, hh, ppm)
}

/// The middle of the edge of the outer ring of the inset from vertex `i` to
/// the next vertex, on the screen.
fn edge_middle(h: &Pad, i: usize) -> Pos2 {
    let ring = &frame(h, 1).shape.rings()[0];
    let ([ax, ay], [bx, by]) = (ring[i], ring[(i + 1) % ring.len()]);
    screen(h, Point::new((ax + bx) / 2.0, (ay + by) / 2.0))
}

fn ring(h: &Pad, index: usize) -> Vec<[f64; 2]> {
    match &frame(h, index).shape {
        FrameShape::Polygon(rings) => rings[0].clone(),
        FrameShape::Rectangle(_) => panic!("not a polygon"),
    }
}

/// A page with a main frame and a polygon inset, with the Vertex tool and
/// no snapping.
fn vertex_pad() -> Pad {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, POLYGON);
    tap(&mut h, VERTEX);
    h.state_mut().atlas.snap = false;
    h.run_steps(2);
    h
}

fn selected_vertices(h: &Pad) -> Vec<(usize, usize)> {
    let mut v = h.state().atlas.vertices.clone();
    v.sort_unstable();
    v
}

fn is_disabled(h: &Pad, name: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    h.get_by_label(name).accesskit_node().is_disabled()
}

/// Starts Map from region from the list of the Frame cell, with the globe
/// centered on a place.
fn start_region(h: &mut Pad, lon: f64, lat: f64) {
    choose(h, FRAME_TOOL, vale_app::ui::region::MAP_FROM_REGION);
    assert_eq!(h.state().workspace, Workspace::Globe);
    h.state_mut().globe.view = vale_app::globe::view::GlobeView::centered(lon, lat);
    h.run_steps(3);
}

fn globe_at(h: &Pad, lon: f64, lat: f64) -> Pos2 {
    let dir = vale_app::globe::math::lonlat_to_dir(lon, lat);
    let pos = h.state().globe.project(dir);
    pos.unwrap_or_else(|| panic!("{lon}, {lat} does not show"))
}

/// A pen drag on the globe over 10 W to 10 E, 40 N to 50 N.
fn drag_region(h: &mut Pad) {
    start_region(h, 0.0, 45.0);
    let (from, to) = (globe_at(h, -10.0, 50.0), globe_at(h, 10.0, 40.0));
    drag(h, from, to, Input::Pen);
}

/// The settings of a map that are its own.
fn own_settings(h: &Pad, map: MapId) -> vale_store::MapRecord {
    h.state().doc.project.atlas.map(map).unwrap().clone()
}

/// The count of the rules of Rivers: in the globe style, or in a map.
fn rivers_rules(h: &Pad, map: Option<MapId>) -> usize {
    let rivers = layer_id(h, "Rivers");
    let doc = &h.state().doc;
    let style = match map {
        Some(map) => doc.map_style(map, rivers).unwrap(),
        None => doc.layer_style(rivers).unwrap(),
    };
    style.style.rules.len()
}

/// The items of a frame of the open page as text, with no font IDs. Each
/// compose loads the fonts again, with new IDs.
fn look(h: &mut Pad, index: usize) -> Vec<String> {
    (frame_items(h, index).iter())
        .map(|item| {
            let text = format!("{item:?}");
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find("Blob { id: ") {
                out.push_str(&rest[..at]);
                rest = rest[at + 11..].trim_start_matches(|c: char| c.is_ascii_digit());
            }
            out.push_str(rest);
            out
        })
        .collect()
}

/// Asserts that two looks are the same, with a short message.
fn same_look(a: &[String], b: &[String], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: the count of the items");
    if let Some(i) = (0..a.len()).find(|&i| a[i] != b[i]) {
        let short = |t: &str| t.chars().take(300).collect::<String>();
        panic!("{what}: item {i}: {} != {}", short(&a[i]), short(&b[i]));
    }
}

/// The map style that a map links to.
fn linked(h: &Pad, map: MapId) -> Option<vale_store::MapStyleId> {
    own_settings(h, map).style
}

fn swipe_row(h: &mut Pad, name: &str, dx: f32) {
    let row = control(h, name).unwrap_or_else(|| panic!("no row {name}"));
    let from = row.right_center() - vec2(10.0, 0.0);
    drag(h, from, from + vec2(dx, 0.0), Input::Finger);
    // The row snaps open or shut.
    h.run_steps(5);
}

/// Scrolls the panel up or down until a control shows.
fn find(h: &mut Pad, name: &str) {
    scroll_up_to(h, name);
    scroll_to(h, name);
}

/// A page with a main frame and an inset frame, and a new point layer with
/// a town at the middle of the inset. The layer is the selected layer, the
/// Select tool is the tool, and the inset is entered.
fn towns_pad(size: (f32, f32)) -> (Pad, Pos2, vale_app::globe::select::FeatureRef) {
    towns_pad_with(state(), size)
}

/// `towns_pad` from a state, for example a state with a session.
fn towns_pad_with(
    state: AppState,
    size: (f32, f32),
) -> (Pad, Pos2, vale_app::globe::select::FeatureRef) {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::LayerRef;
    let mut h = pad_with(state, size);
    add_frame(&mut h);
    add_frame(&mut h);
    let at = middle(&h, 1);
    let lonlat = place_at(&mut h, 1, at);
    let s = h.state_mut();
    let layer = s.doc.add_layer(GeometryKind::Point);
    let town = Feature::new(Geometry::Points(vec![lonlat]), Default::default());
    let found = FeatureRef {
        layer,
        uuid: town.uuid(),
    };
    assert!(s.doc.project.add_feature(layer, town));
    s.pipeline.forget(layer);
    s.touch();
    s.select(Some(LayerRef::Vector(layer)));
    h.run_steps(2);
    tap(&mut h, SELECT_TOOL);
    assert_eq!(h.state().atlas.tool, AtlasTool::Select);
    let inset = frame(&h, 1).id;
    atlas::enter_frame(h.state_mut(), inset);
    h.run_steps(2);
    let at = pos_of(&mut h, 1, lonlat);
    (h, at, found)
}

/// A finger that stays on a control until its menu opens.
fn long_press(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    touch(h, 1, egui::TouchPhase::Start, rect.center(), None);
    h.run_steps(8);
    touch(h, 1, egui::TouchPhase::End, rect.center(), None);
    h.run_steps(2);
}

/// An iPhone 16 in portrait, and its safe area: top, right, bottom, left.
const IPHONE: ((f32, f32), [f32; 4]) = ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]);

fn iphone_pad() -> Pad {
    let (size, [top, right, bottom, left]) = IPHONE;
    let mut h = pad_with(state(), size);
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    h
}

fn key(h: &Pad, index: usize) -> vale_store::ColorKeyItem {
    match item(h, index).item {
        Furniture::ColorKey(k) => k,
        other => panic!("not a color key: {other:?}"),
    }
}

/// Taps the tile `name` of the open Panels menu. A tab of a frame panel
/// below the menu can have the same name.
fn tap_tile(h: &mut Pad, name: &str) {
    let menu = h.state().pad.panels_menu_rect.expect("the Panels menu");
    let controls = &h.state().pad.controls;
    let tile = controls
        .iter()
        .find(|c| c.name == name && menu.contains_rect(c.rect));
    let rect = tile.unwrap_or_else(|| panic!("no tile `{name}`")).rect;
    tap_with(h, rect.center(), Input::Finger);
}

/// `towns_pad` with the inset exited and selected.
fn towns_pad_outside(size: (f32, f32)) -> (Pad, Pos2, vale_app::globe::select::FeatureRef) {
    let (mut h, at, town) = towns_pad(size);
    atlas::exit_frame(h.state_mut());
    h.run_steps(2);
    (h, at, town)
}

/// A state with a session in a new folder, so that edits are undo steps.
fn session_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    (dir, s)
}

/// Saves the waiting edits and undoes the last step.
fn undo(h: &mut Pad) {
    h.state_mut().save_waiting().unwrap();
    tap(h, "Undo");
    h.state_mut().save_waiting().unwrap();
}

/// Opens the Projection tab of the inset frame with a conic projection.
fn conic_projection_tab(size: (f32, f32)) -> Pad {
    let mut h = inset_pad(size);
    show_tab(&mut h, "Projection");
    tap_projection(&mut h, ProjectionKind::LambertConformal);
    // The inset shows a region at the middle latitudes, so that its corners
    // are on the map.
    let inset = frame(&h, 1);
    let lon0 = h.state().doc.projection(inset.map).lon0;
    let s = h.state_mut();
    let f = s.doc.project.atlas.frame_mut(inset.id).unwrap();
    (f.center, f.scale) = ([lon0, 45.0], 2e7);
    s.touch();
    h.run_steps(3);
    h
}

/// Moves a finger along a slider by `dx` points and holds it there.
fn hold_slider(h: &mut Pad, name: &str, dx: f32) -> Pos2 {
    scroll_up_to(h, PROJECTION);
    scroll_to(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no slider `{name}`"));
    let from = rect.center();
    let to = from + vec2(dx, 0.0);
    drag_steps(h, from, to, Input::Finger, 6);
    to
}

fn tap_projection(h: &mut Pad, kind: ProjectionKind) {
    scroll_up_to(h, PROJECTION);
    tap(h, PROJECTION);
    scroll_to(h, kind.name());
    tap(h, kind.name());
    h.run_steps(3);
}

/// The height of the test layer at each degree of latitude, in meters.
const METERS_PER_DEGREE: f64 = 60.0;

/// Shows 20° of latitude around `lat` in the inset frame.
fn look_at(h: &mut Pad, lat: f64) {
    let f = frame(h, 1);
    let tall = shape_bbox(&f.shape).height();
    let s = h.state_mut();
    let ground = s.doc.project.world.radius_km * 1000.0 * 20f64.to_radians();
    let record = s.doc.project.atlas.frame_mut(f.id).unwrap();
    record.center = [0.0, lat];
    record.rotation = 0.0;
    record.scale = ground * 1000.0 / tall;
}

/// Waits for the level areas, and draws the result.
fn wait_areas(h: &mut Pad) {
    h.run_steps(1);
    h.state_mut().areas.poll(true);
    h.run_steps(2);
}

/// A page with an inset frame that shows 20° of latitude around `lat`,
/// and a height layer whose height grows with the latitude. The page of
/// the color stops of the layer in the Layers tab of the inset is open.
fn frame_stops_pad(lat: f64) -> (Pad, vale_store::RasterId, LayerId) {
    frame_stops_on(inset_pad(BOARDS[0]), lat)
}

/// `frame_stops_pad` on `h`, a pad with two frames.
fn frame_stops_on(mut h: Pad, lat: f64) -> (Pad, vale_store::RasterId, LayerId) {
    use vale_app::ui::pad::raster::COLOR_STOPS;
    let height = h.state_mut().add_height();
    let layer = h.state().doc.project.raster_layer(height).unwrap();
    let (layer, name) = (layer.id, layer.name.clone());
    let bands = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let n = map.face_size();
    for face in 0..6 {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            let lat = map.texel_dir(face, x, y)[2].asin().to_degrees();
            map.set(face, x, y, bands.level(lat * METERS_PER_DEGREE));
        }
    }
    look_at(&mut h, lat);
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[2]);
    let open = format!("Open {name}");
    scroll_to(&mut h, &open);
    tap(&mut h, &open);
    scroll_to(&mut h, COLOR_STOPS);
    tap(&mut h, COLOR_STOPS);
    wait_areas(&mut h);
    (h, height, layer)
}

/// The bands that the stops page of the frame shows.
fn stops_window(h: &Pad) -> vale_app::ui::pad::stops::FrameWindow {
    h.state().atlas.stops_window.clone().expect("a window")
}

fn shown(h: &Pad, name: &str) -> bool {
    h.query_by_label(name).is_some()
}

fn frame_texts(h: &Pad) -> Vec<(String, Rect)> {
    fn visit(shape: &egui::Shape, texts: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => {
                texts.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut texts);
    }
    texts
}

/// Adds the custom ramp `name`, and opens its card from the stops page or
/// the ramps page of the frame.
fn open_ramp_card(h: &mut Pad, name: &str, colors: Vec<[u8; 3]>) {
    use vale_app::ui::pad::raster::COLOR_RAMPS;
    h.state_mut().ramps.add(name, colors).unwrap();
    if h.state().atlas.layer_page != Some(vale_app::ui::pad::Page::Ramps) {
        scroll_to(h, COLOR_RAMPS);
        tap(h, COLOR_RAMPS);
    }
    scroll_to(h, name);
    tap(h, name);
    assert!(h.state().pad.style.ramp_card.is_some());
}

/// Three land colors for a ramp.
const LAND_RAMP: [[u8; 3]; 3] = [[200, 40, 40], [220, 180, 40], [250, 250, 200]];

/// The values of the stops of the height layer in the style of the inset
/// map.
fn inset_values(h: &Pad, layer: LayerId) -> Vec<f64> {
    let style = raster_style(h, Some(frame(h, 1).map), layer);
    style.stops.iter().map(|s| s.value).collect()
}

/// `frame_stops_pad(lat)` with a color key of the height layer in the
/// inset frame on the page, in `layout`, and the panel of the key. Gives
/// the ID of the key.
fn frame_key_pad(
    lat: f64,
    layout: vale_store::KeyLayout,
) -> (Pad, LayerId, vale_store::FurnitureId) {
    let (mut h, _, layer) = frame_stops_pad(lat);
    let inset = frame(&h, 1).id;
    let s = h.state_mut();
    let id = atlas::add_item_in(s, ItemKind::ColorKey, [10.0, 10.0, 200.0, 120.0]).unwrap();
    atlas::edit_key(s, id, false, |k| {
        k.frame = Some(inset);
        k.layer = Some(layer);
        k.layout = layout;
    });
    h.run_steps(3);
    show_tab(&mut h, FRAME_TABS[0]);
    (h, layer, id)
}

/// The runs of text of the key `id` in an export: the text, and the left
/// and the right end of the run in page points.
fn key_runs(h: &mut Pad, id: vale_store::FurnitureId) -> Vec<(String, f64, f64)> {
    let s = h.state_mut();
    let rec = s.doc.project.atlas.furniture(id).unwrap().clone();
    let target = vale_app::atlas::FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: vale_app::atlas::PT_PER_MM,
    };
    let mut fonts = vale_app::pipeline::fonts().unwrap();
    let purpose = vale_app::furniture::Purpose::Export;
    let items =
        vale_app::furniture::items(&mut s.pipeline, &s.doc, &rec, target, &mut fonts, purpose);
    (items.iter())
        .filter_map(|i| match i {
            vale_render::Item::Glyphs(run) => {
                let style = vale_labeler::TextStyle::new(
                    vale_app::fonts::DEFAULT_FAMILY,
                    f64::from(run.font_size),
                );
                let x0 = run.glyphs[0].1.translation().x;
                let w = fonts.measure(&run.text, &style).advance;
                Some((run.text.clone(), x0, x0 + w))
            }
            _ => None,
        })
        .collect()
}

/// The text of the items of the key `id` in an export.
fn key_texts(h: &mut Pad, id: vale_store::FurnitureId) -> Vec<String> {
    key_runs(h, id).into_iter().map(|(t, _, _)| t).collect()
}

/// Opens the Frame break page of the selected frame from its row on the
/// Frame tab.
fn open_frame_break(h: &mut Pad) {
    use vale_app::ui::pad::frame_break::FRAME_BREAK;
    tap_row(h, FRAME_BREAK);
    let page = h.state().atlas.open_frame_break().map(|(_, p)| p);
    assert_eq!(page, Some(atlas::FrameBreakPage::Main));
}

/// A pad with a project file and one frame whose frame break shows the
/// chosen features of Land, with its first feature chosen. The globe has
/// the Pan tool. Returns the pad, the frame, and Land.
fn pick_pad(size: (f32, f32), dir: &std::path::Path) -> (Pad, FrameId, LayerId) {
    pick_pad_on(size, dir, false)
}

/// `pick_pad`, on the wgpu renderer with `gpu`.
fn pick_pad_on(size: (f32, f32), dir: &std::path::Path, gpu: bool) -> (Pad, FrameId, LayerId) {
    use vale_app::ui::atlas::{set_frame_break, set_frame_break_area, set_frame_break_features};
    let path = dir.join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    s.globe.tool = vale_app::globe::Tool::Pan;
    let mut h = match gpu {
        true => {
            let setup = egui_kittest::wgpu::default_wgpu_setup();
            let size = (f64::from(size.0), f64::from(size.1));
            let mut h = vale_app::headless::ui_harness(s, size, 1.0, setup);
            h.set_render_every_step(true);
            h.run_steps(3);
            h
        }
        false => pad_with(s, size),
    };
    add_frame(&mut h);
    let id = frame(&h, 0).id;
    let land = layer_id(&h, "Land");
    let first = h.state().doc.project.layer(land).unwrap().features[0].uuid();
    let st = h.state_mut();
    set_frame_break(st, id, true);
    set_frame_break_area(st, id, vale_store::FrameBreakArea::Features);
    set_frame_break_features(st, id, [first].into());
    st.save_waiting().unwrap();
    h.run_steps(2);
    assert_eq!(frame(&h, 0).frame_break.layer, Some(land));
    (h, id, land)
}

/// Taps Select features… on the Frame break page.
fn start_pick(h: &mut Pad) {
    use vale_app::ui::pad::frame_break::SELECT_FEATURES;
    if h.state().atlas.open_frame_break().is_none() {
        open_frame_break(h);
    }
    tap_row(h, SELECT_FEATURES);
    h.run_steps(3);
}
