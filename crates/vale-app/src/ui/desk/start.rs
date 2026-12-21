//! The start screen: an inset sidebar of the places and a grid of the
//! worlds. A click picks a world, a double click opens it, and a secondary
//! click opens the menu of the world.

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::theme;

use super::command::Command;
use super::geometry::{MARGIN, SURFACE_RADIUS, TITLE_BAR};
use super::{Platform, native_menu};
use crate::files::Availability;
use crate::projects::{Entry, Location};
use crate::ui::browser::{self, open_entry};
use crate::ui::pad::browser::{COPY, DELETE, RENAME, open_name};
use crate::ui::settings_page::{self, SETTINGS};
use crate::ui::world_form::{self, NEW_WORLD, WorldForm};
use crate::ui::{Action, AppState};

/// The width of the room of the sidebar, from the left edge of the window.
pub const SIDEBAR: f32 = 220.0;
/// The height of the row with the title, the search field, and the button.
const HEADER: f32 = 64.0;
/// The space between the sidebar or the window edge and the grid.
const SIDE: f32 = 48.0;
/// The space between the header and the grid.
const GRID_TOP: f32 = 32.0;
/// The edge of the picture of a world.
pub const GLOBE: f32 = 164.0;
/// The smallest space between two columns of the grid.
const COLUMN_GAP: f32 = 96.0;
/// The space between two rows of the grid.
const ROW_GAP: f32 = 34.0;
/// The space between the picture and the name.
const NAME_GAP: f32 = 12.0;
/// The space between the picture and the ring of a picked world.
const RING_GAP: f32 = 7.0;
/// The height of a row of the sidebar and of the menu.
const ROW: f32 = 30.0;
const MENU_ROW: f32 = 28.0;
const MENU_WIDTH: f32 = 196.0;
/// The padding of the sidebar and of the menu.
const PAD: f32 = 6.0;
const SEARCH_WIDTH: f32 = 220.0;
const CONTROL: f32 = 28.0;

pub const RECENT: &str = "Recent";
pub const OPEN_FILE: &str = "Open file…";
pub const SEARCH: &str = "Search";
pub const OPEN: &str = "Open";
pub const EMPTY: &str = "No worlds yet.";
pub const NO_MATCH: &str = "No worlds match.";

/// The item of the menu that shows the file of a world in the file
/// manager of the platform.
pub fn show_in_folder(platform: Platform) -> &'static str {
    match platform {
        Platform::Mac => "Show in Finder",
        Platform::Win => "Show in Explorer",
        Platform::Linux => "Show in Files",
    }
}

/// The text of the shortcut of Duplicate.
pub fn duplicate_keys(platform: Platform) -> String {
    let keys = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::D);
    match platform {
        Platform::Mac => keys.format(&egui::ModifierNames::SYMBOLS, true),
        _ => keys.format(&egui::ModifierNames::NAMES, false),
    }
}

/// A row of the sidebar: all the worlds, or the worlds of one folder.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Recent,
    Folder(Location),
}

impl Place {
    pub fn label(self, platform: Platform) -> &'static str {
        match (self, platform) {
            (Place::Recent, _) => RECENT,
            (Place::Folder(Location::Local), Platform::Mac) => "On this Mac",
            (Place::Folder(location), _) => location.label(false),
        }
    }

    fn paint_icon(self, painter: &egui::Painter, rect: Rect, color: Color32) {
        let icon = match self {
            Place::Recent => return paint_clock(painter, rect, color),
            Place::Folder(Location::Local) => Icon::Folder,
            Place::Folder(Location::Cloud) => Icon::Cloud,
        };
        icons::paint(painter, rect, icon, rect.width(), color);
    }
}

/// The open menu of a world.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldMenu {
    pub path: PathBuf,
    /// The upper left corner of the menu.
    pub at: Pos2,
}

/// The state of the start screen.
#[derive(Default)]
pub struct StartState {
    pub place: Place,
    /// The text of the search field.
    pub search: String,
    /// The picked world.
    pub picked: Option<PathBuf>,
    pub menu: Option<WorldMenu>,
    /// The name of a world whose menu opens when the screen shows it. The
    /// screenshots use it.
    pub menu_of: Option<String>,
}

/// The rows of the sidebar for the folders of the app.
pub fn places(state: &AppState) -> Vec<Place> {
    let mut places = vec![Place::Recent];
    for location in [Location::Local, Location::Cloud] {
        if state.projects.dir(location).is_some() {
            places.push(Place::Folder(location));
        }
    }
    places
}

/// The worlds of the grid: the worlds of the place that match the search,
/// the last changed first.
pub fn shown(state: &AppState) -> Vec<Entry> {
    let start = &state.desk.start;
    let search = start.search.trim().to_lowercase();
    let mut entries: Vec<Entry> = state
        .browser
        .entries
        .iter()
        .filter(|e| match start.place {
            Place::Recent => true,
            Place::Folder(location) => e.location == location,
        })
        .filter(|e| search.is_empty() || e.name.to_lowercase().contains(&search))
        .cloned()
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.modified));
    entries
}

/// A clock in a box of 16 points: a circle and two hands.
fn paint_clock(painter: &egui::Painter, rect: Rect, color: Color32) {
    let unit = rect.width() / 16.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * unit;
    let stroke = egui::Stroke::new(1.3 * unit, color);
    painter.circle_stroke(rect.center(), 6.2 * unit, stroke);
    painter.add(egui::Shape::line(
        vec![at(8.0, 4.5), at(8.0, 8.0), at(10.5, 9.5)],
        stroke,
    ));
}

/// The fill of a field.
fn field() -> Color32 {
    match theme::palette().is_dark() {
        true => Color32::from_rgb(0x27, 0x27, 0x23),
        false => Color32::from_rgb(0xea, 0xe9, 0xe5),
    }
}

/// The fill of the menu of a world.
fn menu_fill() -> Color32 {
    match theme::palette().is_dark() {
        true => Color32::from_rgb(0x21, 0x22, 0x1f),
        false => Color32::from_rgb(0xec, 0xed, 0xe8),
    }
}

/// The thin edge of the sidebar and of the menu.
fn rim() -> egui::Stroke {
    let color = match theme::palette().is_dark() {
        true => Color32::from_rgba_unmultiplied(255, 255, 245, 42),
        false => Color32::from_rgba_unmultiplied(0, 0, 0, 14),
    };
    egui::Stroke::new(1.0, color)
}

/// The medium weight of the font of the UI at `size`, or the regular weight
/// before the medium weight is ready.
fn medium(ctx: &egui::Context, size: f32) -> FontId {
    let heading = theme::heading(ctx);
    FontId::new(theme::text(size), heading.family)
}

/// The fill and the text color of the primary button.
fn primary() -> (Color32, Color32) {
    match theme::palette().is_dark() {
        true => (theme::text_color(), Color32::from_rgb(0x16, 0x16, 0x14)),
        false => (Color32::from_rgb(0x1d, 0x1d, 0x1f), Color32::WHITE),
    }
}

/// The color of the ring of a picked world.
fn picked_color() -> Color32 {
    match theme::palette().is_dark() {
        true => Color32::from_rgb(0xb4, 0xc7, 0xab),
        false => Color32::from_rgb(0x1f, 0x2a, 0x1c),
    }
}

/// Draws the start screen over the whole window.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    super::apply(state);
    let ctx = ui.ctx().clone();
    // The test harness puts a margin around the UI. See `ui::draw`.
    let screen = ctx.content_rect();
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        ui.painter().rect_filled(screen, 0.0, theme::canvas());
        let top = screen.top() + TITLE_BAR;
        let side = Rect::from_min_max(
            pos2(screen.left() + MARGIN, top),
            pos2(screen.left() + SIDEBAR - 2.0, screen.bottom() - MARGIN),
        );
        sidebar(ui, state, side);
        let header = Rect::from_min_max(
            pos2(screen.left() + SIDEBAR + SIDE, top),
            pos2(screen.right() - SIDE, top + HEADER),
        );
        header_row(ui, state, header);
        let grid = Rect::from_min_max(
            pos2(header.left(), header.bottom() + GRID_TOP),
            pos2(header.right(), screen.bottom()),
        );
        worlds(ui, state, grid);
        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), TITLE_BAR));
        super::frame::draw_start(ui, state, bar);
    });
    native_menu::poll(&ctx, state);
    keys(&ctx, state);
    menu(&ctx, state);
    browser::dialogs(ui, state);
    let top = ctx.content_rect().top() + TITLE_BAR + MARGIN;
    world_form::window(&ctx, state, top);
    settings_page::window(&ctx, state, top);
    crate::ui::about::window(&ctx, state, top);
}

/// A row that the pointer can click, with its name for the tests.
fn row(ui: &egui::Ui, rect: Rect, name: &str, enabled: bool, on: Option<bool>) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, ui.id().with(name), sense);
    resp.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, name),
        None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name),
    });
    resp
}

fn sidebar(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let painter = ui.painter();
    let radius = CornerRadius::from(SURFACE_RADIUS);
    painter.add(theme::shadow().as_shape(rect, radius));
    painter.rect_filled(rect, radius, theme::card());
    painter.rect_stroke(rect, radius, rim(), egui::StrokeKind::Inside);
    let width = rect.width() - 2.0 * PAD;
    let mut y = rect.top() + 12.0;
    for place in places(state) {
        let row_rect = Rect::from_min_size(pos2(rect.left() + PAD, y), vec2(width, ROW));
        let on = state.desk.start.place == place;
        let label = place.label(state.desk.platform);
        let resp = row(ui, row_rect, label, true, Some(on));
        if resp.clicked() {
            state.desk.start.place = place;
            state.desk.start.menu = None;
        }
        place_row(ui, row_rect, Some(place), label, on, &resp);
        y += ROW + 2.0;
    }
    let mut row_rect = Rect::from_min_size(
        pos2(rect.left() + PAD, rect.bottom() - 12.0 - ROW),
        vec2(width, ROW),
    );
    let resp = row(ui, row_rect, SETTINGS, true, None);
    if resp.clicked() {
        Command::Settings.run(state);
    }
    place_row(ui, row_rect, None, SETTINGS, false, &resp);
    if state.file_buttons {
        row_rect = row_rect.translate(vec2(0.0, -ROW - 2.0));
        let resp = row(ui, row_rect, OPEN_FILE, true, None);
        if resp.clicked() {
            state.actions.push(Action::OpenProjectDialog);
        }
        place_row(ui, row_rect, None, OPEN_FILE, false, &resp);
    }
}

fn place_row(
    ui: &egui::Ui,
    rect: Rect,
    icon: Option<Place>,
    label: &str,
    on: bool,
    resp: &egui::Response,
) {
    let painter = ui.painter();
    let radius = 8.0;
    if on {
        painter.rect_filled(rect, radius, theme::pick());
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, theme::raise());
    }
    let color = if on {
        theme::text_color()
    } else {
        theme::mute()
    };
    let mut x = rect.left() + 10.0;
    if let Some(place) = icon {
        let icon_rect = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0));
        place.paint_icon(painter, icon_rect, color);
        x += 26.0;
    }
    let font = if on {
        medium(ui.ctx(), 12.0)
    } else {
        theme::font(12.0)
    };
    painter.text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
}

/// The title of the place, the search field, and the button of a new world.
fn header_row(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let mid = rect.center().y;
    ui.painter().text(
        pos2(rect.left(), mid),
        egui::Align2::LEFT_CENTER,
        state.desk.start.place.label(state.desk.platform),
        medium(ui.ctx(), 18.0),
        theme::text_color(),
    );
    let font = theme::font(12.0);
    let new_width = ui
        .painter()
        .layout_no_wrap(NEW_WORLD.to_owned(), medium(ui.ctx(), 12.0), Color32::WHITE)
        .size()
        .x
        + 43.0;
    let button = Rect::from_min_size(
        pos2(rect.right() - new_width, mid - CONTROL / 2.0),
        vec2(new_width, CONTROL),
    );
    let resp = row(ui, button, NEW_WORLD, true, None);
    let (fill, text) = primary();
    let fill = if resp.hovered() {
        fill.gamma_multiply(0.9)
    } else {
        fill
    };
    let painter = ui.painter();
    painter.rect_filled(button, CONTROL / 2.0, fill);
    let icon = Rect::from_center_size(pos2(button.left() + 18.0, mid), vec2(12.0, 12.0));
    icons::paint(painter, icon, Icon::Plus, 12.0, text);
    painter.text(
        pos2(button.left() + 31.0, mid),
        egui::Align2::LEFT_CENTER,
        NEW_WORLD,
        medium(ui.ctx(), 12.0),
        text,
    );
    if resp.clicked() {
        state.world_form = Some(WorldForm::new_world());
    }

    let field_fill = field();
    let field = Rect::from_min_size(
        pos2(button.left() - 10.0 - SEARCH_WIDTH, mid - CONTROL / 2.0),
        vec2(SEARCH_WIDTH, CONTROL),
    );
    painter.rect_filled(field, CONTROL / 2.0, field_fill);
    let icon = Rect::from_center_size(pos2(field.left() + 15.0, mid), vec2(12.0, 12.0));
    icons::paint(painter, icon, Icon::Search, 12.0, theme::mute());
    let text_rect =
        Rect::from_min_max(pos2(field.left() + 28.0, field.top()), field.right_bottom());
    let hint = egui::RichText::new(SEARCH).color(theme::mute());
    let edit = egui::TextEdit::singleline(&mut state.desk.start.search)
        .frame(egui::Frame::NONE)
        .font(font)
        .text_color(theme::text_color())
        .hint_text(hint)
        .vertical_align(egui::Align::Center)
        .desired_width(text_rect.width() - 10.0);
    ui.put(text_rect, edit);

    if !state.status.is_empty() {
        ui.painter().text(
            pos2(rect.left(), rect.bottom() + 8.0),
            egui::Align2::LEFT_TOP,
            &state.status,
            theme::font(12.0),
            theme::mute(),
        );
    }
}

/// The grid of the worlds, in four columns at the width of the mockups.
fn worlds(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let entries = shown(state);
    if entries.is_empty() {
        let text = match state.browser.entries.is_empty() {
            true => EMPTY,
            false => NO_MATCH,
        };
        ui.painter().text(
            pos2(rect.center().x, rect.top() + GLOBE / 2.0),
            egui::Align2::CENTER_CENTER,
            text,
            theme::font(13.0),
            theme::mute(),
        );
        return;
    }
    let menu_for = match state.desk.start.menu_of.take() {
        Some(name) => match entries.iter().find(|e| e.name == name) {
            Some(entry) => Some(entry.path.clone()),
            None => {
                state.desk.start.menu_of = Some(name);
                None
            }
        },
        None => None,
    };
    let columns = ((rect.width() + COLUMN_GAP) / (GLOBE + COLUMN_GAP))
        .floor()
        .max(1.0) as usize;
    let step_x = match columns {
        1 => 0.0,
        n => (rect.width() - GLOBE) / (n - 1) as f32,
    };
    let name_height = 16.0;
    let step_y = GLOBE + NAME_GAP + name_height + ROW_GAP;
    let rows = entries.len().div_ceil(columns);
    // The room of the ring of a picked world around the grid.
    let ring = RING_GAP + 2.0;
    let height = rows as f32 * step_y + ring;
    let outer = Rect::from_min_max(rect.min - vec2(ring, ring), rect.max + vec2(ring, 0.0));
    let mut scroll_ui = ui.new_child(egui::UiBuilder::new().max_rect(outer));
    egui::ScrollArea::vertical()
        .id_salt("desk_start_grid")
        .auto_shrink(false)
        .show(&mut scroll_ui, |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(outer.width(), height), Sense::hover());
            for (index, entry) in entries.iter().enumerate() {
                let (col, line) = (index % columns, index / columns);
                let min = area.min + vec2(ring + col as f32 * step_x, ring + line as f32 * step_y);
                let globe = Rect::from_min_size(min, egui::Vec2::splat(GLOBE));
                let menu = menu_for.as_ref() == Some(&entry.path);
                world(ui, state, entry, globe, menu);
            }
        });
}

/// One world: the picture of its globe and its name.
/// `menu`: open the menu of the world.
fn world(ui: &mut egui::Ui, state: &mut AppState, entry: &Entry, globe: Rect, menu: bool) {
    let label = open_name(&entry.name);
    let resp = row(ui, globe, &label, true, None);
    let picked = state.desk.start.picked.as_ref() == Some(&entry.path);
    let painter = ui.painter();
    let radius = GLOBE / 2.0;
    painter.add(theme::shadow().as_shape(globe, CornerRadius::from(radius)));
    match state.browser.texture(ui.ctx(), entry) {
        Some(texture) => {
            egui::Image::new(&texture)
                .corner_radius(radius)
                .paint_at(ui, globe);
        }
        // A file of an older version has no picture until it is open one
        // time.
        None => {
            painter.circle_filled(globe.center(), radius, theme::ground());
        }
    }
    let painter = ui.painter();
    if picked {
        let stroke = egui::Stroke::new(2.0, picked_color());
        painter.circle_stroke(globe.center(), radius + RING_GAP, stroke);
    } else if resp.hovered() {
        let stroke = egui::Stroke::new(1.0, theme::mute());
        painter.circle_stroke(globe.center(), radius + RING_GAP, stroke);
    }
    if !entry.availability.on_device() {
        let badge =
            Rect::from_center_size(globe.right_bottom() - vec2(18.0, 18.0), vec2(28.0, 28.0));
        painter.circle_filled(badge.center(), 14.0, theme::card().to_opaque());
        icons::paint(painter, badge, Icon::Cloud, 16.0, theme::mute());
    }
    let name_pos = pos2(globe.center().x, globe.bottom() + NAME_GAP);
    painter.text(
        name_pos,
        egui::Align2::CENTER_TOP,
        &entry.name,
        medium(ui.ctx(), 13.0),
        theme::text_color(),
    );
    let (line, warning) = browser::info_line(entry, false, false);
    if warning {
        painter.text(
            name_pos + vec2(0.0, 18.0),
            egui::Align2::CENTER_TOP,
            line,
            theme::font(11.5),
            theme::warn(),
        );
    }

    if resp.clicked() || resp.secondary_clicked() {
        state.desk.start.picked = Some(entry.path.clone());
        state.desk.start.menu = None;
    }
    if resp.double_clicked() {
        open(state, entry);
    }
    if resp.secondary_clicked() || menu {
        let beside = globe.right_top() + vec2(12.0, 46.0);
        let at = match resp.secondary_clicked() {
            true => resp.interact_pointer_pos().unwrap_or(beside),
            false => beside,
        };
        state.desk.start.picked = Some(entry.path.clone());
        state.desk.start.menu = Some(WorldMenu {
            path: entry.path.clone(),
            at,
        });
    }
}

/// Opens a world, or shows the error of a file that the app cannot read.
fn open(state: &mut AppState, entry: &Entry) {
    match &entry.error {
        Some(error) => state.browser.show_entry_problem(entry, error),
        None => open_entry(state, entry),
    }
}

/// The keys of the picked world: Return opens it, and the command key with
/// D duplicates it.
fn keys(ctx: &egui::Context, state: &mut AppState) {
    if state.browser.dialog.is_some() || state.world_form.is_some() || state.settings_page.is_some()
    {
        return;
    }
    // The menu bar of macOS runs the shortcut itself.
    if !state.desk.keys.native_shortcuts
        && let Some(shortcut) = Command::Settings.key()
        && ctx.input_mut(|i| i.consume_key(shortcut.modifiers(), shortcut.key))
    {
        Command::Settings.run(state);
        return;
    }
    if ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    let Some(entry) = picked_entry(state) else {
        return;
    };
    let duplicate = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::D);
    if ctx.input_mut(|i| i.consume_shortcut(&duplicate)) && can_change(&entry) {
        state.actions.push(Action::CopyProject(entry.path.clone()));
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        open(state, &entry);
    }
}

fn picked_entry(state: &AppState) -> Option<Entry> {
    let path = state.desk.start.picked.as_ref()?;
    state
        .browser
        .entries
        .iter()
        .find(|e| &e.path == path)
        .cloned()
}

/// True if the app can rename and duplicate the file of the world.
fn can_change(entry: &Entry) -> bool {
    entry.error.is_none() && entry.availability == Availability::Here
}

/// The items of the menu of a world, with the text of their shortcut. `None`
/// is a divider.
pub fn menu_items(platform: Platform) -> Vec<Option<(&'static str, Option<String>)>> {
    vec![
        Some((OPEN, None)),
        Some((RENAME, None)),
        Some((COPY, Some(duplicate_keys(platform)))),
        Some((show_in_folder(platform), None)),
        None,
        Some((DELETE, None)),
    ]
}

/// Draws the open menu of a world over the screen.
fn menu(ctx: &egui::Context, state: &mut AppState) {
    let Some(open_menu) = state.desk.start.menu.clone() else {
        return;
    };
    let Some(entry) = state
        .browser
        .entries
        .iter()
        .find(|e| e.path == open_menu.path)
        .cloned()
    else {
        state.desk.start.menu = None;
        return;
    };
    let platform = state.desk.platform;
    let items = menu_items(platform);
    let height = 2.0 * PAD
        + items
            .iter()
            .map(|i| if i.is_some() { MENU_ROW } else { 9.0 })
            .sum::<f32>();
    let screen = ctx.content_rect();
    let mut at = open_menu.at;
    at.x = at.x.min(screen.right() - MARGIN - MENU_WIDTH);
    at.y = at.y.min(screen.bottom() - MARGIN - height);
    let rect = Rect::from_min_size(at, vec2(MENU_WIDTH, height));
    let mut close = false;
    egui::Area::new(egui::Id::new("desk_start_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let radius = CornerRadius::from(SURFACE_RADIUS);
            ui.painter().add(theme::shadow().as_shape(rect, radius));
            ui.painter().rect_filled(rect, radius, menu_fill());
            let rim = rim();
            ui.painter()
                .rect_stroke(rect, radius, rim, egui::StrokeKind::Inside);
            let mut y = rect.top() + PAD;
            for item in items {
                let Some((label, keys)) = item else {
                    let line = Rect::from_min_size(
                        pos2(rect.left() + PAD + 8.0, y + 4.0),
                        vec2(rect.width() - 2.0 * PAD - 16.0, 1.0),
                    );
                    ui.painter().rect_filled(line, 0.0, theme::divider());
                    y += 9.0;
                    continue;
                };
                let item_rect = Rect::from_min_size(
                    pos2(rect.left() + PAD, y),
                    vec2(rect.width() - 2.0 * PAD, MENU_ROW),
                );
                y += MENU_ROW;
                let enabled = match label {
                    RENAME | COPY => can_change(&entry),
                    _ => true,
                };
                let resp = row(ui, item_rect, label, enabled, None);
                let painter = ui.painter();
                if enabled && resp.hovered() {
                    painter.rect_filled(item_rect, 8.0, theme::raise());
                }
                let color = if enabled {
                    theme::text_color()
                } else {
                    theme::mute().gamma_multiply(0.6)
                };
                let mid = item_rect.center().y;
                painter.text(
                    pos2(item_rect.left() + 10.0, mid),
                    egui::Align2::LEFT_CENTER,
                    label,
                    theme::font(12.0),
                    color,
                );
                if let Some(keys) = keys {
                    painter.text(
                        pos2(item_rect.right() - 10.0, mid),
                        egui::Align2::RIGHT_CENTER,
                        keys,
                        theme::font(12.0),
                        theme::mute(),
                    );
                }
                if resp.clicked() {
                    close = true;
                    run_item(ctx, state, &entry, label, platform);
                }
            }
        });
    let outside = ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
    });
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.desk.start.menu = None;
    }
}

/// Runs the item of the menu with this label on the world.
fn run_item(
    ctx: &egui::Context,
    state: &mut AppState,
    entry: &Entry,
    label: &str,
    platform: Platform,
) {
    let (path, name) = (entry.path.clone(), entry.name.clone());
    match label {
        OPEN => open(state, entry),
        RENAME => state.browser.ask_rename(path, name),
        COPY => state.actions.push(Action::CopyProject(path)),
        DELETE => state.browser.ask_delete(path, name),
        _ if label == show_in_folder(platform) => {
            if let Some(dir) = path.parent() {
                let url = format!("file://{}", dir.display());
                ctx.open_url(egui::OpenUrl::same_tab(url));
            }
        }
        _ => {}
    }
}
