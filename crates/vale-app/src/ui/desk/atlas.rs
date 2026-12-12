//! The Atlas workspace: the page canvas, the Pages panel, the Frame panel,
//! and Fit map.

use eframe::egui::{self, Align2, Color32, Rect, Sense, pos2, vec2};

use super::geometry::{self, GROUP_INSET, Rects};
use super::part;
use crate::atlas as math;
use crate::ui::AppState;
use crate::ui::atlas::{self, FrameTab};
use crate::ui::pad::atlas as pad;
use crate::ui::pad::widgets::{self, Controls, Keys};
use vale_shell::pad::theme;

/// The name of the Pages panel.
pub const PAGES: &str = "Pages";
/// The name of the field of the map name in the Frame panel.
pub const MAP: &str = "Map";
/// The names of the rows that open a group of the Frame panel.
pub const POSITION: &str = "Position";
pub const BORDER: &str = pad::BORDER;
/// The name of the switch of the border, in the Border group.
pub const SHOW_BORDER: &str = "Show border";
/// The height of the sheet of a page in the Pages panel.
const SHEET: f32 = 34.0;

/// The state of the Atlas workspace.
#[derive(Default)]
pub struct AtlasState {
    /// The Position group of the Frame panel is open.
    pub position: bool,
    /// The Border group of the Frame panel is open.
    pub border: bool,
}

/// Draws the open page in `rect`, centered in the space between the docks.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let rects = geometry::layout(&state.desk.layout_input(rect, true));
    let mut free = rects.free;
    free.min.x = free.min.x.max(rects.rail.right());
    let free = free.shrink(16.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        atlas::canvas(ui, state, rect, free, theme::canvas());
    });
}

/// Shows the Pages panel in the left dock and the Frame panel in the right
/// dock.
pub fn docks(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    if let Some(rect) = rects.left_dock {
        part(ctx, "desk_atlas_pages", rect.shrink(GROUP_INSET), |ui| {
            pages_panel(ui, state)
        });
    }
    if let Some(rect) = rects.right_dock {
        part(ctx, "desk_atlas_frame", rect.shrink(GROUP_INSET), |ui| {
            frame_panel(ui, state)
        });
    }
}

/// True if Fit map can act: a map frame is selected.
pub fn fit_map_enabled(state: &AppState) -> bool {
    state.atlas.frame().is_some()
}

/// Fits the map of the selected frame in the frame.
pub fn fit_map(state: &mut AppState) {
    if let Some(id) = state.atlas.frame() {
        atlas::fit_map(state, id);
    }
}

/// The title of a panel.
fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(text)
            .font(theme::heading(ui.ctx()))
            .color(theme::text_color()),
    );
    ui.add_space(4.0);
}

/// The Pages panel: the pages of the atlas, each with its sheet and its
/// name, and "Add page".
pub fn pages_panel(ui: &mut egui::Ui, state: &mut AppState) {
    let mut controls = Controls::new();
    title(ui, PAGES);
    let pages: Vec<_> = state
        .doc
        .project
        .atlas
        .pages
        .iter()
        .map(|p| (p.id, p.name.clone(), p.width_mm, p.height_mm, p.paper))
        .collect();
    let open = state.atlas.page;
    egui::ScrollArea::vertical()
        .id_salt("desk_pages")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, (id, name, w, h, paper)) in pages.into_iter().enumerate() {
                let title = pad::page_title(index, &name);
                let shown = if name.trim().is_empty() {
                    title.as_str()
                } else {
                    name.as_str()
                };
                let (row, _) = ui
                    .allocate_exact_size(vec2(ui.available_width(), SHEET + 12.0), Sense::hover());
                let resp = widgets::hit(
                    ui,
                    &mut controls,
                    row,
                    &title,
                    Sense::click(),
                    true,
                    Some(id == open),
                );
                let painter = ui.painter();
                if id == open {
                    painter.rect_filled(row, 8.0, theme::raise());
                } else if resp.hovered() {
                    painter.rect_filled(row, 8.0, theme::track());
                }
                let aspect = (w / h.max(1.0)) as f32;
                let size = vec2(SHEET * aspect, SHEET);
                let sheet =
                    Rect::from_center_size(pos2(row.left() + 8.0 + SHEET, row.center().y), size);
                let [r, g, b] = paper;
                painter.rect_filled(sheet, 2.0, Color32::from_rgb(r, g, b));
                painter.text(
                    pos2(row.left() + 16.0 + 2.0 * SHEET, row.center().y),
                    Align2::LEFT_CENTER,
                    shown,
                    theme::body(),
                    theme::text_color(),
                );
                if resp.clicked() && id != open {
                    open_page(state, id);
                }
            }
            ui.add_space(6.0);
            if widgets::button_row(ui, &mut controls, pad::ADD_PAGE, true).clicked() {
                atlas::add_page(state);
            }
        });
}

/// Opens a page and clears the selection of the page before.
fn open_page(state: &mut AppState, id: vale_store::PageId) {
    let pages = &state.doc.project.atlas.pages;
    let (from, _) = atlas::page_index(state);
    if let Some(to) = pages.iter().position(|p| p.id == id) {
        atlas::go_to_page(state, to as isize - from as isize);
    }
}

/// The Frame panel of the selected map frame: the tabs Frame, Projection,
/// Layers, and Labels. The Frame tab has the map and the scale at the top.
pub fn frame_panel(ui: &mut egui::Ui, state: &mut AppState) {
    let mut controls = Controls::new();
    let Some(id) = state.atlas.frame() else {
        title(ui, pad::FRAME_ROW);
        ui.label(
            egui::RichText::new(pad::frame_hint(crate::ui::pad::Panel::Properties))
                .color(theme::mute()),
        );
        return;
    };
    let tabs = [
        FrameTab::Frame,
        FrameTab::Projection,
        FrameTab::Layers,
        FrameTab::Labels,
    ];
    let active = tabs.iter().position(|t| *t == state.atlas.tab).unwrap_or(0);
    let items = pad::FRAME_TABS.map(|n| (n, n, true));
    if let Some(i) = pad::named_tabs(ui, &mut controls, &items, active) {
        state.atlas.tab = tabs[i];
    }
    egui::ScrollArea::vertical()
        .id_salt("desk_frame")
        .auto_shrink([false, true])
        .show(ui, |ui| match state.atlas.tab {
            FrameTab::Frame => frame_rows(ui, state, &mut controls, id),
            FrameTab::Projection => pad::projection_tab(ui, state, &mut controls, id),
            FrameTab::Layers => pad::layers_tab(ui, state, &mut controls, id),
            FrameTab::Labels => crate::ui::pad::labels::tab(ui, state, &mut controls, id),
        });
}

/// The rows of the Frame tab: the map and the scale, the graticule, the
/// neatline, and the rows that open Position, Border, and Frame break.
fn frame_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
) {
    let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
        return;
    };
    let map = state.doc.project.atlas.map(frame.map);
    let mut name = map.map_or_else(String::new, |m| m.name.clone());
    if widgets::text_field(ui, controls, pad::MAP_NAME, MAP, None, &mut name, true).changed() {
        atlas::rename_map(state, id, &name);
    }
    let keys = Keys::Number;
    let shown = math::scale_text(frame.scale);
    let valid = |text: &str| math::parse_scale(text).is_some();
    if let Some(scale) = widgets::key_field(
        ui,
        controls,
        pad::SCALE,
        pad::SCALE,
        "",
        &shown,
        keys,
        valid,
    )
    .as_deref()
    .and_then(math::parse_scale)
    {
        atlas::set_scale(state, id, scale);
    }
    pad::map_style_rows(ui, state, controls, id, frame.map);
    ui.add_space(6.0);

    let mut graticule = frame.graticule.on;
    let name = crate::ui::pad::GRATICULE;
    if widgets::switch_row(ui, controls, name, name, &mut graticule) {
        atlas::set_graticule(state, id, graticule);
    }
    if frame.graticule.on {
        pad::graticule_rows(ui, state, controls, &frame);
    }
    let mut neatline = frame.neatline.on;
    if widgets::switch_row(ui, controls, pad::NEATLINE, pad::NEATLINE, &mut neatline) {
        atlas::set_neatline(state, id, neatline);
    }
    if frame.neatline.on {
        pad::neatline_rows(ui, state, controls, &frame);
    }
    ui.add_space(6.0);

    if widgets::open_row(ui, controls, POSITION, "").clicked() {
        state.desk.atlas.position = !state.desk.atlas.position;
    }
    if state.desk.atlas.position {
        position_rows(ui, state, controls, &frame);
    }
    if widgets::open_row(ui, controls, BORDER, "").clicked() {
        state.desk.atlas.border = !state.desk.atlas.border;
    }
    if state.desk.atlas.border {
        border_rows(ui, state, controls, &frame);
    }
    crate::ui::pad::frame_break::row(ui, state, controls, &frame);
}

/// The rows of Position: the center, the rotation, the fits, and the shape.
fn position_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let keys = Keys::Number;
    let [lon, lat] = frame.center;
    let degrees = |text: &str| math::parse_degrees(text);
    let shown = math::lon_text(lon);
    let typed = widgets::key_field(
        ui,
        controls,
        pad::LONGITUDE,
        pad::LONGITUDE,
        "",
        &shown,
        keys,
        |t| degrees(t).is_some(),
    );
    if let Some(lon) = typed.as_deref().and_then(degrees) {
        atlas::set_longitude(state, id, lon);
    }
    let shown = math::lat_text(lat);
    let typed = widgets::key_field(
        ui,
        controls,
        pad::LATITUDE,
        pad::LATITUDE,
        "",
        &shown,
        keys,
        |t| degrees(t).is_some_and(|v| v.abs() <= 90.0),
    );
    if let Some(lat) = typed.as_deref().and_then(degrees) {
        atlas::set_latitude(state, id, lat);
    }
    let mut rotation = frame.rotation as f32;
    if widgets::compass_row(ui, controls, pad::ROTATION, pad::ROTATION, &mut rotation) {
        atlas::set_rotation(state, id, f64::from(rotation));
    }
    let fits = [
        pad::CENTER_MAP,
        pad::FIT_MAP_TO_FRAME,
        pad::FIT_FRAME_TO_MAP,
    ]
    .map(|n| (n, n));
    match widgets::plain_cells(ui, controls, &fits) {
        Some(0) => atlas::center_map(state, id),
        Some(1) => atlas::fit_map(state, id),
        Some(2) => atlas::fit_frame(state, id),
        _ => {}
    }
    let polygon = matches!(frame.shape, vale_store::FrameShape::Polygon(_));
    let shapes = [pad::RECTANGLE, pad::POLYGON];
    if let Some(chosen) = widgets::choice_row(
        ui,
        controls,
        pad::SHAPE,
        &shapes,
        Some(usize::from(polygon)),
    ) {
        atlas::set_polygon(state, id, chosen == 1);
    }
    if polygon && widgets::button_row(ui, controls, pad::ADD_HOLE, true).clicked() {
        atlas::add_hole(state, id);
    }
    if widgets::text_row(ui, controls, pad::EDIT_ON_GLOBE, 0.0, false, true).clicked() {
        state.show_map_on_globe(frame.map);
    }
}

/// The rows of Border: the world outline, the border, and the reference
/// grid.
fn border_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    frame: &vale_store::FrameRecord,
) {
    let id = frame.id;
    let mut on = frame.world_outline.on;
    let name = pad::WORLD_OUTLINE;
    if widgets::switch_row(ui, controls, name, name, &mut on) {
        atlas::set_world_outline(state, id, on);
    }
    if frame.world_outline.on {
        pad::world_outline_rows(ui, state, controls, frame);
    }
    let mut on = frame.border.on;
    if widgets::switch_row(ui, controls, SHOW_BORDER, pad::BORDER, &mut on) {
        atlas::set_border(state, id, on);
    }
    if frame.border.on {
        pad::border_rows(ui, state, controls, frame);
    }
    let mut grid = frame.border.grid;
    let name = pad::REFERENCE_GRID;
    if widgets::switch_row(ui, controls, name, name, &mut grid) {
        atlas::set_border_grid(state, id, grid);
    }
}
