//! The desktop layout: the title bar, the rail and the open section at
//! the left, the dock with its tabs at the right, the canvas between them
//! with the legend card and the month bar, and the status bar.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::panels::Panel;
use super::rail::RAIL_WIDTH;
use super::sections::CLOSE;
use super::top_row::{DOCK, VIEW};
use super::{CARD_PAD, IsothermApp, REDO, UNDO, start};
use crate::explore::{self, Layer};

/// The ids of the parts of the desktop layout.
pub const TITLE_BAR: &str = "title-bar";
pub const STATUS_BAR: &str = "status-bar";
pub const SECTION_COLUMN: &str = "section-column";
pub const DOCK_COLUMN: &str = "dock-column";
pub const DOCK_TABS: &str = "dock-tabs";
pub const LEGEND_CARD: &str = "legend-card";

/// The panels of the tabs of the dock. The legend is a card on the canvas.
pub const DOCK_TABS_PANELS: [Panel; 3] = [Panel::Layers, Panel::Point, Panel::Run];

/// The height of the title bar: the height of the run capsule.
pub const TITLE_HEIGHT: f32 = TOUCH + 2.0 * PAD;
/// The height of the status bar.
pub const STATUS_HEIGHT: f32 = 24.0;
/// The width of the column of the open section.
pub const SECTION_WIDTH: f32 = 288.0;
/// The width of the dock.
pub const DOCK_COLUMN_WIDTH: f32 = 300.0;
/// The width of the legend card.
const LEGEND_WIDTH: f32 = 268.0;
/// The space between the edge of the canvas and a card on it.
const CANVAS_GAP: f32 = 12.0;
/// The height of the header of the section column.
const SECTION_HEADER: f32 = 48.0;
/// The width of the view button: the globe and a chevron.
const VIEW_WIDTH: f32 = TOUCH + 16.0;

/// The name of the tab of a panel in the dock.
pub fn dock_tab(panel: Panel) -> String {
    format!("{} tab", panel.name())
}

impl IsothermApp {
    /// The desktop layout of an open world, or the start screen.
    pub(super) fn draw_desktop(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        safe: Rect,
        controls: &mut Controls,
    ) {
        if self.on_start() {
            self.desktop_start(ui, controls, screen, safe);
            return;
        }
        let ctx = ui.ctx().clone();
        let bar = Rect::from_min_max(screen.min, pos2(screen.right(), safe.top() + TITLE_HEIGHT));
        let status = Rect::from_min_max(
            pos2(screen.left(), safe.bottom() - STATUS_HEIGHT),
            screen.max,
        );
        let section = self.open_section.filter(|s| s.visible());
        let left_width = RAIL_WIDTH + section.map_or(0.0, |_| SECTION_WIDTH);
        let left = Rect::from_min_max(
            pos2(screen.left(), bar.bottom()),
            pos2(safe.left() + left_width, status.top()),
        );
        let right = self.dock_open.then(|| {
            Rect::from_min_max(
                pos2(safe.right() - DOCK_COLUMN_WIDTH, bar.bottom()),
                pos2(screen.right(), status.top()),
            )
        });
        let canvas = Rect::from_min_max(
            pos2(left.right(), bar.bottom()),
            pos2(right.map_or(screen.right(), |r| r.left()), status.top()),
        );
        self.canvas(ui, canvas);

        // The bars and the columns are opaque, with the color of a card.
        let painter = ui.painter().clone();
        let [r, g, b, _] = theme::card().to_srgba_unmultiplied();
        let fill = egui::Color32::from_rgb(r, g, b);
        let line = egui::Stroke::new(1.0, theme::divider());
        for rect in [Some(bar), Some(status), Some(left), right]
            .into_iter()
            .flatten()
        {
            painter.rect_filled(rect, 0.0, fill);
        }
        painter.hline(bar.x_range(), bar.bottom(), line);
        painter.hline(status.x_range(), status.top(), line);
        painter.vline(left.right(), left.y_range(), line);
        if let Some(right) = right {
            painter.vline(right.left(), right.y_range(), line);
        }
        self.cards.push((TITLE_BAR, bar));
        self.cards.push((STATUS_BAR, status));

        self.title_bar(ui, controls, bar, safe);
        self.rail(&ctx, controls, pos2(safe.left(), bar.bottom() + 4.0));
        if let Some(section) = section {
            let column = Rect::from_min_max(pos2(safe.left() + RAIL_WIDTH, bar.bottom()), left.max);
            self.section_column(ui, controls, column, section);
        }
        if let Some(right) = right {
            let column = Rect::from_min_max(right.min, pos2(safe.right(), right.bottom()));
            self.dock_column(ui, controls, column);
        }
        self.legend_card(&ctx, canvas);
        self.month_bar(
            &ctx,
            controls,
            canvas.center().x,
            canvas.bottom() - CANVAS_GAP,
        );
        self.status_bar(ui, status.intersect(safe));
    }

    /// The title bar: the Worlds button and the world name with the world
    /// menu at the left, the run capsule at the middle, and the view
    /// button, Undo, Redo, and the Dock button at the right.
    fn title_bar(&mut self, ui: &mut egui::Ui, controls: &mut Controls, bar: Rect, safe: Rect) {
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar).id_salt(TITLE_BAR));
        bar_ui.set_clip_rect(bar);
        let y = bar.center().y;
        self.desktop_world_buttons(&bar_ui, controls, safe.left() + 8.0, y);
        self.capsule_card(&bar_ui, controls, safe.center().x, bar.top());

        let cell = |right: f32, width: f32| {
            Rect::from_min_size(pos2(right - width, y - TOUCH / 2.0), vec2(width, TOUCH))
        };
        let dock = cell(safe.right() - 8.0, TOUCH);
        let redo = cell(dock.left() - 8.0, TOUCH);
        let undo = cell(redo.left(), TOUCH);
        let view = cell(undo.left() - 8.0, VIEW_WIDTH);
        let (can_undo, can_redo) = (self.doc.can_undo(), self.doc.can_redo());
        if widgets::icon_button_at(&bar_ui, controls, undo, UNDO, Icon::Undo, false, can_undo)
            .clicked()
        {
            self.undo();
        }
        if widgets::icon_button_at(&bar_ui, controls, redo, REDO, Icon::Redo, false, can_redo)
            .clicked()
        {
            self.redo();
        }
        let open = self.dock_open;
        if widgets::icon_button_at(&bar_ui, controls, dock, DOCK, Icon::Dock, open, true).clicked()
        {
            self.dock_open = !open;
        }
        self.cards.push(("view-button", view));
        let on = self.view_menu;
        let resp = widgets::hit(
            &bar_ui,
            controls,
            view,
            VIEW,
            Sense::click(),
            true,
            Some(on),
        );
        if on {
            let back = view.shrink(widgets::HIGHLIGHT_INSET);
            bar_ui
                .painter()
                .rect_filled(back, theme::capsule(back), theme::raise());
        }
        widgets::fill(&bar_ui, view, &resp, false);
        let globe = Rect::from_center_size(pos2(view.left() + 20.0, y), vec2(22.0, 22.0));
        icons::paint(bar_ui.painter(), globe, Icon::World, 22.0, theme::MUTE);
        let chevron = Rect::from_center_size(pos2(view.right() - 14.0, y), vec2(14.0, 14.0));
        icons::paint(bar_ui.painter(), chevron, Icon::Down, 14.0, theme::MUTE);
        if resp.clicked() {
            self.view_menu = !self.view_menu;
            self.view_anchor = Some(view);
        }
    }

    /// The column of the open section: a header with its icon, its name,
    /// and the Close button, and its body.
    fn section_column(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        column: Rect,
        section: crate::settings::Section,
    ) {
        self.cards.push((SECTION_COLUMN, column));
        let header = Rect::from_min_size(column.min, vec2(column.width(), SECTION_HEADER));
        let head_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(header)
                .id_salt(SECTION_COLUMN),
        );
        let icon = Rect::from_center_size(
            pos2(header.left() + 16.0 + 10.0, header.center().y),
            vec2(20.0, 20.0),
        );
        icons::paint(head_ui.painter(), icon, section.icon(), 20.0, theme::TEXT);
        head_ui.painter().text(
            pos2(icon.right() + 10.0, header.center().y),
            Align2::LEFT_CENTER,
            section.name(),
            start::medium(ui.ctx(), 15.0),
            theme::TEXT,
        );
        let close = Rect::from_min_size(
            pos2(
                header.right() - 4.0 - TOUCH,
                header.center().y - TOUCH / 2.0,
            ),
            vec2(TOUCH, TOUCH),
        );
        if widgets::icon_button_at(&head_ui, controls, close, CLOSE, Icon::Close, false, true)
            .clicked()
        {
            self.open_section = None;
        }
        let body = Rect::from_min_max(
            pos2(column.left(), header.bottom()),
            pos2(column.right(), column.bottom() - CARD_PAD),
        );
        self.column(
            ui,
            controls,
            section.card_id(),
            body,
            |app, ui, controls| {
                app.section_body(ui, controls, section);
            },
        );
    }

    /// The dock: the tabs of the panels Layers, Point, and Run, and the
    /// body of the chosen panel.
    fn dock_column(&mut self, ui: &mut egui::Ui, controls: &mut Controls, column: Rect) {
        self.cards.push((DOCK_COLUMN, column));
        let tabs = Rect::from_min_size(
            column.min + vec2(8.0, 8.0),
            vec2(column.width() - 16.0, TOUCH + 2.0 * PAD),
        );
        self.cards.push((DOCK_TABS, tabs));
        let tabs_ui = ui.new_child(egui::UiBuilder::new().max_rect(tabs).id_salt(DOCK_TABS));
        tabs_ui
            .painter()
            .rect_filled(tabs, theme::capsule(tabs), theme::glass_tone());
        let width = (tabs.width() - 2.0 * PAD) / DOCK_TABS_PANELS.len() as f32;
        for (index, panel) in DOCK_TABS_PANELS.into_iter().enumerate() {
            let min = pos2(tabs.left() + PAD + index as f32 * width, tabs.top() + PAD);
            let rect = Rect::from_min_size(min, vec2(width, TOUCH));
            let on = panel == self.dock_tab;
            let name = dock_tab(panel);
            let resp = widgets::hit(
                &tabs_ui,
                controls,
                rect,
                &name,
                Sense::click(),
                true,
                Some(on),
            );
            if on {
                let thumb = rect.shrink(widgets::HIGHLIGHT_INSET);
                tabs_ui
                    .painter()
                    .rect_filled(thumb, theme::capsule(thumb), theme::raise());
            }
            widgets::fill(&tabs_ui, rect, &resp, false);
            let color = if on { theme::TEXT } else { theme::MUTE };
            tabs_ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                panel.name(),
                theme::body(),
                color,
            );
            if resp.clicked() {
                self.dock_tab = panel;
            }
        }
        let body = Rect::from_min_max(
            pos2(column.left() + 8.0, tabs.bottom() + CARD_PAD),
            pos2(column.right() - 8.0, column.bottom() - CARD_PAD),
        );
        let panel = self.dock_tab;
        self.column(ui, controls, "dock", body, |app, ui, controls| {
            app.panel_body(ui, controls, panel);
        });
    }

    /// A column of rows of the desktop in `body`.
    fn column(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        id: &'static str,
        body: Rect,
        rows: impl FnOnce(&mut IsothermApp, &mut egui::Ui, &mut Controls),
    ) {
        self.cards.push((id, body));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let builder = egui::UiBuilder::new()
            .max_rect(body)
            .layout(layout)
            .id_salt(id);
        let mut child = ui.new_child(builder);
        child.set_clip_rect(body);
        self.scroll_body(&mut child, id, controls, rows);
    }

    /// The legend card at the top right of the canvas.
    fn legend_card(&mut self, ctx: &egui::Context, canvas: Rect) {
        let default = 36.0 + explore::LEGEND_HEIGHT;
        let height = self.measured(ctx, LEGEND_CARD, default);
        let rect = Rect::from_min_size(
            pos2(
                canvas.right() - CANVAS_GAP - LEGEND_WIDTH,
                canvas.top() + CANVAS_GAP,
            ),
            vec2(LEGEND_WIDTH, height),
        );
        self.cards.push((LEGEND_CARD, rect));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same(16);
        let mut controls = Controls::new();
        widgets::card(
            ctx,
            backdrop,
            LEGEND_CARD,
            rect,
            egui::Order::Middle,
            radius,
            |ui| {
                let body = rect.shrink2(vec2(4.0, CARD_PAD));
                let layout = egui::Layout::top_down(egui::Align::Min);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(layout)
                        .id_salt(LEGEND_CARD),
                );
                child.set_clip_rect(body);
                self.scroll_body(&mut child, LEGEND_CARD, &mut controls, |app, ui, _| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    app.legend_body(ui);
                });
            },
        );
    }

    /// The value of the shown layer under the pointer, and its place with
    /// its height. `None` while the pointer is not on the world.
    pub fn hover_text(&self) -> Option<(String, String)> {
        let place = self.explore.hover?;
        let height = super::meters_text(explore::height_at(&self.doc.world.terrain, place));
        let layer = self.shown_layer();
        if layer == Layer::Terrain {
            return Some((height, explore::place_text(place)));
        }
        let value = explore::value_at(self.field()?, self.explore.period, place)?;
        let place = format!("{} · {height}", explore::place_text(place));
        Some((layer.value_text(value), place))
    }

    /// The status bar: the value under the pointer and its place.
    fn status_bar(&mut self, ui: &mut egui::Ui, status: Rect) {
        let Some((value, place)) = self.hover_text() else {
            return;
        };
        let inner = status.shrink2(vec2(14.0, 0.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(layout)
                .id_salt(STATUS_BAR),
        );
        child.set_clip_rect(status);
        child.spacing_mut().item_spacing.x = 18.0;
        let text = |text: String, color| {
            egui::RichText::new(text)
                .font(theme::font(12.0))
                .color(color)
        };
        child.add(egui::Label::new(text(value, theme::TEXT)).selectable(false));
        child.add(egui::Label::new(text(place, start::secondary())).selectable(false));
    }
}
