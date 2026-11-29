//! The section rail at the left edge: a cell with an icon and a label for
//! each section, and Presets below a divider.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::IsothermApp;
use crate::settings::{Section, differs_from_earth};

/// The width of the rail.
pub const RAIL_WIDTH: f32 = 64.0;
/// The size of a cell.
const CELL: egui::Vec2 = egui::vec2(56.0, 52.0);
/// The space above and below the cells.
const RAIL_PAD: f32 = 6.0;
/// The height of the divider and its space.
const DIVIDER: f32 = 13.0;
const ICON: f32 = 22.0;

/// The height of the rail.
pub fn rail_height() -> f32 {
    let cells = Section::ALL.iter().filter(|s| s.visible()).count() as f32;
    2.0 * RAIL_PAD + cells * CELL.y + DIVIDER
}

impl IsothermApp {
    /// The rail with its top left corner at `min`. A tap on a cell opens
    /// its card, a tap on the cell of the open card closes it, and a tap
    /// on another cell swaps it.
    pub(super) fn rail(&mut self, ctx: &egui::Context, controls: &mut Controls, min: egui::Pos2) {
        let rect = Rect::from_min_size(min, vec2(RAIL_WIDTH, rail_height()));
        self.cards.push(("rail", rect));
        let backdrop = self.globe.backdrop();
        let mut tapped = None;
        let open = self.open_section;
        let mut dots = Vec::new();
        widgets::card(
            ctx,
            backdrop,
            "rail",
            rect,
            egui::Order::Middle,
            CornerRadius::same(theme::CARD_RADIUS as u8 - 8),
            |ui| {
                let mut y = rect.top() + RAIL_PAD;
                let x = rect.center().x - CELL.x / 2.0;
                for section in Section::ALL.into_iter().filter(|s| s.visible()) {
                    if section == Section::Presets {
                        let line = Rect::from_min_size(
                            pos2(rect.left() + 10.0, y + DIVIDER / 2.0),
                            vec2(rect.width() - 20.0, 1.0),
                        );
                        ui.painter().rect_filled(line, 0.0, theme::divider());
                        y += DIVIDER;
                    }
                    let cell = Rect::from_min_size(pos2(x, y), CELL);
                    y += CELL.y;
                    let on = open == Some(section);
                    let resp = widgets::hit(
                        ui,
                        controls,
                        cell,
                        section.name(),
                        Sense::click(),
                        true,
                        Some(on),
                    );
                    if on || resp.is_pointer_button_down_on() {
                        ui.painter()
                            .rect_filled(cell, theme::TILE_RADIUS, theme::raise());
                    }
                    let color = if on { theme::TEXT } else { theme::MUTE };
                    let icon = Rect::from_center_size(
                        pos2(cell.center().x, cell.top() + 19.0),
                        vec2(ICON, ICON),
                    );
                    icons::paint(ui.painter(), icon, section.icon(), ICON, color);
                    ui.painter().text(
                        pos2(cell.center().x, cell.bottom() - 11.0),
                        Align2::CENTER_CENTER,
                        section.name(),
                        theme::font(10.0),
                        color,
                    );
                    if differs_from_earth(section, &self.doc.world) {
                        let dot = pos2(cell.right() - 12.0, cell.top() + 10.0);
                        ui.painter().circle_filled(dot, 5.0, theme::card());
                        ui.painter().circle_filled(dot, 3.0, theme::MUTE);
                        dots.push((
                            section.dot_id(),
                            Rect::from_center_size(dot, vec2(6.0, 6.0)),
                        ));
                    }
                    if resp.clicked() {
                        tapped = Some(section);
                    }
                }
            },
        );
        self.cards.extend(dots);
        if let Some(section) = tapped {
            self.toggle_section(section);
        }
    }

    /// Opens the card of a section, or closes it if it is open.
    pub fn toggle_section(&mut self, section: Section) {
        self.open_section = match self.open_section {
            Some(open) if open == section => None,
            _ => Some(section),
        };
    }
}
