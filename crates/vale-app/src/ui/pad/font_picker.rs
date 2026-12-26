//! The font picker of the iPad layout: a card with a search field, the
//! fonts that the project names, and the fonts of the system. On iPadOS, the
//! font picker of the system takes its place.

use eframe::egui;
use egui::{Rect, pos2, vec2};

use super::fonts::FONT;
use super::widgets::{self, BODY_PAD};
use super::{browser, filter, geometry, theme};
use crate::fonts::DEFAULT_FAMILY;
use crate::keyboard;
use crate::ui::font_dialog::{NO_MATCH, SEARCH, TITLE, matches};
use crate::ui::{Action, AppState};

/// The title of the fonts that the project names.
pub const IN_PROJECT: &str = "Project";
/// The title of the fonts of the system.
pub const IN_SYSTEM: &str = "System";

const CARD: &str = "pad-font";
const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 600.0;
const MARGIN: f32 = 12.0;
const TITLE_HEIGHT: f32 = 30.0;

/// Shows the font picker if it is open. The card is above the keyboard of
/// the system.
pub fn show(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut dialog) = state.font_dialog.take() else {
        return;
    };
    let Some(current) = state.font_of(dialog.target) else {
        return;
    };
    let current = current.unwrap_or_else(|| DEFAULT_FAMILY.to_string());
    let used = state.doc.used_fonts();
    let mut controls = std::mem::take(&mut state.pad.controls);
    let screen = ctx.viewport_rect();
    let bands = geometry::bands(ctx);
    let part = geometry::canvas_part(screen, state.pad.fold);
    let top = part.top().max(screen.top() + bands.top) + MARGIN;
    let covered = keyboard::cover().unwrap_or(0.0).max(bands.bottom);
    let bottom = part.bottom().min(screen.bottom() - covered) - MARGIN;
    let width = WIDTH.min(part.width() - 2.0 * MARGIN);
    let rect = Rect::from_min_size(
        pos2(part.center().x - width / 2.0, top),
        vec2(width, (bottom - top).min(HEIGHT)),
    );
    let mut close = browser::scrim(ctx, "pad-font-scrim", screen, 120);
    // The picker covers each other control.
    controls.clear();
    let mut picked = None;
    browser::card_above(ctx, CARD, rect, None, |ui| {
        close |= widgets::title_row(ui, &mut controls, TITLE, None, false).close;
        let inner = ui.available_rect_before_wrap();
        let inner = inner.shrink2(vec2(BODY_PAD, 0.0));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        filter::search_field(ui, &mut controls, SEARCH, &mut dialog.search);
        let groups = [
            (IN_PROJECT, matches(&used, &dialog.search)),
            (IN_SYSTEM, matches(&state.font_families, &dialog.search)),
        ];
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        area.show(ui, |ui| {
            if groups.iter().all(|(_, families)| families.is_empty()) {
                title(ui, NO_MATCH);
            }
            for (group, families) in groups {
                if families.is_empty() {
                    continue;
                }
                title(ui, group);
                for family in families {
                    let name = row_name(group, family);
                    let on = *family == current;
                    let row = widgets::option_row(ui, &mut controls, &name, family, &[], on);
                    if row.clicked() {
                        picked = Some(family.clone());
                    }
                }
            }
            ui.add_space(MARGIN);
        });
    });
    state.pad.controls = controls;
    if let Some(family) = picked {
        state.run_action(Action::SetFont(dialog.target, family));
    } else if !close {
        state.font_dialog = Some(dialog);
    }
}

/// The name of the control of the row of `family` in a group.
pub fn row_name(group: &str, family: &str) -> String {
    widgets::choice_row_name(&format!("{group} {}", FONT.to_lowercase()), family)
}

fn title(ui: &mut egui::Ui, text: &str) {
    let size = vec2(ui.available_width(), TITLE_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().text(
        pos2(rect.left() + MARGIN, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        theme::small(),
        theme::mute(),
    );
}
