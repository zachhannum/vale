//! The Panels menu: the tiles of the panels that the app gives, and the
//! buttons "Close all" and "Reset layout". A tinted tile is an open panel.

use eframe::egui::{self, Align2, Order, Pos2, Rect, Sense, pos2, vec2};
use eframe::egui_wgpu::wgpu;

use super::edge_content;
use super::edge_radius;
use crate::pad::icons::{self, Icon};
use crate::pad::theme;
use crate::pad::widgets::{self, Controls, ICON, PANEL_ROW};

pub const CLOSE_ALL: &str = "Close all";
pub const RESET_LAYOUT: &str = "Reset layout";
/// The width of the menu, without the band at the right edge.
pub const WIDTH: f32 = 360.0;

/// The padding of the menu.
const PAD: f32 = theme::ROW_INSET;
/// The space between the edge of the card and a heading.
const HEADING_LEFT: f32 = 14.0;
const TILE_GAP: f32 = 8.0;
/// The most tiles in a row.
const COLUMNS: usize = 4;
/// The least space at each side of the name of a tile.
const NAME_PAD: f32 = 4.0;
/// The height of a tile.
const TILE: f32 = 78.0;
/// The height of the heading of a group.
const HEADING: f32 = 28.0;

/// A tile of the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile<P> {
    pub entry: P,
    /// The name on the tile.
    pub name: &'static str,
    /// The name of the control.
    pub control: &'static str,
    pub icon: Icon,
    pub open: bool,
}

/// A group of tiles under a heading. A group with an empty heading has no
/// heading row.
#[derive(Clone, Debug, PartialEq)]
pub struct TileGroup<P> {
    pub heading: &'static str,
    pub tiles: Vec<Tile<P>>,
}

/// What the user did in the menu in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick<P> {
    /// A tap on a tile.
    Tile(Tile<P>),
    CloseAll,
    ResetLayout,
    /// A press outside the menu and outside its button, which closes it.
    Outside,
}

/// The place of the menu on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub rect: Rect,
    pub screen: Rect,
    /// The width of the band of the system at the left edge of the screen.
    pub band_left: f32,
    /// The width of the band of the system at the right edge of the screen.
    pub band_right: f32,
    /// The button that opens the menu. The menu grows out of it.
    pub button: Option<Rect>,
}

/// The number of tiles in a row of a menu `width` wide: four, or fewer if
/// a name does not fit in its tile.
fn columns<P>(ctx: &egui::Context, width: f32, groups: &[TileGroup<P>]) -> usize {
    let name = groups
        .iter()
        .flat_map(|g| &g.tiles)
        .map(|t| {
            ctx.fonts_mut(|f| f.layout_no_wrap(t.name.to_owned(), theme::hint(), theme::mute()))
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let inner = width - 2.0 * PAD;
    (1..=COLUMNS)
        .rev()
        .find(|&c| tile_width(inner, c) >= name + 2.0 * NAME_PAD)
        .unwrap_or(1)
}

/// The width of a tile in a row of `columns` tiles in `inner`.
fn tile_width(inner: f32, columns: usize) -> f32 {
    (inner - (columns - 1) as f32 * TILE_GAP) / columns as f32
}

/// The height of the menu `width` wide with these groups. `width` leaves
/// out the band of the system at the edge of the screen.
pub fn height<P>(ctx: &egui::Context, width: f32, groups: &[TileGroup<P>]) -> f32 {
    let columns = columns(ctx, width, groups);
    let tiles: f32 = groups
        .iter()
        .map(|g| {
            let rows = g.tiles.len().div_ceil(columns) as f32;
            heading(g) + rows * TILE + (rows - 1.0).max(0.0) * TILE_GAP + TILE_GAP
        })
        .sum();
    PAD + tiles + PANEL_ROW + PAD
}

fn heading<P>(group: &TileGroup<P>) -> f32 {
    if group.heading.is_empty() {
        0.0
    } else {
        HEADING
    }
}

/// The menu at `place`, with these groups of tiles.
pub fn show<P: Copy>(
    ctx: &egui::Context,
    controls: &mut Controls,
    backdrop: Option<wgpu::TextureFormat>,
    place: &Place,
    groups: &[TileGroup<P>],
) -> Option<Pick<P>> {
    let (rect, button) = (place.rect, place.button);
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    let outside = |pos: Pos2| !rect.contains(pos) && !button.is_some_and(|b| b.contains(pos));
    let mut pick = pressed.is_some_and(outside).then_some(Pick::Outside);
    let radius = edge_radius(rect, place.screen);
    let inner = edge_content(rect, place.screen, place.band_left, place.band_right).shrink(PAD);
    let origin = button.map_or(rect.right_top(), |b| b.center().clamp(rect.min, rect.max));
    widgets::card_from(
        ctx,
        backdrop,
        "pad-panels-menu",
        rect,
        Order::Foreground,
        radius,
        origin,
        |ui| {
            let columns = columns(ctx, inner.width() + 2.0 * PAD, groups);
            let width = tile_width(inner.width(), columns);
            let mut top = inner.top();
            for group in groups {
                if !group.heading.is_empty() {
                    let at = pos2(inner.left() - PAD + HEADING_LEFT, top + HEADING / 2.0);
                    let heading = group.heading.to_uppercase();
                    ui.painter().text(
                        at,
                        Align2::LEFT_CENTER,
                        heading,
                        theme::hint(),
                        theme::mute(),
                    );
                }
                top += heading(group);
                for (index, tile) in group.tiles.iter().enumerate() {
                    let (row, column) = (index / columns, index % columns);
                    let min = pos2(
                        inner.left() + column as f32 * (width + TILE_GAP),
                        top + row as f32 * (TILE + TILE_GAP),
                    );
                    let cell = Rect::from_min_size(min, vec2(width, TILE));
                    if paint_tile(ui, controls, cell, tile) {
                        pick = Some(Pick::Tile(*tile));
                    }
                }
                let rows = group.tiles.len().div_ceil(columns) as f32;
                top += rows * TILE + (rows - 1.0).max(0.0) * TILE_GAP + TILE_GAP;
            }
            let half = (inner.width() - TILE_GAP) / 2.0;
            let left = Rect::from_min_size(pos2(inner.left(), top), vec2(half, PANEL_ROW));
            let right = left.translate(vec2(half + TILE_GAP, 0.0));
            if text_button(ui, controls, left, CLOSE_ALL) {
                pick = Some(Pick::CloseAll);
            }
            if text_button(ui, controls, right, RESET_LAYOUT) {
                pick = Some(Pick::ResetLayout);
            }
        },
    );
    pick
}

/// A tile: the icon of the panel above its name. Returns true for a tap.
fn paint_tile<P>(ui: &egui::Ui, controls: &mut Controls, rect: Rect, tile: &Tile<P>) -> bool {
    let resp = widgets::hit(
        ui,
        controls,
        rect,
        tile.control,
        Sense::click(),
        true,
        Some(tile.open),
    );
    let start = widgets::press_start(ui);
    let fill = if tile.open {
        theme::pick()
    } else {
        theme::track()
    };
    let fill = if resp.is_pointer_button_down_on() {
        fill.blend(theme::raise())
    } else {
        fill
    };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::ROW_RADIUS, fill);
    let color = if tile.open {
        theme::text_color()
    } else {
        theme::mute()
    };
    let icon = Rect::from_center_size(pos2(rect.center().x, rect.top() + 26.0), vec2(ICON, ICON));
    icons::paint(painter, icon, tile.icon, ICON, color);
    let color = if tile.open {
        theme::text_color()
    } else {
        theme::mute()
    };
    let at = pos2(rect.center().x, rect.bottom() - 18.0);
    painter.text(at, Align2::CENTER_CENTER, tile.name, theme::hint(), color);
    widgets::press_end(ui, &resp, start);
    resp.clicked()
}

/// A button with a text in the middle. Returns true for a tap.
fn text_button(ui: &egui::Ui, controls: &mut Controls, rect: Rect, name: &str) -> bool {
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), true, None);
    let fill = if resp.is_pointer_button_down_on() {
        theme::raise()
    } else {
        theme::track()
    };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::capsule(rect), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        theme::body(),
        theme::text_color(),
    );
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiles(n: usize) -> Vec<Tile<usize>> {
        (0..n)
            .map(|entry| Tile {
                entry,
                name: "Tile",
                control: "Tile",
                icon: Icon::Layers,
                open: false,
            })
            .collect()
    }

    /// Runs `f` in a frame, where the fonts exist.
    fn in_frame(mut f: impl FnMut(&egui::Context)) {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui.ctx()));
        out.textures_delta.clear();
    }

    #[test]
    fn a_group_with_no_heading_has_no_heading_row() {
        in_frame(|ctx| {
            let named = [TileGroup {
                heading: "World",
                tiles: tiles(5),
            }];
            let bare = [TileGroup {
                heading: "",
                tiles: tiles(5),
            }];
            let h = |g: &[TileGroup<usize>]| height(ctx, WIDTH, g);
            assert_eq!(h(&named) - h(&bare), HEADING);
            // Two rows of four columns.
            assert_eq!(
                h(&bare),
                PAD + 2.0 * TILE + 2.0 * TILE_GAP + PANEL_ROW + PAD
            );
        });
    }

    #[test]
    fn a_long_name_makes_fewer_columns() {
        in_frame(|ctx| {
            let mut group = TileGroup {
                heading: "",
                tiles: tiles(5),
            };
            assert_eq!(columns(ctx, WIDTH, std::slice::from_ref(&group)), COLUMNS);
            group.tiles[0].name = "Attributes and more";
            let fewer = columns(ctx, WIDTH, std::slice::from_ref(&group));
            assert!(fewer < COLUMNS);
            let inner = WIDTH - 2.0 * PAD;
            let name = ctx
                .fonts_mut(|f| {
                    f.layout_no_wrap(group.tiles[0].name.into(), theme::hint(), theme::mute())
                })
                .size()
                .x;
            assert!(tile_width(inner, fewer) >= name + 2.0 * NAME_PAD);
        });
    }
}
