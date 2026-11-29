//! The compact layout below 600 points, the compact layout of Vale: the top
//! row, the section cells, the month bar, and the panels in the sheet of
//! `vale_shell::compact`. Below 450 points, the cells are a floating row
//! card at the bottom, and the sheet grows up from it. From 450 points, the
//! cells are a rail at the right, and the sheet is beside it.

use eframe::egui::{self, CornerRadius, Rect, pos2, vec2};
use vale_shell::compact::{
    self, BAR_PAD, BAR_TOP_PAD, Bands, CELL_INSET, COLUMN, COLUMN_INSET, Form, Frame, GAP, ROW_GAP,
    SheetInput, SheetLayout, SheetPlaces,
};
use vale_shell::dock::{self, menu};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, ROW, TOUCH, WidthClass};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::sections::CARD_WIDTH;
use super::{IsothermApp, Layout, MONTH_BAR_HEIGHT, VIEW, WORLD_MENU, actions_width};
use crate::settings::Section;

/// The id of the card of the sheet.
pub const SHEET: &str = "sheet";
/// The id of the floating row card of the section cells.
pub const SECTION_ROW: &str = "section-row";
/// The id of the rail of the section cells.
const RAIL: &str = "rail";
/// The height of the divider before Presets in the rail, with its space.
const COLUMN_DIVIDER: f32 = 13.0;
/// The space from a popover to the edges of its room.
const POPOVER_MARGIN: f32 = 8.0;

/// The places of the compact layout in a frame.
#[derive(Clone, Copy)]
struct Places {
    frame: Frame,
    /// The row of the cells, or the rail.
    cells: Rect,
    sheet: SheetPlaces,
}

impl Places {
    /// The places with the sheet `input`, below `full_top` at its full
    /// height.
    fn new(frame: Frame, full_top: f32, input: SheetInput) -> Places {
        match frame.form {
            Form::Row => {
                // The cells end on the line of the bottom band. The card is
                // `BAR_TOP_PAD` above their highlights.
                let bottom = frame.cells_end + PAD;
                let cells =
                    Rect::from_min_max(pos2(frame.left, bottom - ROW), pos2(frame.right, bottom));
                let bar_top = cells.top() + PAD + CELL_INSET - BAR_TOP_PAD;
                let sheet = frame.row_sheet(bar_top, full_top, input);
                Places {
                    frame,
                    cells,
                    sheet,
                }
            }
            _ => {
                let cells = frame.rail_rect(rail_height());
                let sheet = frame.rail_sheet(cells, full_top, input);
                Places {
                    frame,
                    cells,
                    sheet,
                }
            }
        }
    }

    fn layout(&self) -> SheetLayout {
        let frame = &self.frame;
        SheetLayout {
            screen: frame.screen,
            bands: frame.bands,
            form: frame.form,
            sheet: self.sheet.sheet,
            footer: self.sheet.footer,
            bar: self.sheet.bar,
            radius: frame.sheet_radius(),
            detents: self.sheet.detents,
        }
    }
}

/// The sections with a cell.
fn cell_sections() -> impl Iterator<Item = Section> {
    Section::ALL.into_iter().filter(|s| s.visible())
}

/// The height of the contents of the rail: the cells, and the divider
/// before Presets.
fn rail_height() -> f32 {
    2.0 * COLUMN_INSET + cell_sections().count() as f32 * TOUCH + COLUMN_DIVIDER
}

/// A cell of a section: its icon alone, with a highlight while its card is
/// open.
fn icon_cell(
    ui: &egui::Ui,
    controls: &mut Controls,
    cell: Rect,
    section: Section,
    on: bool,
) -> bool {
    let name = section.name();
    let resp = widgets::hit(
        ui,
        controls,
        cell,
        name,
        egui::Sense::click(),
        true,
        Some(on),
    );
    if on || resp.is_pointer_button_down_on() {
        let back = cell.shrink(CELL_INSET);
        ui.painter()
            .rect_filled(back, theme::capsule(back), theme::raise());
    }
    let color = if on { theme::TEXT } else { theme::MUTE };
    icons::paint(ui.painter(), cell, section.icon(), widgets::ICON, color);
    resp.clicked()
}

impl IsothermApp {
    /// The window is in the compact layout: the pad layout below 600
    /// points.
    pub(super) fn is_compact(&self, ctx: &egui::Context) -> bool {
        self.layout == Layout::Pad
            && WidthClass::of(ctx.viewport_rect().width()) == WidthClass::Compact
    }

    /// The compact layout of an open world. The globe fills the screen, and
    /// the cards float over it.
    pub(super) fn draw_compact(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        safe: Rect,
        controls: &mut Controls,
    ) {
        let ctx = ui.ctx().clone();
        self.canvas(ui, screen);
        let bands = Bands::new(screen, safe).free_camera_side(screen, self.camera);
        let frame = Frame::new(screen, bands, self.camera, Form::of(screen.width()));
        let capsule = self.compact_top_row(ui, controls, &frame);
        let full_top = frame.below_top_row().max(capsule.bottom() + GAP);
        let glass = self.globe.backdrop().is_some();
        let keyboard = ctx.egui_wants_keyboard_input();
        let input = |open: bool, offset: f32| SheetInput {
            open,
            offset,
            glass,
            keyboard,
        };
        let backdrop = self.globe.backdrop();

        // A sheet at its full height or at its title row stays there.
        self.sheet.pin(self.shown_sheet);
        let open = self.dock.sheet_panel().is_some();
        let places = Places::new(frame, full_top, input(open, self.sheet.offset));
        self.sheet.clamp(places.sheet.detents);
        let places = Places::new(frame, full_top, input(open, self.sheet.offset));
        let layout = places.layout();
        let closing = compact::sheet::closing_offset(&ctx, !open, places.sheet.detents.closed)
            .and_then(|offset| {
                Places::new(frame, full_top, input(true, offset))
                    .sheet
                    .sheet
            });
        let cells = places.cells;
        match frame.form {
            Form::Row => {
                compact::sheet::bar(&ctx, backdrop, &layout, closing, |ui| {
                    self.row_cells(ui, controls, cells);
                });
                if let Some(bar) = layout.bar.filter(|_| layout.sheet.is_none()) {
                    self.cards.push((SECTION_ROW, closing.unwrap_or(bar)));
                }
            }
            _ => {
                compact::sheet::rail_closing(&ctx, backdrop, &layout, closing);
                self.rail_card(&ctx, controls, cells);
            }
        }

        // A button above can open or close a panel. The sheet uses the new
        // state, and it follows its offset on a spring.
        let open = self.dock.sheet_panel().is_some();
        let mut places = Places::new(frame, full_top, input(open, self.sheet.offset));
        if open {
            let shown = self.sheet.shown_offset(&ctx, places.sheet.detents.closed);
            places = Places::new(frame, full_top, input(true, shown));
        }
        let layout = places.layout();
        if dock::begin(&ctx, self) {
            self.dock_ui.drag = None;
            if let Some(sheet) = layout.sheet.filter(|_| !compact::sheet::bar_shown(&ctx)) {
                self.cards.push((SHEET, sheet));
            }
            let mut footer = |ui: &mut egui::Ui, app: &mut IsothermApp, c: &mut Controls| {
                app.row_cells(ui, c, cells);
            };
            compact::sheet::show(&ctx, self, controls, &layout, &mut footer);
        }
        dock::pane_menu(&ctx, self, controls);
        self.shown_sheet = layout.sheet.map(|_| places.sheet.detents);

        self.compact_month_bar_above(&ctx, controls, &places, closing, full_top);
        if let Some(section) = self.open_section.filter(|s| s.visible()) {
            self.compact_section_card(&ctx, controls, &places, full_top, section);
        }
        if self.panels_menu {
            let rail = frame.rail().then_some(cells);
            let right = rail.map_or(screen.right() - bands.right, |r| r.left()) - POPOVER_MARGIN;
            let left = screen.left() + bands.left + POPOVER_MARGIN;
            let width = menu::WIDTH.min(right - left);
            let size = vec2(width, self.panels_menu_height());
            let rect = Rect::from_min_size(pos2(right - width, full_top), size);
            self.panels_menu_at(&ctx, controls, screen, (bands.left, bands.right), rect);
        }
    }

    /// The top row: the card with the world menu and the view button, the
    /// capsule, and the actions card. The actions card keeps out of the
    /// region of a camera and, beside the rail, out of the column of the
    /// rail. The capsule is at the middle of the screen, or else at the
    /// middle of the room between the cards, or else below the row.
    /// Returns the rect of the capsule.
    fn compact_top_row(&mut self, ui: &egui::Ui, controls: &mut Controls, frame: &Frame) -> Rect {
        let ctx = ui.ctx().clone();
        let screen = frame.screen;
        let top = frame.top;
        let width = 2.0 * PAD + 2.0 * TOUCH;
        let mut left = Rect::from_min_size(pos2(frame.left, top), vec2(width, ROW));
        let mut end = frame.right;
        if let Some(camera) = self.camera.filter(|c| c.intersects(frame.row_band())) {
            if camera.center().x > screen.center().x {
                end = end.min(camera.left() - ROW_GAP);
            } else {
                left = left.translate(vec2((camera.right() + ROW_GAP - left.left()).max(0.0), 0.0));
            }
        }
        if frame.rail() {
            end = end.min(frame.rail_left - ROW_GAP);
        }
        let width = actions_width(true);
        let actions = Rect::from_min_size(pos2(end - width, top), vec2(width, ROW));
        self.compact_world_card(&ctx, controls, left);
        self.actions_card(&ctx, controls, actions, true);
        let half = self.capsule_width(ui) / 2.0;
        let room = egui::Rangef::new(left.right() + PAD, actions.left() - PAD);
        let fits = |middle: f32| middle - half >= room.min && middle + half <= room.max;
        let (middle, capsule_top) = if fits(screen.center().x) {
            (screen.center().x, top)
        } else if fits(room.center()) {
            (room.center(), top)
        } else {
            (screen.center().x, top + ROW + ROW_GAP)
        };
        self.capsule_card(ui, controls, middle, capsule_top)
    }

    /// The card at the left of the top row: the button of the world menu,
    /// whose first row opens the start screen, and the view button.
    fn compact_world_card(&mut self, ctx: &egui::Context, controls: &mut Controls, rect: Rect) {
        self.cards.push(("world-menu-card", rect));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same(255);
        let mut menu_pressed = None;
        let mut view_pressed = None;
        let (menu_open, view_open) = (self.world_menu.open.is_some(), self.view_menu);
        widgets::card(
            ctx,
            backdrop,
            "world-menu-card",
            rect,
            egui::Order::Middle,
            radius,
            |ui| {
                let menu = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(TOUCH, TOUCH));
                let resp = widgets::icon_button_at(
                    ui,
                    controls,
                    menu,
                    WORLD_MENU,
                    Icon::Folder,
                    menu_open,
                    true,
                );
                if resp.clicked() {
                    menu_pressed = Some(menu);
                }
                let view = menu.translate(vec2(TOUCH, 0.0));
                self.cards.push(("view-button", view));
                let resp =
                    widgets::icon_button_at(ui, controls, view, VIEW, Icon::World, view_open, true);
                if resp.clicked() {
                    view_pressed = Some(view);
                }
            },
        );
        if let Some(menu) = menu_pressed {
            self.world_menu.open = match menu_open {
                true => None,
                false => Some(menu),
            };
        }
        if let Some(view) = view_pressed {
            self.view_menu = !self.view_menu;
            self.view_anchor = Some(view);
        }
    }

    /// The section cells in the row `cells`, on the columns of the header
    /// of the sheet: the first cell under its first control and the last
    /// cell under its Close button. A divider is before Presets.
    fn row_cells(&mut self, ui: &egui::Ui, controls: &mut Controls, cells: Rect) {
        let sections: Vec<Section> = cell_sections().collect();
        let line = cells.left() + BAR_PAD;
        let highlight = TOUCH - 2.0 * CELL_INSET;
        let span = cells.right() - BAR_PAD - highlight - line;
        let pitch = span / (sections.len().max(2) - 1) as f32;
        let center = |i: usize| line + TOUCH / 2.0 - CELL_INSET + i as f32 * pitch;
        let y = cells.top() + PAD + TOUCH / 2.0;
        let mut rects = Vec::new();
        let mut tapped = None;
        for (i, section) in sections.into_iter().enumerate() {
            if section == Section::Presets && i > 0 {
                let x = (center(i - 1) + center(i)) / 2.0;
                let rule = Rect::from_center_size(pos2(x, y), vec2(1.0, 24.0));
                ui.painter().rect_filled(rule, 0.0, theme::divider());
            }
            let cell = Rect::from_center_size(pos2(center(i), y), vec2(TOUCH, TOUCH));
            rects.push((section, cell));
            if icon_cell(
                ui,
                controls,
                cell,
                section,
                self.open_section == Some(section),
            ) {
                tapped = Some(section);
            }
        }
        self.rail_cells = rects;
        if let Some(section) = tapped {
            self.toggle_section(section);
        }
    }

    /// The rail of the section cells at `rail`: a capsule at the right
    /// inset that grows up from the bottom band, with a divider before
    /// Presets.
    fn rail_card(&mut self, ctx: &egui::Context, controls: &mut Controls, rail: Rect) {
        self.cards.push((RAIL, rail));
        let backdrop = self.globe.backdrop();
        let radius = CornerRadius::same((COLUMN / 2.0) as u8);
        let mut rects = Vec::new();
        let mut tapped = None;
        let open = self.open_section;
        widgets::card(
            ctx,
            backdrop,
            RAIL,
            rail,
            egui::Order::Middle,
            radius,
            |ui| {
                let x = rail.left() + COLUMN_INSET;
                let mut y = rail.top() + COLUMN_INSET;
                for section in cell_sections() {
                    if section == Section::Presets {
                        let rule = Rect::from_center_size(
                            pos2(rail.center().x, y + COLUMN_DIVIDER / 2.0),
                            vec2(TOUCH - 4.0, 1.0),
                        );
                        ui.painter().rect_filled(rule, 0.0, theme::divider());
                        y += COLUMN_DIVIDER;
                    }
                    let cell = Rect::from_min_size(pos2(x, y), vec2(TOUCH, TOUCH));
                    y += TOUCH;
                    rects.push((section, cell));
                    if icon_cell(ui, controls, cell, section, open == Some(section)) {
                        tapped = Some(section);
                    }
                }
            },
        );
        self.rail_cells = rects;
        if let Some(section) = tapped {
            self.toggle_section(section);
        }
    }

    /// The month bar above the sheet, the row card, or a sheet that closes.
    /// Beside the rail with no sheet, it is on the bottom band. It does not
    /// show where it would reach above `full_top`.
    fn compact_month_bar_above(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        places: &Places,
        closing: Option<Rect>,
        full_top: f32,
    ) {
        let frame = &places.frame;
        let card = places.sheet.sheet.or(closing).or(places.sheet.bar);
        let bottom = card.map_or(frame.floor, |c| c.top() - ROW_GAP);
        let right = match frame.rail() {
            true => places.cells.left() - ROW_GAP,
            false => frame.right,
        };
        let rect = Rect::from_min_max(
            pos2(frame.left, bottom - MONTH_BAR_HEIGHT),
            pos2(right, bottom),
        );
        if rect.top() >= full_top {
            self.compact_month_bar(ctx, controls, rect);
        }
    }

    /// The card of the open section: above the row card, and grown from
    /// its cell, or at the left of the rail beside its cell.
    fn compact_section_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        places: &Places,
        full_top: f32,
        section: Section,
    ) {
        let frame = places.frame;
        if frame.row() {
            let card = places.sheet.bar.unwrap_or(places.cells);
            let bottom = card.top() - GAP;
            let room = Rect::from_min_max(pos2(frame.left, full_top), pos2(frame.right, bottom));
            self.section_card_at(ctx, controls, section, room.height(), |height, cell| {
                let width = CARD_WIDTH.min(room.width());
                let left = cell.left().min(room.right() - width).max(room.left());
                Rect::from_min_size(pos2(left, bottom - height), vec2(width, height))
            });
        } else {
            let right = places.cells.left() - GAP;
            let room = Rect::from_min_max(pos2(frame.left, full_top), pos2(right, frame.floor));
            self.section_card_at(ctx, controls, section, room.height(), |height, cell| {
                let width = CARD_WIDTH.min(room.width());
                let top = cell.top().min(room.bottom() - height).max(room.top());
                Rect::from_min_size(pos2(right - width, top), vec2(width, height))
            });
        }
    }
}
