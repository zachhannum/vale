//! The dock of a workspace on the screen: the panes in one card on the
//! right edge, from `vale_shell::dock`. On a compact screen, the pane of
//! the last focus is a sheet. While the eyedropper is on, the dock slides
//! off its edge and the sheet slides down, so the map under them shows.

use eframe::egui::{self, Rect};
use eframe::egui_wgpu::wgpu;
use vale_shell::compact::{self, SheetHost, SheetState};
use vale_shell::dock::{self as shell, DockArea, DockHost};

use super::geometry::{Rects, WidthClass};
use super::icons::Icon;
use super::widgets::Controls;
use super::{
    Head, HeadParts, Panel, color_page, eyedropper, motion, panel_body, panel_head, panel_icon,
    panel_name, panel_title, panel_top, point_card, popover,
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
        let inner = panel_head(self, panel);
        color_page::head(self, inner)
    }

    fn body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head) {
        if let Some(inner) = head.page.inner.as_mut() {
            color_page::body(ui, self, controls, inner);
            return;
        }
        self.pad.color_page.host = Some(color_page::Host::Panel(head.panel));
        match head.page.view.as_mut().and_then(|v| v.body.take()) {
            Some(body) => body(ui, self, controls),
            None => panel_body(ui, self, controls, head),
        }
        self.pad.color_page.host = None;
    }

    fn top(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head) {
        if head.page.inner.is_some() {
            return;
        }
        match head.page.view.as_mut().and_then(|v| v.top.take()) {
            Some(top) => top(ui, self, controls),
            None => panel_top(ui, self, controls, head),
        }
        super::map_collections(ui, self, controls, head);
    }

    fn back(&mut self, head: &mut Head) {
        if head.page.inner.is_some() {
            color_page::close(self);
            return;
        }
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
        if head.page.inner.is_some() {
            return;
        }
        super::collections_button(ui, self, controls, head, slot);
    }

    fn close(&mut self, panel: Panel) {
        match panel {
            // The close of the panel of a fit is a cancel.
            Panel::Fit => super::height_fit::cancel(self),
            _ => self.pad.close(panel),
        }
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

impl SheetHost for AppState {
    fn sheet_state(&mut self) -> &mut SheetState {
        &mut self.pad.sheet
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

/// The shorter side of the smallest screen that shows a picker page in a
/// card beside the dock: an iPad mini has room for it, and a foldable
/// phone does not.
pub const BESIDE_MIN_SIDE: f32 = 700.0;

/// The rows of the tools of a workspace, in the footer of the sheet.
pub type Footer<'a> = &'a mut dyn FnMut(&mut egui::Ui, &mut AppState, &mut Controls, &Rects);

pub fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    footer: Footer<'_>,
) {
    // The pick of sea level of a fit hides the dock and the sheet too.
    let away = eyedropper::active(ctx) || super::height_fit::picking(state);
    state.pad.dock_ui.away = away;
    if rects.class != WidthClass::Compact {
        let screen = rects.screen;
        let room = popover::beside_room(ctx, rects.dock, color_page::CARD_WIDTH)
            .filter(|_| screen.width().min(screen.height()) >= BESIDE_MIN_SIDE);
        state.pad.color_page.room = room;
        state.pad.color_page.recent = color_page::recent(state);
        let grip = !state.pad.panels_menu;
        let shown = shell::show(ctx, state, controls, &area(rects), grip);
        if away && shown {
            eyedropper::hold(ctx);
        }
        return;
    }
    if !shell::begin(ctx, state) {
        return;
    }
    // The sheet slides down off the screen while it is away.
    let id = egui::Id::new(("pad-sheet-away", state.pad.workspace as u64));
    let down = motion::value(ctx, id, f32::from(u8::from(away)), motion::SNAPPY);
    if down >= 1.0 {
        return;
    }
    if away {
        eyedropper::hold(ctx);
    }
    state.pad.dock_ui.drag = None;
    if crate::ui::new_feature::point_card(state, rects.class) {
        let rect = point_card::show(ctx, state, controls, rects);
        state.pad.panels.push((Panel::Attributes, rect));
    } else {
        let mut layout = rects.sheet_layout();
        if let Some(sheet) = layout.sheet {
            let shift = egui::vec2(0.0, down * (rects.screen.bottom() - sheet.top()));
            layout.sheet = Some(sheet.translate(shift));
            layout.footer = layout.footer.map(|f| f.translate(shift));
        }
        compact::sheet::show(ctx, state, controls, &layout, &mut |ui, s, c| {
            footer(ui, s, c, rects)
        });
    }
    shell::pane_menu(ctx, state, controls);
}

/// The handle at the middle of the left edge of the dock, and the label of
/// the width during its drag.
pub fn handle(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    shell::handle(ctx, state, controls, &area(rects));
}
