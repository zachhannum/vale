//! The menus of the title bar. On Windows and Linux, the menu button opens
//! a glass card with the names of the menus, and a card with the items of
//! the open menu, each with its key. The world menu opens a card with the
//! items of the World menu.

use std::path::PathBuf;

use eframe::egui::{self, Align2, Pos2, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::Platform;
use super::command::{Command, Item, Menu};
use super::geometry::{MARGIN, Rects, SURFACE_RADIUS};
use crate::session::{WorldFile, worlds_of};
use crate::ui::pad::{DELETE_LAYER, RENAME_LAYER};
use crate::ui::{Action, AppState, Workspace};

/// The state of the menus.
#[derive(Default)]
pub struct MenuState {
    /// The menu button opened the menus.
    pub open: bool,
    /// The menu that shows its items.
    pub menu: Option<Menu>,
    /// The world menu of the title bar is open.
    pub world: bool,
    /// The worlds of the folder of the projects while a menu is open.
    pub worlds: Option<Vec<WorldFile>>,
    /// The sheet of "Open world…" is open, with these worlds.
    pub open_list: Option<Vec<WorldFile>>,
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

    /// Opens the list of the worlds of the project files at `paths`.
    pub fn open_worlds(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.open_list = Some(worlds_of(paths));
        self.open = false;
        self.world = false;
    }
}

/// The width of the card of the names of the menus.
const NAMES_WIDTH: f32 = 160.0;
/// The width of the card of the items of a menu.
const ITEMS_WIDTH: f32 = 280.0;
/// The space between the edge of a menu card and its items.
pub const MENU_PAD: f32 = widgets::MENU_PAD;
/// The height of an item of a menu.
pub const ITEM: f32 = widgets::MENU_ITEM;
/// The space between the edge of the highlight of an item and its text.
pub const ITEM_PAD: f32 = widgets::MENU_ITEM_PAD;
/// The height of a divider, with its margins.
const DIVIDER: f32 = 9.0;
/// The room of the tick at the left of the text of an item.
const TICK: f32 = 18.0;
/// The most worlds that the world menu shows. More worlds scroll.
const WORLD_ROWS: usize = 8;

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
    let bar_open = state.desk.menu.open && state.desk.platform != Platform::Mac;
    if !state.desk.menu.world && !bar_open {
        state.desk.menu.worlds = None;
        return;
    }
    if state.desk.menu.worlds.is_none() {
        let paths = state.projects.paths(state.files.as_ref());
        state.desk.menu.worlds = Some(worlds_of(paths));
    }
    if state.desk.menu.world {
        let anchor = state.desk.frame.world_menu_rect.unwrap_or(rects.title_bar);
        show_world(
            ctx,
            state,
            pos2(anchor.left(), rects.title_bar.bottom() + MARGIN),
        );
    } else {
        let origin = pos2(
            rects.title_bar.left() + MARGIN,
            rects.title_bar.bottom() + MARGIN,
        );
        show(ctx, state, origin);
    }
}

/// The width of the menu of a layer row.
const LAYER_MENU_WIDTH: f32 = 180.0;

/// Draws the menu of a layer row that a right-click opened, at the
/// pointer. A press outside it, Escape, or a click on an item closes it.
pub fn layer_menu(ctx: &egui::Context, state: &mut AppState) {
    let Some(open) = state.pad.cards.menu else {
        return;
    };
    let name = state.doc.project.layer(open.layer).map(|l| l.name.clone());
    let Some(name) = name.filter(|_| state.workspace == Workspace::Globe) else {
        state.pad.cards.menu = None;
        return;
    };
    let size = vec2(LAYER_MENU_WIDTH, 2.0 * MENU_PAD + 2.0 * ITEM);
    let screen = ctx.content_rect();
    let min = open.at.min(screen.max - size - vec2(MARGIN, MARGIN));
    let rect = Rect::from_min_size(min, size);
    let outside = ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
    });
    if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.pad.cards.menu = None;
        return;
    }
    let mut controls = Controls::default();
    let mut picked = None;
    card(ctx, "desk-layer-menu", rect, open.at, |ui| {
        for label in [RENAME_LAYER, DELETE_LAYER] {
            if item(ui, &mut controls, label, label, true, false).clicked() {
                picked = Some(label);
            }
        }
    });
    let Some(label) = picked else {
        return;
    };
    state.pad.cards.menu = None;
    let list = state.pad.cards.lists.entry(open.card).or_default();
    list.clear_for_change();
    if label == RENAME_LAYER {
        list.rename = Some((open.layer, name));
    } else {
        state.remove_layer(open.layer);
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

/// The height of the list of `worlds` in a menu, with its divider.
fn worlds_height(worlds: usize) -> f32 {
    match worlds {
        0 => 0.0,
        n => n.min(WORLD_ROWS) as f32 * ITEM + DIVIDER,
    }
}

/// The height of a card with `items`, and with `worlds` in its list of the
/// worlds.
pub fn items_height(items: &[Item], worlds: usize) -> f32 {
    let rows: f32 = items
        .iter()
        .map(|item| match item {
            Item::Command(_) => ITEM,
            Item::Worlds => worlds_height(worlds),
            Item::Divider => DIVIDER,
        })
        .sum();
    2.0 * MENU_PAD + rows
}

/// The number of worlds in the menus.
fn world_count(state: &AppState) -> usize {
    state.desk.menu.worlds.as_ref().map_or(0, Vec::len)
}

/// Shows the World menu with the top-left corner at `origin`.
pub fn show_world(ctx: &egui::Context, state: &mut AppState, origin: Pos2) {
    let items = Menu::World.items(state.workspace);
    let height = items_height(&items, world_count(state));
    let list = Rect::from_min_size(origin, vec2(ITEMS_WIDTH, height));
    if pressed_outside(ctx, state, &[list]) {
        state.desk.menu.world = false;
        return;
    }
    let mut controls = Controls::default();
    let picked = items_card(ctx, state, &mut controls, "desk-world-menu", list, &items);
    state.desk.menu.rects = vec![list];
    if let Some(picked) = picked {
        state.desk.menu.world = false;
        picked.run(state);
    }
}

/// Shows the menus with the top-left corner at `origin`. A press outside
/// the menus closes them, and a click on an item runs its command.
pub fn show(ctx: &egui::Context, state: &mut AppState, origin: Pos2) {
    let mut controls = Controls::default();
    let open = state.desk.menu.menu.unwrap_or(Menu::World);
    let names = Rect::from_min_size(
        origin,
        vec2(NAMES_WIDTH, 2.0 * MENU_PAD + Menu::ALL.len() as f32 * ITEM),
    );
    let items = open.items(state.workspace);
    let height = items_height(&items, world_count(state));
    let index = Menu::ALL.iter().position(|m| *m == open).unwrap_or(0) as f32;
    let top = names.top() + index * ITEM;
    let list = Rect::from_min_size(pos2(names.right() + MARGIN, top), vec2(ITEMS_WIDTH, height));
    if pressed_outside(ctx, state, &[names, list]) {
        state.desk.menu.open = false;
        return;
    }
    let mut hovered = None;
    card(ctx, "desk-menus", names, origin, |ui| {
        for menu in Menu::ALL {
            let resp = item(
                ui,
                &mut controls,
                menu.name(),
                menu.name(),
                true,
                menu == open,
            );
            let chevron = Rect::from_center_size(
                pos2(resp.rect.right() - ITEM_PAD - 6.0, resp.rect.center().y),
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
    if let Some(picked) = picked {
        menu.open = false;
        picked.run(state);
    }
}

/// A glass card of a menu in `rect`, with the items from the top. The card
/// grows from `origin`.
pub fn card(
    ctx: &egui::Context,
    id: &str,
    rect: Rect,
    origin: Pos2,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let order = egui::Order::Foreground;
    let radius = SURFACE_RADIUS.into();
    let backdrop = widgets::backdrop(ctx);
    widgets::card_from(ctx, backdrop, id, rect, order, radius, origin, |ui| {
        let inner = rect.shrink(MENU_PAD);
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        contents(&mut ui);
    });
}

/// An item of a menu: a row with `text`, and a capsule highlight while the
/// pointer is over it or while `on`. `name` is the name of the control.
pub fn item(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &str,
    enabled: bool,
    on: bool,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM), Sense::hover());
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), enabled, None);
    let hot = enabled && (resp.hovered() || resp.is_pointer_button_down_on());
    if on || hot {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::raise());
    }
    let color = widgets::fade(theme::text_color(), enabled);
    let at = pos2(rect.left() + ITEM_PAD, rect.center().y);
    let painter = ui
        .painter()
        .with_clip_rect(rect.shrink2(vec2(ITEM_PAD, 0.0)));
    painter.text(at, Align2::LEFT_CENTER, text, theme::body(), color);
    resp
}

/// A line between two groups of items.
fn divider(ui: &mut egui::Ui) {
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), DIVIDER), Sense::hover());
    let line = Rect::from_center_size(rule.center(), vec2(rule.width() - 2.0 * ITEM_PAD, 1.0));
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

/// The item that a click picked in a menu.
pub enum Picked {
    Command(Command),
    World(PathBuf),
}

impl Picked {
    fn run(self, state: &mut AppState) {
        match self {
            Picked::Command(command) => {
                command.run(state);
            }
            Picked::World(path) => state.actions.push(Action::OpenWorld(path)),
        }
    }
}

/// Draws a card with the items of a menu in `list`. Returns the item that
/// was clicked.
fn items_card(
    ctx: &egui::Context,
    state: &AppState,
    controls: &mut Controls,
    id: &str,
    list: Rect,
    items: &[Item],
) -> Option<Picked> {
    let mut picked = None;
    let platform = state.desk.platform;
    card(ctx, id, list, list.left_top(), |ui| {
        for entry in items {
            let command = match *entry {
                Item::Divider => {
                    divider(ui);
                    continue;
                }
                Item::Worlds => {
                    if let Some(path) = worlds(ui, state, controls) {
                        picked = Some(Picked::World(path));
                    }
                    continue;
                }
                Item::Command(command) => command,
            };
            let enabled = command.enabled(state);
            let title = command.title(state);
            let resp = command_item(ui, controls, platform, title, command.key(), enabled);
            if command.checked(state) {
                tick(ui, resp.rect);
            }
            if resp.clicked() {
                picked = Some(Picked::Command(command));
            }
        }
    });
    picked
}

/// An item of a command, with its key at the right.
pub(super) fn command_item(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    platform: Platform,
    title: &str,
    key: Option<super::command::Shortcut>,
    enabled: bool,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM), Sense::hover());
    let resp = widgets::hit(ui, controls, rect, title, Sense::click(), enabled, None);
    let hot = enabled && (resp.hovered() || resp.is_pointer_button_down_on());
    if hot {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::raise());
    }
    let color = widgets::fade(theme::text_color(), enabled);
    let at = pos2(rect.left() + ITEM_PAD + TICK, rect.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, title, theme::body(), color);
    if let Some(key) = key {
        let color = widgets::fade(theme::mute(), enabled);
        let at = pos2(rect.right() - ITEM_PAD, rect.center().y);
        paint_key(ui.painter(), at, &key.label(platform), color);
    }
    resp
}

/// A part of the text of a key: a run of text, or a sign that the fonts do
/// not have.
enum KeyPart {
    Text(std::sync::Arc<egui::Galley>),
    Shift,
    Option,
}

/// Paints the text of a key with its right end at `right`. The app paints
/// the signs of Shift and Option, because the fonts do not have them.
pub fn paint_key(painter: &egui::Painter, right: Pos2, label: &str, color: egui::Color32) {
    let font = theme::body();
    let sign = font.size * 0.8;
    let mut parts = Vec::new();
    let mut run = String::new();
    let flush = |run: &mut String, parts: &mut Vec<KeyPart>| {
        if !run.is_empty() {
            let galley = painter.layout_no_wrap(std::mem::take(run), font.clone(), color);
            parts.push(KeyPart::Text(galley));
        }
    };
    for c in label.chars() {
        match c {
            '⇧' | '⌥' => {
                flush(&mut run, &mut parts);
                parts.push(if c == '⇧' {
                    KeyPart::Shift
                } else {
                    KeyPart::Option
                });
            }
            c => run.push(c),
        }
    }
    flush(&mut run, &mut parts);
    let width = |part: &KeyPart| match part {
        KeyPart::Text(galley) => galley.size().x,
        _ => sign + 1.0,
    };
    let mut x = right.x - parts.iter().map(width).sum::<f32>();
    let stroke = egui::Stroke::new(1.1, color);
    for part in &parts {
        let w = width(part);
        let cell = Rect::from_center_size(pos2(x + w / 2.0, right.y), vec2(sign, sign));
        match part {
            KeyPart::Text(galley) => {
                let top = right.y - galley.size().y / 2.0;
                painter.galley(pos2(x, top), galley.clone(), color);
            }
            KeyPart::Shift => {
                // An outlined arrow up: a head and a stem.
                let (l, r, t, b) = (cell.left(), cell.right(), cell.top(), cell.bottom());
                let c = cell.center().x;
                let mid = t + cell.height() * 0.5;
                let stem = cell.width() * 0.22;
                let points = vec![
                    pos2(c, t),
                    pos2(r, mid),
                    pos2(c + stem, mid),
                    pos2(c + stem, b),
                    pos2(c - stem, b),
                    pos2(c - stem, mid),
                    pos2(l, mid),
                ];
                painter.add(egui::Shape::closed_line(points, stroke));
            }
            KeyPart::Option => {
                // A line from the top left that drops to the bottom right,
                // and a short line at the top right.
                let (l, r, t, b) = (
                    cell.left(),
                    cell.right(),
                    cell.top() + 1.5,
                    cell.bottom() - 1.5,
                );
                let bend = l + cell.width() * 0.38;
                let turn = l + cell.width() * 0.62;
                painter.line(
                    vec![pos2(l, t), pos2(bend, t), pos2(turn, b), pos2(r, b)],
                    stroke,
                );
                painter.line_segment([pos2(turn + 1.0, t), pos2(r, t)], stroke);
            }
        }
        x += w;
    }
}

/// A tick at the left of the text of the item in `row`.
pub(super) fn tick(ui: &egui::Ui, row: Rect) {
    let rect = Rect::from_center_size(
        pos2(row.left() + ITEM_PAD + 7.0, row.center().y),
        vec2(14.0, 14.0),
    );
    icons::paint(ui.painter(), rect, Icon::Tick, 14.0, theme::text_color());
}

/// The items of the worlds, and a divider below them. The open world has a
/// tick. Returns the path of the world that was clicked.
fn worlds(ui: &mut egui::Ui, state: &AppState, controls: &mut Controls) -> Option<PathBuf> {
    let worlds = state.desk.menu.worlds.as_deref().unwrap_or_default();
    if worlds.is_empty() {
        return None;
    }
    let current = state.session.as_ref().map(|s| s.path());
    let mut picked = None;
    let mut rows = |ui: &mut egui::Ui| {
        for world in worlds {
            let open = current == Some(world.path.as_path());
            let platform = state.desk.platform;
            let resp = command_item(ui, controls, platform, &world.name, None, true);
            if open {
                tick(ui, resp.rect);
            }
            if resp.clicked() && !open {
                picked = Some(world.path.clone());
            }
        }
    };
    if worlds.len() > WORLD_ROWS {
        let width = ui.available_width();
        egui::ScrollArea::vertical()
            .id_salt("desk-worlds")
            .max_height(WORLD_ROWS as f32 * ITEM)
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                rows(ui)
            });
    } else {
        rows(ui);
    }
    divider(ui);
    picked
}
