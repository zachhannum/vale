//! The mode list next to the rail: the recent modes, a search field, and
//! the groups Sculpt, Land, and Sea floor.

use eframe::egui::{self, Align2, Pos2, Rect, vec2};
use vale_terrain::Mode;

use super::geometry::{Rects, SURFACE_RADIUS};
use super::rail::Edge;
use crate::globe::Tool;
use crate::ui::AppState;
use crate::ui::block::Block;
use crate::ui::pad::icons::{self, Icon};
use crate::ui::pad::widgets;
use crate::ui::pad::{SCULPT_MODES, TERRAIN_MODES, TERRAIN_SECTIONS};
use vale_shell::pad::theme;

/// The number of recent modes that the list keeps.
pub const RECENT: usize = 4;
/// The hint of the search field.
pub const SEARCH: &str = "Search";
/// The width of the list.
const WIDTH: f32 = 640.0;
/// The space between the rail and the list.
const GAP: f32 = 8.0;
/// The inset of the contents of the list.
const INSET: f32 = 10.0;
/// The height of a row, a chip, and the search field.
const ROW: f32 = 30.0;
/// The size of the profile icon of a mode.
const PROFILE: f32 = 18.0;

/// A mode with its name and its profile icon.
pub type Entry = (&'static str, Icon, Mode);

/// The state of the mode list.
#[derive(Default)]
pub struct ModesState {
    pub open: bool,
    /// The text of the search field.
    pub query: String,
    /// The modes that the brush had before, the latest first.
    pub recent: Vec<Mode>,
    /// The mode of the brush in the last frame.
    last: Option<Mode>,
}

impl ModesState {
    /// Puts `mode` first in the recent modes.
    pub fn record(&mut self, mode: Mode) {
        self.recent.retain(|&m| m != mode);
        self.recent.insert(0, mode);
        self.recent.truncate(RECENT);
    }

    /// Records the mode that the brush leaves when its mode changes.
    pub fn follow(&mut self, mode: Mode) {
        if let Some(last) = self.last.filter(|&m| m != mode) {
            self.record(last);
        }
        self.last = Some(mode);
    }
}

/// The groups of the list: Sculpt, Land (the sections Land and Erosion of
/// the iPad), and Sea floor.
pub fn groups() -> [(&'static str, &'static [Entry]); 3] {
    let land = TERRAIN_SECTIONS[0].3.start..TERRAIN_SECTIONS[1].3.end;
    let sea = TERRAIN_SECTIONS[2].3.clone();
    [
        ("Sculpt", &SCULPT_MODES[..]),
        ("Land", &TERRAIN_MODES[land]),
        ("Sea floor", &TERRAIN_MODES[sea]),
    ]
}

/// The modes of each group whose name contains `query`, with no regard to
/// case. A group with no such mode is left out.
pub fn visible(query: &str) -> Vec<(&'static str, Vec<Entry>)> {
    let query = query.trim().to_lowercase();
    groups()
        .into_iter()
        .map(|(name, modes)| {
            let found = modes
                .iter()
                .filter(|(n, ..)| n.to_lowercase().contains(&query))
                .copied();
            (name, found.collect::<Vec<_>>())
        })
        .filter(|(_, modes)| !modes.is_empty())
        .collect()
}

/// The entry of a mode.
fn entry(mode: Mode) -> Entry {
    let (name, icon) = crate::ui::pad::mode_face(mode);
    (name, icon, mode)
}

/// Draws the mode list, if it is open, at the side of the rail that faces
/// the canvas.
pub fn draw(ctx: &egui::Context, state: &mut AppState, _rects: &Rects) {
    let mode = state.globe.brush.mode;
    state.desk.modes.follow(mode);
    if !state.desk.modes.open {
        return;
    }
    let rail = &state.desk.rail;
    let (Some(bar), Some(cell)) = (rail.rect, rail.brush_cell) else {
        return;
    };
    let (at, pivot) = match rail.edge {
        Edge::Left => (
            Pos2::new(bar.right() + GAP, cell.top() - INSET),
            Align2::LEFT_TOP,
        ),
        Edge::Right => (
            Pos2::new(bar.left() - GAP, cell.top() - INSET),
            Align2::RIGHT_TOP,
        ),
        Edge::Top => (
            Pos2::new(cell.left() - INSET, bar.bottom() + GAP),
            Align2::LEFT_TOP,
        ),
        Edge::Bottom => (
            Pos2::new(cell.left() - INSET, bar.top() - GAP),
            Align2::LEFT_BOTTOM,
        ),
    };
    let area = egui::Area::new(egui::Id::new("desk-modes"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .pivot(pivot)
        .constrain(true)
        .show(ctx, |ui| {
            let slots = super::glass::reserve(ui.painter());
            let frame = egui::Frame::new().inner_margin(INSET);
            let shown = frame.show(ui, |ui| {
                ui.set_width(WIDTH - 2.0 * INSET);
                contents(ui, state)
            });
            super::glass::set(ui.painter(), slots, shown.response.rect, SURFACE_RADIUS);
            shown
        });
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .pointer_interact_pos()
            .is_some_and(|p| !area.response.rect.contains(p) && !cell.contains(p));
    if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.desk.modes.open = false;
    }
}

/// The recent modes, the search field, and the groups.
fn contents(ui: &mut egui::Ui, state: &mut AppState) {
    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
    let mut chosen = None;
    let mut why = None;
    let recent = state.desk.modes.recent.iter();
    let recent: Vec<Entry> = recent
        .filter(|&&m| state.has_mode(m))
        .map(|&m| entry(m))
        .collect();
    if !recent.is_empty() {
        ui.horizontal(|ui| {
            for e in recent {
                match chip(ui, state, e) {
                    Click::Choose => chosen = Some(e.2),
                    Click::Why(block, rect) => why = Some((block, rect)),
                    Click::None => {}
                }
            }
        });
        ui.add_space(6.0);
    }
    search(ui, &mut state.desk.modes.query);
    ui.add_space(6.0);
    let mut groups = visible(&state.desk.modes.query);
    for (_, modes) in &mut groups {
        modes.retain(|e| state.has_mode(e.2));
    }
    groups.retain(|(_, modes)| !modes.is_empty());
    if groups.is_empty() {
        ui.label(egui::RichText::new("No modes").color(theme::mute()));
    }
    // Each group is a column, and Land has two.
    let columns: usize = groups.iter().map(|(_, m)| m.len().div_ceil(8)).sum();
    let width = (ui.available_width() - 14.0 * (columns.max(1) - 1) as f32) / columns.max(1) as f32;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (name, modes) in groups {
            let parts = modes.len().div_ceil(8);
            let group_width = width * parts as f32 + 14.0 * (parts - 1) as f32;
            ui.vertical(|ui| {
                ui.set_width(group_width);
                let head = egui::RichText::new(name)
                    .font(theme::small())
                    .color(theme::mute());
                ui.add_space(6.0);
                ui.label(head);
                ui.add_space(2.0);
                ui.horizontal_top(|ui| {
                    for part in modes.chunks(8) {
                        ui.vertical(|ui| {
                            for &e in part {
                                match row(ui, state, e, width) {
                                    Click::Choose => chosen = Some(e.2),
                                    Click::Why(block, rect) => why = Some((block, rect)),
                                    Click::None => {}
                                }
                            }
                        });
                    }
                });
            });
        }
    });
    if let Some(mode) = chosen {
        choose(state, mode);
    }
    if let Some((block, rect)) = why {
        state.pad.flyouts.tell(ui.ctx(), block, rect);
    }
}

/// What a click on a mode did.
enum Click {
    None,
    Choose,
    /// A click on an off mode, which shows the reason.
    Why(Block, Rect),
}

impl Click {
    fn of(ui: &egui::Ui, resp: &egui::Response, block: Option<Block>) -> Click {
        match block {
            None if resp.clicked() => Click::Choose,
            Some(block) if widgets::tapped_off(ui, resp.rect) => Click::Why(block, resp.rect),
            _ => Click::None,
        }
    }
}

/// Chooses the brush in `mode` and closes the list.
pub fn choose(state: &mut AppState, mode: Mode) {
    state.globe.tool = Tool::Brush;
    state.globe.brush.mode = mode;
    let modes = &mut state.desk.modes;
    modes.open = false;
    modes.query.clear();
}

/// The search field.
fn search(ui: &mut egui::Ui, query: &mut String) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, ROW / 2.0, theme::raise().gamma_multiply(0.6));
    let glass = Rect::from_center_size(
        rect.left_center() + vec2(8.0 + PROFILE / 2.0, 0.0),
        vec2(PROFILE, PROFILE),
    );
    icons::paint(ui.painter(), glass, Icon::Search, 16.0, theme::mute());
    let field = Rect::from_min_max(
        rect.min + vec2(PROFILE + 14.0, 0.0),
        rect.max - vec2(12.0, 0.0),
    );
    let edit = egui::TextEdit::singleline(query)
        .id(egui::Id::new("desk-modes-search"))
        .hint_text(SEARCH)
        .frame(egui::Frame::NONE)
        .vertical_align(egui::Align::Center)
        .font(theme::body());
    ui.put(field, edit);
}

/// A chip of a recent mode.
fn chip(ui: &mut egui::Ui, state: &AppState, (name, icon, mode): Entry) -> Click {
    let galley = ui
        .painter()
        .layout_no_wrap(name.to_owned(), theme::body(), theme::text_color());
    let size = vec2(8.0 + PROFILE + 7.0 + galley.size().x + 12.0, ROW);
    let block = state.blocks().brush(mode);
    let on = block.is_none();
    let sense = if on {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = theme::raise().gamma_multiply(if resp.hovered() { 0.9 } else { 0.5 });
    ui.painter().rect_filled(rect, ROW / 2.0, fill);
    face(ui, rect, name, icon, on, false);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, name));
    Click::of(ui, &resp, block)
}

/// A row of a mode in a group.
fn row(ui: &mut egui::Ui, state: &AppState, (name, icon, mode): Entry, width: f32) -> Click {
    let block = state.blocks().brush(mode);
    let on = block.is_none();
    let sense = if on {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW), sense);
    let current = state.globe.brushing() && state.globe.brush.mode == mode;
    if current {
        ui.painter().rect_filled(rect, ROW / 2.0, theme::pick());
    } else if resp.hovered() && on {
        ui.painter()
            .rect_filled(rect, ROW / 2.0, theme::raise().gamma_multiply(0.6));
    }
    face(ui, rect, name, icon, on, current);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, on, current, name));
    Click::of(ui, &resp, block)
}

/// The profile icon and the name of a mode, from the left of `rect`.
fn face(ui: &egui::Ui, rect: Rect, name: &str, icon: Icon, on: bool, current: bool) {
    let fade = |c: egui::Color32| if on { c } else { c.gamma_multiply(0.4) };
    let profile = Rect::from_center_size(
        rect.left_center() + vec2(8.0 + PROFILE / 2.0, 0.0),
        vec2(PROFILE, PROFILE),
    );
    let tone = if current {
        theme::text_color()
    } else {
        theme::mute()
    };
    icons::paint(ui.painter(), profile, icon, PROFILE, fade(tone));
    let at = rect.left_center() + vec2(8.0 + PROFILE + 7.0, 0.0);
    let font = if current {
        theme::semibold(ui.ctx(), 12.5)
    } else {
        theme::body()
    };
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        name,
        font,
        fade(theme::text_color()),
    );
}
