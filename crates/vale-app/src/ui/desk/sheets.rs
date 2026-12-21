//! The sheets of the window: the world form, the Settings page, the export
//! forms, the raster form, and the list of the worlds of "Open world…". A sheet hangs from the title bar in the
//! middle of the window. The banner of a failed save is below the title bar.

use eframe::egui::{self, Rect, pos2, vec2};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::geometry::{MARGIN, Rects};
use super::menu;
use crate::ui::pad::geometry::ROW;
use crate::ui::pad::readout;
use crate::ui::{
    Action, AppState, about, export_form, raster_export_form, raster_form, settings_page,
    world_form,
};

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
    settings_page::sheet(ctx, state, &mut controls, screen, |width, height| {
        place(rects, width, height)
    });
    about::sheet(ctx, state, &mut controls, screen, |width, height| {
        place(rects, width, height)
    });
    export_form::sheet(ctx, state, &mut controls, screen, false, 0.0, |body| {
        let rect = place(rects, export_form::WIDTH, ROW + body);
        (rect, theme::CARD_RADIUS.into())
    });
    raster_form::sheet(ctx, state, &mut controls, screen, |body| {
        place(rects, raster_form::WIDTH, ROW + body)
    });
    raster_export_form::sheet(ctx, state, &mut controls, screen, false, 0.0, |body| {
        let rect = place(rects, raster_export_form::WIDTH, ROW + body);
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
    let shown = worlds.len().clamp(1, LIST_ROWS) as f32 * menu::ITEM;
    let rect = place(rects, LIST_WIDTH, ROW + shown + menu::MENU_PAD);
    let current = state.session.as_ref().map(|s| s.path().to_path_buf());
    let platform = state.desk.platform;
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
            let top = ui.available_rect_before_wrap().top();
            let inner = Rect::from_min_max(
                pos2(rect.left() + menu::MENU_PAD, top),
                pos2(
                    rect.right() - menu::MENU_PAD,
                    rect.bottom() - menu::MENU_PAD,
                ),
            );
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            ui.spacing_mut().item_spacing.y = 0.0;
            if worlds.is_empty() {
                menu::command_item(&mut ui, controls, platform, NO_WORLDS, None, false);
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
                        let resp =
                            menu::command_item(ui, controls, platform, &world.name, None, true);
                        if here {
                            menu::tick(ui, resp.rect);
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
