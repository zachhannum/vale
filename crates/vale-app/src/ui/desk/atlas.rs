//! The Atlas workspace: the page canvas, the Pages panel, the Frame panel,
//! and Fit map.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, pos2, vec2};

use super::{docks, geometry};
use crate::atlas as math;
use crate::ui::AppState;
use crate::ui::atlas::{self, FrameTab};
use crate::ui::pad::Panel;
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
/// The largest height of the sheet of a page in the Pages panel.
const SHEET: f32 = 126.0;
/// The space at the sides of the sheet of a page.
const SHEET_INSET: f32 = 26.0;
/// The height of the name below the sheet of a page.
const NAME_ROW: f32 = 18.0;
/// The color of a map frame in the picture of a page.
const MAP_TONE: Color32 = Color32::from_rgb(112, 136, 120);
/// The height of the row of the tabs of the Frame panel.
const TABS: f32 = 36.0;

/// The state of the Atlas workspace.
#[derive(Default)]
pub struct AtlasState {
    /// The Position group of the Frame panel is open.
    pub position: bool,
    /// The Border group of the Frame panel is open.
    pub border: bool,
    /// The menu of the maps in the Frame panel is open.
    pub maps_open: bool,
    /// The Frame panel is alone in its stack, so the tab strip of the stack
    /// shows the tabs of the panel.
    pub sections_in_strip: bool,
}

/// Draws the open page in `rect`, centered in the space between the docks.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let rects = geometry::layout(&state.desk.layout_input(rect, docks::show(state)));
    let mut free = rects.free;
    free.min.x = free.min.x.max(rects.rail.right());
    let free = free.shrink(16.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        atlas::canvas(ui, state, rect, free, theme::canvas());
    });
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
    let pages: Vec<_> = state.doc.project.atlas.pages.clone();
    let open = state.atlas.page;
    egui::ScrollArea::vertical()
        .id_salt("desk_pages")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add_space(4.0);
            for (index, page) in pages.iter().enumerate() {
                let id = page.id;
                let title = pad::page_title(index, &page.name);
                let shown = if page.name.trim().is_empty() {
                    title.as_str()
                } else {
                    page.name.as_str()
                };
                let width = ui.available_width();
                let room = vec2(width - 2.0 * SHEET_INSET, SHEET);
                let aspect = (page.width_mm / page.height_mm.max(1.0)) as f32;
                let size = if room.x / aspect > room.y {
                    vec2(room.y * aspect, room.y)
                } else {
                    vec2(room.x, room.x / aspect)
                };
                let (row, _) =
                    ui.allocate_exact_size(vec2(width, size.y + NAME_ROW + 12.0), Sense::hover());
                let resp = widgets::hit(
                    ui,
                    &mut controls,
                    row,
                    &title,
                    Sense::click(),
                    true,
                    Some(id == open),
                );
                let sheet =
                    Rect::from_min_size(pos2(row.left() + SHEET_INSET, row.top() + 4.0), size);
                let painter = ui.painter();
                if id == open {
                    let ring = sheet.expand(3.0);
                    painter.rect_stroke(
                        ring,
                        4.0,
                        egui::Stroke::new(2.0, theme::text_color()),
                        egui::StrokeKind::Inside,
                    );
                } else if resp.hovered() {
                    painter.rect_filled(sheet.expand(3.0), 4.0, theme::track());
                }
                thumbnail(painter, sheet, page);
                painter.text(
                    pos2(sheet.left(), sheet.bottom() + 6.0 + NAME_ROW / 2.0),
                    Align2::LEFT_CENTER,
                    shown,
                    theme::body(),
                    if id == open {
                        theme::text_color()
                    } else {
                        theme::mute()
                    },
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

/// A small picture of a page: the paper, the map frames as blocks of the
/// color of a map, and the other items as lines.
fn thumbnail(painter: &egui::Painter, sheet: Rect, page: &vale_store::PageRecord) {
    let [r, g, b] = page.paper;
    painter.rect_filled(sheet, 2.0, Color32::from_rgb(r, g, b));
    let k = sheet.width() / page.width_mm.max(1.0) as f32;
    let place = |[x0, y0, x1, y1]: [f64; 4]| {
        let a = sheet.min + vec2(x0 as f32, y0 as f32) * k;
        let b = sheet.min + vec2(x1 as f32, y1 as f32) * k;
        Rect::from_two_pos(a, b).intersect(sheet)
    };
    for frame in &page.frames {
        let bounds = match &frame.shape {
            vale_store::FrameShape::Rectangle(r) => *r,
            vale_store::FrameShape::Polygon(rings) => {
                let ring = rings.first().map_or(&[][..], Vec::as_slice);
                ring.iter().fold(
                    [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                    |[a, b, c, d], [x, y]| [a.min(*x), b.min(*y), c.max(*x), d.max(*y)],
                )
            }
        };
        if bounds[0] < bounds[2] {
            painter.rect_filled(place(bounds), 0.0, MAP_TONE);
        }
    }
    for item in &page.furniture {
        let rect = place(item.rect);
        let line = rect.top() + rect.height().min(4.0);
        let stroke = egui::Stroke::new(2.0, Color32::from_gray(70));
        painter.line_segment([pos2(rect.left(), line), pos2(rect.right(), line)], stroke);
    }
}

/// Opens a page and clears the selection of the page before.
fn open_page(state: &mut AppState, id: vale_store::PageId) {
    let pages = &state.doc.project.atlas.pages;
    let (from, _) = atlas::page_index(state);
    if let Some(to) = pages.iter().position(|p| p.id == id) {
        atlas::go_to_page(state, to as isize - from as isize);
    }
}

/// The Frame panel of the selected map frame in `rect`: the tabs Frame,
/// Projection, Layers, and Labels. Each tab is the page of its iPad panel,
/// so a row that opens an editor opens it in the panel, with a back row.
/// The Frame tab has the map and the scale at the top. `strip` is the tab
/// strip of the stack.
pub fn frame_panel(ui: &mut egui::Ui, state: &mut AppState, rect: Rect, strip: Rect) {
    let Some(_) = state.atlas.frame() else {
        title(ui, pad::FRAME_ROW);
        ui.label(
            egui::RichText::new(pad::frame_hint(crate::ui::pad::Panel::Properties))
                .color(theme::mute()),
        );
        return;
    };
    if !state.desk.atlas.sections_in_strip {
        let mut controls = Controls::new();
        let active = active_tab(state);
        if let Some(i) = text_tabs(ui, &mut controls, &pad::FRAME_TABS, active) {
            state.atlas.tab = FRAME_TABS[i];
        }
    }
    let panel = match state.atlas.tab {
        FrameTab::Frame => Panel::Properties,
        FrameTab::Projection => Panel::Projection,
        FrameTab::Layers => Panel::Layers,
        FrameTab::Labels => Panel::Labels,
    };
    // The cards of a raster style are beside the panel.
    if panel == Panel::Layers {
        state.pad.panels.push((panel, rect));
    }
    // The tabs fill the strip of a stack of the Frame panel alone.
    let strip = (!state.desk.atlas.sections_in_strip).then_some(strip);
    super::panels::pad_panel_in(ui, state, panel, strip);
}

/// The tabs of the Frame panel.
const FRAME_TABS: [FrameTab; 4] = [
    FrameTab::Frame,
    FrameTab::Projection,
    FrameTab::Layers,
    FrameTab::Labels,
];

/// The index of the open tab of the Frame panel.
fn active_tab(state: &AppState) -> usize {
    FRAME_TABS
        .iter()
        .position(|t| *t == state.atlas.tab)
        .unwrap_or(0)
}

/// The tabs of the Frame panel in the tab strip of its stack, as the tabs
/// of the panels of a stack. A click opens a tab, and a drag of a tab drags
/// the panel, which shows in `stack`. Returns the place after the last tab.
pub fn section_tabs(ui: &mut egui::Ui, state: &mut AppState, strip: Rect, stack: Rect) -> Pos2 {
    let (rects, after) = docks::tab_rects(ui, strip, &pad::FRAME_TABS);
    let active = active_tab(state);
    for (i, (r, name)) in rects.iter().zip(pad::FRAME_TABS).enumerate() {
        let response = ui.interact(
            *r,
            egui::Id::new(("desk_frame_tab", i)),
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, i == active, name)
        });
        docks::paint_tab(ui.painter(), *r, name, i == active);
        if response.clicked() {
            state.atlas.tab = FRAME_TABS[i];
        }
        if response.drag_started() {
            let pointer = ui
                .ctx()
                .input(|i| i.pointer.press_origin())
                .unwrap_or(r.center());
            let frame = docks::Stack::new(&[docks::PanelId::Frame]);
            state.desk.docking.start(frame, stack, pointer);
        }
    }
    after
}

/// A row of tabs with short text, as the tabs of a dock. Returns the tab
/// that the user chose.
fn text_tabs(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    names: &[&str],
    active: usize,
) -> Option<usize> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TABS), Sense::hover());
    let mut left = row.left();
    let mut chosen = None;
    for (i, name) in names.iter().enumerate() {
        let on = i == active;
        let color = if on {
            theme::text_color()
        } else {
            theme::mute()
        };
        let galley = ui
            .painter()
            .layout_no_wrap(name.to_string(), theme::body(), color);
        let tab = Rect::from_min_size(
            pos2(left, row.center().y - 14.0),
            vec2(galley.size().x + 20.0, 28.0),
        );
        left = tab.right() + 2.0;
        let resp = widgets::hit(ui, controls, tab, name, Sense::click(), true, Some(on));
        if on {
            ui.painter().rect_filled(tab, 8.0, theme::raise());
        } else if resp.hovered() {
            ui.painter().rect_filled(tab, 8.0, theme::track());
        }
        let at = tab.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, color);
        if resp.clicked() && !on {
            chosen = Some(i);
        }
    }
    chosen
}

/// The rows of the Frame tab: the map and the scale, the graticule, the
/// neatline, and the rows that open Position, Border, and Frame break.
pub(crate) fn frame_rows(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::FrameId,
) {
    let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
        return;
    };
    let maps: Vec<_> = (state.doc.project.atlas.maps.iter())
        .map(|m| (m.id, m.name.clone()))
        .collect();
    let names: Vec<String> = maps.iter().map(|(_, n)| n.clone()).collect();
    let map = state.doc.project.atlas.map(frame.map);
    let mut name = map.map_or_else(String::new, |m| m.name.clone());
    let mut open = state.desk.atlas.maps_open;
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::set_plain_fields(ui.ctx(), true, 0.0);
    let (resp, chosen) =
        widgets::choice_field(ui, controls, MAP, &mut name, true, &names, &mut open);
    widgets::set_plain_fields(ui.ctx(), false, 0.0);
    state.desk.atlas.maps_open = open;
    if let Some(i) = chosen {
        let map = maps[i].0;
        atlas::edit_frame(state, id, |f, _| {
            let changed = f.map != map;
            f.map = map;
            changed
        });
    } else if resp.changed() {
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
    widgets::group_break(ui);

    let mut graticule = frame.graticule.on;
    let name = crate::ui::pad::GRATICULE;
    if widgets::switch_row(ui, controls, name, name, &mut graticule) {
        atlas::set_graticule(state, id, graticule);
    }
    if frame.graticule.on {
        pad::graticule_rows(ui, state, controls, &frame);
    }
    widgets::group_break(ui);
    let mut neatline = frame.neatline.on;
    if widgets::switch_row(ui, controls, pad::NEATLINE, pad::NEATLINE, &mut neatline) {
        atlas::set_neatline(state, id, neatline);
    }
    if frame.neatline.on {
        pad::neatline_rows(ui, state, controls, &frame);
    }
    widgets::group_break(ui);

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
/// grid with its labels.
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
    if frame.border.grid {
        pad::reference_grid_rows(ui, state, controls, frame);
    }
}
