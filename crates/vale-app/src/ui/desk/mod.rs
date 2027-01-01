//! The desktop layout: the canvas fills the window, and the title bar, the
//! docks, the rail, and the view control float over it.
//!
//! Each part has its own module with a function that draws the part into a
//! given rectangle. The places come from [`geometry::layout`].

pub mod atlas;
pub mod command;
pub mod docking;
pub mod docks;
pub mod frame;
pub mod frame_mask;
pub mod geometry;
pub mod glass;
pub mod keys;
pub mod menu;
pub mod modes;
pub mod native_menu;
pub mod panels;
#[cfg(target_os = "macos")]
pub mod platform_mac;
#[cfg(target_os = "windows")]
pub mod platform_win;
pub mod rail;
pub mod sheets;
pub mod start;
pub mod table_dock;
pub mod view_control;

use eframe::egui::{self, Rect};
use vale_shell::pad::metrics::{self, Density};
use vale_shell::pad::theme::{self, Palette};

use super::pad::compile_card;
use super::{AppState, Workspace, globe};

/// The theme of the desktop layout.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Theme {
    /// Dark: a warm gray, with a sage accent.
    #[default]
    Stone,
    /// Light: a warm off-white, with an ink accent.
    Fog,
}

impl Theme {
    /// The palette of the UI in the theme.
    pub fn palette(self) -> Palette {
        match self {
            Theme::Stone => Palette::Stone,
            Theme::Fog => Palette::Fog,
        }
    }
}

/// Sets the palette of the theme and the density of the pointer on the
/// thread that draws.
pub fn apply(state: &AppState) {
    theme::set_palette(state.desk.theme.palette());
    metrics::set_density(Density::Desk);
}

/// The platform of the window buttons and the menus.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Platform {
    Mac,
    Win,
    Linux,
}

impl Default for Platform {
    /// The platform of the host.
    fn default() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Win
        } else {
            Platform::Linux
        }
    }
}

/// The state of the desktop layout, with one part for each module.
#[derive(Default)]
pub struct DeskState {
    pub theme: Theme,
    pub platform: Platform,
    pub frame: frame::FrameState,
    pub menu: menu::MenuState,
    pub keys: keys::KeysState,
    pub rail: rail::RailState,
    pub modes: modes::ModesState,
    pub view: view_control::ViewState,
    pub docks: docks::DocksState,
    pub docking: docking::DockingState,
    pub panels: panels::PanelsState,
    pub table: table_dock::TableState,
    pub start: start::StartState,
    pub atlas: atlas::AtlasState,
    /// The places of the parts in the last frame.
    pub rects: Option<geometry::Rects>,
}

impl DeskState {
    /// The input of the layout from the open docks.
    pub fn layout_input(&self, screen: Rect, show: docks::Show) -> geometry::Input {
        // The docks keep their places while a panel is dragged.
        let model = &self.docks.model;
        let has = |side| !model.shown(side, &show).is_empty();
        geometry::Input {
            screen,
            left: geometry::DockIn {
                width: self.docks.left_width,
                shown: self.docks.shown[0],
            },
            right: geometry::DockIn {
                width: self.docks.right_width,
                shown: self.docks.shown[1],
            },
            bottom: has(docks::Side::Bottom).then_some(self.table.height),
        }
    }
}

/// Draws a workspace in the desktop layout.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    let ctx = ui.ctx().clone();
    // The test harness puts a margin around the UI. See `browser::draw`.
    let screen = ctx.viewport_rect();
    table_dock::sync(state);
    let atlas = state.workspace == Workspace::Atlas;
    state.desk.docks.sync_workspace(atlas);
    docks::animate(&ctx, state);
    let rects = geometry::layout(&state.desk.layout_input(screen, docks::show(state)));
    apply(state);
    vale_shell::pad::widgets::set_backdrop(&ctx, state.globe.backdrop());
    native_menu::poll(&ctx, state);
    keys::handle(&ctx, state);
    // A press anywhere takes the focus from the layer list. A click on a
    // layer row gives it back.
    if ctx.input(|i| i.pointer.any_pressed()) {
        state.pad.cards.focus = false;
    }
    state.pad.panels.clear();
    state.pad.flyouts.begin_frame();
    state.pad.add_button = None;
    state.pad.collections_button = None;
    state.pad.workspace = state.workspace;
    let canvas = match state.workspace {
        Workspace::Globe => {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rects.canvas), |ui| {
                ui.set_clip_rect(rects.canvas);
                globe::canvas_input(ui, state, theme::canvas())
            })
            .inner
        }
        Workspace::Atlas => {
            atlas::draw(ui, state, rects.canvas);
            None
        }
    };
    docks::draw(&ctx, state, &rects);
    docks::edges(&ctx, state, &rects);
    panels::overlays(&ctx, state, &rects);
    let rail_room = rail::room(state.desk.rail.edge, &rects);
    part(&ctx, "desk_rail", rail_room, |ui| {
        rail::draw(ui, state, rail_room)
    });
    let mut controls = vale_shell::pad::widgets::Controls::new();
    if state.workspace == Workspace::Globe {
        compile_card::globe(&ctx, state, rects.free);
        let room = rects.free.shrink(geometry::MARGIN);
        crate::ui::section::card(&ctx, state, &mut controls, room);
    }
    rail::overlays(&ctx, state, &mut controls);
    // The card of the map on the globe stays clear of the rail.
    let mut free = rects.free;
    if let Some(rail) = state.desk.rail.rect {
        if rail.width() > rail.height() && rail.top() < free.center().y {
            free.min.y = free.min.y.max(rail.bottom());
        } else if rail.left() < free.center().x {
            free.min.x = free.min.x.max(rail.right());
        }
    }
    crate::ui::pad::map_card::desk(&ctx, state, &mut controls, free);
    crate::ui::frame_break_pick::desktop_keys(&ctx, state);
    part(&ctx, "desk_view", rects.view_control, |ui| {
        view_control::draw(ui, state, rects.view_control)
    });
    part(&ctx, "desk_title", rects.title_bar, |ui| {
        frame::draw(ui, state, rects.title_bar)
    });
    modes::draw(&ctx, state, &rects);
    view_control::popover(&ctx, state, &rects);
    menu::draw(&ctx, state, &rects);
    crate::ui::pad::height_fit::desk(&ctx, state, &rects);
    menu::layer_menu(&ctx, state);
    sheets::draw(&ctx, state, &rects);
    docking::draw(&ctx, state, &rects);
    if let Some(rect) = canvas {
        globe::paint_canvas(ui, state, rect, theme::canvas());
    }
    let top = rects.title_bar.bottom() + geometry::MARGIN;
    crate::ui::pad::eyedropper::draw_below(&ctx, &mut controls, Some(top));
    state.desk.rects = Some(rects);
}

/// Shows a part of the layout over the canvas, in `rect`.
pub fn part<R>(
    ctx: &egui::Context,
    id: &str,
    rect: Rect,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    if !rect.is_positive() {
        return None;
    }
    let area = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), add)
                .inner
        });
    Some(area.inner)
}
