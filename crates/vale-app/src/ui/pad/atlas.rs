//! The iPad layout of the Atlas workspace: the page on the canvas, the top
//! row with the page controls, the tool strip, and the panels of the
//! selection and of the atlas in the dock.

use eframe::egui::{self, Align2, Order, Rect, pos2, vec2};
use vale_sphere::{INTERVALS, ProjectionKind, ProjectionSpec, interval_text};
use vale_store::{
    Border, BorderStyle, FrameShape, Graticule, GridColumns, LayerId, LayoutGrid, MapId,
    MapStyleId, Neatline, PageUnits, RasterId,
};

use super::flyout::{self, Choice, Flyout};
use super::geometry::{self, GAP, Input, MARGIN, PAD, ROW, Rects, TOUCH, WidthClass};
use super::icons::Icon;
use super::list;
use super::number::Number;
use super::panes;
use super::readout;
use super::text_style;
use super::widgets::{self, COPY, CUT, Controls, Keys, PASTE, keypad_below, panel_row};
use super::{GRATICULE, Head, PageParts, Panel, WORKSPACES, WORLDS_ROW};
use super::{NO_LAYERS, export_form_row, rule, theme, toggle_worlds, worlds_menu};
use crate::atlas::{self as math, PAGE_PRESETS};
use crate::distortion::{self, ScaleError};
use crate::ui::atlas::{self, AtlasSelection, AtlasTool, ClassColor, FrameFeature, clip};
use crate::ui::{AppState, Workspace};
use crate::ui::{region, select};
use crate::world::VALUE_GAP;

/// The name of the cell of the Frame tool. Its label is "Frame", as the
/// label of the Frame tab.
pub const FRAME_TOOL: &str = "Frame tool";
pub const VERTEX: &str = "Vertex";
pub const MOVE: &str = "Move";
pub const PREVIOUS_PAGE: &str = "Previous page";
pub const NEXT_PAGE: &str = "Next page";
/// The cell of the furniture tools.
pub const FURNITURE: &str = "Furniture";
/// The row of the list of the Frame cell that chooses the Frame tool.
pub const FRAME_ROW: &str = "Frame";
/// The tabs of the panel of a frame.
pub const FRAME_TABS: [&str; 4] = ["Frame", "Projection", "Layers", "Labels"];
/// The name of the panel of the selected map frame or item.
pub const PROPERTIES: &str = "Properties";
pub const MAP_NAME: &str = "Map name";
pub const MAP_STYLE: &str = "Map style";
/// The value of the Map style row when the map has no map style.
pub const NO_MAP_STYLE: &str = "None";
/// The name of the row of the Map style page that unlinks the map style.
pub const NO_MAP_STYLE_ROW: &str = "No map style";
pub const MAP_STYLE_NAME: &str = "Map style name";
pub const SAVE_AS_MAP_STYLE: &str = "Save as map style…";
pub const DELETE_MAP_STYLE: &str = "Delete map style";
/// The name of the header button that deletes the selected map styles.
pub const DELETE_MAP_STYLES: &str = "Delete map styles";
pub const UPDATE_MAP_STYLE: &str = "Update map style";
pub const RESET_TO_MAP_STYLE: &str = "Reset to map style";
/// The mark of a map, and of a layer in a map, with local changes.
pub const EDITED: &str = "Edited";
/// The value of the Map style row of a map with local changes.
pub fn edited_value(name: &str) -> String {
    format!("{name} ({})", EDITED.to_lowercase())
}
/// The name of the row of a map style in the Map style page.
pub fn map_style_row(name: &str) -> String {
    format!("Map style {name}")
}
pub const COPY_GLOBE_STYLE: &str = "Copy globe style";
pub const SHAPE: &str = "Shape";
pub const RECTANGLE: &str = "Rectangle";
pub const POLYGON: &str = "Polygon";
pub const ADD_HOLE: &str = "Add hole";
pub const EDIT_ON_GLOBE: &str = "Edit on globe";
pub const SCALE: &str = "Scale";
pub const LONGITUDE: &str = "Longitude";
pub const LATITUDE: &str = "Latitude";
pub const ROTATION: &str = "Rotation";
pub const FRAME_SECTION: &str = "Frame";
pub const PAPER: &str = "Paper";
pub const POSITION: &str = "Position";
pub const LINES_AND_GRIDS: &str = "Lines and grids";
pub const CENTER_MAP: &str = "Center map";
pub const FIT_MAP_TO_FRAME: &str = "Fit map";
pub const FIT_FRAME_TO_MAP: &str = "Fit frame";
pub const AUTO_INTERVAL: &str = "Auto interval";
pub const INTERVAL: &str = "Interval";
pub const GRATICULE_COLOR: &str = "Graticule color";
pub const GRATICULE_WIDTH: &str = "Graticule width";
pub const LABEL_FORMAT: &str = "Label format";
/// The choices of the label format, in the order of `CoordFormat::ALL`.
pub const LABEL_FORMATS: [&str; 2] = ["DMS", "Decimal"];
pub const NEATLINE: &str = "Neatline";
pub const NEATLINE_COLOR: &str = "Neatline color";
pub const NEATLINE_WIDTH: &str = "Neatline width";
pub const WORLD_OUTLINE: &str = "World outline";
pub const WORLD_OUTLINE_COLOR: &str = "World outline color";
pub const WORLD_OUTLINE_WIDTH: &str = "World outline width";
pub const BORDER: &str = "Border";
pub const BORDER_STYLE: &str = "Border style";
/// The choices of the border style, in the order of `BorderStyle::ALL`.
pub const BORDER_STYLES: [&str; 2] = ["Solid", "Graduated"];
pub const BORDER_COLOR: &str = "Border color";
pub const SECOND_COLOR: &str = "Second color";
pub const BORDER_WIDTH: &str = "Border width";
pub const BORDER_DISTANCE: &str = "Border distance";
pub const DISTANCE_BY_SIDE: &str = "Distance by side";
pub const BORDER_GAP: &str = "Border gap";
pub const GRID_COLUMNS: &str = "Columns";
/// The choices of the labels of the columns, in the order of
/// `GridColumns::ALL`.
pub const GRID_COLUMN_NAMES: [&str; 2] = ["Letters", "Numbers"];
/// The distance of each side of the border: top, right, bottom, left.
pub const SIDE_DISTANCES: [&str; 4] = [
    "Top distance",
    "Right distance",
    "Bottom distance",
    "Left distance",
];
pub const BORDER_STROKE: &str = "Border stroke";
pub const STROKE_COLOR: &str = "Stroke color";
pub const STROKE_WIDTH: &str = "Stroke width";
pub const REFERENCE_GRID: &str = "Reference grid";
pub const PAPER_COLOR: &str = "Paper color";
pub const RESOLUTION: &str = "Resolution";
pub const PIXEL_PREVIEW: &str = "Pixel preview";
pub const SNAP_TO_LAYOUT: &str = "Snap to layout";
pub const EXIT_FRAME: &str = "Exit frame";
pub const LAYOUT_GRID: &str = "Layout grid";
/// The switch of the layout grid in the context strip.
pub const GRID: &str = "Grid";
/// The Maps menu of the desktop layout: the list of the map frames of the
/// open page.
pub const MAPS: &str = "Maps";
pub const NO_FRAMES: &str = "Add a map frame to see it here.";
pub const GRID_SPACING: &str = "Grid spacing";
pub const GRID_COLOR: &str = "Grid color";
pub const CENTER_ON_FRAME: &str = "Center on frame";
pub const PROJECTION: &str = "Map projection";
pub const CENTER_LONGITUDE: &str = "Center longitude";
pub const CENTER_LATITUDE: &str = "Center latitude";
pub const FIRST_PARALLEL: &str = "First parallel";
pub const SECOND_PARALLEL: &str = "Second parallel";
pub const OBLIQUE: &str = "Oblique";
pub const AZIMUTH: &str = "Azimuth";
pub const DISTORTION: &str = "Distortion";
pub const TISSOT_CIRCLES: &str = "Tissot circles";
pub const PROJECTION_NAME: &str = "Projection name";
/// The name field of a custom projection that the user renames.
pub const CUSTOM_PROJECTION_NAME: &str = "Custom projection name";
pub const SAVE_PROJECTION: &str = "Save projection";
pub const DELETE_PROJECTION: &str = "Delete projection";
/// The name of the row of a custom projection.
pub fn custom_row(name: &str) -> String {
    format!("Custom projection {name}")
}
pub const PAGE_NAME: &str = "Page name";
pub const SIZE: &str = "Size";
pub const ORIENTATIONS: [&str; 2] = ["Portrait", "Landscape"];
pub const WIDTH: &str = "Width";
pub const HEIGHT: &str = "Height";
pub const UNIT_NAMES: [&str; 2] = ["mm", "in"];
pub const ADD_PAGE: &str = "Add page";
pub const DELETE_PAGE: &str = "Delete page";

const TOOL_CELLS: usize = 7;
/// The smallest space at each side of the text of a tab.
pub const TAB_PAD: f32 = 12.0;

fn text_width(ctx: &egui::Context, text: &str) -> f32 {
    let galley =
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), theme::body(), theme::text_color()));
    galley.size().x.ceil()
}

/// The name of a page in the top row and in the title of its panel.
pub fn page_title(index: usize, name: &str) -> String {
    match name.trim() {
        "" => format!("Page {}", index + 1),
        name => format!("Page {}: {name}", index + 1),
    }
}

/// A length of a page in its units, for example "297" or "8.5".
pub fn length_text(mm: f64, units: PageUnits) -> String {
    let text = match units {
        PageUnits::Mm => format!("{mm:.1}"),
        PageUnits::In => format!("{:.2}", mm / 25.4),
    };
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub fn unit_name(units: PageUnits) -> &'static str {
    match units {
        PageUnits::Mm => UNIT_NAMES[0],
        PageUnits::In => UNIT_NAMES[1],
    }
}

/// The text of the readout: the size of the open page and its place in the
/// atlas, for example "297 × 210 mm   1 / 2".
pub fn readout_text(state: &AppState) -> String {
    let page = atlas::open_page(state);
    let (index, count) = atlas::page_index(state);
    let units = page.units;
    format!(
        "{} × {} {}{VALUE_GAP}{} / {count}",
        length_text(page.width_mm, units),
        length_text(page.height_mm, units),
        unit_name(units),
        index + 1
    )
}

pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    let ctx = ui.ctx().clone();
    let screen = ctx.viewport_rect();
    state.pad.workspace = Workspace::Atlas;
    widgets::set_backdrop(&ctx, state.globe.backdrop());
    atlas::sync(state);
    let class = WidthClass::of(screen.width());
    let measuring = state.measuring();
    follow_selection(state);
    super::pin_sheet(&mut state.pad);
    // On a compact screen, the tool strip and the context strip are rows at
    // the bottom, as in the globe workspace.
    let row = class == WidthClass::Compact;
    let mut input = Input {
        screen,
        bands: geometry::bands(&ctx),
        workspace_width: super::workspace_width(ui, class, WORKSPACES[1]),
        panel: !state.pad.dock().panes.is_empty(),
        sheet_offset: state.pad.sheet.offset,
        cells: if measuring {
            geometry::MEASURE_CELLS
        } else {
            0
        },
        strip: false,
        extra: if row && !measuring {
            context_cells(state)
        } else {
            0
        },
        tools: TOOL_CELLS,
        row,
        column: column_input(state, measuring),
        dock_width: state.pad.docks.atlas.width,
        camera: state.pad.camera,
        fold: state.pad.fold,
        glass: state.globe.backdrop().is_some(),
        keyboard: ctx.egui_wants_keyboard_input(),
        top_view: false,
    };
    let mut rects = geometry::layout(&input);
    state.pad.sheet.offset = input
        .sheet_offset
        .clamp(-rects.sheet_rise, rects.sheet_travel);
    if input.panel {
        input.sheet_offset = state.pad.sheet.shown_offset(&ctx, rects.sheet_closed);
        rects = geometry::layout(&input);
    }

    let mut controls = std::mem::take(&mut state.pad.controls);
    controls.clear();
    state.pad.panels.clear();
    state.pad.flyouts.begin_frame();
    state.pad.menu_rect = None;
    state.atlas.panel_rect = None;

    top_row(&ctx, state, &mut controls, &rects);
    if rects.row {
        let closing = super::closing_sheet(&ctx, &input, &rects);
        super::bottom_bar(&ctx, state, &mut controls, &rects, &mut footer, closing);
    } else {
        super::rail_closing(
            &ctx,
            state,
            &rects,
            super::closing_sheet(&ctx, &input, &rects),
        );
        tool_column(&ctx, state, &mut controls, &rects, measuring);
    }
    // A button above can open or close a panel. The panels use the new
    // state.
    input.panel = !state.pad.dock().panes.is_empty();
    input.sheet_offset = state.pad.sheet.offset;
    input.column = column_input(state, state.measuring());
    rects = geometry::layout(&input);
    if input.panel {
        input.sheet_offset = state.pad.sheet.shown_offset(&ctx, rects.sheet_closed);
        rects = geometry::layout(&input);
    }
    super::table::check(state);
    super::table::widen(state, &mut rects);
    super::popover::set_layout(&ctx, &rects);
    if super::labels::wide(state) && class != WidthClass::Compact {
        rects.dock = super::expression::wider(&rects, super::expression::PANEL_WIDTH);
    }
    state.sync_selection_form(state.pad.shows(Panel::Attributes));
    crate::ui::select::drop_focus(&ctx, state);
    let shown = Some((state.atlas.selection, state.atlas.tab, false));
    if state.atlas.shown != shown {
        widgets::close_keypad(&ctx);
        state.atlas.shown = shown;
        state.atlas.item_page = None;
        state.pad.color_page.close();
        if !sheet_lowered(state) {
            state.pad.sheet.offset = 0.0;
        }
    }
    state.atlas.every_tab = true;
    super::dock_ui::show(&ctx, state, &mut controls, &rects, &mut footer);
    state.pad.docks.atlas.learn();
    // A touch in the pane of a panel of a frame chooses that panel.
    let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.press_origin()));
    if let Some(at) = pressed.flatten()
        && let Some(&(panel, _)) = (state.pad.panels.iter())
            .find(|(panel, rect)| panel.frame_tab().is_some() && rect.contains(at))
    {
        state.pad.docks.atlas.focus = Some(panel);
    }
    // The panel of the frame that the user chose last is the tab of the
    // frame. A tab that changed in this frame opens its panel in the next.
    let focus = state.pad.docks.atlas.focus.and_then(Panel::frame_tab);
    if let Some(tab) = focus
        && state.atlas.frame().is_some()
        && state.pad.atlas_tab == Some(state.atlas.tab)
    {
        state.atlas.tab = tab;
        state.pad.atlas_tab = Some(tab);
    }
    state.atlas.panel_rect = state
        .pad
        .dock_ui
        .rect
        .or_else(|| state.pad.panels.first().map(|&(_, rect)| rect));
    if state.pad.shows(Panel::Layers) {
        let room = super::raster::CardRoom::pad(&rects);
        raster_cards(&ctx, state, &mut controls, &room);
    }
    super::color_page::frame(&ctx, state);
    page_card(&ctx, state, &mut controls, &rects);
    // The View popover of the readout is a part of the World workspace.
    state.pad.view_menu = false;
    state.pad.view_menu_rect = None;
    state.pad.view_list = None;
    state.pad.view_list_rect = None;
    super::flyout::tooltip(&ctx, state.globe.backdrop(), &mut state.pad.flyouts, &rects);
    state.pad.panels_menu_rect = None;
    if state.pad.panels_menu {
        let groups = super::panels_menu::atlas(state);
        super::panels_menu::show(&ctx, state, &mut controls, &rects, &groups);
    }
    match state.pad.flyouts.open {
        Some(Flyout::Frame) => frame_flyout(&ctx, state, &mut controls, &rects),
        Some(Flyout::Furniture) => furniture_flyout(&ctx, state, &mut controls, &rects),
        // The cells of the globe workspace are not here.
        Some(_) => state.pad.flyouts.open = None,
        None => {}
    }
    if state.pad.menu && class == WidthClass::Compact {
        workspace_menu(&ctx, state, &mut controls, &rects);
    } else {
        state.pad.menu = false;
    }
    state.pad.worlds_rect = None;
    if state.pad.worlds.is_some() {
        worlds_menu(&ctx, state, &mut controls, &rects);
    }
    crate::ui::world_form::pad(&ctx, state, &mut controls, &rects);
    crate::ui::settings_page::pad(&ctx, state, &mut controls, &rects);
    crate::ui::export_form::pad(&ctx, state, &mut controls, &rects);
    crate::ui::raster_export_form::pad(&ctx, state, &mut controls, &rects);
    readout::banner(&ctx, state, &rects);
    super::dock_ui::handle(&ctx, state, &mut controls, &rects);

    // The page fits the space between the cards. The dock floats over the
    // canvas, so the page stays in place when the dock shows, hides, or
    // changes its width.
    let mut free = page_space(&rects);
    // In the row layout, the page is at the top of the space, so a sheet
    // covers only its lower part.
    if rects.top_overlay() {
        let page = atlas::open_page(state);
        let height = free.width() * (page.height_mm / page.width_mm) as f32;
        free.max.y = free.max.y.min(free.top() + height);
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        atlas::canvas(ui, state, screen, free, theme::canvas());
    });

    state.pad.controls = controls;
    state.pad.rects = Some(rects);
}

/// The space between the cards that the page fits in, above the readout.
/// Outside a compact screen, it leaves room for a dock of the default
/// width, whether the dock shows or not, so the page does not move with
/// the dock.
fn page_space(rects: &Rects) -> Rect {
    let left = match rects.top_overlay() {
        true => rects.left_margin(),
        false => rects.tools.right() + GAP,
    };
    let right = match rects.class {
        // The page ends at the left of the rail.
        WidthClass::Compact if rects.rail => rects.tools.left() - GAP,
        WidthClass::Compact => rects.screen.right() - rects.bands.right - MARGIN,
        // The page leaves room for the dock and its width handle.
        _ => {
            let dock = panes::WIDTH + super::dock_ui::HANDLE.0;
            geometry::edge_content(rects.dock, rects.screen, rects.bands).right() - dock - GAP
        }
    };
    let bottom = rects
        .readout
        .map_or(rects.panel_bottom, |r| r.bottom() - ROW - GAP);
    // On a compact screen, the page pill is below the top row.
    let top = match rects.top_overlay() {
        true => rects.column_top + ROW + GAP,
        false => rects.column_top,
    };
    let space = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
    // On a partially folded device, the page is in one part of the canvas.
    let part = geometry::canvas_part(rects.screen, rects.fold);
    space.intersect(part)
}

/// The contents of the tool column for the tool of the Atlas.
fn column_input(state: &AppState, measuring: bool) -> geometry::ColumnInput {
    let cells = if measuring {
        geometry::MEASURE_CELLS + super::extra_cells(state)
    } else {
        context_cells(state)
    };
    geometry::ColumnInput {
        tools: TOOL_CELLS,
        cells,
        lead: 0,
        sliders: 0,
        brush_button: false,
    }
}

/// The sheet of the last frame is at its title row. A new selection keeps
/// it there, as it keeps a collapsed dock collapsed.
fn sheet_lowered(state: &AppState) -> bool {
    (state.pad.rects)
        .is_some_and(|r| r.sheet.is_some() && state.pad.sheet.offset >= r.sheet_travel - 0.5)
}

/// A new selection opens at most one pane and closes none: a frame opens the
/// Frame panel if no panel of a frame is open, the page opens the Pages
/// panel, and an item opens the Item panel. A panel that the user closed
/// does not open. A change of the tab of the frame shows its panel, and a
/// new frame with a new tab opens the panel of the tab in place of Frame.
fn follow_selection(state: &mut AppState) {
    let selection = state.atlas.selection;
    let before = state.pad.atlas_selection.replace(selection);
    let dock = &mut state.pad.docks.atlas;
    let frame = matches!(selection, AtlasSelection::Frame(_));
    let tab = state.atlas.tab;
    let new_tab = frame && state.pad.atlas_tab.is_some_and(|t| t != tab);
    if before != Some(selection) {
        match selection {
            AtlasSelection::Frame(_) if new_tab && dock.is_open(Panel::from(tab)) => {
                dock.follow(Panel::from(tab));
            }
            AtlasSelection::Frame(_) if new_tab => dock.follow_grouped(Panel::from(tab)),
            AtlasSelection::Frame(_) => dock.follow_grouped(Panel::Properties),
            AtlasSelection::Page => dock.follow(Panel::Pages),
            AtlasSelection::Item(_) => dock.follow(Panel::Properties),
            AtlasSelection::None => {}
        }
        if !sheet_lowered(state) {
            state.pad.sheet.offset = 0.0;
        }
    } else if new_tab {
        dock.follow(Panel::from(tab));
    }
    state.pad.atlas_tab = Some(tab);
}

fn divider(ui: &egui::Ui, x: f32, card: Rect) {
    let line = Rect::from_center_size(pos2(x, card.center().y), vec2(1.0, 24.0));
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

fn top_row(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    super::workspace_card(ctx, state, controls, rects);
    widgets::edge_card(
        ctx,
        state.globe.backdrop(),
        "pad-actions",
        rects.actions,
        rects,
        |ui| {
            let card = ui.max_rect();
            let inset = geometry::actions_inset(rects.class);
            let at = |x: f32| {
                let min = pos2(card.left() + inset + x, card.top() + PAD);
                Rect::from_min_size(min, vec2(TOUCH, TOUCH))
            };
            let step = TOUCH + PAD;
            let can_undo = state.can_undo();
            if widgets::icon_button_at(ui, controls, at(0.0), "Undo", Icon::Undo, false, can_undo)
                .clicked()
            {
                state.undo();
            }
            let can_redo = state.can_redo();
            if widgets::icon_button_at(ui, controls, at(step), "Redo", Icon::Redo, false, can_redo)
                .clicked()
            {
                state.redo();
            }
            divider(ui, card.left() + inset + 2.0 * step + 4.5, card);
            let x = 2.0 * step + 9.0 + PAD;
            super::panels_button(ui, state, controls, at(x));
            if rects.class != WidthClass::Compact {
                super::dock_button(ui, state, controls, at(x + step));
            }
        },
    );
}

/// The rows of the tools in the footer of the sheet: the controls of the
/// tool above the tool strip.
fn footer(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let ctx = ui.ctx().clone();
    if state.measuring() {
        super::cell_card_in(ui, state, controls, rects);
    } else if let Some(place) = rects.brush.filter(|_| context_cells(state) > 0) {
        let mut row = super::row_at(ui, place);
        let cell = frame_cells(
            &mut super::row_in(&mut row, rects.row_grid, 0),
            state,
            controls,
        );
        selectable_menu(&ctx, state, controls, rects, cell);
    } else {
        state.pad.selectable = false;
    }
    strip_cells(&mut super::row_at(ui, rects.tools), state, controls, rects);
    widgets::set_cell_style(&ctx, widgets::CellStyle::default());
}

/// Opens the list of the Selectable cell at `cell`, while it is open.
fn selectable_menu(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    cell: Option<Rect>,
) {
    match cell {
        Some(cell) if state.pad.selectable => {
            super::selectable::menu(ctx, state, controls, rects, cell);
        }
        _ => state.pad.selectable = false,
    }
}

/// The controls of the tool. With the Frame tool, an item tool, and the
/// Select tool outside an entered frame, the switch that snaps a frame to
/// the layout of the page, the switch of the layout grid, and with a
/// selection "Delete selection" and Deselect, and then Cut, Copy, and
/// Paste. With the Vertex tool, the two
/// switches, and with a frame "Delete vertex" and Deselect. In an entered
/// frame, Selectable, Add, "Exit frame", and with selected features
/// Deselect. With the Pan tool or the Move tool and a selection, Deselect. Returns the place
/// of the Selectable cell.
pub(crate) fn frame_cells(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
) -> Option<Rect> {
    let tool = state.atlas.tool;
    let entered = state.atlas.entered.is_some();
    let mut selectable_cell = None;
    let on = state.atlas.snap;
    let label = super::SNAP;
    let places = match tool {
        AtlasTool::Frame | AtlasTool::Furniture(_) => true,
        AtlasTool::Select => !entered,
        _ => false,
    };
    if (places || tool == AtlasTool::Vertex)
        && widgets::tool_cell(ui, controls, SNAP_TO_LAYOUT, label, Icon::Magnet, on, true).clicked()
    {
        state.atlas.snap = !on;
    }
    let grid = state.doc.project.atlas.grid.on;
    if (places || tool == AtlasTool::Vertex)
        && widgets::tool_cell(ui, controls, GRID, GRID, Icon::LayoutGrid, grid, true).clicked()
    {
        atlas::edit_grid(state, |g| g.on = !grid);
    }
    if tool == AtlasTool::Select && entered {
        selectable_cell = Some(super::selectable::cell(ui, state, controls));
        let (name, add) = (select::ADD_TO_SELECTION, state.select_add);
        if widgets::tool_cell(ui, controls, name, "Add", Icon::Plus, add, true).clicked() {
            state.select_add = !add;
        }
        let name = EXIT_FRAME;
        if widgets::tool_cell(ui, controls, name, "Exit", Icon::Back, false, true).clicked() {
            atlas::exit_frame(state);
        }
    }
    if tool == AtlasTool::Vertex {
        if !can_deselect(state) {
            return selectable_cell;
        }
        let (name, can) = (super::DELETE_VERTEX, atlas::can_delete_vertices(state));
        if widgets::tool_cell(ui, controls, name, "Delete", Icon::Delete, false, can).clicked() {
            atlas::delete_vertices(state);
        }
    } else if places && can_delete(state) {
        let name = select::DELETE;
        if widgets::tool_cell(ui, controls, name, "Delete", Icon::Trash, false, true).clicked() {
            atlas::delete_selection(state);
        }
    }
    let name = super::DESELECT;
    if can_deselect(state)
        && widgets::tool_cell(ui, controls, name, name, Icon::Close, false, true).clicked()
    {
        if matches!(tool, AtlasTool::Vertex | AtlasTool::Select) {
            atlas::deselect(state);
        } else {
            atlas::clear_selection(state);
        }
    }
    if places {
        clip_cells(ui, state, controls);
    }
    selectable_cell
}

/// Cut and Copy while a frame or an item is selected, and Paste while the
/// app holds a copy.
fn clip_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let ctx = ui.ctx().clone();
    if can_delete(state) {
        if widgets::tool_cell(ui, controls, CUT, CUT, Icon::Cut, false, true).clicked() {
            clip::cut(&ctx, state);
        }
        if widgets::tool_cell(ui, controls, COPY, COPY, Icon::Copy, false, true).clicked() {
            clip::copy(&ctx, state);
        }
    }
    if can_paste(state)
        && widgets::tool_cell(ui, controls, PASTE, PASTE, Icon::Paste, false, true).clicked()
    {
        clip::paste(state);
    }
}

/// Paste shows in the context strip of the tools of "Delete selection"
/// while the app holds a copied frame or item.
fn can_paste(state: &AppState) -> bool {
    let places = match state.atlas.tool {
        AtlasTool::Frame | AtlasTool::Furniture(_) => true,
        AtlasTool::Select => state.atlas.entered.is_none(),
        _ => false,
    };
    places && state.atlas.can_paste()
}

/// "Delete selection" shows in the context strip of the Frame tool, an item
/// tool, and the Select tool outside an entered frame while a frame or an
/// item is selected.
fn can_delete(state: &AppState) -> bool {
    match state.atlas.tool {
        AtlasTool::Frame | AtlasTool::Furniture(_) => atlas::has_selection(state),
        AtlasTool::Select => state.atlas.entered.is_none() && atlas::has_selection(state),
        _ => false,
    }
}

/// Deselect shows in the context strip while the tool has something to
/// clear.
fn can_deselect(state: &AppState) -> bool {
    let features = !state.feature_selection.is_empty();
    match state.atlas.tool {
        AtlasTool::Vertex => state.atlas.frame().is_some(),
        AtlasTool::Frame | AtlasTool::Furniture(_) | AtlasTool::Pan | AtlasTool::Move => {
            atlas::has_selection(state)
        }
        AtlasTool::Select if state.atlas.entered.is_some() => features,
        AtlasTool::Select => atlas::has_selection(state) || features,
        _ => false,
    }
}

/// The number of cells of the context strip. Zero: the tool has no context
/// strip. Snap and Grid always show with the Frame tool, an item tool, the
/// Vertex tool, and the Select tool outside an entered frame.
fn context_cells(state: &AppState) -> usize {
    let deselect = usize::from(can_deselect(state));
    match state.atlas.tool {
        AtlasTool::Vertex => 2 + 2 * deselect,
        AtlasTool::Frame | AtlasTool::Furniture(_) => 2 + clip_and_delete(state) + deselect,
        AtlasTool::Pan | AtlasTool::Move => deselect,
        AtlasTool::Select if state.atlas.entered.is_some() => 3 + deselect,
        AtlasTool::Select => 2 + clip_and_delete(state) + deselect,
        _ => 0,
    }
}

/// The number of cells of Cut, Copy, Paste, and "Delete selection".
fn clip_and_delete(state: &AppState) -> usize {
    3 * usize::from(can_delete(state)) + usize::from(can_paste(state))
}

/// The cells of the tool strip, in a row that fills `ui`.
fn strip_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let mut ui = super::row_in(ui, rects.grid, 0);
    if rects.tool_cells < TOOL_CELLS {
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut ui, |ui| tool_cells(ui, state, controls));
    } else {
        tool_cells(&mut ui, state, controls);
    }
}

/// The cells of the tools: Frame, Furniture, Select, Vertex, Pan, Move,
/// and Measure.
pub(crate) fn tool_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    frame_cell(ui, state, controls);
    furniture_cell(ui, state, controls);
    for (name, label, icon, tool) in [
        (select::TOOL, select::TOOL, Icon::Select, AtlasTool::Select),
        (VERTEX, VERTEX, Icon::Vertex, AtlasTool::Vertex),
        (super::PAN, super::PAN, Icon::Hand, AtlasTool::Pan),
        (MOVE, MOVE, Icon::Move, AtlasTool::Move),
        (
            super::MEASURE,
            super::MEASURE,
            Icon::Measure,
            AtlasTool::Measure,
        ),
    ] {
        let active = state.atlas.tool == tool;
        let flyouts = &mut state.pad.flyouts;
        if super::flyout::tool(ui, controls, flyouts, None, name, label, icon, active, None) {
            state.atlas.tool = tool;
        }
    }
}

/// The Frame cell. A tap chooses the Frame tool, and a tap while the Frame
/// tool is on or a hold opens its list: Frame and "Map from region".
fn frame_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let active = state.atlas.tool == AtlasTool::Frame;
    let flyouts = &mut state.pad.flyouts;
    let key = Some(Flyout::Frame);
    let (name, label) = (FRAME_TOOL, FRAME_ROW);
    if flyout::tool(
        ui,
        controls,
        flyouts,
        key,
        name,
        label,
        Icon::Frame,
        active,
        None,
    ) {
        if active {
            flyouts.toggle(Flyout::Frame);
        } else {
            state.atlas.tool = AtlasTool::Frame;
            flyouts.open = None;
        }
    }
}

/// The icon of a kind of furniture.
pub fn kind_icon(kind: atlas::ItemKind) -> Icon {
    match kind {
        atlas::ItemKind::Text => Icon::TextCursor,
        atlas::ItemKind::Legend => Icon::Legend,
        atlas::ItemKind::ScaleBar => Icon::ScaleBar,
        atlas::ItemKind::NorthArrow => Icon::NorthArrow,
        atlas::ItemKind::ColorKey => Icon::ColorKey,
    }
}

/// The Furniture cell. It shows the kind of the tool while the tool is on,
/// and else the last kind that was chosen. A tap chooses that tool, and a
/// tap while the tool is on or a hold opens the list of the kinds.
fn furniture_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let current = match state.atlas.tool {
        AtlasTool::Furniture(kind) => Some(kind),
        _ => None,
    };
    if current.is_some() {
        state.pad.furniture_kind = current;
    }
    let face = state.pad.furniture_kind.unwrap_or(atlas::ItemKind::Text);
    let active = current.is_some();
    let flyouts = &mut state.pad.flyouts;
    let key = Some(Flyout::Furniture);
    if flyout::tool(
        ui,
        controls,
        flyouts,
        key,
        FURNITURE,
        face.name(),
        kind_icon(face),
        active,
        None,
    ) {
        if active {
            flyouts.toggle(Flyout::Furniture);
        } else {
            state.atlas.tool = AtlasTool::Furniture(face);
            flyouts.open = None;
        }
    }
}

/// The list of the Frame cell.
fn frame_flyout(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let choices = [
        Choice::new(FRAME_ROW, Icon::Frame, true),
        Choice::new(region::MAP_FROM_REGION, Icon::World, true),
    ];
    let current = (state.atlas.tool == AtlasTool::Frame).then_some(0);
    let backdrop = state.globe.backdrop();
    let flyouts = &mut state.pad.flyouts;
    match flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current) {
        Some(0) => state.atlas.tool = AtlasTool::Frame,
        Some(_) => region::start(state),
        None => {}
    }
}

/// The list of the Furniture cell.
fn furniture_flyout(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let kinds = atlas::ItemKind::ALL;
    let choices = kinds.map(|kind| Choice::new(kind.name(), kind_icon(kind), true));
    let current = (kinds.iter()).position(|&k| state.atlas.tool == AtlasTool::Furniture(k));
    let backdrop = state.globe.backdrop();
    let flyouts = &mut state.pad.flyouts;
    if let Some(i) = flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current) {
        state.atlas.tool = AtlasTool::Furniture(kinds[i]);
    }
}

/// The tool column: the tool cells, and below a divider the controls of
/// the tool.
fn tool_column(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    measuring: bool,
) {
    let context = rects.column_context;
    let mut selectable_cell = None;
    let backdrop = state.globe.backdrop();
    // In the rail, the controls of the tool are above the tools.
    super::column_card(ctx, backdrop, rects, |ui| {
        if !rects.rail {
            tool_cells(ui, state, controls);
        }
        if context {
            if !rects.rail {
                super::column_divider(ui);
            }
            if measuring {
                super::measure_cells(ui, state, controls);
            } else {
                selectable_cell = frame_cells(ui, state, controls);
            }
            if rects.rail {
                super::column_divider(ui);
            }
        }
        if rects.rail {
            tool_cells(ui, state, controls);
        }
    });
    selectable_menu(ctx, state, controls, rects, selectable_cell);
}

/// The button of the page card that opens the Pages panel.
pub const OPEN_PAGES: &str = "Open Pages";

/// The text of the page card, for example "Page 1 of 3".
pub fn page_pill_text(state: &AppState) -> String {
    let (index, count) = atlas::page_index(state);
    format!("Page {} of {count}", index + 1)
}

/// The card at the lower left of the canvas: the previous page, the place
/// of the open page in the atlas, and the next page. A tap on
/// the text opens the Pages panel. The result of the Measure tool is at the
/// right of the next page.
fn page_card(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let text = page_pill_text(state);
    let name = text_width(ctx, &text);
    let readout = state.measure_readout().unwrap_or_default();
    let pages = 2.0 * TOUCH + name + 2.0 * TAB_PAD + 2.0 * PAD;
    // On a compact screen, the pill is centered below the top row, and
    // the result of the Measure tool is an overlay below it.
    let (rect, extra) = if rects.top_overlay() {
        // The pill is centered over the space of the page.
        let center = page_space(rects).center().x;
        let rect = Rect::from_min_size(
            pos2(center - pages / 2.0, rects.column_top),
            vec2(pages, ROW),
        );
        if !readout.is_empty() {
            let left = rects.left_margin();
            let room = rects.screen.right() - rects.bands.right - MARGIN - left;
            let at = pos2(left, rect.bottom() + GAP);
            let backdrop = state.globe.backdrop();
            readout::text_capsule(
                ctx,
                backdrop,
                "pad-measure",
                at,
                room,
                &readout,
                rects.sheet,
            );
        }
        (rect, 0.0)
    } else {
        let Some(band) = rects.readout else {
            return;
        };
        let extra = match readout.is_empty() {
            true => 0.0,
            false => super::DIVIDER + readout::mono_width(ctx, &readout) + readout::READOUT_PAD,
        };
        let width = (pages + extra).min(band.width());
        let rect = Rect::from_min_size(pos2(band.left(), band.bottom() - ROW), vec2(width, ROW));
        (rect, extra)
    };
    let (index, count) = atlas::page_index(state);
    widgets::card(
        ctx,
        state.globe.backdrop(),
        "pad-pages",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        |ui| {
            let at = |x: f32| Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(TOUCH, TOUCH));
            let previous = at(rect.left() + PAD);
            let next = at(rect.left() + pages - PAD - TOUCH);
            let back = widgets::icon_button_at(
                ui,
                controls,
                previous,
                PREVIOUS_PAGE,
                Icon::Back,
                false,
                index > 0,
            );
            if back.clicked() {
                atlas::go_to_page(state, -1);
            }
            let on = index + 1 < count;
            if widgets::icon_button_at(ui, controls, next, NEXT_PAGE, Icon::Open, false, on)
                .clicked()
            {
                atlas::go_to_page(state, 1);
            }
            let middle = Rect::from_min_max(
                pos2(previous.right(), previous.top()),
                pos2(next.left(), next.bottom()),
            );
            let open = state.pad.shows(Panel::Pages);
            let button = widgets::hit(
                ui,
                controls,
                middle,
                OPEN_PAGES,
                egui::Sense::click(),
                true,
                Some(open),
            );
            if button.is_pointer_button_down_on() {
                let fill = middle.shrink(widgets::HIGHLIGHT_INSET);
                ui.painter()
                    .rect_filled(fill, widgets::control_radius(fill), theme::raise());
            }
            if button.clicked() {
                state.pad.open(Panel::Pages);
            }
            let at = middle.center();
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                &text,
                theme::body(),
                theme::text_color(),
            );
            if extra > 0.0 {
                divider(
                    ui,
                    rect.left() + pages + super::DIVIDER / 2.0 - PAD / 2.0,
                    rect,
                );
                let left = rect.left() + pages + super::DIVIDER;
                let place = Rect::from_min_max(
                    pos2(left, rect.top()),
                    pos2(rect.right() - readout::READOUT_PAD, rect.bottom()),
                );
                readout::paint_line(ui, place, &readout);
            }
        },
    );
}

/// Closes a menu when a touch starts outside it and outside its button.
fn pressed_outside(ctx: &egui::Context, menu: Rect, button: Rect) -> bool {
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    pressed.is_some_and(|pos| !menu.contains(pos) && !button.contains(pos))
}

fn workspace_menu(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let compact = rects.class == WidthClass::Compact;
    let rows = if compact { 4.0 } else { 2.0 };
    let rules = if compact { 2.0 } else { 0.0 };
    let size = vec2(
        geometry::MENU_WIDTH,
        2.0 * widgets::menu_inset().y + rows * panel_row() + rules * 13.0,
    );
    let rect = Rect::from_min_size(rects.menu, size);
    state.pad.menu_rect = Some(rect);
    if pressed_outside(ctx, rect, rects.workspace) {
        state.pad.menu = false;
    }
    let origin = rects.workspace.center().clamp(rect.min, rect.max);
    let backdrop = state.globe.backdrop();
    widgets::menu_card(ctx, backdrop, "pad-menu", rect, origin, |ui| {
        if widgets::text_row(ui, controls, WORKSPACES[0], 0.0, false, true).clicked() {
            state.workspace = Workspace::Globe;
            state.pad.menu = false;
        }
        if widgets::text_row(ui, controls, WORKSPACES[1], 0.0, true, true).clicked() {
            state.pad.menu = false;
        }
        if compact {
            rule(ui);
        }
        if compact && widgets::text_row(ui, controls, WORLDS_ROW, 0.0, false, true).clicked() {
            state.pad.menu = false;
            toggle_worlds(state);
        }
        if compact {
            rule(ui);
            if export_form_row(ui, state, controls) {
                state.pad.menu = false;
            }
        }
    });
}

/// The hint of a panel of a frame with no frame selected.
pub fn frame_hint(panel: Panel) -> &'static str {
    match panel {
        Panel::Projection => "Select a map frame to see its projection.",
        Panel::Layers => "Select a map frame to see its layers.",
        Panel::Labels => "Select a map frame to see its labels.",
        _ => "Select a map frame or an item to see its properties.",
    }
}

/// The name of the kind of the selected item, the subtitle of the
/// Properties pane.
pub fn item_name(state: &AppState) -> &'static str {
    let item = state.atlas.item();
    let rec = item.and_then(|id| state.doc.project.atlas.furniture(id));
    rec.map_or("Item", |r| atlas::ItemKind::of(&r.item).name())
}

fn no_back(_: &mut AppState) {}

fn no_rows(_: &mut egui::Ui, _: &mut AppState, _: &mut Controls) {}

fn muted(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).color(theme::mute()));
}

/// The first page of a panel of a frame: the rows of `rows`.
fn tab_head(
    panel: Panel,
    key: &'static str,
    id: vale_store::FrameId,
    rows: fn(&mut egui::Ui, &mut AppState, &mut Controls, vale_store::FrameId),
) -> Head {
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        rows(ui, state, controls, id);
    };
    PageParts::new(key, frame_title(panel), None).head(panel, no_back, no_rows, body)
}

fn frame_title(panel: Panel) -> &'static str {
    match panel {
        Panel::Projection => FRAME_TABS[1],
        Panel::Layers => FRAME_TABS[2],
        Panel::Labels => FRAME_TABS[3],
        _ => PROPERTIES,
    }
}

/// The page that the pane of a panel of the Atlas shows. `None`: the panel
/// is a panel of the World workspace too.
pub(super) fn head(state: &mut AppState, panel: Panel) -> Option<Head> {
    let frame = state.atlas.frame();
    let frame_head = match (panel, frame) {
        (Panel::Properties, Some(id)) => {
            if state.atlas.open_map_styles().is_some() {
                map_style_head(state, id)
            } else if state.atlas.open_grid().is_some() {
                super::grid_labels::head(state, id)
            } else if state.atlas.open_edge().is_some() {
                super::edge_labels::head(state, id)
            } else if let Some((_, page)) = state.atlas.open_frame_break() {
                super::frame_break::head(state, id, page)
            } else if let Some(feature) = state.atlas.open_feature() {
                Some(feature_head(id, feature))
            } else if state.layout == crate::ui::Layout::Desktop {
                let rows = crate::ui::desk::atlas::frame_rows;
                Some(tab_head(panel, "pad-atlas-frame", id, rows))
            } else {
                Some(tab_head(panel, "pad-atlas-frame", id, frame_tab))
            }
        }
        (Panel::Projection, Some(id)) => {
            Some(tab_head(panel, "pad-atlas-projection", id, projection_tab))
        }
        (Panel::Layers, Some(id)) => match open_layer(state) {
            Some(_) => layer_head(state, id),
            None => Some(tab_head(panel, "pad-atlas-layers", id, layers_tab)),
        },
        (Panel::Labels, Some(id)) => match super::labels::open_class(state) {
            Some(_) => super::labels::class_head(state, id),
            None if state.atlas.open_weights().is_some() => super::labels::weights_head(state, id),
            None => {
                let mut head = tab_head(panel, "pad-atlas-labels", id, super::labels::tab);
                head.buttons = super::labels::class_group_buttons(state, id);
                Some(head)
            }
        },
        _ => None,
    };
    // With an item selected, Properties shows the settings of the item.
    let item = state.atlas.item();
    if panel == Panel::Properties
        && let Some(mut head) = item.and_then(|id| super::furniture::head(state, id))
    {
        head.summary = Some(item_name(state).to_owned());
        return Some(head);
    }
    let mut head = match panel {
        Panel::Properties | Panel::Projection | Panel::Layers | Panel::Labels => frame_head
            .unwrap_or_else(|| {
                let hint = frame_hint(panel);
                let body = move |ui: &mut egui::Ui, _: &mut AppState, _: &mut Controls| {
                    muted(ui, hint);
                };
                let parts = PageParts::new("pad-atlas-hint", frame_title(panel), None);
                parts.head(panel, no_back, no_rows, body)
            }),
        Panel::Pages => {
            let parts = PageParts::new("pad-atlas-page", super::panels_menu::PAGES, None);
            let mut head = parts.head(panel, no_back, no_rows, page_body);
            let (index, _) = atlas::page_index(state);
            head.summary = Some(format!("Page {}", index + 1));
            head
        }
        _ => return None,
    };
    // The panes of a frame show the name of its map.
    if let Some(id) = frame
        && panes::FRAME_PANELS.contains(&panel)
    {
        let atlas = &state.doc.project.atlas;
        let map = atlas.frame(id).and_then(|f| atlas.map(f.map));
        head.summary = map.map(|m| m.name.clone());
    }
    Some(head)
}

/// A segmented control that fills the width of the panel, with a name for
/// each choice that differs from its label. Each item is a name, a label,
/// and the enabled state.
pub(crate) fn named_tabs(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    items: &[(&str, &str, bool)],
    active: usize,
) -> Option<usize> {
    let names: Vec<&str> = items.iter().map(|&(name, _, _)| name).collect();
    let labels: Vec<&str> = items.iter().map(|&(_, label, _)| label).collect();
    let (field, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), egui::Sense::hover());
    let enabled = |i: usize| items[i].2;
    widgets::segmented_named_at(ui, controls, field, &labels, &names, Some(active), enabled)
}

fn frame_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
) {
    let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::section(ui, None, |ui| {
        let map = state.doc.project.atlas.map(frame.map);
        let mut name = map.map_or_else(String::new, |m| m.name.clone());
        if widgets::text_field(ui, controls, MAP_NAME, "Name", None, &mut name, true).changed() {
            atlas::rename_map(state, id, &name);
        }
        map_style_rows(ui, state, controls, id, frame.map);
    });
    widgets::section(ui, Some(FRAME_SECTION), |ui| {
        let polygon = matches!(frame.shape, FrameShape::Polygon(_));
        let shapes = [RECTANGLE, POLYGON];
        if let Some(chosen) =
            widgets::choice_row(ui, controls, SHAPE, &shapes, Some(usize::from(polygon)))
        {
            atlas::set_polygon(state, id, chosen == 1);
        }
        if polygon && widgets::button_row(ui, controls, ADD_HOLE, true).clicked() {
            atlas::add_hole(state, id);
        }
        super::frame_break::row(ui, state, controls, &frame);
        if widgets::text_row(ui, controls, EDIT_ON_GLOBE, 0.0, false, true).clicked() {
            state.show_map_on_globe(frame.map);
        }
    });
    widgets::section(ui, Some(POSITION), |ui| {
        position_rows(ui, state, controls, &frame);
    });
    widgets::section(ui, Some(LINES_AND_GRIDS), |ui| {
        for feature in FEATURES {
            let value = if feature_on(&frame, feature) {
                "On"
            } else {
                "Off"
            };
            if widgets::open_row(ui, controls, feature_name(feature), value).clicked() {
                state.atlas.feature = Some((id, feature));
            }
        }
    });
}

/// The scale, the center, the fit buttons, and the rotation of a frame.
fn position_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let keys = Keys::Number;
    let shown = math::scale_text(frame.scale);
    let valid = |text: &str| math::parse_scale(text).is_some();
    if let Some(scale) = widgets::key_field(ui, controls, SCALE, SCALE, "", &shown, keys, valid)
        .as_deref()
        .and_then(math::parse_scale)
    {
        atlas::set_scale(state, id, scale);
    }
    keypad_below(ui, controls, SCALE);
    let [lon, lat] = frame.center;
    let degrees = |text: &str| math::parse_degrees(text);
    let shown = math::lon_text(lon);
    let typed = widgets::key_field(ui, controls, LONGITUDE, LONGITUDE, "", &shown, keys, |t| {
        degrees(t).is_some()
    });
    if let Some(lon) = typed.as_deref().and_then(degrees) {
        atlas::set_longitude(state, id, lon);
    }
    keypad_below(ui, controls, LONGITUDE);
    let shown = math::lat_text(lat);
    let typed = widgets::key_field(ui, controls, LATITUDE, LATITUDE, "", &shown, keys, |t| {
        degrees(t).is_some_and(|v| v.abs() <= 90.0)
    });
    if let Some(lat) = typed.as_deref().and_then(degrees) {
        atlas::set_latitude(state, id, lat);
    }
    keypad_below(ui, controls, LATITUDE);
    let fits = [CENTER_MAP, FIT_MAP_TO_FRAME, FIT_FRAME_TO_MAP].map(|n| (n, n));
    match widgets::plain_cells(ui, controls, &fits) {
        Some(0) => atlas::center_map(state, id),
        Some(1) => atlas::fit_map(state, id),
        Some(2) => atlas::fit_frame(state, id),
        _ => {}
    }
    let rotation = format!("{:.0}°", frame.rotation);
    if widgets::open_row(ui, controls, ROTATION, &rotation).clicked() {
        state.atlas.feature = Some((id, FrameFeature::Rotation));
    }
}

/// The line features of a frame, in the order of their rows.
const FEATURES: [FrameFeature; 5] = [
    FrameFeature::Graticule,
    FrameFeature::Neatline,
    FrameFeature::WorldOutline,
    FrameFeature::Border,
    FrameFeature::ReferenceGrid,
];

/// The name of the row and of the page of a feature.
pub fn feature_name(feature: FrameFeature) -> &'static str {
    match feature {
        FrameFeature::Rotation => ROTATION,
        FrameFeature::Graticule => GRATICULE,
        FrameFeature::Neatline => NEATLINE,
        FrameFeature::WorldOutline => WORLD_OUTLINE,
        FrameFeature::Border => BORDER,
        FrameFeature::ReferenceGrid => REFERENCE_GRID,
    }
}

fn feature_on(frame: &vale_store::FrameRecord, feature: FrameFeature) -> bool {
    match feature {
        FrameFeature::Rotation => true,
        FrameFeature::Graticule => frame.graticule.on,
        FrameFeature::Neatline => frame.neatline.on,
        FrameFeature::WorldOutline => frame.world_outline.on,
        FrameFeature::Border => frame.border.on,
        FrameFeature::ReferenceGrid => frame.border.grid,
    }
}

/// The page of a setting of frame `id`. The page of the rotation has the
/// dial. The page of a line feature has its switch, and its rows while it
/// is on.
fn feature_head(id: vale_store::FrameId, feature: FrameFeature) -> Head {
    let back_to = |state: &mut AppState| state.atlas.feature = None;
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::section(ui, None, |ui| {
            feature_rows(ui, state, controls, &frame, feature);
        });
    };
    let name = feature_name(feature);
    let parts = PageParts::new("pad-atlas-frame-feature", name, Some(PROPERTIES));
    parts.head(Panel::Properties, back_to, no_rows, body)
}

fn feature_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
    feature: FrameFeature,
) {
    let id = frame.id;
    let name = feature_name(feature);
    if feature == FrameFeature::Rotation {
        let mut rotation = frame.rotation as f32;
        if widgets::compass_row(ui, controls, ROTATION, ROTATION, &mut rotation) {
            atlas::set_rotation(state, id, f64::from(rotation));
        }
        return;
    }
    let mut on = feature_on(frame, feature);
    if widgets::switch_row(ui, controls, name, name, &mut on) {
        match feature {
            FrameFeature::Rotation => {}
            FrameFeature::Graticule => atlas::set_graticule(state, id, on),
            FrameFeature::Neatline => atlas::set_neatline(state, id, on),
            FrameFeature::WorldOutline => atlas::set_world_outline(state, id, on),
            FrameFeature::Border => atlas::set_border(state, id, on),
            FrameFeature::ReferenceGrid => atlas::set_border_grid(state, id, on),
        }
    }
    if !feature_on(frame, feature) {
        return;
    }
    match feature {
        FrameFeature::Rotation => {}
        FrameFeature::Graticule => graticule_rows(ui, state, controls, frame),
        FrameFeature::Neatline => neatline_rows(ui, state, controls, frame),
        FrameFeature::WorldOutline => world_outline_rows(ui, state, controls, frame),
        FrameFeature::Border => border_rows(ui, state, controls, frame),
        FrameFeature::ReferenceGrid => reference_grid_rows(ui, state, controls, frame),
    }
}

/// The rows of the reference grid of a frame: the columns, and the row
/// that opens the Grid labels page.
pub(crate) fn reference_grid_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let active = GridColumns::ALL
        .iter()
        .position(|c| *c == frame.border.grid_columns);
    if let Some(i) = widgets::choice_row(ui, controls, GRID_COLUMNS, &GRID_COLUMN_NAMES, active) {
        atlas::set_grid_columns(state, id, GridColumns::ALL[i]);
    }
    let summary = super::grid_labels::summary(&frame.border.grid_text);
    if widgets::open_row(ui, controls, super::grid_labels::GRID_LABELS, &summary).clicked() {
        state.atlas.grid = Some(id);
        state.atlas.grid_page = None;
    }
}

/// The Map style row of a map, which opens the Map style page, and the
/// buttons of a map with local changes.
pub(crate) fn map_style_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
    map: MapId,
) {
    let name = (state.doc.project.atlas.style_of(map)).map(|s| s.name.clone());
    let edited = !state.doc.local_changes(map).is_empty();
    let value = match &name {
        Some(name) if edited => edited_value(name),
        Some(name) => name.clone(),
        None => NO_MAP_STYLE.to_owned(),
    };
    if widgets::open_row(ui, controls, MAP_STYLE, &value).clicked() {
        state.atlas.map_styles = Some(id);
        state.atlas.map_style_list = Default::default();
    }
    if edited {
        if widgets::button_row(ui, controls, UPDATE_MAP_STYLE, true).clicked() {
            state.update_map_style(map);
        }
        if widgets::button_row(ui, controls, RESET_TO_MAP_STYLE, true).clicked() {
            state.reset_to_map_style(map);
        }
    }
    ui.add_space(6.0);
}

/// The Map style page of frame `id`: "None" and each map style, with a
/// check on the map style of the map. A tap links the map style. A swipe to
/// the right selects a map style, and a swipe to the left shows its Rename
/// and Delete buttons. Below them is "Save as map style…".
pub(super) fn map_style_head(state: &mut AppState, id: vale_store::FrameId) -> Option<Head> {
    let map = state.doc.project.atlas.frame(id)?.map;
    let back_to = |state: &mut AppState| {
        state.atlas.map_styles = None;
        state.atlas.map_style_list = Default::default();
    };
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        map_style_body(ui, state, controls, map);
    };
    let parts = PageParts::new("pad-atlas-map-style", MAP_STYLE, Some(PROPERTIES));
    let mut head = parts.head(Panel::Properties, back_to, no_rows, body);
    let picked = state.atlas.map_style_list.picked.len();
    let count = state.doc.project.atlas.map_styles.len();
    let buttons = list::group_buttons(picked, count, &[], Some(DELETE_MAP_STYLES));
    head.buttons = buttons.map(|buttons| super::PageButtons {
        buttons,
        act: Box::new(map_style_group),
    });
    Some(head)
}

/// Does the action of a header button of the selected map styles.
fn map_style_group(state: &mut AppState, name: &'static str) {
    let keys: Vec<_> = (state.doc.project.atlas.map_styles.iter())
        .map(|s| s.id)
        .collect();
    let list = &mut state.atlas.map_style_list;
    if let Some(list::Group::Delete(ids)) =
        list::group_action(list, &keys, name, Some(DELETE_MAP_STYLES))
    {
        state.delete_map_styles(&ids);
    }
}

fn map_style_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, map: MapId) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let doc_atlas = &state.doc.project.atlas;
    let linked = doc_atlas.map(map).and_then(|m| m.style);
    let styles: Vec<list::Row<MapStyleId>> = (doc_atlas.map_styles.iter())
        .map(|s| list::Row {
            label: map_style_row(&s.name),
            on: linked == Some(s.id),
            rename: true,
            delete: true,
            ..list::Row::new(s.id, s.name.clone())
        })
        .collect();
    // None is a list of its own, with no gestures.
    let none = list::Row {
        label: NO_MAP_STYLE_ROW.to_owned(),
        on: linked.is_none(),
        ..list::Row::new((), NO_MAP_STYLE)
    };
    let mut gestures = list::ListState::default();
    let spec = list::Spec::default();
    let rows = [none];
    let events = list::show(
        ui,
        controls,
        &mut gestures,
        spec,
        &rows,
        |ui, controls, cell, _| {
            let look = list::Look {
                text: NO_MAP_STYLE,
                check: Some(linked.is_none()),
                ..list::Look::default()
            };
            list::draw(ui, controls, cell, &look)
        },
    );
    if events.contains(&list::Event::Tap(())) && linked.is_some() {
        state.atlas.map_style_list.shut();
        state.set_map_style_link(map, None);
    }

    let rows = styles;
    let list = &mut state.atlas.map_style_list;
    let renamed = list.rename.as_ref().map(|r| r.0);
    let others: Vec<&str> = (rows.iter())
        .filter(|r| Some(r.key) != renamed)
        .map(|r| r.name.as_str())
        .collect();
    let valid = |name: &str| list::not_blank(name) && !others.contains(&name.trim());
    let spec = list::Spec {
        select: true,
        field: MAP_STYLE_NAME,
        valid: &valid,
        ..list::Spec::default()
    };
    let events = list::show(ui, controls, list, spec, &rows, |ui, controls, cell, i| {
        let look = list::Look {
            text: &rows[i].name,
            check: Some(rows[i].on),
            ..list::Look::default()
        };
        list::draw(ui, controls, cell, &look)
    });
    for event in events {
        match event {
            list::Event::Tap(style) if linked != Some(style) => {
                state.set_map_style_link(map, Some(style));
            }
            list::Event::Rename(style, name) => {
                atlas::rename_map_style(state, style, &name);
            }
            list::Event::Delete(style) => state.delete_map_style(style),
            _ => {}
        }
    }
    ui.add_space(14.0);
    if widgets::button_row(ui, controls, SAVE_AS_MAP_STYLE, true).clicked() {
        // The row of the new map style is its name field.
        let made = state.save_as_map_style(map);
        let name =
            made.and_then(|id| Some((id, state.doc.project.atlas.map_style(id)?.name.clone())));
        let list = &mut state.atlas.map_style_list;
        list.shut();
        list.rename = name;
    }
}

/// The rows of the graticule of a frame: the interval, the color, the
/// width, and the edge labels. The interval stepper shows the interval
/// that the frame draws, and its buttons set the interval by hand. A tap on the color opens a color
/// picker below it.
pub(crate) fn graticule_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let g = &frame.graticule;
    let Some((drawn, auto)) = atlas::graticule_intervals(state, id) else {
        return;
    };
    let mut automatic = g.interval.is_none();
    if widgets::switch_row(ui, controls, AUTO_INTERVAL, AUTO_INTERVAL, &mut automatic) {
        atlas::set_graticule_interval(state, id, (!automatic).then_some(auto));
    }
    let last = INTERVALS.len() - 1;
    let index = INTERVALS
        .iter()
        .position(|i| *i >= drawn * (1.0 - 1e-9))
        .unwrap_or(last);
    let range = INTERVALS[0]..=INTERVALS[last];
    let interval = Number::new(INTERVAL, INTERVALS[index], range)
        .choices(&INTERVALS)
        .unit("°")
        .text(interval_text)
        .stepper(ui, controls);
    if let Some(chosen) = interval
        && g.interval != Some(chosen)
    {
        atlas::set_graticule_interval(state, id, Some(chosen));
    }

    let pages = &mut state.pad.color_page;
    let key = ("graticule_color", id);
    if let Some(color) =
        widgets::color_field(ui, controls, pages, GRATICULE_COLOR, key, g.color, true)
    {
        atlas::set_graticule_color(state, id, color);
    }

    if let Some(w) = Number::new(GRATICULE_WIDTH, g.width, Graticule::WIDTHS)
        .step(0.1)
        .unit("pt")
        .stepper(ui, controls)
    {
        atlas::set_graticule_width(state, id, w);
    }

    let summary = super::edge_labels::summary(g);
    if widgets::open_row(ui, controls, super::edge_labels::EDGE_LABELS, summary).clicked() {
        state.atlas.edge = Some(id);
        state.atlas.edge_styles = false;
    }
}

/// The rows of the neatline of a frame: the color and the width. A tap on the
/// color opens its picker page.
pub(crate) fn neatline_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let b = &frame.neatline;
    let pages = &mut state.pad.color_page;
    let key = ("neatline_color", id);
    if let Some(color) =
        widgets::color_field(ui, controls, pages, NEATLINE_COLOR, key, b.color, true)
    {
        atlas::set_neatline_color(state, id, color);
    }

    if let Some(w) = Number::new(NEATLINE_WIDTH, b.width, Neatline::WIDTHS)
        .nice()
        .step(0.05)
        .unit("pt")
        .stepper(ui, controls)
    {
        atlas::set_neatline_width(state, id, w);
    }
}

/// The rows of the world outline of a frame: the color and the width. A tap
/// on the color opens its picker page.
pub(crate) fn world_outline_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let b = &frame.world_outline;
    let pages = &mut state.pad.color_page;
    let key = ("world_outline_color", id);
    if let Some(color) =
        widgets::color_field(ui, controls, pages, WORLD_OUTLINE_COLOR, key, b.color, true)
    {
        atlas::set_world_outline_color(state, id, color);
    }

    if let Some(w) = Number::new(WORLD_OUTLINE_WIDTH, b.width, Neatline::WIDTHS)
        .nice()
        .step(0.05)
        .unit("pt")
        .stepper(ui, controls)
    {
        atlas::set_world_outline_width(state, id, w);
    }
}

/// The rows of the border of a frame: the style, the colors, the width,
/// the distance, and the stroke.
pub(crate) fn border_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let (id, b) = (frame.id, &frame.border);
    let active = BorderStyle::ALL.iter().position(|s| *s == b.style);
    if let Some(i) = widgets::choice_row(ui, controls, BORDER_STYLE, &BORDER_STYLES, active) {
        atlas::set_border_style(state, id, BorderStyle::ALL[i]);
    }
    let first = ClassColor::Border(false);
    if let Some(c) = text_style::rgba_rows(ui, state, controls, BORDER_COLOR, first, b.color) {
        atlas::set_border_color(state, id, false, c);
    }
    if b.style == BorderStyle::Graduated {
        let second = ClassColor::Border(true);
        if let Some(c) = text_style::rgba_rows(ui, state, controls, SECOND_COLOR, second, b.color2)
        {
            atlas::set_border_color(state, id, true, c);
        }
    }
    let mm = |name, value, range, step| Number::new(name, value, range).step(step).unit("mm");
    if let Some(w) = mm(BORDER_WIDTH, b.width_mm, Border::WIDTHS, 0.05)
        .nice()
        .stepper(ui, controls)
    {
        atlas::set_border_width(state, id, w);
    }
    let distance = |name, d| mm(name, d, Border::DISTANCES, 0.5);
    let mut by_side = atlas::border_by_side(state, b);
    if !by_side {
        let d = b.distances_mm[0];
        if let Some(d) = distance(BORDER_DISTANCE, d).stepper(ui, controls) {
            atlas::set_border_distance(state, id, None, d);
        }
    }
    if widgets::switch_row(
        ui,
        controls,
        DISTANCE_BY_SIDE,
        DISTANCE_BY_SIDE,
        &mut by_side,
    ) {
        atlas::set_border_by_side(state, id, by_side);
    }
    if atlas::border_by_side(state, b) {
        for (i, name) in SIDE_DISTANCES.into_iter().enumerate() {
            if let Some(d) = distance(name, b.distances_mm[i]).stepper(ui, controls) {
                atlas::set_border_distance(state, id, Some(i), d);
            }
        }
    }

    if let Some(g) = mm(BORDER_GAP, b.gap_mm, Border::GAPS, 0.25).stepper(ui, controls) {
        atlas::set_border_gap(state, id, g);
    }

    let mut stroke = b.stroke;
    if widgets::switch_row(ui, controls, BORDER_STROKE, BORDER_STROKE, &mut stroke) {
        atlas::set_border_stroke(state, id, stroke);
    }
    if b.stroke {
        let which = ClassColor::BorderStroke;
        if let Some(c) =
            text_style::rgba_rows(ui, state, controls, STROKE_COLOR, which, b.stroke_color)
        {
            atlas::set_border_stroke_color(state, id, c);
        }
        if let Some(w) = Number::new(STROKE_WIDTH, b.stroke_width, Border::STROKE_WIDTHS)
            .nice()
            .step(0.05)
            .unit("pt")
            .stepper(ui, controls)
        {
            atlas::set_border_stroke_width(state, id, w);
        }
    }
}

/// The collections of the map of a frame as cards, from the top of the
/// stack of the map, with the layer switches of the map.
pub(crate) fn layers_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
) {
    let Some(map) = state.doc.project.atlas.frame(id).map(|f| f.map) else {
        return;
    };
    if state.doc.project.layers().is_empty() {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(NO_LAYERS).color(theme::mute()));
        return;
    }
    let view = super::collection::View::Map(map);
    let open = super::collection::cards(ui, state, controls, view);
    if let Some(layer) = open {
        state.select_vector(layer);
        state.atlas.layer = Some((id, layer));
        state.atlas.layer_page = None;
        state.pad.rules = Default::default();
        state.pad.style = Default::default();
    }
}

/// The map of the selected frame while its Layers tab shows the
/// collections of the map, and not the panel of a layer.
pub(super) fn layers_map(state: &AppState) -> Option<vale_store::MapId> {
    let id = state.atlas.frame()?;
    if open_layer(state).is_some() {
        return None;
    }
    state.doc.project.atlas.frame(id).map(|f| f.map)
}

/// The layer whose panel the Layers tab of the selected frame shows.
fn open_layer(state: &AppState) -> Option<vale_store::LayerId> {
    let layer = state.atlas.open_layer()?;
    state.doc.layer_style(layer)?;
    Some(layer)
}

/// The panel of a layer in the Layers tab of frame `id`: the switch between
/// the style of the layer and the style of the map of the frame, and the
/// style section with its pages.
fn layer_head(state: &mut AppState, id: vale_store::FrameId) -> Option<Head> {
    use super::Page;
    let layer = open_layer(state)?;
    if state.doc.entry(layer).is_none() {
        if let Some(raster) = state.doc.layer(layer).and_then(|l| l.raster()) {
            return raster_head(state, id, layer, raster);
        }
        return look_head(state, id, layer);
    }
    let (map, scale) = (state.doc.project.atlas.frame(id)).map(|f| (f.map, f.scale))?;
    let name = state.doc.layer(layer)?.name.clone();
    let rules = state.doc.map_style(map, layer)?.style.rules;
    let page = match state.atlas.layer_page {
        Some(
            Page::Rule(i)
            | Page::Symbols(i)
            | Page::MarkerShape(i)
            | Page::MarkerFill(i)
            | Page::DashPattern(Some(i)),
        ) if i >= rules.len() => None,
        Some(
            Page::Rule(_)
            | Page::Symbols(_)
            | Page::MarkerShape(_)
            | Page::MarkerFill(_)
            | Page::DashPattern(Some(_)),
        ) => state.atlas.layer_page,
        Some(Page::DashPattern(None)) if !state.pad.rules.picked(layer).is_empty() => {
            state.atlas.layer_page
        }
        Some(Page::Classify | Page::Ramps | Page::RampLabels(_) | Page::Mask) => {
            state.atlas.layer_page
        }
        Some(Page::RampEditor) if state.ramp_draft.is_some() => state.atlas.layer_page,
        Some(Page::Table) => state.atlas.layer_page,
        Some(Page::Rules) if !state.pad.rules.picked(layer).is_empty() => state.atlas.layer_page,
        _ => None,
    };
    state.atlas.layer_page = page;
    let rule_name = match page {
        Some(
            Page::Rule(i)
            | Page::Symbols(i)
            | Page::MarkerShape(i)
            | Page::MarkerFill(i)
            | Page::DashPattern(Some(i)),
        ) => rules[i].name.clone(),
        Some(Page::Rules | Page::DashPattern(None)) => super::rules::selection_title(state, layer),
        _ => String::new(),
    };
    let (key, title, back) = match page {
        Some(Page::Symbols(_)) => ("pad-atlas-symbols", super::rules::SYMBOLS, &*rule_name),
        Some(Page::MarkerShape(_)) => (
            "pad-atlas-marker-shape",
            super::rules::MARKER_SHAPE,
            &*rule_name,
        ),
        Some(Page::MarkerFill(_)) => ("pad-atlas-marker-fill", super::rules::FILL, &*rule_name),
        Some(Page::DashPattern(_)) => {
            ("pad-atlas-dash-pattern", super::rules::PATTERN, &*rule_name)
        }
        Some(Page::Classify) => ("pad-atlas-classify", super::classify::TITLE, name.as_str()),
        Some(Page::Mask) => ("pad-atlas-mask", super::rules::MASK, name.as_str()),
        Some(Page::Ramps) => (
            "pad-atlas-classify-ramps",
            super::raster::COLOR_RAMPS,
            super::classify::TITLE,
        ),
        Some(Page::RampLabels(_)) => (
            "pad-atlas-classify-ramp-labels",
            super::raster::LABELS,
            super::raster::COLOR_RAMPS,
        ),
        Some(Page::RampEditor) => (
            "pad-atlas-classify-ramp-editor",
            super::ramp_editor::title(state),
            super::raster::COLOR_RAMPS,
        ),
        Some(Page::Table) => ("pad-atlas-table", super::table::TITLE, name.as_str()),
        Some(Page::Rules) => ("pad-atlas-rules", rule_name.as_str(), name.as_str()),
        Some(_) => ("pad-atlas-rule", rule_name.as_str(), name.as_str()),
        None => ("pad-atlas-layer", name.as_str(), FRAME_TABS[2]),
    };
    let parts = PageParts::new(key, title, Some(back));
    let back_to = move |state: &mut AppState| {
        state.atlas.layer_page = match page {
            Some(
                Page::Symbols(i)
                | Page::MarkerShape(i)
                | Page::MarkerFill(i)
                | Page::DashPattern(Some(i)),
            ) => Some(Page::Rule(i)),
            Some(Page::DashPattern(None)) => Some(Page::Rules),
            Some(Page::Ramps) => Some(Page::Classify),
            Some(Page::RampLabels(_)) => Some(Page::Ramps),
            Some(Page::RampEditor) => {
                state.ramp_draft = None;
                Some(Page::Ramps)
            }
            Some(_) => None,
            None => {
                state.atlas.layer = None;
                None
            }
        };
        // The selection of the rules stays.
        let picked = std::mem::take(&mut state.pad.rules.list.picked);
        state.pad.rules = Default::default();
        state.pad.rules.list.picked = picked;
    };
    let table = page == Some(Page::Table);
    // The table fills the page, and its rows have their own scroll. The
    // attributes are not a part of the style of the map.
    let top = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        if table {
            let size = ui.available_size();
            ui.allocate_ui(size, |ui| super::table::page(ui, state, controls));
        }
    };
    let features = state.doc.layer(layer)?.features.len().to_string();
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        if table {
            return;
        }
        if page.is_none() {
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        state.edit_map_style(map, layer, |state| match page {
            Some(Page::Rule(i)) => super::rules::rule_body(ui, state, controls, layer, i),
            Some(Page::Rules) => super::rules::selection_body(ui, state, controls, layer),
            Some(Page::Symbols(i)) => super::rules::symbols_body(ui, state, controls, layer, i),
            Some(Page::MarkerShape(i)) => {
                super::rules::shape_body(ui, state, controls, layer, i);
            }
            Some(Page::MarkerFill(i)) => {
                super::rules::marker_fill_body(ui, state, controls, layer, i);
            }
            Some(Page::DashPattern(rule)) => {
                super::rules::dash_pattern_body(ui, state, controls, layer, rule);
            }
            Some(Page::Classify) => super::classify::body(ui, state, controls, layer),
            Some(Page::Mask) => super::rules::mask_body(ui, state, controls, layer),
            Some(Page::Ramps) => super::raster::ramps_body(
                ui,
                state,
                controls,
                super::raster::RampUser::Classify(layer),
            ),
            Some(Page::RampLabels(i)) => super::raster::labels_body(ui, state, controls, i),
            Some(Page::RampEditor) => super::ramp_editor::body(ui, state, controls),
            _ => super::rules::section(ui, state, controls, layer, scale),
        });
        if page.is_none() {
            widgets::section(ui, None, |ui| {
                if widgets::open_row(ui, controls, super::table::FEATURES, &features).clicked() {
                    state.open_table(layer);
                }
            });
            style_source_rows(ui, state, controls, map, layer);
        }
    };
    let mut head = parts.head(Panel::Layers, back_to, top, body);
    if page == Some(Page::Ramps) {
        head.buttons = ramp_buttons(state, super::raster::RampUser::Classify(layer));
    }
    if page.is_none() {
        let buttons = super::rules::selection_buttons(state, layer, rules.len());
        head.buttons = buttons.map(|buttons| super::PageButtons {
            buttons,
            act: Box::new(move |state, name| {
                state.edit_map_style(map, layer, |state| {
                    super::rules::selection_action(state, layer, name);
                });
            }),
        });
    }
    Some(head)
}

/// The header buttons of the selected color ramps.
fn ramp_buttons(state: &AppState, user: super::raster::RampUser) -> Option<super::PageButtons> {
    super::raster::ramp_buttons(state).map(|buttons| super::PageButtons {
        buttons,
        act: Box::new(move |state, name| super::raster::ramp_group(state, user, name)),
    })
}

/// The rows that set the style of a layer in a map from its map style or
/// from the globe style.
fn style_source_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    map: MapId,
    layer: LayerId,
) {
    ui.add_space(12.0);
    if state.doc.local_changes(map).contains(&layer)
        && widgets::button_row(ui, controls, RESET_TO_MAP_STYLE, true).clicked()
    {
        state.reset_layer_to_map_style(map, layer);
    }
    let differs = state.differs_from_globe(map, layer);
    if widgets::button_row(ui, controls, COPY_GLOBE_STYLE, differs).clicked() {
        state.copy_globe_style(map, layer);
    }
}

/// The open raster layer of the Layers tab, with the map of its frame.
fn open_raster(state: &AppState) -> Option<(MapId, LayerId, RasterId)> {
    let layer = open_layer(state)?;
    let raster = state.doc.layer(layer)?.raster()?;
    let frame = state.atlas.frame()?;
    let map = state.doc.project.atlas.frame(frame)?.map;
    Some((map, layer, raster))
}

/// The cards of the raster editors of the open raster layer: the band, the
/// reset, the ramp, and the shade color. For a vector layer, the card of a
/// ramp of the Classify form.
pub(crate) fn raster_cards(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: &super::raster::CardRoom,
) {
    let Some((map, layer, raster)) = open_raster(state) else {
        let open = open_layer(state).zip(state.atlas.frame());
        if let Some((layer, frame)) = open
            && let Some(map) = state.doc.project.atlas.frame(frame).map(|f| f.map)
        {
            state.edit_map_style(map, layer, |state| {
                super::raster::ramp_card(ctx, state, controls, room, None);
            });
        }
        return;
    };
    let frame = state.atlas.frame();
    state.edit_map_raster(map, layer, raster, |state| {
        super::raster::band_card(ctx, state, controls, room);
        super::raster::reset_card(ctx, state, controls, room);
        super::raster::ramp_card(ctx, state, controls, room, frame);
    });
}

/// The panel of a raster layer in the Layers tab of frame `id`: the switch,
/// the opacity, and the style of the layer, with the pages of the color
/// stops, the color ramps, the hillshade, and the blend mode.
fn raster_head(
    state: &mut AppState,
    id: vale_store::FrameId,
    layer: LayerId,
    raster: RasterId,
) -> Option<Head> {
    use super::Page;
    use super::raster::{BLEND, COLOR_RAMPS, COLOR_STOPS, HILLSHADE, LABELS, SMOOTHING};
    let map = state.doc.project.atlas.frame(id)?.map;
    let name = state.doc.layer(layer)?.name.clone();
    let page = state.atlas.layer_page.filter(|p| {
        matches!(
            p,
            Page::Stops
                | Page::Ramps
                | Page::RampLabels(_)
                | Page::Hillshade
                | Page::Smoothing
                | Page::Blend
        ) || *p == Page::RampEditor && state.ramp_draft.is_some()
    });
    state.atlas.layer_page = page;
    let editor_back = super::ramp_editor::back_page(state);
    let (key, title, back) = match page {
        Some(Page::Ramps) => ("pad-atlas-ramps", COLOR_RAMPS, COLOR_STOPS),
        Some(Page::RampLabels(_)) => ("pad-atlas-ramp-labels", LABELS, COLOR_RAMPS),
        Some(Page::RampEditor) => (
            "pad-atlas-ramp-editor",
            super::ramp_editor::title(state),
            editor_back.1,
        ),
        Some(Page::Stops) => ("pad-atlas-stops", COLOR_STOPS, name.as_str()),
        Some(Page::Hillshade) => ("pad-atlas-hillshade", HILLSHADE, name.as_str()),
        Some(Page::Smoothing) => ("pad-atlas-smoothing", SMOOTHING, name.as_str()),
        Some(_) => ("pad-atlas-blend", BLEND, name.as_str()),
        None => ("pad-atlas-raster", name.as_str(), FRAME_TABS[2]),
    };
    let parts = PageParts::new(key, title, Some(back));
    let back_to = move |state: &mut AppState| {
        state.atlas.layer_page = match page {
            Some(Page::Ramps) => Some(Page::Stops),
            Some(Page::RampLabels(_)) => Some(Page::Ramps),
            Some(Page::RampEditor) => {
                state.ramp_draft = None;
                Some(editor_back.0)
            }
            Some(_) => None,
            None => {
                state.atlas.layer = None;
                None
            }
        };
    };
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        ui.spacing_mut().item_spacing.y = 0.0;
        state.edit_map_raster(map, layer, raster, |state| match state.pad.page {
            Some(Page::Stops) => {
                super::raster::stops_body(ui, state, controls, raster, Some(id));
            }
            Some(Page::Ramps) => super::raster::ramps_body(
                ui,
                state,
                controls,
                super::raster::RampUser::Raster(raster),
            ),
            Some(Page::RampLabels(i)) => super::raster::labels_body(ui, state, controls, i),
            Some(Page::RampEditor) => super::ramp_editor::body(ui, state, controls),
            Some(Page::Hillshade) => {
                super::raster::hillshade_body(ui, state, controls, raster);
            }
            Some(Page::Smoothing) => super::raster::smoothing_body(ui, state, controls, raster),
            Some(Page::Blend) => super::raster::blend_body(ui, state, controls, raster),
            _ => {
                let Some(opacity) = state.doc.project.raster(raster).map(|r| r.opacity) else {
                    return;
                };
                widgets::section(ui, None, |ui| {
                    if let Some(v) = Number::new(super::OPACITY, f64::from(opacity), 0.0..=1.0)
                        .label("Opacity")
                        .percent()
                        .slider(ui, controls)
                    {
                        state.set_raster_opacity(raster, v as f32);
                    }
                });
                super::raster::style(ui, state, controls, raster, Some(id));
            }
        });
        if page.is_none() {
            style_source_rows(ui, state, controls, map, layer);
        }
    };
    let mut head = parts.head(Panel::Layers, back_to, no_rows, body);
    if page == Some(Page::Ramps) {
        head.buttons = ramp_buttons(state, super::raster::RampUser::Raster(raster));
    }
    Some(head)
}

/// The panel of an image layer in the Layers tab of frame `id`: the
/// switch, the opacity, and the blend mode, with its page.
fn look_head(
    state: &mut AppState,
    id: vale_store::FrameId,
    layer: vale_store::LayerId,
) -> Option<Head> {
    use super::Page;
    use super::raster::{BLEND, SHOW_AS, blend_rows};
    let map = state.doc.project.atlas.frame(id)?.map;
    let l = state.doc.layer(layer)?;
    let (name, raster) = (l.name.clone(), l.raster().is_some());
    let page = state.atlas.layer_page.filter(|p| *p == Page::Blend);
    state.atlas.layer_page = page;
    let (key, title, back) = match page {
        Some(_) => ("pad-atlas-blend", BLEND, name.as_str()),
        None => ("pad-atlas-look", name.as_str(), FRAME_TABS[2]),
    };
    let parts = PageParts::new(key, title, Some(back));
    let back_to = move |state: &mut AppState| {
        if page.is_none() {
            state.atlas.layer = None;
        }
        state.atlas.layer_page = None;
    };
    let body = move |ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let scope = Some(map);
        let Some(mut look) = state.look(scope, layer) else {
            return;
        };
        let old = look;
        if page.is_some() {
            if let Some(mode) = blend_rows(ui, controls, look.blend) {
                look.blend = mode;
            }
        } else {
            if let Some(v) = Number::new(super::OPACITY, f64::from(look.opacity), 0.0..=1.0)
                .label("Opacity")
                .percent()
                .slider(ui, controls)
            {
                look.opacity = v as f32;
            }
            if raster {
                let all = vale_store::RasterDisplay::ALL;
                let active = all.iter().position(|d| *d == look.display);
                let displays = &crate::ui::elevation::DISPLAYS;
                if let Some(i) = widgets::choice_row(ui, controls, SHOW_AS, displays, active) {
                    look.display = all[i];
                }
            }
            let label = crate::ui::elevation::blend_label(look.blend);
            if widgets::open_row(ui, controls, BLEND, label).clicked() {
                state.atlas.layer_page = Some(Page::Blend);
            }
        }
        if look != old {
            state.set_look(scope, layer, look);
        }
        if page.is_none() {
            style_source_rows(ui, state, controls, map, layer);
        }
    };
    Some(parts.head(Panel::Layers, back_to, no_rows, body))
}

pub(crate) fn projection_tab(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
) {
    let Some(map) = state.doc.project.atlas.frame(id).map(|f| f.map) else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    let spec = state.doc.projection(map);
    let current = atlas::current_preset(state, id);
    let shown = current
        .clone()
        .unwrap_or_else(|| spec.kind.name().to_string());
    // The list of the projections opens below the Map projection row, out of
    // the card.
    widgets::section(ui, None, |ui| {
        if widgets::open_row(ui, controls, PROJECTION, &shown).clicked() {
            state.atlas.kinds = !state.atlas.kinds;
        }
        if let Some(reason) = atlas::suggestion_reason(state, id) {
            let text = egui::RichText::new(reason).color(theme::mute());
            ui.add(egui::Label::new(text).truncate());
            ui.add_space(4.0);
        }
        if !state.atlas.kinds {
            center_rows(ui, state, controls, id, map);
        }
    });
    if state.atlas.kinds {
        for kind in ProjectionKind::ALL {
            let on = spec.kind == kind && current.is_none();
            let row = widgets::option_row(ui, controls, kind.name(), kind.name(), &[], on);
            if row.clicked() {
                atlas::set_projection_kind(state, id, kind);
                state.atlas.kinds = false;
            }
        }
        preset_rows(ui, state, controls, id, current.as_deref());
        widgets::section(ui, None, |ui| center_rows(ui, state, controls, id, map));
    }
    widgets::section(ui, Some(DISTORTION), |ui| {
        distortion_table(ui, &atlas::frame_errors(state, id));
        let mut tissot = state.atlas.tissot;
        if widgets::switch_row(ui, controls, TISSOT_CIRCLES, TISSOT_CIRCLES, &mut tissot) {
            state.atlas.tissot = tissot;
        }
    });
    widgets::section(ui, None, |ui| {
        let mut name = state.atlas.preset_name.clone();
        let hint = Some("Name");
        if widgets::text_field(ui, controls, PROJECTION_NAME, "Name", hint, &mut name, true)
            .changed()
        {
            state.atlas.preset_name = name;
        }
    });
    ui.add_space(12.0);
    let named = !state.atlas.preset_name.trim().is_empty();
    if widgets::button_row(ui, controls, SAVE_PROJECTION, named).clicked() {
        atlas::save_preset(state, id);
    }
    let saved = state
        .doc
        .presets()
        .iter()
        .any(|p| p.name == state.atlas.preset_name);
    if widgets::button_row_in(ui, controls, DELETE_PROJECTION, saved, theme::warn()).clicked() {
        atlas::delete_preset(state);
    }
}

/// The rows of the projection of a map, and the Center on frame button.
fn center_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
    map: MapId,
) {
    // Each slider changes the map while it moves, so each frame of the map
    // redraws during the drag.
    let spec = state.doc.projection(map);
    if let Some(spec) = spec_rows(ui, controls, spec, true) {
        atlas::set_projection(state, id, spec);
    }
    if widgets::button_row(ui, controls, CENTER_ON_FRAME, true).clicked() {
        atlas::center_projection(state, id);
    }
}

/// The center, the parallels, the oblique switch, and the azimuth of a
/// projection. Returns the projection after a change. `longitude`: the
/// normal aspect has the row of the longitude.
pub(crate) fn spec_rows(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    old: ProjectionSpec,
    longitude: bool,
) -> Option<ProjectionSpec> {
    let mut spec = old;
    if longitude || old.azimuth.is_some() {
        let lon = Number::new(CENTER_LONGITUDE, old.lon0, -180.0..=180.0)
            .label("Longitude")
            .step(0.1)
            .text(math::lon_text);
        if let Some(lon) = lon.slider(ui, controls) {
            spec.lon0 = lon;
        }
    }
    let has_latitude = old.kind.has_origin_latitude() || old.azimuth.is_some();
    if has_latitude && old.kind != ProjectionKind::PolarStereographic {
        let lat = Number::new(CENTER_LATITUDE, old.lat0, -90.0..=90.0)
            .label("Latitude")
            .step(0.1)
            .text(math::lat_text);
        if let Some(lat) = lat.slider(ui, controls) {
            spec.lat0 = lat;
        }
    }
    if old.kind == ProjectionKind::PolarStereographic {
        let pole = ["South pole", "North pole"];
        let north = usize::from(old.lat0 >= 0.0);
        if let Some(chosen) = widgets::choice_row(ui, controls, "Pole", &pole, Some(north)) {
            spec.lat0 = if chosen == 1 { 90.0 } else { -90.0 };
        }
    }
    if old.kind.is_conic() {
        for (name, label, value) in [
            (FIRST_PARALLEL, "Parallel 1", &mut spec.lat1),
            (SECOND_PARALLEL, "Parallel 2", &mut spec.lat2),
        ] {
            let parallel = Number::new(name, *value, -89.0..=89.0)
                .label(label)
                .step(0.1)
                .text(math::lat_text);
            if let Some(v) = parallel.slider(ui, controls) {
                *value = v;
            }
        }
    }
    if old.kind.can_tilt() {
        let mut oblique = old.azimuth.is_some();
        if widgets::switch_row(ui, controls, OBLIQUE, OBLIQUE, &mut oblique) {
            spec.azimuth = oblique.then_some(atlas::OBLIQUE_AZIMUTH);
        }
        if let Some(azimuth) = old.azimuth {
            let mut angle = azimuth as f32;
            if widgets::compass_row(ui, controls, AZIMUTH, AZIMUTH, &mut angle) {
                spec.azimuth = Some(f64::from(angle));
            }
        }
    }
    (spec != old).then_some(spec)
}

/// The rows of the custom projections, with a check on the projection of
/// the map of frame `id`. A tap applies a custom projection, and a swipe to
/// the left shows its Rename and Delete buttons.
fn preset_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
    current: Option<&str>,
) {
    let names: Vec<String> = state.doc.presets().iter().map(|p| p.name.clone()).collect();
    let rows: Vec<list::Row<usize>> = (names.iter().enumerate())
        .map(|(i, name)| list::Row {
            label: custom_row(name),
            on: current == Some(name.as_str()),
            rename: true,
            delete: true,
            ..list::Row::new(i, name.clone())
        })
        .collect();
    let list = &mut state.atlas.preset_list;
    let renamed = list.rename.as_ref().map(|r| r.0);
    let others: Vec<&str> = (rows.iter())
        .filter(|r| Some(r.key) != renamed)
        .map(|r| r.name.as_str())
        .collect();
    let valid = |name: &str| list::not_blank(name) && !others.contains(&name.trim());
    let spec = list::Spec {
        field: CUSTOM_PROJECTION_NAME,
        valid: &valid,
        ..list::Spec::default()
    };
    let events = list::show(ui, controls, list, spec, &rows, |ui, controls, cell, i| {
        let look = list::Look {
            text: &rows[i].name,
            check: Some(rows[i].on),
            ..list::Look::default()
        };
        list::draw(ui, controls, cell, &look)
    });
    for event in events {
        match event {
            list::Event::Tap(i) => {
                atlas::apply_preset(state, id, &names[i]);
                state.atlas.kinds = false;
            }
            list::Event::Rename(i, name) => {
                atlas::rename_preset(state, &names[i], &name);
            }
            list::Event::Delete(i) => atlas::delete_preset_named(state, &names[i]),
            _ => {}
        }
    }
}

/// The scale error and the area error at the corners and the center of a
/// frame. A place off the globe shows a dash.
fn distortion_table(ui: &mut egui::Ui, errors: &[Option<ScaleError>; 5]) {
    const LINE: f32 = 28.0;
    const COLUMN: f32 = 72.0;
    // On the iPad, the table lines up with the rows of its card.
    let inset = match vale_shell::pad::metrics::density() {
        vale_shell::pad::metrics::Density::Pad => 0.0,
        vale_shell::pad::metrics::Density::Desk => 4.0,
    };
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, LINE), egui::Sense::hover());
    let painter = ui.painter();
    for (i, title) in ["Scale", "Area"].into_iter().enumerate() {
        let at = pos2(
            head.right() - COLUMN * (1 - i) as f32 - inset,
            head.center().y,
        );
        painter.text(
            at,
            Align2::RIGHT_CENTER,
            title,
            theme::small(),
            theme::mute(),
        );
    }
    for (place, error) in distortion::PLACES.iter().zip(errors) {
        let (row, _) = ui.allocate_exact_size(vec2(width, LINE), egui::Sense::hover());
        let painter = ui.painter();
        let at = pos2(row.left() + inset, row.center().y);
        painter.text(
            at,
            Align2::LEFT_CENTER,
            *place,
            theme::body(),
            theme::text_color(),
        );
        let values = match error {
            Some(e) => [
                distortion::percent_text(e.scale),
                distortion::percent_text(e.area),
            ],
            None => ["\u{2014}".to_string(), "\u{2014}".to_string()],
        };
        for (i, value) in values.into_iter().enumerate() {
            let at = pos2(
                row.right() - COLUMN * (1 - i) as f32 - inset,
                row.center().y,
            );
            painter.text(
                at,
                Align2::RIGHT_CENTER,
                value,
                theme::mono(),
                theme::text_color(),
            );
        }
    }
    ui.add_space(4.0);
}

/// The switch of the layout grid, and its spacing, color, and opacity while
/// it is on.
fn grid_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, units: PageUnits) {
    let grid = state.doc.project.atlas.grid.clone();
    let mut on = grid.on;
    if widgets::switch_row(ui, controls, LAYOUT_GRID, LAYOUT_GRID, &mut on) {
        atlas::edit_grid(state, |g| g.on = on);
    }
    if !grid.on {
        return;
    }
    let parse = move |text: &str| {
        atlas::parse_length(text, units).filter(|mm| LayoutGrid::SPACINGS.contains(mm))
    };
    let shown = length_text(grid.spacing_mm, units);
    let suffix = unit_name(units);
    let name = GRID_SPACING;
    let typed = widgets::key_field(
        ui,
        controls,
        name,
        name,
        suffix,
        &shown,
        Keys::Number,
        |t| parse(t).is_some(),
    );
    if let Some(mm) = typed.as_deref().and_then(parse) {
        atlas::edit_grid(state, |g| g.spacing_mm = mm);
    }
    keypad_below(ui, controls, GRID_SPACING);
    let which = ClassColor::LayoutGrid;
    if let Some(c) = text_style::rgba_rows(ui, state, controls, GRID_COLOR, which, grid.color) {
        atlas::edit_grid(state, |g| g.color = c);
    }
}

fn page_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let page = atlas::open_page(state).clone();

    ui.spacing_mut().item_spacing.y = 0.0;
    let units = page.units;
    let keys = Keys::Number;
    widgets::section(ui, None, |ui| {
        let mut name = page.name.clone();
        if widgets::text_field(ui, controls, PAGE_NAME, "Name", None, &mut name, true).changed() {
            atlas::edit_page(state, |p| p.name = name);
        }
        let preset = math::preset_of(page.width_mm, page.height_mm);
        let landscape = page.width_mm > page.height_mm;
        if widgets::open_row(ui, controls, SIZE, preset).clicked() {
            state.atlas.sizes = !state.atlas.sizes;
        }
        if state.atlas.sizes {
            for p in PAGE_PRESETS {
                if widgets::option_row(ui, controls, p.name, p.name, &[], p.name == preset)
                    .clicked()
                {
                    atlas::set_page_preset(state, &p);
                    state.atlas.sizes = false;
                }
            }
        }
        let orientation = usize::from(landscape);
        if widgets::choice_row(
            ui,
            controls,
            "Orientation",
            &ORIENTATIONS,
            Some(orientation),
        )
        .is_some()
        {
            atlas::turn_page(state);
        }

        let parse = move |text: &str| atlas::parse_length(text, units);
        let suffix = unit_name(units);
        let shown = length_text(page.width_mm, units);
        let typed = widgets::key_field(ui, controls, WIDTH, WIDTH, suffix, &shown, keys, |t| {
            parse(t).is_some()
        });
        if let Some(mm) = typed.as_deref().and_then(parse) {
            atlas::edit_page(state, |p| p.width_mm = mm);
        }
        keypad_below(ui, controls, WIDTH);
        let shown = length_text(page.height_mm, units);
        let typed = widgets::key_field(ui, controls, HEIGHT, HEIGHT, suffix, &shown, keys, |t| {
            parse(t).is_some()
        });
        if let Some(mm) = typed.as_deref().and_then(parse) {
            atlas::edit_page(state, |p| p.height_mm = mm);
        }
        keypad_below(ui, controls, HEIGHT);
        let active = PageUnits::ALL.iter().position(|u| *u == units);
        if let Some(chosen) = widgets::choice_row(ui, controls, "Units", &UNIT_NAMES, active) {
            let units = PageUnits::ALL[chosen];
            atlas::edit_page(state, |p| p.units = units);
        }
    });
    widgets::section(ui, Some(PAPER), |ui| {
        let paper = atlas::open_page(state).paper;
        let which = ClassColor::Paper;
        if let Some(c) = text_style::rgb_rows(ui, state, controls, PAPER_COLOR, which, paper) {
            atlas::set_paper(state, c);
        }
        let shown = page.dpi.to_string();
        let typed = widgets::key_field(
            ui,
            controls,
            RESOLUTION,
            RESOLUTION,
            "dpi",
            &shown,
            keys,
            |t| atlas::parse_dpi(t).is_some(),
        );
        if let Some(dpi) = typed.as_deref().and_then(atlas::parse_dpi) {
            atlas::edit_page(state, |p| p.dpi = dpi);
        }
        keypad_below(ui, controls, RESOLUTION);
        let mut preview = state.atlas.pixel_preview;
        if widgets::switch_row(ui, controls, PIXEL_PREVIEW, PIXEL_PREVIEW, &mut preview) {
            state.atlas.pixel_preview = preview;
        }
    });
    widgets::section(ui, None, |ui| {
        grid_rows(ui, state, controls, units);
    });
    ui.add_space(12.0);
    if widgets::button_row(ui, controls, ADD_PAGE, true).clicked() {
        atlas::add_page(state);
    }
    let count = state.doc.project.atlas.pages.len();
    let delete = widgets::button_row_in(ui, controls, DELETE_PAGE, count > 1, theme::warn());
    if delete.clicked() {
        atlas::delete_page(state);
    }
}
