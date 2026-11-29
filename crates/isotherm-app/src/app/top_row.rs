//! The actions card at the right of the top row: the view button, Undo,
//! Redo, the Panels button, and the Dock button.

use eframe::egui::{self, CornerRadius, Rect, pos2, vec2};
use vale_shell::pad::icons::Icon;
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::{IsothermApp, REDO, UNDO};

pub const VIEW: &str = "View";
pub const PANELS: &str = "Panels";
pub const DOCK: &str = "Dock";

/// The width of a divider between groups of buttons.
const DIVIDER: f32 = 9.0;

/// A cell of the actions card.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Button(&'static str, Icon),
    Divider,
}

fn cells(compact: bool) -> Vec<Cell> {
    use Cell::*;
    if compact {
        vec![Button(UNDO, Icon::Undo), Button(PANELS, Icon::Panels)]
    } else {
        vec![
            Button(VIEW, Icon::World),
            Divider,
            Button(UNDO, Icon::Undo),
            Button(REDO, Icon::Redo),
            Divider,
            Button(PANELS, Icon::Panels),
            Button(DOCK, Icon::Dock),
        ]
    }
}

fn cell_width(cell: Cell) -> f32 {
    match cell {
        Cell::Button(..) => TOUCH,
        Cell::Divider => DIVIDER,
    }
}

/// The width of the actions card.
pub fn actions_width(compact: bool) -> f32 {
    cells(compact).into_iter().map(cell_width).sum::<f32>() + 2.0 * PAD
}

impl IsothermApp {
    /// The actions card in `rect`. On a compact screen it holds Undo and
    /// the Panels button, and the Panels button collapses and expands the
    /// bottom sheet.
    pub(super) fn actions_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        rect: Rect,
        compact: bool,
    ) {
        self.cards.push(("actions", rect));
        let backdrop = self.globe.backdrop();
        let mut pressed = None;
        let can_undo = self.doc.can_undo();
        let can_redo = self.doc.can_redo();
        let (view, panels, dock) = (self.view_menu, self.panels_menu, self.dock_open);
        widgets::card(
            ctx,
            backdrop,
            "actions",
            rect,
            egui::Order::Middle,
            CornerRadius::same(255),
            |ui| {
                let mut x = rect.left() + PAD;
                for cell in cells(compact) {
                    let w = cell_width(cell);
                    let at = Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(w, TOUCH));
                    x += w;
                    let Cell::Button(name, icon) = cell else {
                        let line = Rect::from_center_size(at.center(), vec2(1.0, 24.0));
                        ui.painter().rect_filled(line, 0.0, theme::divider());
                        continue;
                    };
                    let (active, enabled) = match name {
                        VIEW => (view, true),
                        UNDO => (false, can_undo),
                        REDO => (false, can_redo),
                        PANELS => (panels && !compact, true),
                        _ => (dock, true),
                    };
                    if name == VIEW {
                        self.cards.push(("view-button", at));
                    }
                    if name == DOCK && active {
                        // The Dock button has the accent color while the
                        // dock shows.
                        let back = at.shrink(widgets::HIGHLIGHT_INSET);
                        let fill = theme::ACCENT.gamma_multiply(0.24);
                        ui.painter().rect_filled(back, theme::capsule(back), fill);
                    }
                    let on = active && name != DOCK;
                    let resp = widgets::icon_button_at(ui, controls, at, name, icon, on, enabled);
                    if resp.clicked() {
                        pressed = Some((name, at));
                    }
                }
            },
        );
        match pressed {
            Some((VIEW, at)) => {
                self.view_menu = !self.view_menu;
                self.view_anchor = Some(at);
            }
            Some((UNDO, _)) => self.undo(),
            Some((REDO, _)) => self.redo(),
            Some((PANELS, _)) if compact => self.sheet_collapsed = !self.sheet_collapsed,
            Some((PANELS, _)) => self.panels_menu = !self.panels_menu,
            Some((DOCK, _)) => self.dock_open = !self.dock_open,
            _ => {}
        }
    }
}
