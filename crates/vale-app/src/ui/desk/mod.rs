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
pub mod geometry;
pub mod keys;
pub mod menu;
pub mod modes;
pub mod native_menu;
pub mod panels;
pub mod rail;
pub mod start;
pub mod table_dock;
pub mod view_control;

use eframe::egui::{self, Color32, Rect};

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
    /// The color of the canvas around the globe and the pages.
    pub fn canvas(self) -> Color32 {
        match self {
            Theme::Stone => Color32::from_rgb(0x12, 0x12, 0x10),
            Theme::Fog => Color32::from_rgb(0xd9, 0xd8, 0xd4),
        }
    }

    /// The color of the docks.
    pub fn panel(self) -> Color32 {
        match self {
            Theme::Stone => Color32::from_rgb(0x1d, 0x1d, 0x1a),
            Theme::Fog => Color32::from_rgb(0xf5, 0xf4, 0xf1),
        }
    }

    /// The tint of the glass of the controls over the canvas.
    pub fn glass(self) -> Color32 {
        match self {
            Theme::Stone => Color32::from_rgba_unmultiplied(28, 28, 25, 107),
            Theme::Fog => Color32::from_rgba_unmultiplied(250, 250, 247, 128),
        }
    }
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
    pub fn layout_input(&self, screen: Rect) -> geometry::Input {
        geometry::Input {
            screen,
            left_open: self.docks.left_open,
            right_open: self.docks.right_open,
            bottom: self.table.open.then_some(self.table.height),
        }
    }
}

/// Draws a workspace in the desktop layout.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    let ctx = ui.ctx().clone();
    // The test harness puts a margin around the UI. See `browser::draw`.
    let screen = ctx.viewport_rect();
    let rects = geometry::layout(&state.desk.layout_input(screen));
    let theme = state.desk.theme;
    keys::handle(&ctx, state);
    let canvas = match state.workspace {
        Workspace::Globe => {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rects.canvas), |ui| {
                ui.set_clip_rect(rects.canvas);
                globe::canvas_input(ui, state, theme.canvas())
            })
            .inner
        }
        Workspace::Atlas => {
            atlas::draw(ui, state, rects.canvas);
            None
        }
    };
    docks::draw(&ctx, state, &rects);
    if let Some(rect) = rects.bottom_dock {
        part(&ctx, "desk_table", rect, |ui| {
            table_dock::draw(ui, state, rect)
        });
    }
    part(&ctx, "desk_rail", rects.rail, |ui| {
        rail::draw(ui, state, rects.rail)
    });
    part(&ctx, "desk_view", rects.view_control, |ui| {
        view_control::draw(ui, state, rects.view_control)
    });
    part(&ctx, "desk_title", rects.title_bar, |ui| {
        frame::draw(ui, state, rects.title_bar)
    });
    modes::draw(&ctx, state, &rects);
    menu::draw(&ctx, state, &rects);
    docking::draw(&ctx, state, &rects);
    if let Some(rect) = canvas {
        globe::paint_canvas(ui, state, rect, theme.canvas());
    }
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
