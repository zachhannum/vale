//! The card of a section at the right of the rail, and the bodies of the
//! Star, Orbit, Rotation, and Air sections.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use isotherm_world::presets::StarPreset;
use isotherm_world::{Humidity, Planet};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::number::slider_block;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};

use super::figures;
use super::rail::RAIL_WIDTH;
use super::terrain_card::value_row;
use super::{CARD_PAD, IsothermApp, wrapped};
use crate::settings::{Section, Setting};

pub const TYPE: &str = "Type";
pub const CLOSEST_APPROACH: &str = "Closest approach";
pub const LOCK: &str = "Lock";
pub const HUMIDITY: &str = "Humidity";
pub const GREENHOUSE_WARMING: &str = "Greenhouse warming";
pub const FREE: &str = "Free";
pub const LOCKED: &str = "Tidally locked";
pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The width of a section card.
pub const CARD_WIDTH: f32 = 320.0;
/// The space between the rail and a section card.
pub const RAIL_GAP: f32 = 12.0;
/// The id of the list of the months.
const MONTHS: &str = "months";
/// The space at each side of the body of a card.
const SIDE: f32 = 16.0;
/// The solar day that a planet gets when it stops being locked, in seconds.
const UNLOCKED_DAY_S: f64 = 86_400.0;
/// The width of the list of the months.
const MONTH_LIST_WIDTH: f32 = 220.0;

impl IsothermApp {
    /// The card of the open section at the right of the rail, beside its
    /// cell, in `room`. The card grows from its cell. A press outside the
    /// card and the cell closes it, and the card shrinks back to the cell.
    pub(super) fn section_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        room: Rect,
        section: Section,
    ) {
        let left = room.left() + RAIL_WIDTH + RAIL_GAP;
        self.section_card_at(ctx, controls, section, room.height(), |height, cell| {
            let top = cell.top().min(room.bottom() - height).max(room.top());
            Rect::from_min_size(pos2(left, top), vec2(CARD_WIDTH, height))
        });
    }

    /// The card of the open section at the place that `place` gives for
    /// the height of the card and the cell of the section. The card is at
    /// most `most` high.
    pub(super) fn section_card_at(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        section: Section,
        most: f32,
        place: impl FnOnce(f32, Rect) -> Rect,
    ) {
        let Some(cell) = self.rail_cell(section) else {
            return;
        };
        let id = section.card_id();
        let height = self.measured(ctx, id, 4.0 * PANEL_ROW).min(most);
        let rect = place(height, cell);
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // The list of the months and a form over the screen belong to the
        // card.
        let months = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("months-rect")));
        let in_months =
            self.month_menu && months.is_some_and(|r| pressed.is_some_and(|p| r.contains(p)));
        let form = self.new_world.is_some();
        if !form && !in_months && pressed.is_some_and(|p| !rect.contains(p) && !cell.contains(p)) {
            self.open_section = None;
            self.month_menu = false;
            return;
        }
        self.cards.push((id, rect));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same(theme::CARD_RADIUS as u8);
        let origin = cell.center().clamp(rect.min, rect.max);
        let order = egui::Order::Foreground;
        widgets::card_from(ctx, backdrop, id, rect, order, radius, origin, |ui| {
            // The rows have 16 points of space at each side.
            let body = Rect::from_min_max(
                pos2(rect.left() + SIDE - 8.0, rect.top() + CARD_PAD),
                pos2(rect.right() - SIDE + 8.0, rect.bottom() - CARD_PAD),
            );
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(layout)
                    .id_salt(id),
            );
            child.set_clip_rect(body);
            self.scroll_body(&mut child, id, controls, |app, ui, controls| {
                app.section_body(ui, controls, section);
            });
        });
    }

    /// The body of a section: the same in the card of the pad layout and
    /// in the column of the desktop.
    pub fn section_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, section: Section) {
        match section {
            Section::Terrain => self.terrain_body(ui, controls),
            Section::Star => self.star_body(ui, controls),
            Section::Orbit => self.orbit_body(ui, controls),
            Section::Rotation => self.rotation_body(ui, controls),
            Section::Air => {
                self.humidity_row(ui, controls);
                self.slider(ui, controls, Setting::Pressure);
                self.slider(ui, controls, Setting::Co2);
                value_row(ui, GREENHOUSE_WARMING, &self.greenhouse_text());
            }
            Section::Moons => {}
            Section::Presets => self.presets_body(ui, controls),
        }
        if section != Section::Terrain
            && let Some(status) = &self.status
        {
            ui.add_space(4.0);
            wrapped(ui, status, theme::hint(), theme::WARN);
        }
        ui.add_space(8.0);
    }

    fn star_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let row = label_row(ui, TYPE);
        let names = StarPreset::ALL.map(StarPreset::name);
        let active = StarPreset::of(&self.doc.world.planet)
            .and_then(|p| StarPreset::ALL.iter().position(|&q| q == p))
            .unwrap_or(usize::MAX);
        let width = (row.width() - 64.0).max(widgets::small_segments_width(ui, &names));
        let rect = Rect::from_min_size(
            pos2(row.right() - width, row.center().y - (TOUCH - 8.0) / 2.0),
            vec2(width, TOUCH - 8.0),
        );
        let control_names = names.map(star_name);
        let control_names: Vec<&str> = control_names.iter().map(String::as_str).collect();
        if let Some(i) =
            widgets::small_segments_named(ui, controls, rect, (&names, &control_names), active)
        {
            self.edit(|p| p.keep_lock(|p| StarPreset::ALL[i].apply(p)));
        }
        self.slider(ui, controls, Setting::Temperature);
        self.slider(ui, controls, Setting::Luminosity);
    }

    fn orbit_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        figures::orbit_figure(ui, &self.doc.world.planet, self.explore.period);
        ui.add_space(4.0);
        self.slider(ui, controls, Setting::Distance);
        self.slider(ui, controls, Setting::Eccentricity);
        let month = isotherm_sim::sun::closest_approach_month(&self.doc.world.planet);
        let open = self.month_menu;
        let resp = widgets::text_row(ui, controls, CLOSEST_APPROACH, 0.0, open, true);
        let rect = resp.rect;
        let chevron =
            Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(16.0, 16.0));
        icons::paint(ui.painter(), chevron, Icon::Down, 16.0, theme::MUTE);
        ui.painter().text(
            pos2(chevron.left() - 6.0, rect.center().y),
            Align2::RIGHT_CENTER,
            MONTH_NAMES[month],
            theme::body(),
            theme::MUTE,
        );
        if resp.clicked() {
            self.month_menu = !open;
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::new("closest-approach-row"), rect));
    }

    fn rotation_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        figures::tilt_figure(ui, &self.doc.world.planet);
        ui.add_space(4.0);
        self.slider(ui, controls, Setting::Tilt);
        let locked = self.doc.world.planet.is_locked();
        if !locked {
            self.slider(ui, controls, Setting::DayLength);
        }
        let row = label_row(ui, LOCK);
        let labels = [FREE, LOCKED];
        let width = widgets::small_segments_width(ui, &labels);
        let rect = Rect::from_min_size(
            pos2(row.right() - width, row.center().y - (TOUCH - 8.0) / 2.0),
            vec2(width, TOUCH - 8.0),
        );
        if let Some(i) = widgets::small_segments(ui, controls, rect, &labels, usize::from(locked)) {
            self.edit(|p| match i {
                1 => p.lock(),
                _ => p.set_solar_day_s(UNLOCKED_DAY_S),
            });
        }
    }

    /// The row of the humidity: Drier, Earth-like, or Wetter. A tap is one
    /// undo step.
    fn humidity_row(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let row = label_row(ui, HUMIDITY);
        let labels = Humidity::ALL.map(humidity_name);
        let width = widgets::small_segments_width(ui, &labels);
        let rect = Rect::from_min_size(
            pos2(row.right() - width, row.center().y - (TOUCH - 8.0) / 2.0),
            vec2(width, TOUCH - 8.0),
        );
        let now = self.doc.world.planet.atmosphere.humidity;
        let active = Humidity::ALL.iter().position(|&h| h == now).unwrap_or(1);
        if let Some(i) = widgets::small_segments(ui, controls, rect, &labels, active) {
            self.edit(|p| p.atmosphere.humidity = Humidity::ALL[i]);
        }
    }

    /// The greenhouse warming of the planet, for example "+33 °C".
    pub fn greenhouse_text(&self) -> String {
        let params = isotherm_sim::Params::earth();
        match isotherm_sim::summary::greenhouse_warming_k(&self.doc.world.planet, &params) {
            Some(k) => format!("+{k:.0} °C"),
            None => "—".to_owned(),
        }
    }

    /// The list of the months next to the row of the closest approach,
    /// while it is open. A tap on a month moves the closest approach to it
    /// as one undo step.
    pub(super) fn month_list(&mut self, ctx: &egui::Context, controls: &mut Controls, safe: Rect) {
        let row = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("closest-approach-row")));
        let Some(row) = row.filter(|_| self.month_menu && self.shows_section(Section::Orbit))
        else {
            self.month_menu = false;
            return;
        };
        let inset = widgets::menu_inset();
        let bounds = safe.shrink(8.0);
        let height = (2.0 * inset.y + 12.0 * PANEL_ROW).min(bounds.height());
        let left = (row.right() - MONTH_LIST_WIDTH).clamp(bounds.left(), bounds.right());
        let top = (row.bottom() + 8.0)
            .min(bounds.bottom() - height)
            .max(bounds.top());
        let rect = Rect::from_min_size(pos2(left, top), vec2(MONTH_LIST_WIDTH, height));
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if pressed.is_some_and(|p| !rect.contains(p) && !row.contains(p)) {
            self.month_menu = false;
            return;
        }
        self.cards.push((MONTHS, rect));
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("months-rect"), rect));
        let current = isotherm_sim::sun::closest_approach_month(&self.doc.world.planet);
        let mut chosen = None;
        let backdrop = widgets::backdrop(ctx);
        let origin = row.center().clamp(rect.min, rect.max);
        widgets::menu_card(ctx, backdrop, "months", rect, origin, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("months")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for (i, name) in MONTH_NAMES.iter().enumerate() {
                        if widgets::text_row(ui, controls, name, 0.0, i == current, true).clicked()
                        {
                            chosen = Some(i);
                        }
                    }
                });
        });
        if let Some(month) = chosen {
            self.edit(|p| isotherm_sim::sun::set_closest_approach_month(p, month));
            self.month_menu = false;
        }
    }

    /// True if the body of a section shows.
    fn shows_section(&self, section: Section) -> bool {
        self.open_section == Some(section)
    }

    /// A change of the planet at once, as one undo step.
    pub(super) fn edit(&mut self, edit: impl FnOnce(&mut Planet)) {
        let mut planet = self.doc.world.planet.clone();
        edit(&mut planet);
        if planet == self.doc.world.planet {
            return;
        }
        self.edited();
        let old = std::mem::replace(&mut self.doc.world.planet, planet);
        let result = self.doc.save_planet(&old);
        self.saved(result);
    }

    /// The slider of a setting, with the value of the Earth as a mark. A
    /// drag changes the planet at once, and the end of the drag is one undo
    /// step.
    fn slider(&mut self, ui: &mut egui::Ui, controls: &mut Controls, setting: Setting) {
        let (lo, hi, _) = setting.range();
        let shown = setting.get(&self.doc.world.planet);
        let mut value = shown.clamp(lo, hi);
        let text = setting.text(shown);
        let resp = slider_block(
            ui,
            controls,
            setting.label(),
            &mut value,
            lo..=hi,
            setting.scale(),
            &text,
            Some(setting.earth()),
        );
        if resp.started {
            self.edited();
            self.planet_start = Some(self.doc.world.planet.clone());
        }
        if resp.changed && self.planet_start.is_some() {
            setting.set(&mut self.doc.world.planet, value);
        }
        if resp.released
            && let Some(old) = self.planet_start.take()
        {
            let result = self.doc.save_planet(&old);
            self.saved(result);
        }
    }
}

/// The name of a humidity setting.
pub fn humidity_name(humidity: Humidity) -> &'static str {
    match humidity {
        Humidity::Drier => "Drier",
        Humidity::EarthLike => "Earth-like",
        Humidity::Wetter => "Wetter",
    }
}

/// The control name of a star type, for example "Star G".
pub fn star_name(name: &str) -> String {
    format!("Star {name}")
}

/// A row with a label at the left. Returns the rect of the row.
fn label_row(ui: &mut egui::Ui, label: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
    ui.painter().text(
        pos2(row.left() + PAD + 4.0, row.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::TEXT,
    );
    row
}
