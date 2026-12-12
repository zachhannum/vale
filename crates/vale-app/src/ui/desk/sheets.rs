//! The sheets of the window: the world form, the export form, and the list
//! of the worlds of "Open world…". A sheet hangs from the title bar in the
//! middle of the window. The banner of a failed save is below the title bar.

use eframe::egui::{self, Rect, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, panel_row};

use super::geometry::{MARGIN, Rects};
use crate::ui::pad::geometry::ROW;
use crate::ui::pad::readout;
use crate::ui::{Action, AppState, export_form, world_form};

/// The title of the list of the worlds.
pub const OPEN_WORLD_TITLE: &str = "Open world";
/// The text of the list of the worlds with no world.
pub const NO_WORLDS: &str = "No worlds";
/// The width of the list of the worlds.
const LIST_WIDTH: f32 = 400.0;
/// The most rows of worlds that the list shows. More rows scroll.
const LIST_ROWS: usize = 10;

/// The place of a sheet of the size that it wants in the window of `rects`.
pub fn place(rects: &Rects, width: f32, height: f32) -> Rect {
    let window = rects.canvas;
    let top = rects.title_bar.bottom() + MARGIN;
    let width = width.min(window.width() - 2.0 * MARGIN);
    let height = height.min(window.bottom() - MARGIN - top);
    Rect::from_min_size(
        pos2(window.center().x - width / 2.0, top),
        vec2(width, height),
    )
}

/// Draws the open sheet and the banner.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let mut controls = Controls::new();
    let screen = rects.canvas;
    world_form::sheet(ctx, state, &mut controls, screen, |width, height| {
        place(rects, width, height)
    });
    export_form::sheet(ctx, state, &mut controls, screen, false, 0.0, |body| {
        let rect = place(rects, export_form::WIDTH, ROW + body);
        (rect, theme::CARD_RADIUS.into())
    });
    open_world(ctx, state, &mut controls, rects);
    let room = rects.free.shrink(MARGIN);
    readout::banner_in(ctx, state, room, rects.title_bar.bottom() + MARGIN);
}

/// The list of the worlds of "Open world…". A click on a world opens it.
fn open_world(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let Some(worlds) = state.desk.menu.open_list.take() else {
        return;
    };
    let row = panel_row();
    let shown = worlds.len().clamp(1, LIST_ROWS) as f32 * row;
    let rect = place(rects, LIST_WIDTH, ROW + shown + 2.0 * MARGIN);
    let current = state.session.as_ref().map(|s| s.path().to_path_buf());
    let mut open = true;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(
        ctx,
        "desk-open-world",
        rects.canvas,
        rect,
        radius,
        false,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let title =
                crate::ui::pad::widgets::title_row(ui, controls, OPEN_WORLD_TITLE, None, false);
            if title.close {
                open = false;
            }
            let inner = ui
                .available_rect_before_wrap()
                .shrink2(vec2(widgets::BODY_PAD, 0.0));
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            ui.spacing_mut().item_spacing.y = 0.0;
            if worlds.is_empty() {
                widgets::text_row(&mut ui, controls, NO_WORLDS, 0.0, false, false);
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("desk-open-world-list")
                .max_height(shown)
                .show(&mut ui, |ui| {
                    ui.set_width(inner.width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for world in &worlds {
                        let here = current.as_ref() == Some(&world.path);
                        let resp = widgets::text_row(ui, controls, &world.name, 0.0, here, true);
                        if here {
                            let tick = Rect::from_center_size(
                                pos2(resp.rect.right() - 10.0, resp.rect.center().y),
                                vec2(16.0, 16.0),
                            );
                            icons::paint(ui.painter(), tick, Icon::Tick, 16.0, theme::text_color());
                        }
                        if resp.clicked() {
                            if !here {
                                state.actions.push(Action::OpenWorld(world.path.clone()));
                            }
                            open = false;
                        }
                    }
                });
        },
    );
    if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    if open {
        state.desk.menu.open_list = Some(worlds);
    }
}
