//! The view control at the lower right of the canvas: Globe or Flat, zoom
//! out, and zoom in. In the Atlas workspace: zoom out and zoom in.

use eframe::egui::{self, Rect, pos2, vec2};

use super::geometry::{SURFACE_RADIUS, VIEW_CONTROL};
use crate::globe::WorldView;
use crate::ui::pad::icons::{self, Icon};
use crate::ui::{AppState, Workspace};
use vale_shell::pad::metrics::DESK_TOUCH;
use vale_shell::pad::theme;

pub const GLOBE: &str = "Globe";
pub const FLAT: &str = "Flat";
pub const ZOOM_OUT: &str = "Zoom out";
pub const ZOOM_IN: &str = "Zoom in";

/// The factor of one step of zoom.
pub const ZOOM_STEP: f64 = 1.25;

/// The state of the view control.
#[derive(Default)]
pub struct ViewState {}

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
    ui.painter()
        .rect_filled(rect, SURFACE_RADIUS, theme::glass_tone());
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
