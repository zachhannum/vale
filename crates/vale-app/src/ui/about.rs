//! The About card: the version, the build number, and the commit of the
//! app, and the log for a bug report.

use eframe::egui::{self, Rect, pos2, vec2};

use super::pad::geometry::{GAP, MARGIN, ROW, Rects};
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls, panel_row};
use super::{Action, AppState};
use crate::build_info::BuildInfo;

pub const TITLE: &str = "About Vale";
pub const VERSION: &str = "Version";
pub const BUILD: &str = "Build";
pub const COMMIT: &str = "Commit";
pub const COPY_VERSION: &str = "Copy version";
pub const SHARE_LOG: &str = "Share log…";
pub const SHOW_LOG: &str = "Show log";
pub const CARD: &str = "about";
const WIDTH: f32 = 360.0;
const BUTTON_GAP: f32 = 14.0;
const BOTTOM: f32 = 16.0;

/// The button of the log: the share sheet where the host shares files,
/// and the file manager on the desktop.
fn log_button(state: &AppState) -> Option<&'static str> {
    if state.share_exports {
        Some(SHARE_LOG)
    } else if cfg!(target_os = "android") {
        None
    } else {
        Some(SHOW_LOG)
    }
}

/// The card in the middle of the window, with its top at `top`. The desktop
/// layout and the plain layout show it.
pub fn window(ctx: &egui::Context, state: &mut AppState, top: f32) {
    let screen = ctx.content_rect();
    let mut controls = Controls::default();
    sheet(ctx, state, &mut controls, screen, |width, height| {
        let width = width.min(screen.width() - 2.0 * MARGIN);
        let height = height.min(screen.bottom() - MARGIN - top);
        Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The card in the iPad layout, below the workspace bar.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    sheet(ctx, state, controls, rects.screen, |width, height| {
        let part = super::pad::geometry::canvas_part(rects.screen, rects.fold);
        let bottom = rects.panel_bottom.min(part.bottom());
        let width = width.min(part.width() - 2.0 * MARGIN);
        let height = height.min(bottom - rects.bands.top - GAP);
        let top = (rects.workspace.bottom() + GAP).min(bottom - height);
        Rect::from_min_size(
            pos2(part.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The card over a clear layer that takes each touch on `screen`. `place`
/// gives the place of the card from the width and the height that it wants.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    place: impl FnOnce(f32, f32) -> Rect,
) {
    if !state.about {
        return;
    }
    let info = BuildInfo::current();
    let log = log_button(state);
    let buttons = 1.0 + f32::from(log.is_some());
    let height = ROW + 3.0 * panel_row() + BUTTON_GAP + buttons * panel_row() + BOTTOM;
    let height_id = egui::Id::new(CARD).with("height");
    let height = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(height);
    let rect = place(WIDTH, height);

    // The card covers each other control.
    controls.clear();
    let mut close = false;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(ctx, CARD, screen, rect, radius, false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        close = widgets::title_row(ui, controls, TITLE, None, false).close;
        let inner = ui.available_rect_before_wrap().shrink2(vec2(BODY_PAD, 0.0));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::detail_row(ui, VERSION, &info.version);
        widgets::detail_row(ui, BUILD, &info.build);
        widgets::detail_row(ui, COMMIT, &info.commit);
        ui.add_space(BUTTON_GAP);
        if widgets::button_row(ui, controls, COPY_VERSION, true).clicked() {
            crate::clipboard::set(ui.ctx(), &info.line());
        }
        if let Some(name) = log {
            let row = widgets::button_row(ui, controls, name, true);
            if row.clicked() {
                state.actions.push(match name {
                    SHARE_LOG => Action::ShareLog(row.rect),
                    _ => Action::ShowLog,
                });
            }
        }
        let bottom = (controls.iter()).fold(ui.min_rect().bottom(), |b, c| b.max(c.rect.bottom()));
        ctx.data_mut(|d| d.insert_temp(height_id, bottom - rect.top() + BOTTOM));
    });
    if close {
        state.about = false;
    }
}
