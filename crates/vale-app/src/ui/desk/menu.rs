//! The menus of the title bar. On Windows and Linux, the menu button opens
//! a glass card with the names of the menus, and a card with the items of
//! the open menu, each with its key. The world menu opens a card with the
//! items of the World menu.

use eframe::egui::{self, Align2, Pos2, Rect, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::Platform;
use super::command::{Command, Item, Menu};
use super::geometry::{MARGIN, Rects};
use crate::ui::AppState;

/// The state of the menus.
#[derive(Default)]
pub struct MenuState {
    /// The menu button opened the menus.
    pub open: bool,
    /// The menu that shows its items.
    pub menu: Option<Menu>,
    /// The world menu of the title bar is open.
    pub world: bool,
    /// The places of the cards in the last frame.
    pub rects: Vec<Rect>,
}

impl MenuState {
    /// Opens the menus, or closes them while they are open.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.menu = self.open.then_some(Menu::World);
        self.world = false;
    }

    /// Opens the world menu, or closes it while it is open.
    pub fn toggle_world(&mut self) {
        self.world = !self.world;
        self.open = false;
    }
}

const NAMES_WIDTH: f32 = 140.0;
const ITEMS_WIDTH: f32 = 260.0;
const DIVIDER: f32 = 13.0;

/// Draws the open menus: the menus of the menu button below it, on
/// Windows and Linux, and the world menu below the name of the world.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let frame = &state.desk.frame;
    let (bar, world) = (frame.menu_clicked, frame.world_menu_clicked);
    if bar {
        state.desk.menu.toggle();
    } else if world {
        state.desk.menu.toggle_world();
    }
    state.desk.menu.rects.clear();
    if state.desk.menu.world {
        let anchor = state.desk.frame.world_menu_rect.unwrap_or(rects.title_bar);
        show_world(
            ctx,
            state,
            pos2(anchor.left(), rects.title_bar.bottom() + MARGIN),
        );
    } else if state.desk.menu.open && state.desk.platform != Platform::Mac {
        let origin = pos2(
            rects.title_bar.left() + MARGIN,
            rects.title_bar.bottom() + MARGIN,
        );
        show(ctx, state, origin);
    }
}

/// True if the pointer was pressed outside the menus and their buttons in
/// the title bar.
fn pressed_outside(ctx: &egui::Context, state: &AppState, cards: &[Rect]) -> bool {
    let frame = &state.desk.frame;
    let buttons = [frame.menu_rect, frame.world_menu_rect];
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    pressed.is_some_and(|pos| {
        !cards.iter().any(|r| r.contains(pos)) && !buttons.iter().flatten().any(|r| r.contains(pos))
    })
}

/// The height of a card with `items`.
fn items_height(items: &[Item]) -> f32 {
    let row = vale_shell::pad::metrics::row();
    let inset = widgets::menu_inset();
    let dividers = items.iter().filter(|i| **i == Item::Divider).count() as f32;
    2.0 * inset.y + (items.len() as f32 - dividers) * row + dividers * DIVIDER
}

/// Shows the World menu with the top-left corner at `origin`.
pub fn show_world(ctx: &egui::Context, state: &mut AppState, origin: Pos2) {
    let items = Menu::World.items(state.workspace);
    let list = Rect::from_min_size(origin, vec2(ITEMS_WIDTH, items_height(&items)));
    if pressed_outside(ctx, state, &[list]) {
        state.desk.menu.world = false;
        return;
    }
    let mut controls = Controls::default();
    let picked = items_card(ctx, state, &mut controls, "desk-world-menu", list, &items);
    state.desk.menu.rects = vec![list];
    if let Some(command) = picked {
        state.desk.menu.world = false;
        command.run(state);
    }
}

/// Shows the menus with the top-left corner at `origin`. A press outside
/// the menus closes them, and a click on an item runs its command.
pub fn show(ctx: &egui::Context, state: &mut AppState, origin: Pos2) {
    let row = vale_shell::pad::metrics::row();
    let inset = widgets::menu_inset();
    let backdrop = state.globe.backdrop();
    let mut controls = Controls::default();
    let open = state.desk.menu.menu.unwrap_or(Menu::World);
    let names = Rect::from_min_size(
        origin,
        vec2(NAMES_WIDTH, 2.0 * inset.y + Menu::ALL.len() as f32 * row),
    );
    let items = open.items(state.workspace);
    let height = items_height(&items);
    let index = Menu::ALL.iter().position(|m| *m == open).unwrap_or(0) as f32;
    let top = names.top() + index * row;
    let list = Rect::from_min_size(pos2(names.right() + MARGIN, top), vec2(ITEMS_WIDTH, height));
    if pressed_outside(ctx, state, &[names, list]) {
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
    let picked = items_card(ctx, state, &mut controls, "desk-menu-items", list, &items);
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

/// Draws a card with the items of a menu in `list`. Returns the command of
/// the item that was clicked.
fn items_card(
    ctx: &egui::Context,
    state: &AppState,
    controls: &mut Controls,
    id: &str,
    list: Rect,
    items: &[Item],
) -> Option<Command> {
    let mut picked = None;
    let platform = state.desk.platform;
    widgets::menu_card(
        ctx,
        state.globe.backdrop(),
        id,
        list,
        list.left_top(),
        |ui| {
            for item in items {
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
                let enabled = command.enabled(state);
                let title = command.title(state);
                let resp = widgets::text_row_as(ui, controls, title, title, 22.0, false, enabled);
                if command.checked(state) {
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
    picked
}
