//! The Panels menu of `vale_shell::dock::menu`, with a tile for each panel
//! of the workspace.

use eframe::egui::{self, Rect, pos2, vec2};
use vale_shell::dock::menu::{self, Pick, Place};

use super::geometry::{self, PANELS_MENU_WIDTH, Rects, WidthClass};
use super::icons::Icon;
use super::widgets::Controls;
use super::{PANELS, Panel};
use crate::ui::{AppState, Workspace, select};

pub use vale_shell::dock::menu::{CLOSE_ALL, RESET_LAYOUT};

pub const BRUSH: &str = "Brush";
pub const PAGES: &str = "Pages";
pub const WORLD: &str = "World";
pub const SELECTION: &str = "Selection";
pub const ATLAS: &str = "Atlas";
/// The name of the control of the Snap tile, which differs from the name
/// of the Snap cell of the cards.
pub const SNAP_TILE: &str = "Snap panel";

/// A tile of the menu.
pub type Tile = menu::Tile<Panel>;
/// A group of tiles under a heading.
pub type Group = menu::TileGroup<Panel>;

/// The tiles of the World workspace.
pub fn world(state: &AppState) -> Vec<Group> {
    let panel = |entry: Panel, name, icon| Tile {
        entry,
        name,
        control: if entry == Panel::Snap {
            SNAP_TILE
        } else {
            name
        },
        icon,
        open: state.pad.is_open(entry),
    };
    vec![Group {
        heading: WORLD,
        tiles: vec![
            panel(Panel::Layers, "Layers", Icon::Layers),
            panel(Panel::Attributes, select::ATTRIBUTES, Icon::Attributes),
            panel(Panel::Toolbox, super::TOOLBOX, Icon::Toolbox),
            panel(Panel::Brush, BRUSH, Icon::Brush),
            panel(Panel::Snap, super::SNAP, Icon::Magnet),
        ],
    }]
}

/// The tiles of the Atlas workspace.
pub fn atlas(state: &AppState) -> Vec<Group> {
    let panel = |entry: Panel, name, icon| Tile {
        entry,
        name,
        control: if entry == Panel::Snap {
            SNAP_TILE
        } else {
            name
        },
        icon,
        open: state.pad.is_open(entry),
    };
    let [_, projection, layers, labels] = super::atlas::FRAME_TABS;
    vec![
        Group {
            heading: SELECTION,
            tiles: vec![
                panel(
                    Panel::Properties,
                    super::atlas::PROPERTIES,
                    Icon::Properties,
                ),
                panel(Panel::Projection, projection, Icon::Projection),
                panel(Panel::Layers, layers, Icon::Layers),
                panel(Panel::Labels, labels, Icon::Tag),
            ],
        },
        Group {
            heading: ATLAS,
            tiles: vec![
                panel(Panel::Pages, PAGES, Icon::Pages),
                panel(Panel::Attributes, select::ATTRIBUTES, Icon::Attributes),
                panel(Panel::Brush, BRUSH, Icon::Brush),
                panel(Panel::Snap, super::SNAP, Icon::Magnet),
            ],
        },
    ]
}

/// The menu, on the right edge below the top row. A tap outside the menu
/// and outside the Panels button closes it.
pub fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    groups: &[Group],
) {
    let collapsed = state.pad.dock().collapsed;
    // On a compact screen, the menu floats at the right of the popover
    // room, below the top row and clear of the rail.
    let rect = match rects.class {
        WidthClass::Compact => {
            let room = geometry::popover_room(rects, rects.actions);
            let width = PANELS_MENU_WIDTH.min(room.width());
            let size = vec2(width, menu::height(ctx, width, groups));
            Rect::from_min_size(pos2(room.right() - width, rects.column_top), size)
        }
        _ => {
            let height = menu::height(ctx, PANELS_MENU_WIDTH, groups);
            let size = vec2(PANELS_MENU_WIDTH + rects.bands.right, height);
            Rect::from_min_size(pos2(rects.screen.right() - size.x, rects.column_top), size)
        }
    };
    let room = Rect::from_x_y_ranges(
        rects.screen.x_range(),
        rects.column_top..=rects.panel_bottom,
    );
    let rect = geometry::off_fold(rect, rects.actions, rects.fold, room);
    state.pad.panels_menu_rect = Some(rect);
    let place = Place {
        rect,
        screen: rects.screen,
        band_left: rects.bands.left,
        band_right: rects.bands.right,
        button: controls.iter().find(|c| c.name == PANELS).map(|c| c.rect),
    };
    let backdrop = state.globe.backdrop();
    let pick = menu::show(ctx, controls, backdrop, &place, groups);
    match pick {
        Some(Pick::Tile(tile)) => {
            // A tile of an open panel of a collapsed dock shows the panel.
            if collapsed && tile.open {
                state.pad.open(tile.entry);
                state.pad.dock_mut().collapsed = false;
            } else {
                state.pad.toggle(tile.entry);
            }
        }
        Some(Pick::CloseAll) => state.pad.dock_mut().close_all(),
        Some(Pick::ResetLayout) => {
            state.pad.dock_mut().reset();
            // A selected frame opens its Frame panel.
            if state.workspace == Workspace::Atlas && state.atlas.frame().is_some() {
                state.pad.dock_mut().follow_grouped(Panel::Properties);
            }
        }
        Some(Pick::Outside) | None => {}
    }
    if pick.is_some() {
        state.pad.panels_menu = false;
    }
}
