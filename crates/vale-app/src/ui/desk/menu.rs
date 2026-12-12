//! The menus of the menu button of the title bar on Windows and Linux: a
//! glass card with the names of the menus, and a card with the items of the
//! open menu, each with its key.

use eframe::egui::{self, Align2, Pos2, Rect, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::Platform;
use super::command::{Item, Menu};
use super::geometry::{MARGIN, Rects};
use crate::ui::AppState;

/// The state of the menus.
#[derive(Default)]
pub struct MenuState {
    /// The menu button opened the menus.
    pub open: bool,
    /// The menu that shows its items.
    pub menu: Option<Menu>,
    /// The places of the cards in the last frame.
    pub rects: Vec<Rect>,
}

impl MenuState {
    /// Opens the menus, or closes them while they are open.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.menu = self.open.then_some(Menu::World);
    }
}

const NAMES_WIDTH: f32 = 140.0;
const ITEMS_WIDTH: f32 = 260.0;
const DIVIDER: f32 = 13.0;

/// Draws the open menus below the menu button, on Windows and Linux.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    if !state.desk.menu.open || state.desk.platform == Platform::Mac {
        state.desk.menu.rects.clear();
        return;
    }
    let origin = pos2(
        rects.title_bar.left() + MARGIN,
        rects.title_bar.bottom() + MARGIN,
    );
    show(ctx, state, origin);
}

/// Shows the menus with the top-left corner at `origin`. A press outside
/// the menus closes them, and a click on an item runs its command.
pub fn show(ctx: &egui::Context, state: &mut AppState, origin: Pos2) {
    let row = widgets::panel_row();
    let inset = widgets::menu_inset();
    let backdrop = state.globe.backdrop();
    let mut controls = Controls::default();
    let menu_state = &state.desk.menu;
    let open = menu_state.menu.unwrap_or(Menu::World);
    let names = Rect::from_min_size(
        origin,
        vec2(NAMES_WIDTH, 2.0 * inset.y + Menu::ALL.len() as f32 * row),
    );
    let items = open.items(state.workspace);
    let dividers = items.iter().filter(|i| **i == Item::Divider).count() as f32;
    let height = 2.0 * inset.y + (items.len() as f32 - dividers) * row + dividers * DIVIDER;
    let index = Menu::ALL.iter().position(|m| *m == open).unwrap_or(0) as f32;
    let top = names.top() + index * row;
    let list = Rect::from_min_size(pos2(names.right() + MARGIN, top), vec2(ITEMS_WIDTH, height));
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|pos| !names.contains(pos) && !list.contains(pos)) {
        state.desk.menu.open = false;
        return;
    }
    let mut hovered = None;
    widgets::menu_card(ctx, backdrop, "desk-menus", names, origin, |ui| {
        for menu in Menu::ALL {
            let resp = widgets::text_row(ui, &mut controls, menu.name(), 0.0, menu == open, true);
            let chevron = Rect::from_center_size(
                pos2(resp.rect.right() - 8.0, resp.rect.center().y),
                vec2(16.0, 16.0),
            );
            icons::paint(ui.painter(), chevron, Icon::Open, 16.0, theme::mute());
            if resp.hovered() || resp.clicked() {
                hovered = Some(menu);
            }
        }
    });
    let mut picked = None;
    let platform = state.desk.platform;
    let state_ref = &*state;
    widgets::menu_card(
        ctx,
        backdrop,
        "desk-menu-items",
        list,
        list.left_top(),
        |ui| {
            for item in &items {
                let Item::Command(command) = *item else {
                    let (rule, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), DIVIDER),
                        egui::Sense::hover(),
                    );
                    let y = rule.center().y;
                    ui.painter().line_segment(
                        [pos2(rule.left(), y), pos2(rule.right(), y)],
                        egui::Stroke::new(1.0, theme::divider()),
                    );
                    continue;
                };
                let enabled = command.enabled(state_ref);
                let title = command.title(state_ref);
                let resp =
                    widgets::text_row_as(ui, &mut controls, title, title, 22.0, false, enabled);
                if command.checked(state_ref) {
                    let tick = Rect::from_center_size(
                        pos2(resp.rect.left() + 8.0, resp.rect.center().y),
                        vec2(16.0, 16.0),
                    );
                    icons::paint(ui.painter(), tick, Icon::Tick, 16.0, theme::text_color());
                }
                if let Some(key) = command.key() {
                    let color = if enabled {
                        theme::mute()
                    } else {
                        theme::mute().gamma_multiply(0.5)
                    };
                    ui.painter().text(
                        pos2(resp.rect.right(), resp.rect.center().y),
                        Align2::RIGHT_CENTER,
                        key.label(platform),
                        theme::body(),
                        color,
                    );
                }
                if resp.clicked() {
                    picked = Some(command);
                }
            }
        },
    );
    let menu = &mut state.desk.menu;
    menu.rects = vec![names, list];
    if let Some(m) = hovered {
        menu.menu = Some(m);
    }
    if let Some(command) = picked {
        menu.open = false;
        command.run(state);
    }
}
