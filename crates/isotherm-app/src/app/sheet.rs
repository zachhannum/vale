//! The compact layout below 600 points: the top row, the slim legend card,
//! the month bar, and the bottom sheet with the tabs Planet, Layers,
//! Point, and Run.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use isotherm_world::presets::{ClimatePreset, StarPreset, highlight};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH, WidthClass};
use vale_shell::pad::motion;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::new_world::land_text;
use super::panels::Panel;
use super::sections::LOCKED;
use super::{BACK, CARD_PAD, IsothermApp, Layout, MARGIN, PLANET, VIEW, WORLD_MENU, actions_width};
use crate::settings::{Section, Setting};

/// The id of the card of the bottom sheet.
pub const SHEET: &str = "sheet";
/// The id of the slim legend card below the top row.
pub const COMPACT_LEGEND: &str = "compact-legend";
/// The height of a row of a section in the Planet tab.
pub const PLANET_ROW: f32 = 48.0;

/// The corners of the top of the bottom sheet.
const SHEET_RADIUS: u8 = 40;
/// The space of the grabber at the top of the bottom sheet.
const GRABBER: f32 = 16.0;
/// The header of the bottom sheet: the grabber and the tabs. A tap on the
/// grabber or a drag on the header collapses or expands the sheet.
const SHEET_HEADER: f32 = GRABBER + TOUCH + 8.0;
/// The drag in points that moves the sheet to the other detent.
const SHEET_SNAP: f32 = 40.0;
/// The part of the height of the safe area that the open sheet takes.
const SHEET_SHARE: f32 = 0.56;
/// The space between the sheet and the month bar, and between the cards.
const GAP: f32 = 8.0;
/// The size of the icon of a row of the Planet tab.
const ROW_ICON: f32 = 20.0;

/// A tab of the bottom sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetTab {
    Planet,
    Layers,
    Point,
    Run,
}

impl SheetTab {
    pub const ALL: [SheetTab; 4] = [
        SheetTab::Planet,
        SheetTab::Layers,
        SheetTab::Point,
        SheetTab::Run,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SheetTab::Planet => PLANET,
            SheetTab::Layers => Panel::Layers.name(),
            SheetTab::Point => Panel::Point.name(),
            SheetTab::Run => Panel::Run.name(),
        }
    }

    /// The panel that the tab shows. The Planet tab shows the sections.
    pub fn panel(self) -> Option<Panel> {
        match self {
            SheetTab::Planet => None,
            SheetTab::Layers => Some(Panel::Layers),
            SheetTab::Point => Some(Panel::Point),
            SheetTab::Run => Some(Panel::Run),
        }
    }

    /// The tab of a panel. The legend is a card, not a tab.
    pub fn of(panel: Panel) -> Option<SheetTab> {
        SheetTab::ALL.into_iter().find(|t| t.panel() == Some(panel))
    }

    /// The id of the scroll area of the tab.
    fn scroll_id(self) -> &'static str {
        match self {
            SheetTab::Planet => "sheet-planet",
            SheetTab::Layers => "sheet-layers",
            SheetTab::Point => "sheet-point",
            SheetTab::Run => "sheet-run",
        }
    }
}

impl IsothermApp {
    /// The window is in the compact layout: the pad layout below 600
    /// points.
    pub(super) fn is_compact(&self, ctx: &egui::Context) -> bool {
        self.layout == Layout::Pad
            && WidthClass::of(ctx.viewport_rect().width()) == WidthClass::Compact
    }

    /// The compact layout of an open world. The globe fills the screen
    /// above the sheet.
    pub(super) fn draw_compact(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        safe: Rect,
        controls: &mut Controls,
    ) {
        let ctx = ui.ctx().clone();
        let (sheet, open) = self.sheet_rect(&ctx, safe);
        ui.painter().rect_filled(screen, 0.0, theme::CANVAS);
        let globe = Rect::from_min_max(screen.min, pos2(screen.right(), sheet.top()));
        self.canvas(ui, globe);

        let top = super::row_top(screen, safe);
        let row = TOUCH + 2.0 * PAD;
        let width = 2.0 * PAD + 2.0 * TOUCH;
        let left = Rect::from_min_size(pos2(safe.left() + MARGIN, top), vec2(width, row));
        self.compact_world_card(&ctx, controls, left);
        let width = actions_width(true);
        let actions =
            Rect::from_min_size(pos2(safe.right() - MARGIN - width, top), vec2(width, row));
        self.actions_card(&ctx, controls, actions, true);
        // The capsule is at the middle of the window, and below the top
        // row in the rare case that the row has no room for it.
        let middle = screen.center().x;
        let half = self.capsule_width(ui) / 2.0;
        let fits = middle - half >= left.right() + 4.0 && middle + half <= actions.left() - 4.0;
        let capsule_top = if fits { top } else { top + row + GAP };
        let capsule = self.capsule_card(ui, controls, middle, capsule_top);

        let legend_top = capsule.bottom().max(left.bottom()) + GAP;
        self.compact_legend(&ctx, controls, safe, legend_top);
        let bar = Rect::from_min_max(
            pos2(safe.left() + MARGIN, sheet.top() - GAP - row),
            pos2(safe.right() - MARGIN, sheet.top() - GAP),
        );
        self.compact_month_bar(&ctx, controls, bar);
        self.sheet(&ctx, controls, sheet, open);
    }

    /// The card at the left of the top row: the Worlds button and the view
    /// button.
    fn compact_world_card(&mut self, ctx: &egui::Context, controls: &mut Controls, rect: Rect) {
        self.cards.push(("world-menu-card", rect));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same(255);
        let mut view_pressed = None;
        let view_open = self.view_menu;
        widgets::card(
            ctx,
            backdrop,
            "world-menu-card",
            rect,
            egui::Order::Middle,
            radius,
            |ui| {
                let folder = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(TOUCH, TOUCH));
                self.worlds_button(ui, controls, folder);
                let view = folder.translate(vec2(TOUCH, 0.0));
                self.cards.push(("view-button", view));
                let resp =
                    widgets::icon_button_at(ui, controls, view, VIEW, Icon::World, view_open, true);
                if resp.clicked() {
                    view_pressed = Some(view);
                }
            },
        );
        if let Some(view) = view_pressed {
            self.view_menu = !self.view_menu;
            self.view_anchor = Some(view);
        }
    }

    /// The slim legend card across the window from `top` down.
    fn compact_legend(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        safe: Rect,
        top: f32,
    ) {
        let height = self.measured(ctx, COMPACT_LEGEND, 60.0);
        let rect = Rect::from_min_max(
            pos2(safe.left() + MARGIN, top),
            pos2(safe.right() - MARGIN, top + height),
        );
        self.cards.push((COMPACT_LEGEND, rect));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same(theme::CARD_RADIUS as u8);
        widgets::card(
            ctx,
            backdrop,
            COMPACT_LEGEND,
            rect,
            egui::Order::Middle,
            radius,
            |ui| {
                let body = rect.shrink2(vec2(0.0, CARD_PAD));
                let layout = egui::Layout::top_down(egui::Align::Min);
                let builder = egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(layout)
                    .id_salt(COMPACT_LEGEND);
                let mut child = ui.new_child(builder);
                self.scroll_body(&mut child, COMPACT_LEGEND, controls, |app, ui, _| {
                    app.legend_body(ui);
                });
            },
        );
    }

    /// The rect of the bottom sheet, and the part of the way from the
    /// collapsed sheet to the open sheet, from 0 to 1. The open sheet takes
    /// about half of the safe area, and the collapsed sheet shows only its
    /// header.
    fn sheet_rect(&self, ctx: &egui::Context, safe: Rect) -> (Rect, f32) {
        let low = SHEET_HEADER;
        let full = (safe.height() * SHEET_SHARE).max(low + PLANET_ROW);
        let open = motion::value(
            ctx,
            egui::Id::new("sheet-open"),
            if self.sheet_collapsed { 0.0 } else { 1.0 },
            motion::SNAPPY,
        );
        let height = (low + (full - low) * open - self.sheet_drag.unwrap_or(0.0)).clamp(low, full);
        let rect = Rect::from_min_max(
            pos2(safe.left() + GAP, safe.bottom() - GAP - height),
            pos2(safe.right() - GAP, safe.bottom() - GAP),
        );
        (rect, (height - low) / (full - low))
    }

    /// The bottom sheet in `rect`: the header with the grabber and the
    /// tabs, and the body of the tab.
    fn sheet(&mut self, ctx: &egui::Context, controls: &mut Controls, rect: Rect, open: f32) {
        self.cards.push((SHEET, rect));
        let radius = CornerRadius {
            nw: SHEET_RADIUS,
            ne: SHEET_RADIUS,
            sw: theme::CARD_RADIUS as u8,
            se: theme::CARD_RADIUS as u8,
        };
        let backdrop = self.globe.backdrop();
        widgets::card(
            ctx,
            backdrop,
            SHEET,
            rect,
            egui::Order::Middle,
            radius,
            |ui| {
                let header = Rect::from_min_size(rect.min, vec2(rect.width(), SHEET_HEADER));
                self.sheet_header(ui, controls, header, open);
                let tabs = Rect::from_min_max(
                    pos2(header.left() + 12.0, header.top() + GRABBER),
                    pos2(header.right() - 12.0, header.top() + GRABBER + TOUCH),
                );
                self.sheet_tabs(ui, controls, tabs);
                let body = Rect::from_min_max(
                    pos2(rect.left() + 8.0, header.bottom()),
                    pos2(rect.right() - 8.0, rect.bottom() - CARD_PAD),
                );
                if body.height() < 1.0 {
                    return;
                }
                let tab = self.sheet_tab;
                let layout = egui::Layout::top_down(egui::Align::Min);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(layout)
                        .id_salt("sheet-body"),
                );
                child.set_clip_rect(body);
                let id = match (tab, self.sheet_page) {
                    (SheetTab::Planet, Some(section)) => section.card_id(),
                    _ => tab.scroll_id(),
                };
                self.scroll_body(&mut child, id, controls, |app, ui, controls| {
                    match tab.panel() {
                        Some(panel) => app.panel_body(ui, controls, panel),
                        None => app.planet_tab(ui, controls),
                    }
                });
            },
        );
    }

    /// The header of the bottom sheet in `rect`. A tap on the grabber
    /// collapses or expands the sheet, and a drag on the header moves it
    /// with the finger. The tabs are on top of the header and take the
    /// taps on them. `open` is the part of the way from the collapsed
    /// sheet to the open sheet, from 0 to 1.
    fn sheet_header(&mut self, ui: &mut egui::Ui, controls: &mut Controls, rect: Rect, open: f32) {
        let handle = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + GRABBER / 2.0),
            vec2(36.0, 5.0),
        );
        ui.painter().rect_filled(handle, 2.5, theme::divider());
        let label = if self.sheet_collapsed {
            "Expand sheet"
        } else {
            "Collapse sheet"
        };
        let resp = ui
            .interact(rect, ui.id().with("sheet-header"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        controls.push(widgets::Control {
            name: label.to_owned(),
            rect,
        });
        if resp.clicked() {
            self.sheet_collapsed = !self.sheet_collapsed;
        }
        if resp.dragged() {
            *self.sheet_drag.get_or_insert(0.0) += resp.drag_delta().y;
        }
        if resp.drag_stopped() {
            let drag = self.sheet_drag.take().unwrap_or(0.0);
            if drag > SHEET_SNAP {
                self.sheet_collapsed = true;
            } else if drag < -SHEET_SNAP {
                self.sheet_collapsed = false;
            }
            // The sheet moves on from where the finger left it.
            motion::set(ui.ctx(), egui::Id::new("sheet-open"), open);
        }
    }

    /// The tabs of the sheet on a track in `rect`. A tap on a tab shows it
    /// and expands the sheet.
    fn sheet_tabs(&mut self, ui: &mut egui::Ui, controls: &mut Controls, rect: Rect) {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::track());
        let width = rect.width() / SheetTab::ALL.len() as f32;
        let cell = |i: usize| {
            Rect::from_min_size(
                pos2(rect.left() + i as f32 * width, rect.top()),
                vec2(width, TOUCH),
            )
        };
        let active = SheetTab::ALL.iter().position(|&t| t == self.sheet_tab);
        if let Some(active) = active {
            let id = ui.id().with("sheet-tabs");
            let thumb = widgets::slide_thumb(ui, id, rect.x_range(), cell(active))
                .shrink(widgets::HIGHLIGHT_INSET);
            ui.painter()
                .rect_filled(thumb, theme::capsule(thumb), theme::raise());
        }
        for (i, tab) in SheetTab::ALL.into_iter().enumerate() {
            let at = cell(i);
            let on = tab == self.sheet_tab;
            let resp = widgets::hit(ui, controls, at, tab.name(), Sense::click(), true, Some(on));
            widgets::fill(ui, at, &resp, false);
            let color = if on { theme::TEXT } else { theme::MUTE };
            ui.painter().text(
                at.center(),
                Align2::CENTER_CENTER,
                tab.name(),
                theme::body(),
                color,
            );
            if resp.clicked() {
                self.sheet_tab = tab;
                self.sheet_collapsed = false;
            }
        }
    }

    /// The Planet tab: the page of a section, or the world menu and a row
    /// for each section.
    fn planet_tab(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        if let Some(section) = self.sheet_page {
            if self.page_header(ui, controls, section) {
                self.sheet_page = None;
                return;
            }
            self.section_body(ui, controls, section);
            return;
        }
        self.world_row(ui, controls);
        for section in Section::ALL.into_iter().filter(|s| s.visible()) {
            let summary = self.section_summary(ui, section);
            if section_row(ui, controls, section, &summary).clicked() {
                self.sheet_page = Some(section);
            }
        }
    }

    /// The row of the world name with the world menu button.
    fn world_row(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::hover());
        let button = Rect::from_min_size(pos2(row.right() - TOUCH, row.top()), vec2(TOUCH, TOUCH));
        let name = super::start::one_line(
            ui,
            &self.doc.world.name,
            theme::title(),
            theme::TEXT,
            button.left() - row.left() - 18.0,
        );
        let at = pos2(row.left() + 10.0, row.center().y - name.size().y / 2.0);
        ui.painter().galley(at, name, theme::TEXT);
        let enabled = self.doc.file.is_some();
        let open = self.world_menu.open.is_some();
        let resp =
            widgets::icon_button_at(ui, controls, button, WORLD_MENU, Icon::More, open, enabled);
        if resp.clicked() {
            self.world_menu.open = Some(button);
        }
    }

    /// The header of the page of a section: the Back button and the name
    /// of the section. Returns true when the Back button is tapped.
    fn page_header(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        section: Section,
    ) -> bool {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::hover());
        let text_width = widgets::text_width(ui, PLANET, theme::body());
        let back = Rect::from_min_size(row.min, vec2((text_width + 34.0).max(TOUCH), TOUCH));
        let resp = widgets::hit(ui, controls, back, BACK, Sense::click(), true, None);
        widgets::fill(ui, back, &resp, false);
        let icon =
            Rect::from_center_size(pos2(back.left() + 14.0, row.center().y), vec2(18.0, 18.0));
        icons::paint(ui.painter(), icon, Icon::Back, 18.0, theme::ACCENT);
        ui.painter().text(
            pos2(icon.right() + 2.0, row.center().y),
            Align2::LEFT_CENTER,
            PLANET,
            theme::body(),
            theme::ACCENT,
        );
        ui.painter().text(
            row.center(),
            Align2::CENTER_CENTER,
            section.name(),
            theme::body(),
            theme::TEXT,
        );
        resp.clicked()
    }

    /// The value of a section on its row of the Planet tab, for example
    /// "1.00 AU".
    fn section_summary(&self, ui: &egui::Ui, section: Section) -> String {
        let planet = &self.doc.world.planet;
        let value = |setting: Setting| setting.text(setting.get(planet));
        match section {
            Section::Terrain => land_text(self.terrain_areas(ui).1),
            Section::Star => match StarPreset::of(planet) {
                Some(star) => star.name().to_owned(),
                None => value(Setting::Temperature),
            },
            Section::Orbit => value(Setting::Distance),
            Section::Rotation if planet.is_locked() => LOCKED.to_owned(),
            Section::Rotation => value(Setting::Tilt),
            Section::Air => value(Setting::Co2),
            Section::Moons => planet.moons.len().to_string(),
            Section::Presets => highlight(&ClimatePreset::ALL, planet, self.preset_pick)
                .map_or_else(String::new, |p| p.name().to_owned()),
        }
    }
}

/// A row of a section in the Planet tab: the icon, the name, the value,
/// and a chevron.
fn section_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    section: Section,
    summary: &str,
) -> egui::Response {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLANET_ROW), Sense::hover());
    let resp = widgets::hit(
        ui,
        controls,
        row,
        section.name(),
        Sense::click(),
        true,
        None,
    );
    if resp.is_pointer_button_down_on() {
        let back = row.shrink2(vec2(0.0, widgets::HIGHLIGHT_INSET));
        ui.painter()
            .rect_filled(back, theme::row_radius(back), theme::raise());
    }
    let y = row.center().y;
    let icon = Rect::from_center_size(pos2(row.left() + 22.0, y), vec2(ROW_ICON, ROW_ICON));
    icons::paint(ui.painter(), icon, section.icon(), ROW_ICON, theme::MUTE);
    let painter = ui.painter();
    painter.text(
        pos2(icon.right() + 14.0, y),
        Align2::LEFT_CENTER,
        section.name(),
        theme::body(),
        theme::TEXT,
    );
    let chevron = pos2(row.right() - 14.0, y);
    painter.text(
        chevron,
        Align2::CENTER_CENTER,
        "›",
        theme::title(),
        theme::MUTE,
    );
    painter.text(
        pos2(chevron.x - 16.0, y),
        Align2::RIGHT_CENTER,
        summary,
        theme::hint(),
        theme::MUTE,
    );
    resp
}
