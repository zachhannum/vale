//! The view control at the lower right of the canvas: Globe or Flat, the
//! View popover, zoom out, and zoom in. In the Atlas workspace: zoom out and
//! zoom in.

use eframe::egui::{self, Rect, pos2, vec2};

use super::geometry::{MARGIN, Rects, SURFACE_RADIUS, VIEW_CONTROL};
use super::menu;
use crate::globe::WorldView;
use crate::ui::pad::icons::{self, Icon};
use crate::ui::pad::{ViewList, readout};
use crate::ui::{AppState, Workspace};
use vale_shell::pad::metrics::DESK_TOUCH;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, panel_row};

pub const GLOBE: &str = "Globe";
pub const FLAT: &str = "Flat";
pub const ZOOM_OUT: &str = "Zoom out";
pub const ZOOM_IN: &str = "Zoom in";
/// The cell that opens the View popover.
pub const VIEW: &str = crate::ui::pad::VIEW;

/// The factor of one step of zoom.
pub const ZOOM_STEP: f64 = 1.25;

/// The state of the view control.
#[derive(Default)]
pub struct ViewState {
    /// The View cell in the last frame.
    pub button: Option<Rect>,
    /// The View popover in the last frame.
    pub popover: Option<Rect>,
    /// The card that a row of the popover opened, in the last frame.
    pub list: Option<Rect>,
}

/// The width of the View popover.
const POPOVER_WIDTH: f32 = 260.0;
/// The width of the list of the projections.
const PROJECTIONS_WIDTH: f32 = 220.0;
/// The width of the settings of the rock overlay.
const OVERLAY_WIDTH: f32 = 300.0;

/// The space between the edge of the control and its cells.
const INSET: f32 = (VIEW_CONTROL - DESK_TOUCH) / 2.0;
/// The space of the divider between the views and the zoom.
const DIVIDER: f32 = 9.0;
/// The size of an icon.
const ICON: f32 = 18.0;

/// A cell of the control.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Cell {
    View(WorldView),
    Options,
    Divider,
    Zoom(bool),
}

/// Draws the view control in `room`, from its right edge. The control is as
/// wide as its cells.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, room: Rect) -> Rect {
    let cells: &[Cell] = match state.workspace {
        Workspace::Globe => &[
            Cell::View(WorldView::Globe),
            Cell::View(WorldView::Flat),
            Cell::Options,
            Cell::Divider,
            Cell::Zoom(false),
            Cell::Zoom(true),
        ],
        Workspace::Atlas => &[Cell::Zoom(false), Cell::Zoom(true)],
    };
    let width = |c: &Cell| {
        if *c == Cell::Divider {
            DIVIDER
        } else {
            DESK_TOUCH
        }
    };
    let inner: f32 = cells.iter().map(width).sum();
    let size = vec2((inner + 2.0 * INSET).min(room.width()), VIEW_CONTROL);
    let rect = Rect::from_min_size(room.right_top() - vec2(size.x, 0.0), size);
    glass(ui, rect);
    state.desk.view.button = None;
    let mut x = rect.left() + INSET;
    for cell in cells {
        let w = width(cell);
        let place = Rect::from_min_size(pos2(x, rect.top() + INSET), vec2(w, DESK_TOUCH));
        x += w;
        match *cell {
            Cell::Divider => {
                let line = Rect::from_center_size(place.center(), vec2(1.0, DESK_TOUCH - 10.0));
                ui.painter().rect_filled(line, 0.0, theme::divider());
            }
            Cell::View(view) => {
                let (name, icon) = match view {
                    WorldView::Globe => (GLOBE, Icon::World),
                    WorldView::Flat => (FLAT, Icon::Map),
                };
                let on = state.globe.world_view == view;
                if button(ui, place, name, Some(icon), on).clicked() {
                    state.globe.world_view = view;
                }
            }
            Cell::Options => {
                let open = state.pad.view_menu;
                state.desk.view.button = Some(place);
                if button(ui, place, VIEW, Some(Icon::Grid), open).clicked() {
                    state.pad.view_menu = !open;
                    state.pad.view_list = None;
                }
            }
            Cell::Zoom(closer) => {
                let (name, icon) = if closer {
                    (ZOOM_IN, Some(Icon::Plus))
                } else {
                    (ZOOM_OUT, None)
                };
                if button(ui, place, name, icon, false).clicked() {
                    zoom(state, rect, closer);
                }
            }
        }
    }
    rect
}

/// Paints a surface of Liquid Glass at `rect`, on the layer of `ui`, and
/// keeps the pointer off the canvas below it.
fn glass(ui: &egui::Ui, rect: Rect) {
    super::glass::paint(ui.painter(), rect, SURFACE_RADIUS);
    ui.interact(
        rect,
        ui.id().with("desk-view-surface"),
        egui::Sense::hover(),
    );
}

/// The View popover above the view control, at its right edge, and the
/// card that one of its rows opens, at the left of the popover. A press outside them and outside the View cell closes them.
pub fn popover(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let view = &mut state.desk.view;
    view.popover = None;
    view.list = None;
    let flat = state.globe.world_view == WorldView::Flat;
    let button = view.button.filter(|_| state.workspace == Workspace::Globe);
    let Some(button) = button.filter(|_| state.pad.view_menu) else {
        state.pad.view_menu = false;
        state.pad.view_list = None;
        return;
    };
    readout::close_view_list(state);
    let rows = readout::view_option_rows(state, flat);
    let height = 2.0 * menu::MENU_PAD + rows * panel_row();
    let control = rects.view_control;
    let rect = Rect::from_min_size(
        pos2(
            control.right() - POPOVER_WIDTH,
            control.top() - MARGIN - height,
        ),
        vec2(POPOVER_WIDTH, height),
    );
    let list = |open: ViewList| {
        let width = match open {
            ViewList::Projections => PROJECTIONS_WIDTH,
            ViewList::Overlay => OVERLAY_WIDTH,
        };
        let height = 2.0 * menu::MENU_PAD + readout::view_list_height(open);
        let top = (rect.bottom() - height).max(rects.title_bar.bottom() + MARGIN);
        let left = rect.left() - MARGIN - width;
        Rect::from_min_size(pos2(left, top), vec2(width, height))
    };
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if let Some(pos) = pressed {
        let in_list = state
            .pad
            .view_list
            .is_some_and(|open| list(open).contains(pos));
        if !in_list && !rect.contains(pos) && !button.contains(pos) {
            state.pad.view_menu = false;
            state.pad.view_list = None;
            return;
        }
        if !in_list {
            state.pad.view_list = None;
        }
    }
    let mut controls = Controls::new();
    let origin = button.center().clamp(rect.min, rect.max);
    menu::card(ctx, "desk-view-popover", rect, origin, |ui| {
        readout::view_options(&mut pad_rows(ui), state, &mut controls, flat);
    });
    state.desk.view.popover = Some(rect);
    if let Some(open) = state.pad.view_list {
        let list = list(open);
        state.desk.view.list = Some(list);
        let row = readout::view_list_row(open);
        let opener = controls.iter().find(|c| c.name == row);
        let origin = opener
            .map_or(rect, |c| c.rect)
            .center()
            .clamp(list.min, list.max);
        match open {
            ViewList::Projections => {
                readout::projections(ctx, state, &mut controls, list, origin);
            }
            ViewList::Overlay => menu::card(ctx, "desk-overlay", list, origin, |ui| {
                readout::overlay_rows(&mut pad_rows(ui), state, &mut controls);
            }),
        }
    }
}

/// The part of a menu card for rows of the iPad, which reach past their
/// sides with their highlights.
fn pad_rows(ui: &mut egui::Ui) -> egui::Ui {
    let side = widgets::menu_inset().x - menu::MENU_PAD;
    let inner = ui.max_rect().shrink2(vec2(side, 0.0));
    let layout = egui::Layout::top_down(egui::Align::Min);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ui
}

/// Zooms the view of the workspace one step, in or out.
pub fn zoom(state: &mut AppState, control: Rect, closer: bool) {
    let factor = if closer { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
    match state.workspace {
        Workspace::Globe => {
            let zoom = state.globe.zoom();
            state.globe.set_zoom(zoom * factor);
        }
        Workspace::Atlas => {
            // The page zooms about the middle of the canvas.
            let at = state
                .desk
                .rects
                .map_or(control.center(), |r| r.free.center());
            crate::ui::atlas::zoom_page(state, at, factor);
        }
    }
}

/// A capsule button with an icon. With no icon, it shows a minus.
fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    name: &str,
    icon: Option<Icon>,
    on: bool,
) -> egui::Response {
    let resp = ui
        .interact(
            rect,
            egui::Id::new(("desk-view", name)),
            egui::Sense::click(),
        )
        .on_hover_text(name);
    let fill = if on {
        Some(theme::raise())
    } else {
        resp.hovered().then(|| theme::raise().gamma_multiply(0.6))
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    }
    let color = if on {
        theme::text_color()
    } else {
        theme::mute()
    };
    match icon {
        Some(icon) => icons::paint(ui.painter(), rect, icon, ICON, color),
        None => {
            let bar = Rect::from_center_size(rect.center(), vec2(ICON * 0.6, 1.6));
            ui.painter().rect_filled(bar, 0.8, color);
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    resp
}
