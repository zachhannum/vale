//! The view popover of the view button: Globe or Flat, the projection, and
//! the switches of the overlays.

use eframe::egui::{self, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};

use super::{IsothermApp, PROJECTION, segments_fill};
use crate::globe::WorldView;

pub const CONTOURS: &str = "Contours";
pub const COASTLINE: &str = "Coastline";
pub const GRATICULE: &str = "Graticule";
pub const DETAIL: &str = "Terrain detail";

/// The width of the view popover.
const WIDTH: f32 = 320.0;

impl IsothermApp {
    /// The view popover below the view button, while it is open. A tap
    /// outside it closes it.
    pub(super) fn view_popover(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        safe: Rect,
    ) {
        let Some(button) = self.view_anchor.filter(|_| self.view_menu) else {
            self.view_menu = false;
            return;
        };
        let inset = widgets::menu_inset();
        let rows = 5.0 + f32::from(self.globe.world_view == WorldView::Flat);
        let height = 2.0 * inset.y + TOUCH + 2.0 * PAD + 8.0 + (rows - 1.0) * PANEL_ROW;
        let width = WIDTH.min(safe.width() - 16.0);
        let left = (button.right() - width).clamp(safe.left() + 8.0, safe.right() - 8.0 - width);
        let rect = Rect::from_min_size(pos2(left, button.bottom() + 12.0), vec2(width, height));
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // The list of the projections is drawn after this card.
        let list = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("projections")));
        let in_list =
            self.projections && list.is_some_and(|r| pressed.is_some_and(|p| r.contains(p)));
        if pressed.is_some_and(|p| !rect.contains(p) && !button.contains(p) && !in_list) {
            self.view_menu = false;
            self.projections = false;
            return;
        }
        self.cards.push(("view-menu", rect));
        let origin = button.center().clamp(rect.min, rect.max);
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, "view-menu", rect, origin, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            self.view_rows(ui, controls);
        });
    }

    /// Globe or Flat, the projection of the flat view, and the switches of
    /// the contours, the coastline, and the graticule.
    pub(super) fn view_rows(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let views = [WorldView::Globe, WorldView::Flat];
        let items: Vec<(&str, bool)> = views.iter().map(|v| (v.name(), true)).collect();
        let (row, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), TOUCH + 2.0 * PAD),
            Sense::hover(),
        );
        let track = row.shrink2(vec2(8.0, 0.0));
        ui.painter()
            .rect_filled(track, theme::capsule(track), theme::track());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(track));
        let active = views.iter().position(|&v| v == self.globe.world_view);
        if let Some(i) = segments_fill(&mut child, controls, &items, active.unwrap_or(0)) {
            self.globe.world_view = views[i];
        }
        ui.add_space(8.0);
        if self.globe.world_view == WorldView::Flat {
            let kind = self.globe.flat.spec().kind;
            let open = self.projections;
            let resp = widgets::text_row(ui, controls, PROJECTION, 0.0, open, true);
            let rect = resp.rect;
            let chevron = Rect::from_center_size(
                pos2(rect.right() - 17.0, rect.center().y),
                vec2(18.0, 18.0),
            );
            icons::paint(ui.painter(), chevron, Icon::Down, 18.0, theme::MUTE);
            let galley = ui.painter().layout(
                kind.name().to_owned(),
                theme::body(),
                theme::MUTE,
                f32::INFINITY,
            );
            let room = chevron.left()
                - 6.0
                - rect.left()
                - widgets::text_width(ui, PROJECTION, theme::body())
                - 20.0;
            if galley.size().x <= room {
                let at = pos2(
                    chevron.left() - 6.0 - galley.size().x,
                    rect.center().y - galley.size().y / 2.0,
                );
                ui.painter().galley(at, galley, theme::MUTE);
            }
            if resp.clicked() {
                self.projections = !open;
            }
            let key = egui::Id::new("projection-row");
            ui.data_mut(|d| d.insert_temp(key, rect));
        }
        widgets::switch_row(ui, controls, DETAIL, DETAIL, &mut self.explore.detail);
        widgets::switch_row(ui, controls, CONTOURS, CONTOURS, &mut self.explore.contours);
        widgets::switch_row(
            ui,
            controls,
            COASTLINE,
            COASTLINE,
            &mut self.globe.coastline,
        );
        widgets::switch_row(
            ui,
            controls,
            GRATICULE,
            GRATICULE,
            &mut self.globe.graticule,
        );
    }
}
