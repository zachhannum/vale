//! The start screen: the worlds of the folders as a
//! grid of cards, with search and sort, the menu of the actions of a world,
//! and the dialogs that rename or delete a world. On the desktop, a sidebar
//! has the places and the recent worlds.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, pos2, vec2};
use isotherm_store::RunStatus;
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::TOUCH;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, BODY_PAD, Controls, HIGHLIGHT_INSET, PANEL_ROW};

use super::{IsothermApp, MARGIN, Screen, wrapped};
use crate::worlds::{Entry, Location};

pub const WORLDS: &str = "Worlds";
pub const NEW_WORLD: &str = "New world…";
pub const SEARCH: &str = "Search";
pub const SORT: &str = "Sort";
pub const RENAME: &str = "Rename…";
pub const DUPLICATE: &str = "Duplicate";
pub const DELETE: &str = "Delete";
pub const CANCEL: &str = "Cancel";
pub const RENAME_TITLE: &str = "Rename world";
pub const RENAME_BUTTON: &str = "Rename";
pub const NAME: &str = "Name";
pub const DELETE_TITLE: &str = "Delete world";
pub const DELETE_BUTTON: &str = "Delete";
pub const IN_ICLOUD: &str = "In iCloud";
/// The labels of the marks of the run states.
pub const STABLE: &str = "Stable";
pub const PAUSED: &str = "Paused";
pub const OUT_OF_DATE: &str = "Out of date";
pub const RUN_FAILED: &str = "Run failed";
pub const UNBALANCED: &str = "Unbalanced";
/// The place of the sidebar with the worlds of each folder.
pub const ALL_PLACES: &str = "All worlds";
pub const PLACES: &str = "Places";
pub const RECENT: &str = "Recent";

/// The smallest width of a card on a screen with more than two columns.
const CARD_MIN: f32 = 200.0;
/// The space between two cards on the iPad and on the iPhone.
const GAP: f32 = 16.0;
const PHONE_GAP: f32 = 12.0;
/// The width of a card and the space between two cards on the desktop.
const DESK_CARD: f32 = 200.0;
const DESK_GAP: f32 = 20.0;
/// The width of the search field on the iPad.
const SEARCH_WIDTH: f32 = 260.0;
const MENU_WIDTH: f32 = 220.0;
const DIALOG_WIDTH: f32 = 400.0;
/// The space at the top of the safe area for the workspace switch.
const SWITCH_ROOM: f32 = 80.0;
/// The width of the label at the left of the field of a dialog.
const LABEL_WIDTH: f32 = 64.0;
/// The fill of a button that deletes, as the red of the system.
const DESTRUCTIVE: Color32 = Color32::from_rgb(235, 72, 64);
/// The fills of a card of a world, of the card that makes a world, and of
/// the place of a picture.
const CARD_FILL: Color32 = Color32::from_rgb(26, 29, 34);
const NEW_FILL: Color32 = Color32::from_rgb(34, 37, 42);
const PICTURE_FILL: Color32 = Color32::from_rgb(16, 17, 20);
/// The sidebar, the top bar, and the rows of the desktop.
const SIDEBAR: f32 = 240.0;
const DESK_BAR: f32 = 52.0;
const DESK_ROW: f32 = 26.0;
const DESK_CONTROL: f32 = 24.0;
const DESK_SEARCH: f32 = 220.0;
const DESK_FILL: Color32 = Color32::from_rgb(26, 28, 31);
const SIDEBAR_FILL: Color32 = Color32::from_rgb(38, 40, 44);
/// The time and the largest move of a finger for a long press.
const HOLD_TIME: f64 = 0.4;
const HOLD_SLOP: f32 = 6.0;

/// The name of the card of a world.
pub fn open_name(world: &str) -> String {
    format!("Open {world}")
}

/// The name of the button that opens the menu of the actions of a world.
pub fn actions_name(world: &str) -> String {
    format!("Actions of {world}")
}

/// The text of the dialog that asks before a delete.
pub fn delete_text(world: &str) -> String {
    format!("“{world}” will be deleted.")
}

/// The order of the cards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// The world with the newest change first.
    #[default]
    Recent,
    Name,
}

impl Sort {
    pub const ALL: [Sort; 2] = [Sort::Recent, Sort::Name];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Recent => RECENT,
            Sort::Name => NAME,
        }
    }
}

/// The list of the worlds and the state of the start screen.
#[derive(Default)]
pub struct Start {
    pub entries: Vec<Entry>,
    /// The pictures of the worlds on the GPU.
    textures: HashMap<PathBuf, egui::TextureHandle>,
    /// The text of the search field.
    pub search: String,
    pub sort: Sort,
    /// The place of the sidebar of the desktop. `None`: all worlds.
    pub place: Option<Location>,
    /// The world whose menu of actions is open.
    pub menu: Option<PathBuf>,
    /// The control that opened the menu.
    menu_at: Option<Rect>,
    /// The button of the open sort menu.
    pub sort_menu: Option<Rect>,
    /// The world whose card a finger holds after a long press.
    held: Option<PathBuf>,
    pub dialog: Option<Dialog>,
    /// The field of the dialog takes the focus in the next frame.
    focus: bool,
}

/// A dialog of the start screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Rename { path: PathBuf, name: String },
    Delete { path: PathBuf, name: String },
}

impl Start {
    /// Puts a new list in place, and drops the pictures that changed.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        let old = std::mem::take(&mut self.entries);
        self.textures.retain(|path, _| {
            let was = old.iter().find(|e| &e.path == path);
            let now = entries.iter().find(|e| &e.path == path);
            matches!((was, now), (Some(a), Some(b)) if a.thumbnail == b.thumbnail)
        });
        self.entries = entries;
    }

    /// The worlds of a place. `None`: all worlds.
    pub fn count(&self, place: Option<Location>) -> usize {
        let of_place = |e: &&Entry| place.is_none_or(|p| e.location == p);
        self.entries.iter().filter(of_place).count()
    }

    /// The indices of the worlds that the place and the search show, in
    /// the order of the sort.
    fn shown_indices(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let mut shown: Vec<usize> = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                self.place.is_none_or(|p| e.location == p)
                    && (needle.is_empty() || e.name.to_lowercase().contains(&needle))
            })
            .collect();
        let e = &self.entries;
        match self.sort {
            Sort::Recent => shown.sort_by(|&a, &b| {
                let (a, b) = (&e[a], &e[b]);
                b.modified.cmp(&a.modified).then(a.path.cmp(&b.path))
            }),
            Sort::Name => shown.sort_by(|&a, &b| {
                let (a, b) = (&e[a], &e[b]);
                let order = a.name.to_lowercase().cmp(&b.name.to_lowercase());
                order.then(a.path.cmp(&b.path))
            }),
        }
        shown
    }

    /// The names of the worlds of the cards, in their order.
    pub fn shown(&self) -> Vec<String> {
        let shown = self.shown_indices();
        shown
            .iter()
            .map(|&i| self.entries[i].name.clone())
            .collect()
    }

    /// The picture of a world, made from its thumbnail at the first use.
    fn texture(&mut self, ctx: &egui::Context, entry: &Entry) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.textures.get(&entry.path) {
            return Some(texture.clone());
        }
        let thumb = entry.thumbnail.as_ref()?;
        let size = [thumb.width as usize, thumb.height as usize];
        if thumb.rgba.len() != size[0] * size[1] * 4 {
            return None;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &thumb.rgba);
        let name = format!("world {}", entry.path.display());
        let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        self.textures.insert(entry.path.clone(), texture.clone());
        Some(texture)
    }

    /// Opens a dialog. Its field takes the focus.
    pub(super) fn ask(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.focus = true;
        self.menu = None;
    }
}

/// The arrangement of the start screen in the pad layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Header {
    /// The search field and the sort button in the row of the title.
    Wide,
    /// A narrow screen: the sort button in the row of the title, and the
    /// search field in a row below it.
    Narrow,
}

/// What a tap on the start screen does after the frame.
enum Tap {
    Open(PathBuf),
    Download(PathBuf, String),
    Menu(PathBuf, Rect),
    Problem(String),
    NewWorld,
}

/// The sizes and the colors of the cards of a layout.
struct Look {
    /// The space between the edge of a card and its picture.
    inset: f32,
    /// The height of the picture over its width.
    ratio: f32,
    /// The side of the globe over the width of the picture.
    globe: f32,
    /// The height of the part of a card below its picture.
    info: f32,
    radius: f32,
    picture_radius: f32,
    name_size: f32,
    medium: bool,
    /// The space between the name and the mark of the run state.
    mark_gap: f32,
    /// The side of the "…" button, and its space to the right edge.
    more: f32,
    more_right: f32,
    /// The side of the round plus of the card that makes a world, and its
    /// space to the text.
    plus: f32,
    plus_gap: f32,
    desktop: bool,
}

impl Look {
    const PAD: Look = Look {
        inset: 8.0,
        ratio: 184.0 / 200.0,
        globe: 196.0 / 200.0,
        info: 54.0,
        radius: theme::TILE_RADIUS,
        picture_radius: 10.0,
        name_size: 16.0,
        medium: false,
        mark_gap: 8.0,
        more: TOUCH,
        more_right: 4.0,
        plus: 64.0,
        plus_gap: 14.0,
        desktop: false,
    };
    const PHONE: Look = Look {
        inset: 6.0,
        ratio: 146.0 / 162.0,
        globe: 160.0 / 162.0,
        info: TOUCH,
        radius: theme::TILE_RADIUS,
        picture_radius: 11.0,
        name_size: 15.0,
        medium: false,
        mark_gap: 7.0,
        more: TOUCH,
        more_right: 0.0,
        plus: 56.0,
        plus_gap: 12.0,
        desktop: false,
    };
    const DESK: Look = Look {
        inset: 8.0,
        ratio: 160.0 / 184.0,
        globe: 170.0 / 184.0,
        info: 42.0,
        radius: 10.0,
        picture_radius: 7.0,
        name_size: 13.0,
        medium: true,
        mark_gap: 6.0,
        more: 28.0,
        more_right: 6.0,
        plus: 48.0,
        plus_gap: 10.0,
        desktop: true,
    };

    fn height(&self, width: f32) -> f32 {
        self.inset + (width - 2.0 * self.inset) * self.ratio + self.info
    }
}

/// The font of the UI in the medium weight, or in the light weight before
/// the medium weight is ready.
pub(super) fn medium(ctx: &egui::Context, size: f32) -> FontId {
    let family = egui::FontFamily::Name("Ubuntu-Medium".into());
    match ctx.fonts(|f| f.families().contains(&family)) {
        true => FontId::new(theme::text(size), family),
        false => theme::font(size),
    }
}

/// The color of a secondary text.
pub(super) fn secondary() -> Color32 {
    theme::MUTE.gamma_multiply(0.8)
}

/// One line of text that ends with "…" if it is wider than `width`.
pub(super) fn one_line(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// A button in `rect` with a text on a capsule of `fill`.
fn capsule_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    enabled: bool,
    (fill, text): (Color32, Color32),
) -> egui::Response {
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), enabled, None);
    let start = widgets::press_start(ui);
    let color = match (enabled, resp.is_pointer_button_down_on()) {
        (false, _) => theme::raise(),
        (true, true) => fill,
        (true, false) => fill.gamma_multiply(0.85),
    };
    let back = rect.shrink(HIGHLIGHT_INSET);
    ui.painter().rect_filled(back, theme::capsule(back), color);
    let text = widgets::fade(text, enabled);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        theme::body(),
        text,
    );
    widgets::press_end(ui, &resp, start);
    resp
}

/// A `capsule_button` that fits its text, with its right edge and its
/// middle at `right`.
pub(super) fn button_at(
    ui: &egui::Ui,
    controls: &mut Controls,
    right: Pos2,
    name: &str,
    enabled: bool,
    colors: (Color32, Color32),
) -> egui::Response {
    let width = widgets::text_width(ui, name, theme::body()) + 2.0 * 18.0;
    let rect = Rect::from_min_size(
        pos2(right.x - width, right.y - TOUCH / 2.0),
        vec2(width, TOUCH),
    );
    capsule_button(ui, controls, rect, name, enabled, colors)
}

/// The colors of a button that is not the main one.
pub(super) fn plain() -> (Color32, Color32) {
    (theme::raise(), theme::TEXT)
}

/// The look of a text field.
#[derive(Clone, Copy, Default)]
pub(super) struct Field<'a> {
    /// The text of an empty field.
    placeholder: &'a str,
    /// The icon at the left of the text.
    icon: Option<Icon>,
    /// The small field of the desktop.
    desktop: bool,
}

/// A field for one line of text in `rect`. `focus`: the field takes the
/// focus, with all of its text selected, so that the first key replaces it.
pub(super) fn text_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    text: &mut String,
    focus: bool,
    look: Field,
) -> egui::Response {
    let font = if look.desktop {
        theme::hint()
    } else {
        theme::body()
    };
    let mut left = rect.left() + if look.desktop { 8.0 } else { 14.0 };
    if look.desktop {
        let back = rect.shrink2(vec2(0.0, (rect.height() - DESK_CONTROL) / 2.0));
        ui.painter()
            .rect_filled(back, theme::SMALL_RADIUS, Color32::from_black_alpha(77));
        let stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(20));
        let inside = egui::StrokeKind::Inside;
        ui.painter()
            .rect_stroke(back, theme::SMALL_RADIUS, stroke, inside);
    } else {
        let back = rect.shrink(HIGHLIGHT_INSET);
        let fill = match look.icon {
            Some(_) => Color32::from_white_alpha(20),
            None => theme::raise(),
        };
        ui.painter().rect_filled(back, theme::capsule(back), fill);
    }
    if let Some(icon) = look.icon {
        let size = if look.desktop { 14.0 } else { 18.0 };
        let at = Rect::from_min_size(pos2(left, rect.center().y - size / 2.0), vec2(size, size));
        icons::paint(ui.painter(), at, icon, size, secondary());
        left += size + if look.desktop { 6.0 } else { 8.0 };
    }
    let hint = egui::RichText::new(look.placeholder)
        .font(font.clone())
        .color(secondary());
    let edit = egui::TextEdit::singleline(text)
        .id(ui.id().with(name))
        .frame(egui::Frame::NONE)
        .font(font)
        .text_color(theme::TEXT)
        .hint_text(hint)
        .vertical_align(egui::Align::Center);
    let area = Rect::from_min_max(
        pos2(left, rect.top()),
        pos2(rect.right() - 8.0, rect.bottom()),
    );
    let resp = ui.put(area, edit);
    let shown = text.clone();
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &shown, &shown, "");
        info.label = Some(name.to_owned());
        info
    });
    widgets::push(ui, controls, rect, name);
    if focus {
        use egui::text::{CCursor, CCursorRange};
        resp.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), resp.id);
    }
    resp
}

/// A fill over the whole screen in the foreground that takes each touch.
/// Returns `true` at a tap on the fill.
pub(super) fn scrim(ctx: &egui::Context, id: &str, alpha: u8) -> bool {
    let screen = ctx.viewport_rect();
    let area = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .movable(false)
        .constrain(false)
        .fade_in(false);
    area.show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        let fill = Color32::from_black_alpha(alpha);
        ui.painter().rect_filled(rect, 0.0, fill);
        resp.clicked()
    })
    .inner
}

/// True when the press of the pointer held still for the hold time. Before
/// that, asks for a frame at the end of the hold time.
fn long_press(ui: &egui::Ui) -> bool {
    let press = ui.input(|i| {
        // The frame of the release still has the press.
        if !i.pointer.primary_down() {
            return None;
        }
        let (start, origin) = (i.pointer.press_start_time()?, i.pointer.press_origin()?);
        let pos = i.pointer.interact_pos()?;
        Some((i.time - start, origin.distance(pos)))
    });
    match press {
        Some((held, moved)) if moved <= HOLD_SLOP && held >= HOLD_TIME => {
            ui.ctx().request_repaint();
            true
        }
        Some((held, moved)) if moved <= HOLD_SLOP => {
            let wait = std::time::Duration::from_secs_f64(HOLD_TIME - held);
            ui.ctx().request_repaint_after(wait);
            false
        }
        _ => false,
    }
}

/// A part of the screen that has a name for the accessibility tree and
/// takes no touch.
/// The lines of `text` in the whole width of `ui`, as many as the text
/// needs.
pub(super) fn text_box(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: Color32) {
    let width = ui.available_width();
    let galley = text_lines(ui.ctx(), text, font, color, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
    label_at(ui, rect, text);
}

/// The lines of `text` in `width`.
pub(super) fn text_lines(
    ctx: &egui::Context,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    ctx.fonts_mut(|f| f.layout(text.to_owned(), font, color, width))
}

pub(super) fn label_at(ui: &egui::Ui, rect: Rect, name: &str) {
    let resp = ui.interact(rect, ui.id().with(("label", name)), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
}

/// Paints the mark of the state of a world with its left edge and its
/// middle at `at`, and returns its width: the run state, the state of the
/// download, or a problem.
fn paint_mark(ui: &egui::Ui, at: Pos2, entry: &Entry, size: f32) -> f32 {
    let icon_rect = Rect::from_min_size(pos2(at.x, at.y - size / 2.0), vec2(size, size));
    let icon = |icon: Icon, color: Color32, name: &str| {
        icons::paint(ui.painter(), icon_rect, icon, size, color);
        label_at(ui, icon_rect, name);
        size
    };
    if let Some(error) = &entry.error {
        return icon(Icon::Warning, theme::WARN, error);
    }
    if !entry.availability.on_device() {
        return icon(Icon::Cloud, secondary(), IN_ICLOUD);
    }
    match entry.run {
        RunStatus::None => 0.0,
        RunStatus::Stable => icon(Icon::Tick, theme::ACCENT, STABLE),
        RunStatus::Paused => icon(Icon::Pause, secondary(), PAUSED),
        RunStatus::Failed => icon(Icon::Warning, theme::WARN, RUN_FAILED),
        RunStatus::Unbalanced => icon(Icon::Warning, theme::WARN, UNBALANCED),
        RunStatus::OutOfDate => {
            let rect = Rect::from_min_size(pos2(at.x, at.y - 4.0), vec2(14.0, 8.0));
            ui.painter()
                .circle_filled(pos2(at.x + 7.0, at.y), 4.0, theme::WARN);
            label_at(ui, rect, OUT_OF_DATE);
            14.0
        }
    }
}

impl IsothermApp {
    /// Reads the list of the worlds again if it is stale.
    pub(super) fn refresh_worlds(&mut self) {
        if !self.worlds_stale {
            return;
        }
        self.worlds_stale = false;
        let entries = match &self.folders {
            Some(folders) => folders.list(&*self.files),
            None => Vec::new(),
        };
        self.start.set_entries(entries);
    }

    /// The start screen of the pad layout in `area`: the header, the cards,
    /// the status, and the build, in a scroll area.
    pub(super) fn start_screen(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        area: Rect,
        header: Header,
    ) {
        self.cards.push(("start", area));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
        ui.set_clip_rect(area);
        theme::apply(&mut ui);
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        egui::ScrollArea::vertical()
            .id_salt("start")
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                self.start_header(ui, controls, header);
                let width = ui.available_width();
                let (columns, gap, look) = match header {
                    Header::Narrow => (2.0, PHONE_GAP, &Look::PHONE),
                    Header::Wide => {
                        let columns = ((width + GAP) / (CARD_MIN + GAP)).floor().max(2.0);
                        (columns, GAP, &Look::PAD)
                    }
                };
                let card = (width - (columns - 1.0) * gap) / columns;
                self.start_grid(ui, controls, look, (columns as usize, card, gap));
                self.start_footer(ui);
            });
    }

    /// The title, the search field, and the sort button.
    fn start_header(&mut self, ui: &mut egui::Ui, controls: &mut Controls, header: Header) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        let (title_size, row, above) = match header {
            Header::Wide => (28.0, 84.0, 0.0),
            // The large title of iOS, below the room of a navigation bar.
            Header::Narrow => (34.0, 52.0, 33.0),
        };
        ui.add_space(above);
        let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
        let y = rect.center().y;
        ui.painter().text(
            pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            WORLDS,
            medium(&ctx, title_size),
            theme::TEXT,
        );
        let sort = Rect::from_center_size(pos2(rect.right() - TOUCH / 2.0, y), vec2(TOUCH, TOUCH));
        self.sort_button(ui, controls, sort);
        let search = match header {
            Header::Wide => {
                let width = SEARCH_WIDTH.min(sort.left() - 8.0 - rect.left() - 120.0);
                Rect::from_min_size(
                    pos2(sort.left() - 8.0 - width, y - TOUCH / 2.0),
                    vec2(width, TOUCH),
                )
            }
            Header::Narrow => {
                ui.add_space(12.0);
                let (rect, _) = ui.allocate_exact_size(vec2(width, TOUCH), Sense::hover());
                rect
            }
        };
        let look = Field {
            placeholder: SEARCH,
            icon: Some(Icon::Search),
            desktop: false,
        };
        text_field(
            ui,
            controls,
            search,
            SEARCH,
            &mut self.start.search,
            false,
            look,
        );
        ui.add_space(match header {
            Header::Wide => 8.0,
            Header::Narrow => 20.0,
        });
    }

    /// The round sort button of the pad layout.
    fn sort_button(&mut self, ui: &egui::Ui, controls: &mut Controls, rect: Rect) {
        let back = rect.shrink(HIGHLIGHT_INSET);
        let fill = Color32::from_white_alpha(20);
        ui.painter()
            .circle_filled(back.center(), back.width() / 2.0, fill);
        let open = self.start.sort_menu.is_some();
        if widgets::icon_button_at(ui, controls, rect, SORT, Icon::Sort, open, true).clicked() {
            self.start.sort_menu = Some(rect);
        }
    }

    /// The status and the build, below the cards.
    fn start_footer(&self, ui: &mut egui::Ui) {
        if let Some(status) = &self.status {
            ui.add_space(4.0);
            text_box(ui, status, theme::body(), theme::WARN);
        }
        ui.add_space(GAP);
        wrapped(ui, &self.build, theme::hint(), theme::MUTE);
        ui.add_space(GAP);
    }

    /// The card that makes a world and the cards of the shown worlds, in
    /// rows of `columns` cards of `width`, with `gap` between them.
    fn start_grid(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        look: &Look,
        (columns, width, gap): (usize, f32, f32),
    ) {
        let shown = self.start.shown_indices();
        let entries = std::mem::take(&mut self.start.entries);
        let size = vec2(width, look.height(width));
        let row_width = ui.available_width();
        let mut tap = None;
        let count = shown.len() + 1;
        for row in 0..count.div_ceil(columns.max(1)) {
            let (rect, _) = ui.allocate_exact_size(vec2(row_width, size.y), Sense::hover());
            for column in 0..columns {
                let i = row * columns + column;
                if i >= count {
                    break;
                }
                let left = rect.left() + column as f32 * (width + gap);
                let card = Rect::from_min_size(pos2(left, rect.top()), size);
                if i == 0 {
                    if self.new_card(ui, controls, card, look) {
                        tap = Some(Tap::NewWorld);
                    }
                    continue;
                }
                let entry = &entries[shown[i - 1]];
                ui.push_id(&entry.path, |ui| {
                    if let Some(t) = self.world_card(ui, controls, card, entry, look) {
                        tap = Some(t);
                    }
                });
            }
            ui.add_space(gap);
        }
        self.start.entries = entries;
        self.start_tap(tap);
    }

    fn start_tap(&mut self, tap: Option<Tap>) {
        match tap {
            Some(Tap::Open(path)) => self.open_world(&path),
            Some(Tap::Download(path, name)) => {
                self.status = Some(match self.files.start_download(&path) {
                    Ok(()) => format!("Downloading {name}…"),
                    Err(e) => format!("Could not download {name}: {e}."),
                });
            }
            Some(Tap::Menu(path, at)) => {
                self.start.menu = Some(path);
                self.start.menu_at = Some(at);
            }
            Some(Tap::Problem(error)) => self.status = Some(error),
            Some(Tap::NewWorld) => self.new_world_form(),
            None => {}
        }
    }

    /// The first card: a round plus and "New world…". Returns `true` at a
    /// tap.
    fn new_card(
        &mut self,
        ui: &egui::Ui,
        controls: &mut Controls,
        rect: Rect,
        look: &Look,
    ) -> bool {
        let shown = rect.intersect(ui.clip_rect());
        if shown.is_positive() {
            self.cards.push(("world", shown));
        }
        let resp = widgets::hit(ui, controls, rect, NEW_WORLD, Sense::click(), true, None);
        let painter = ui.painter();
        let fill = match look.desktop {
            true => Color32::from_white_alpha(18),
            false => NEW_FILL,
        };
        painter.rect_filled(rect, look.radius, fill);
        if look.desktop {
            let stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(15));
            painter.rect_stroke(rect, look.radius, stroke, egui::StrokeKind::Inside);
        }
        if resp.is_pointer_button_down_on() {
            painter.rect_filled(rect, look.radius, theme::raise());
        }
        let font = theme::font(if look.desktop { 13.0 } else { 16.0 });
        let text_height = font.size * 1.25;
        let total = look.plus + look.plus_gap + text_height;
        let top = rect.center().y - total / 2.0;
        let plus = Rect::from_min_size(
            pos2(rect.center().x - look.plus / 2.0, top),
            vec2(look.plus, look.plus),
        );
        painter.circle_filled(
            plus.center(),
            look.plus / 2.0,
            Color32::from_white_alpha(31),
        );
        icons::paint(painter, plus, Icon::Plus, widgets::ICON, theme::TEXT);
        let at = pos2(
            rect.center().x,
            plus.bottom() + look.plus_gap + text_height / 2.0,
        );
        painter.text(at, Align2::CENTER_CENTER, NEW_WORLD, font, theme::TEXT);
        resp.clicked()
    }

    /// One world: the picture, the name, the mark of the state, and the
    /// "…" button. A long press or a secondary click opens the menu too.
    fn world_card(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        rect: Rect,
        entry: &Entry,
        look: &Look,
    ) -> Option<Tap> {
        let shown = rect.intersect(ui.clip_rect());
        if shown.is_positive() {
            self.cards.push(("world", shown));
        }
        let open = widgets::hit(
            ui,
            controls,
            rect,
            &open_name(&entry.name),
            Sense::click(),
            true,
            None,
        );
        let painter = ui.painter().clone();
        let fill = match look.desktop {
            true => Color32::from_white_alpha(10),
            false => CARD_FILL,
        };
        painter.rect_filled(rect, look.radius, fill);
        if look.desktop {
            let stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(15));
            painter.rect_stroke(rect, look.radius, stroke, egui::StrokeKind::Inside);
        }
        if open.is_pointer_button_down_on() {
            painter.rect_filled(rect, look.radius, theme::raise());
        }
        if self.doc.path.as_ref() == Some(&entry.path) {
            let stroke = egui::Stroke::new(2.0, theme::ACCENT.gamma_multiply(0.85));
            painter.rect_stroke(rect, look.radius, stroke, egui::StrokeKind::Inside);
        }

        let inner = rect.width() - 2.0 * look.inset;
        let picture = Rect::from_min_size(
            rect.min + vec2(look.inset, look.inset),
            vec2(inner, inner * look.ratio),
        );
        let back = match look.desktop {
            true => Color32::from_rgb(14, 15, 17),
            false => PICTURE_FILL,
        };
        painter.rect_filled(picture, look.picture_radius, back);
        let side = inner * look.globe;
        let globe = Rect::from_center_size(picture.center(), vec2(side, side));
        match self.start.texture(ui.ctx(), entry) {
            Some(texture) => {
                // The globe is a little taller than its place, as in a
                // photo of a planet.
                let clip = picture.intersect(ui.clip_rect());
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                let painter = painter.with_clip_rect(clip);
                painter.image(texture.id(), globe, uv, Color32::WHITE);
            }
            // A world with no picture yet shows a plain globe.
            None => {
                let radius = 0.45 * picture.height();
                painter.circle_filled(picture.center(), radius, theme::GROUND);
            }
        }

        let info = Rect::from_min_max(pos2(rect.left(), picture.bottom()), rect.max);
        let y = info.center().y;
        let button = Rect::from_center_size(
            pos2(rect.right() - look.more_right - look.more / 2.0, y),
            vec2(look.more, look.more),
        );
        let left = picture.left() + if look.desktop { 4.0 } else { 8.0 };
        let font = match look.medium {
            true => medium(ui.ctx(), look.name_size),
            false => theme::font(look.name_size),
        };
        let room = button.left() - 4.0 - left - look.mark_gap - 14.0;
        let name = one_line(ui, &entry.name, font, theme::TEXT, room);
        let name_width = name.size().x;
        painter.galley(pos2(left, y - name.size().y / 2.0), name, theme::TEXT);
        paint_mark(ui, pos2(left + name_width + look.mark_gap, y), entry, 14.0);

        let menu_open = self.start.menu.as_ref() == Some(&entry.path);
        let name = actions_name(&entry.name);
        let actions = if look.desktop {
            self.small_icon_button(ui, controls, button, &name, Icon::More, menu_open)
        } else {
            widgets::icon_button_at(ui, controls, button, &name, Icon::More, menu_open, true)
        };
        let held = self.start.held.as_ref() == Some(&entry.path);
        if held && !ui.input(|i| i.pointer.any_down()) {
            self.start.held = None;
        }
        if !look.desktop && !held && open.is_pointer_button_down_on() && long_press(ui) {
            self.start.held = Some(entry.path.clone());
            return Some(Tap::Menu(entry.path.clone(), rect));
        }
        let on_device = entry.availability.on_device();
        if actions.clicked() || actions.secondary_clicked() || open.secondary_clicked() {
            Some(Tap::Menu(entry.path.clone(), button))
        } else if open.clicked() && !held {
            Some(match &entry.error {
                Some(error) => Tap::Problem(error.clone()),
                None if !on_device => Tap::Download(entry.path.clone(), entry.name.clone()),
                None => Tap::Open(entry.path.clone()),
            })
        } else {
            None
        }
    }

    /// A small button with an icon for the desktop.
    fn small_icon_button(
        &self,
        ui: &egui::Ui,
        controls: &mut Controls,
        rect: Rect,
        name: &str,
        icon: Icon,
        active: bool,
    ) -> egui::Response {
        let resp = widgets::hit(ui, controls, rect, name, Sense::click(), true, Some(active));
        if active || resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(rect, theme::SMALL_RADIUS, theme::raise());
        }
        icons::paint(ui.painter(), rect, icon, 17.0, theme::MUTE);
        resp
    }

    /// The start screen of the desktop: the sidebar with the places and
    /// the recent worlds, the top bar, and the grid of the cards.
    pub(super) fn desktop_start(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        screen: Rect,
        safe: Rect,
    ) {
        let painter = ui.painter().clone();
        painter.rect_filled(screen, 0.0, DESK_FILL);
        let side = Rect::from_min_max(screen.min, pos2(safe.left() + SIDEBAR, screen.bottom()));
        painter.rect_filled(side, 0.0, SIDEBAR_FILL);
        let edge = egui::Stroke::new(1.0, Color32::from_black_alpha(115));
        painter.vline(side.right(), side.y_range(), edge);
        let bar = Rect::from_min_max(
            pos2(side.right(), screen.top()),
            pos2(screen.right(), safe.top() + DESK_BAR),
        );
        let line = egui::Stroke::new(1.0, Color32::from_black_alpha(102));
        painter.hline(bar.x_range(), bar.bottom(), line);
        self.cards.push(("sidebar", side.intersect(safe)));

        let mut side_ui = ui.new_child(egui::UiBuilder::new().max_rect(side).id_salt("sidebar"));
        side_ui.set_clip_rect(side);
        self.sidebar(&mut side_ui, controls, side, safe);
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar).id_salt("top-bar"));
        self.desktop_bar(&mut bar_ui, controls, bar);

        let area = Rect::from_min_max(
            pos2(side.right() + 32.0, bar.bottom() + 1.0),
            pos2(safe.right() - 32.0, safe.bottom()),
        );
        self.cards.push(("start", area));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut grid = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(layout)
                .id_salt("desktop-grid"),
        );
        grid.set_clip_rect(area);
        theme::apply(&mut grid);
        let title = match self.start.place {
            None => ALL_PLACES,
            Some(place) => place.label(false),
        };
        let font = medium(ui.ctx(), 13.0);
        egui::ScrollArea::vertical()
            .id_salt("start")
            .auto_shrink(false)
            .show(&mut grid, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                ui.add_space(21.0);
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                ui.painter().text(
                    row.left_center(),
                    Align2::LEFT_CENTER,
                    title,
                    font,
                    theme::TEXT,
                );
                ui.add_space(21.0);
                let width = ui.available_width();
                let columns = ((width + DESK_GAP) / (DESK_CARD + DESK_GAP))
                    .floor()
                    .max(1.0);
                let geometry = (columns as usize, DESK_CARD, DESK_GAP);
                self.start_grid(ui, controls, &Look::DESK, geometry);
                self.start_footer(ui);
            });
    }

    /// The places, with the count of their worlds, and the recent worlds.
    fn sidebar(&mut self, ui: &mut egui::Ui, controls: &mut Controls, side: Rect, safe: Rect) {
        let left = side.left();
        let mut y = safe.top() + DESK_BAR + 9.0;
        let label = |ui: &egui::Ui, y: f32, text: &str| {
            let at = pos2(left + 14.0, y + 9.0);
            ui.painter().text(
                at,
                Align2::LEFT_CENTER,
                text,
                theme::font(11.0),
                secondary(),
            );
        };
        label(ui, y, PLACES);
        y += 20.0;
        let mut places = vec![(None, ALL_PLACES, Icon::Squares)];
        if let Some(folders) = &self.folders {
            places.push((
                Some(Location::Local),
                Location::Local.label(false),
                Icon::Laptop,
            ));
            if folders.cloud().is_some() {
                places.push((
                    Some(Location::Cloud),
                    Location::Cloud.label(false),
                    Icon::Cloud,
                ));
            }
        }
        for (place, name, icon) in places {
            let row = Rect::from_min_size(pos2(left + 6.0, y), vec2(side.width() - 12.0, DESK_ROW));
            let selected = self.start.place == place;
            let resp = widgets::hit(
                ui,
                controls,
                row,
                name,
                Sense::click(),
                true,
                Some(selected),
            );
            let fill = match (selected, resp.is_pointer_button_down_on()) {
                (true, _) => Some(theme::ACCENT.gamma_multiply(0.2)),
                (false, true) => Some(theme::raise()),
                (false, false) => None,
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(row, theme::SMALL_RADIUS, fill);
            }
            let icon_rect =
                Rect::from_center_size(pos2(row.left() + 15.0, row.center().y), vec2(14.0, 14.0));
            icons::paint(ui.painter(), icon_rect, icon, 14.0, theme::MUTE);
            let at = pos2(row.left() + 30.0, row.center().y);
            ui.painter()
                .text(at, Align2::LEFT_CENTER, name, theme::hint(), theme::TEXT);
            let count = self.start.count(place).to_string();
            let at = pos2(row.right() - 8.0, row.center().y);
            ui.painter()
                .text(at, Align2::RIGHT_CENTER, count, theme::hint(), secondary());
            if resp.clicked() {
                self.start.place = place;
            }
            y += DESK_ROW;
        }

        y += 13.0;
        label(ui, y, RECENT);
        y += 20.0;
        let mut recent: Vec<usize> = (0..self.start.entries.len()).collect();
        let entries = std::mem::take(&mut self.start.entries);
        recent.sort_by(|&a, &b| entries[b].modified.cmp(&entries[a].modified));
        let mut tap = None;
        for &i in recent.iter().take(5) {
            let entry = &entries[i];
            let row = Rect::from_min_size(pos2(left + 6.0, y), vec2(side.width() - 12.0, DESK_ROW));
            let resp = ui.push_id(&entry.path, |ui| {
                widgets::hit(ui, controls, row, &entry.name, Sense::click(), true, None)
            });
            let resp = resp.inner;
            if resp.is_pointer_button_down_on() || resp.hovered() {
                ui.painter()
                    .rect_filled(row, theme::SMALL_RADIUS, theme::raise());
            }
            let thumb =
                Rect::from_center_size(pos2(row.left() + 16.0, row.center().y), vec2(16.0, 16.0));
            match self.start.texture(ui.ctx(), entry) {
                Some(texture) => {
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), thumb, uv, Color32::WHITE);
                }
                None => {
                    ui.painter()
                        .circle_filled(thumb.center(), 7.0, theme::GROUND);
                }
            }
            let room = row.right() - 8.0 - (row.left() + 32.0);
            let name = one_line(ui, &entry.name, theme::hint(), theme::TEXT, room);
            let at = pos2(row.left() + 32.0, row.center().y - name.size().y / 2.0);
            ui.painter().galley(at, name, theme::TEXT);
            if resp.clicked() {
                tap = Some(Tap::Open(entry.path.clone()));
            }
            y += DESK_ROW;
        }
        self.start.entries = entries;
        self.start_tap(tap);
    }

    /// The top bar of the desktop: the title, the sort button, the search
    /// field, and the button that makes a world.
    fn desktop_bar(&mut self, ui: &mut egui::Ui, controls: &mut Controls, bar: Rect) {
        let y = bar.center().y;
        let font = medium(ui.ctx(), 15.0);
        let at = pos2(bar.left() + 20.0, y);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, WORLDS, font, theme::TEXT);
        let small = theme::hint();
        let height = DESK_CONTROL;

        // The button that makes a world, on the accent color.
        let text = widgets::text_width(ui, NEW_WORLD, small.clone());
        let width = 10.0 + 14.0 + 6.0 + text + 10.0;
        let new = Rect::from_min_size(
            pos2(bar.right() - 16.0 - width, y - height / 2.0),
            vec2(width, height),
        );
        let resp = widgets::hit(ui, controls, new, NEW_WORLD, Sense::click(), true, None);
        let fill = match resp.is_pointer_button_down_on() {
            true => theme::ACCENT.gamma_multiply(0.8),
            false => theme::ACCENT,
        };
        ui.painter().rect_filled(new, theme::SMALL_RADIUS, fill);
        let icon = Rect::from_center_size(pos2(new.left() + 17.0, y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), icon, Icon::Plus, 14.0, theme::CANVAS);
        let at = pos2(new.left() + 30.0, y);
        ui.painter().text(
            at,
            Align2::LEFT_CENTER,
            NEW_WORLD,
            small.clone(),
            theme::CANVAS,
        );
        if resp.clicked() {
            self.new_world_form();
        }

        let search = Rect::from_min_size(
            pos2(new.left() - 8.0 - DESK_SEARCH, y - height / 2.0),
            vec2(DESK_SEARCH, height),
        );
        let look = Field {
            placeholder: SEARCH,
            icon: Some(Icon::Search),
            desktop: true,
        };
        text_field(
            ui,
            controls,
            search,
            SEARCH,
            &mut self.start.search,
            false,
            look,
        );

        // The sort button shows the order of the sort.
        let label = self.start.sort.label();
        let width = 10.0 + widgets::text_width(ui, label, small.clone()) + 6.0 + 14.0 + 10.0;
        let sort = Rect::from_min_size(
            pos2(search.left() - 8.0 - width, y - height / 2.0),
            vec2(width, height),
        );
        let open = self.start.sort_menu.is_some();
        let resp = widgets::hit(ui, controls, sort, SORT, Sense::click(), true, Some(open));
        let fill = match open || resp.is_pointer_button_down_on() {
            true => Color32::from_white_alpha(46),
            false => Color32::from_white_alpha(31),
        };
        ui.painter().rect_filled(sort, theme::SMALL_RADIUS, fill);
        let at = pos2(sort.left() + 10.0, y);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, label, small, theme::TEXT);
        let chevron = Rect::from_center_size(pos2(sort.right() - 17.0, y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), chevron, Icon::Down, 14.0, theme::TEXT);
        if resp.clicked() {
            self.start.sort_menu = Some(sort);
        }
    }

    /// The menu of the orders of the sort, below its button.
    pub(super) fn sort_menu(&mut self, ctx: &egui::Context, controls: &mut Controls, safe: Rect) {
        let Some(button) = self.start.sort_menu else {
            return;
        };
        let size = vec2(
            MENU_WIDTH,
            2.0 * widgets::menu_inset().y + Sort::ALL.len() as f32 * PANEL_ROW,
        );
        let left = (button.right() - size.x)
            .max(safe.left() + MARGIN)
            .min(safe.right() - MARGIN - size.x);
        let rect = Rect::from_min_size(pos2(left, button.bottom() + 4.0), size);
        let mut open = !scrim(ctx, "sort-menu-scrim", 0);
        controls.clear();
        self.cards.push(("sort-menu", rect));
        let origin = button.center().clamp(rect.min, rect.max);
        let mut chosen = None;
        let current = self.start.sort;
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, "sort-menu", rect, origin, |ui| {
            for sort in Sort::ALL {
                let on = sort == current;
                let resp = widgets::text_row(ui, controls, sort.label(), 0.0, false, true);
                if on {
                    let tick = Rect::from_center_size(
                        pos2(resp.rect.right() - 11.0, resp.rect.center().y),
                        vec2(22.0, 22.0),
                    );
                    icons::paint(ui.painter(), tick, Icon::Tick, 18.0, theme::ACCENT);
                }
                if resp.clicked() {
                    chosen = Some(sort);
                }
            }
        });
        ctx.move_to_top(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("sort-menu"),
        ));
        if let Some(sort) = chosen {
            self.start.sort = sort;
            open = false;
        }
        if !open {
            self.start.sort_menu = None;
        }
    }

    /// The menu of the actions of one world, below its button.
    pub(super) fn start_menu(&mut self, ctx: &egui::Context, controls: &mut Controls, safe: Rect) {
        let Some(path) = self.start.menu.clone() else {
            return;
        };
        let Some(entry) = self.start.entries.iter().find(|e| e.path == path).cloned() else {
            self.start.menu = None;
            return;
        };
        let button = self
            .start
            .menu_at
            .unwrap_or(Rect::from_center_size(safe.center(), vec2(TOUCH, TOUCH)));
        let readable = entry.error.is_none() && entry.availability.on_device();
        let rows = if readable { 3.0 } else { 1.0 };
        let size = vec2(MENU_WIDTH, 2.0 * widgets::menu_inset().y + rows * PANEL_ROW);
        // The menu opens below the button, or above it near the bottom.
        let lowest = safe.bottom() - MARGIN - size.y;
        let top = if button.bottom() + 4.0 <= lowest {
            button.bottom() + 4.0
        } else {
            (button.top() - 4.0 - size.y).max(safe.top() + MARGIN)
        };
        let left = (button.right() - size.x)
            .max(safe.left() + MARGIN)
            .min(safe.right() - MARGIN - size.x);
        let rect = Rect::from_min_size(pos2(left, top), size);
        let mut open = !scrim(ctx, "start-menu-scrim", 0);
        // The menu covers each other control.
        controls.clear();
        self.cards.push(("start-menu", rect));
        let origin = button.center().clamp(rect.min, rect.max);
        let mut chosen = None;
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, "start-menu", rect, origin, |ui| {
            let items: &[&str] = if readable {
                &[RENAME, DUPLICATE, DELETE]
            } else {
                &[DELETE]
            };
            for &item in items {
                if widgets::text_row(ui, controls, item, 0.0, false, true).clicked() {
                    chosen = Some(item);
                }
            }
        });
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("start-menu"));
        ctx.move_to_top(layer);
        let (path, name) = (entry.path, entry.name);
        match chosen {
            Some(RENAME) => self.start.ask(Dialog::Rename { path, name }),
            Some(DUPLICATE) => {
                self.duplicate_world(&path);
                open = false;
            }
            Some(DELETE) => self.start.ask(Dialog::Delete { path, name }),
            _ => {}
        }
        if !open || chosen.is_some() {
            self.start.menu = None;
        }
    }

    /// The dialog that asks for a new name, or that asks before a delete.
    /// It is in the upper third of the safe area, above the keyboard.
    pub(super) fn start_dialog(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        safe: Rect,
    ) {
        let Some(mut dialog) = self.start.dialog.take() else {
            return;
        };
        let focus = std::mem::take(&mut self.start.focus);
        let width = DIALOG_WIDTH.min(safe.width() - 2.0 * MARGIN);
        let text_width = width - 2.0 * BODY_PAD;
        let title_height = 24.0;
        let body = match &dialog {
            Dialog::Rename { .. } => TOUCH,
            Dialog::Delete { name, .. } => {
                let galley = ctx.fonts_mut(|f| {
                    f.layout(delete_text(name), theme::body(), theme::MUTE, text_width)
                });
                galley.size().y
            }
        };
        let height = 20.0 + title_height + 12.0 + body + 20.0 + TOUCH + 14.0;
        // The dialog stays below the workspace switch.
        let top = safe.top() + ((safe.height() / 3.0 - height) / 2.0).max(SWITCH_ROOM);
        let rect = Rect::from_min_size(
            pos2(safe.center().x - width / 2.0, top),
            vec2(width, height),
        );
        let mut close = scrim(ctx, "start-dialog-scrim", 120);
        // The dialog covers each other control.
        controls.clear();
        self.cards.push(("start-dialog", rect));
        let mut confirm = false;
        let radius = CornerRadius::same(theme::CARD_RADIUS as u8);
        let backdrop = widgets::backdrop(ctx);
        let order = egui::Order::Foreground;
        widgets::card(ctx, backdrop, "start-dialog", rect, order, radius, |ui| {
            let left = rect.left() + BODY_PAD;
            let top = rect.top() + 20.0;
            let title = match &dialog {
                Dialog::Rename { .. } => RENAME_TITLE,
                Dialog::Delete { .. } => DELETE_TITLE,
            };
            ui.painter().text(
                pos2(left, top + title_height / 2.0),
                Align2::LEFT_CENTER,
                title,
                theme::heading(ctx),
                theme::TEXT,
            );
            let body_top = top + title_height + 12.0;
            let y = rect.bottom() - 14.0 - TOUCH / 2.0;
            let right = pos2(rect.right() - BODY_PAD + HIGHLIGHT_INSET, y);
            let (action, enabled, colors) = match &mut dialog {
                Dialog::Rename { name, .. } => {
                    ui.painter().text(
                        pos2(left, body_top + TOUCH / 2.0),
                        Align2::LEFT_CENTER,
                        NAME,
                        theme::body(),
                        theme::MUTE,
                    );
                    let field = Rect::from_min_max(
                        pos2(left + LABEL_WIDTH, body_top),
                        pos2(rect.right() - BODY_PAD, body_top + TOUCH),
                    );
                    let look = Field::default();
                    let resp = text_field(ui, controls, field, NAME, name, focus, look);
                    let valid = !name.trim().is_empty();
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    confirm |= valid && enter;
                    (RENAME_BUTTON, valid, (theme::ACCENT, theme::CANVAS))
                }
                Dialog::Delete { name, .. } => {
                    let text = egui::RichText::new(delete_text(name))
                        .font(theme::body())
                        .color(theme::MUTE);
                    let area = Rect::from_min_size(pos2(left, body_top), vec2(text_width, body));
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(area)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    child.add(egui::Label::new(text).wrap().selectable(false));
                    (DELETE_BUTTON, true, (DESTRUCTIVE, theme::TEXT))
                }
            };
            let main = button_at(ui, controls, right, action, enabled, colors);
            confirm |= main.clicked();
            let right = pos2(main.rect.left() - 8.0, y);
            close |= button_at(ui, controls, right, CANCEL, true, plain()).clicked();
        });
        ctx.move_to_top(egui::LayerId::new(order, egui::Id::new("start-dialog")));
        // The Escape key cancels, as on macOS.
        close |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if confirm {
            match &dialog {
                Dialog::Rename { path, name } => self.rename_world(path, name.trim()),
                Dialog::Delete { path, .. } => self.delete_world(path),
            }
        } else if !close {
            self.start.dialog = Some(dialog);
        }
    }

    /// The start screen is on the screen.
    pub(super) fn on_start(&self) -> bool {
        self.screen == Screen::Start
    }
}
