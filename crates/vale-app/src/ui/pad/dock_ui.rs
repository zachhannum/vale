//! The dock of a workspace on the screen: the panes in one card on the
//! right edge, from `vale_shell::dock`. On a compact screen, the pane of
//! the last focus is a sheet.

use eframe::egui::{self, Order, Rect, pos2, vec2};
use eframe::egui_wgpu::wgpu;
use vale_shell::dock::{self as shell, DockArea, DockHost, PaneMode};

use super::geometry::{self, PAD, ROW, Rects, WidthClass};
use super::icons::Icon;
use super::widgets::{self, Controls};
use super::{
    Head, HeadParts, Panel, panel_body, panel_head, panel_icon, panel_name, panel_title, panel_top,
    point_card, popover, theme,
};
use crate::ui::AppState;

pub use vale_shell::dock::{
    COLLAPSE_DRAG, COLLAPSE_PANE, DOCK_WIDTH, EXPAND_PANE, HANDLE, HIDE_DOCK, MOVE_TO_NEW_PANE,
    SHOW_DOCK, close_name, fold_name, move_name, tab_name,
};

/// What a finger moves in the dock.
pub type DockDrag = shell::DockDrag<Panel>;
/// The menu of a tab, which a long press opens.
pub type PaneMenu = shell::PaneMenu<Panel>;
/// The state of the dock on the screen.
pub type DockUi<P> = shell::DockUi<P>;

/// The extra space at each side of the content of a glass sheet.
const SHEET_GLASS_PAD: f32 = geometry::MARGIN;
/// The distance that the rows of a sheet reach past its header at each side,
/// so the highlight of a row is `BAR_PAD` inside the sheet, on the line of
/// the highlights of the cells of the footer. The buttons of the header,
/// `PAD` inside it, are on the columns of the cells.
const SHEET_ROW_OUT: f32 = geometry::BAR_CELL_INSET - PAD;
/// The space below the content of a sheet with no footer, which keeps the
/// last row clear of the round corners.
const SHEET_FOOT: f32 = 12.0;

impl DockHost for AppState {
    type Panel = Panel;
    type Page = HeadParts;

    fn dock(&self) -> &shell::Dock<Panel> {
        self.pad.dock()
    }

    fn dock_mut(&mut self) -> &mut shell::Dock<Panel> {
        self.pad.dock_mut()
    }

    fn dock_ui(&self) -> &DockUi<Panel> {
        &self.pad.dock_ui
    }

    fn dock_ui_mut(&mut self) -> &mut DockUi<Panel> {
        &mut self.pad.dock_ui
    }

    fn title(&self, panel: Panel) -> String {
        panel_name(self, panel).to_owned()
    }

    fn icon(&self, panel: Panel) -> Icon {
        panel_icon(panel)
    }

    fn head(&mut self, panel: Panel) -> Head {
        panel_head(self, panel)
    }

    fn body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head) {
        match head.page.view.as_mut().and_then(|v| v.body.take()) {
            Some(body) => body(ui, self, controls),
            None => panel_body(ui, self, controls, head),
        }
    }

    fn top(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head) {
        match head.page.view.as_mut().and_then(|v| v.top.take()) {
            Some(top) => top(ui, self, controls),
            None => panel_top(ui, self, controls, head),
        }
        super::map_collections(ui, self, controls, head);
    }

    fn back(&mut self, head: &mut Head) {
        match head.page.view.as_mut().and_then(|v| v.back.take()) {
            Some(back) => back(self),
            None => panel_title(self, head, true, None),
        }
    }

    fn action(&mut self, head: &Head, button: &egui::Response) {
        panel_title(self, head, false, Some(button));
    }

    fn header_buttons(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        head: &Head,
        slot: &mut dyn FnMut() -> Rect,
    ) {
        super::collections_button(ui, self, controls, head, slot);
    }

    fn close(&mut self, panel: Panel) {
        self.pad.close(panel);
    }

    fn placed(&mut self, panel: Panel, rect: Rect) {
        self.pad.panels.push((panel, rect));
    }

    fn popover(
        &self,
        ctx: &egui::Context,
        key: &str,
        anchor: Rect,
        width: f32,
        contents: &mut dyn FnMut(&mut egui::Ui),
    ) -> bool {
        popover::show(ctx, key, anchor, width, contents).closed
    }

    fn backdrop(&self) -> Option<wgpu::TextureFormat> {
        self.globe.backdrop()
    }

    fn salt(&self) -> u64 {
        self.pad.workspace as u64
    }

    fn scroll_locked(&self, ctx: &egui::Context) -> bool {
        super::list::lifted(ctx)
    }

    fn log(&self, text: &str) {
        crate::log_file::write(text);
    }
}

/// The places of the dock in the layout.
pub fn area(rects: &Rects) -> DockArea {
    DockArea {
        screen: rects.screen,
        dock: rects.dock,
        band_left: rects.bands.left,
        band_right: rects.bands.right,
        fold: rects.fold,
        column_right: rects.column_right,
    }
}

/// The rows of the tools of a workspace, in the footer of the sheet.
pub type Footer<'a> = &'a mut dyn FnMut(&mut egui::Ui, &mut AppState, &mut Controls, &Rects);

pub fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    footer: Footer<'_>,
) {
    if rects.class != WidthClass::Compact {
        let grip = !state.pad.panels_menu;
        shell::show(ctx, state, controls, &area(rects), grip);
        return;
    }
    if !shell::begin(ctx, state) {
        return;
    }
    state.pad.dock_ui.drag = None;
    if crate::ui::new_feature::point_card(state, rects.class) {
        let rect = point_card::show(ctx, state, controls, rects);
        state.pad.panels.push((Panel::Attributes, rect));
    } else if let Some(sheet) = rects.sheet
        && !super::bar_shown(ctx)
    {
        // A sheet that a cell of the card of the tools opens shows
        // from the next frame, so the cells show once in a frame.
        show_sheet(ctx, state, controls, rects, sheet, footer);
    }
    shell::pane_menu(ctx, state, controls);
}

/// The handle at the middle of the left edge of the dock, and the label of
/// the width during its drag.
pub fn handle(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    shell::handle(ctx, state, controls, &area(rects));
}

/// The sheet of a compact screen: the panels of all panes as the tabs of
/// one row, with the panel of the last focus open, and a Close button that
/// closes that panel. The tabs do not drag, and the panes do not change.
fn show_sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    rect: Rect,
    footer: Footer<'_>,
) {
    let Some(panel) = state.pad.sheet_panel() else {
        return;
    };
    let Some((i, _)) = state.pad.dock().find(panel) else {
        return;
    };
    let mut head = panel_head(state, panel);
    // In the row layout, the sheet is the floating card of the rows, grown
    // up, and beside the rail it floats on the bottom line of the rail. Its
    // bottom corners are concentric with the corners of the display. Else
    // it reaches the side edges and the bottom edge of the screen, with
    // round top corners.
    let radius = match rects.row || rects.rail {
        true => rects.sheet_radius(),
        false => {
            let r = match widgets::is_glass(ctx) {
                true => theme::SHEET_GLASS_RADIUS as u8,
                false => theme::CARD_RADIUS as u8,
            };
            egui::CornerRadius {
                nw: r,
                ne: r,
                sw: 0,
                se: 0,
            }
        }
    };
    let backdrop = state.globe.backdrop();
    let inner = geometry::edge_content(rect, rects.screen, rects.bands);
    // The buttons of the header of a floating sheet are on the columns of
    // the cells of the footer. A sheet at the screen edges keeps clear of
    // its round corners, at the margin of the cards of the top row.
    // Beside the rail, the buttons of the header are 8 points inside the
    // sheet, and the rows reach `BAR_CELL_INSET` past the header.
    let (header_in, row_out) = match rects.rail {
        true => (theme::ROW_INSET - PAD, geometry::BAR_CELL_INSET),
        false => (SHEET_ROW_OUT, SHEET_ROW_OUT),
    };
    let inner = match (rects.row || rects.rail, widgets::is_glass(ctx)) {
        (true, _) => inner.shrink2(vec2(header_in, 0.0)),
        (false, true) => inner.shrink2(vec2(SHEET_GLASS_PAD, 0.0)),
        (false, false) => inner,
    };
    // The header of a glass sheet starts below the grabber, so the highlight
    // of a tab keeps clear of it.
    let inner = match widgets::is_glass(ctx) {
        true => Rect::from_min_max(inner.min + vec2(0.0, geometry::GRABBER_SPACE), inner.max),
        false => inner,
    };
    // The content ends at the footer: the rows of the tools, below a line.
    // A sheet that rises from the card comes out from behind the line. A
    // sheet at the bottom of the screen keeps its rows out of the bottom
    // band, and a sheet beside the rail ends `BAR_PAD` above its bottom or
    // above the bottom band.
    let at_bottom = rect.bottom() > rects.screen.bottom() - 0.5;
    let band = rects.screen.bottom() - rects.bands.bottom;
    let end = match rects.footer {
        Some(f) => f.top() - 1.0,
        None if at_bottom => rect.bottom() - rects.bands.bottom.max(SHEET_FOOT),
        None => rect.bottom().min(band) - geometry::BAR_PAD,
    };
    let above = Rect::from_min_max(rect.min, pos2(rect.right(), end));
    let mut out = None;
    widgets::card(
        ctx,
        backdrop,
        "pad-sheet",
        rect,
        Order::Middle,
        radius,
        |ui| {
            paint_grabber(ui, rect, above);
            // The rows of the body reach `row_out` past the header.
            let body = Rect::from_min_max(
                pos2(inner.left() - row_out, inner.top()),
                pos2(inner.right() + row_out, end),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(above);
            let header = Rect::from_min_size(inner.min, vec2(inner.width(), ROW));
            out = Some(pane_in_sheet(
                &mut child, state, controls, rects, i, &mut head, header, body,
            ));
            if let Some(footer_rect) = rects.footer {
                paint_footer_line(ui, rect, footer_rect);
                footer(ui, state, controls, rects);
            }
        },
    );
    // The place of the panel is the sheet above its footer.
    state.pad.panels.push((panel, above));
    if let Some(out) = out {
        let dock = state.pad.dock_mut();
        if out.close {
            dock.close(panel);
            state.pad.dock_ui.menu = None;
        } else if let Some(tab) = out.focus
            && let Some(chosen) = dock.all_tabs().get(tab).copied()
        {
            dock.show_in_sheet(chosen);
        }
    }
}

/// The grabber at the top of the sheet `rect`, clipped to `clip`.
fn paint_grabber(ui: &egui::Ui, rect: Rect, clip: Rect) {
    let grabber = Rect::from_center_size(pos2(rect.center().x, rect.top() + 8.5), vec2(36.0, 5.0));
    ui.painter().with_clip_rect(clip).rect_filled(
        grabber,
        theme::capsule(grabber),
        theme::MUTE.gamma_multiply(0.6),
    );
}

/// The line above the footer of the sheet `rect`. It is `BAR_PAD` inside
/// the sheet, as the highlights of the rows and the cells are.
fn paint_footer_line(ui: &egui::Ui, rect: Rect, footer: Rect) {
    let line = Rect::from_min_max(
        pos2(rect.left() + geometry::BAR_PAD, footer.top() - 1.0),
        pos2(rect.right() - geometry::BAR_PAD, footer.top()),
    );
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

/// The grabber and the footer line of a sheet with no panel, as it closes
/// down to the floating card `footer`, or beside the rail to its title row.
pub(super) fn sheet_chrome(ui: &egui::Ui, rect: Rect, footer: Option<Rect>) {
    let end = footer.map_or(rect.bottom(), |f| f.top() - 1.0);
    paint_grabber(
        ui,
        rect,
        Rect::from_min_max(rect.min, pos2(rect.right(), end)),
    );
    if let Some(footer) = footer {
        paint_footer_line(ui, rect, footer);
    }
}

#[allow(clippy::too_many_arguments)]
fn pane_in_sheet(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    i: usize,
    head: &mut Head,
    header: Rect,
    body: Rect,
) -> shell::HeaderOut<Panel> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let out = shell::pane_header(ui, state, controls, i, head, header, PaneMode::Sheet, true);
    ui.advance_cursor_after_rect(header);
    let low = state.pad.sheet_offset > -rects.sheet_rise + 0.5;
    ui.ctx().data_mut(|d| d.insert_temp(super::low_id(), low));
    if super::take_raise(ui.ctx()) {
        state.pad.sheet_offset = -rects.sheet_rise;
    }
    if let Some(bar) = &out.bar {
        super::sheet_drag(ui, &mut state.pad, bar, rects);
    }
    for tab in out
        .tab_drags
        .iter()
        .filter(|t| t.dragged() || t.drag_stopped())
    {
        super::sheet_drag(ui, &mut state.pad, tab, rects);
    }
    if state.pad.sheet_offset >= rects.sheet_travel {
        return out;
    }
    shell::contents(ui, state, controls, head, body.bottom());
    out
}
