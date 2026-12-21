//! Cells with a flyout, the cells of the tool strip, and icon buttons with
//! a tooltip. A cell shows the current choice of its group, and the flyout
//! at the right of the tool column lists all choices of the group. A hold
//! on the cell opens the flyout. A hold on a cell of the tool strip or on
//! an icon button first shows a tooltip with its name. The owner of the
//! cell decides what a tap does.

use eframe::egui::{self, Align2, Order, Rect, pos2, vec2};
use eframe::egui_wgpu::wgpu;

use super::geometry::{self, Rects};
use super::icons::{self, Icon};
use super::widgets::{self, Controls, panel_row};
use super::{HOLD_SLOP, HOLD_TIME, ModeGroup, theme};
use crate::ui::block::Block;

/// A group of choices with a flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flyout {
    /// The modes of a brush cell of the tool strip.
    Brush(ModeGroup),
    /// The modes of the polygon tool, on the brush card.
    PolygonMode,
    /// The area paint of the Mountains mode and the Basin mode, on the
    /// brush card.
    AreaPaint,
    /// The tools of the Vector cell of the tool strip.
    Vector,
    /// The Frame tool and "Map from region" in the Frame cell of the Atlas.
    Frame,
    /// The furniture tools of the Furniture cell of the Atlas.
    Furniture,
}

impl Flyout {
    /// The ID of the card. Each flyout keeps its own scroll.
    fn id(self) -> String {
        format!("pad-flyout-{self:?}")
    }
}

/// One row of a flyout.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub name: &'static str,
    pub icon: Icon,
    pub enabled: bool,
}

impl Choice {
    pub fn new(name: &'static str, icon: Icon, enabled: bool) -> Self {
        Choice {
            name,
            icon,
            enabled,
        }
    }
}

/// A section of a flyout with icon cells: the name that its tooltip
/// shows, the name of its control, and its icon.
pub type IconChoice = (&'static str, &'static str, Icon);

/// The space around the cells of a flyout of icon cells.
const ICONS_INSET: f32 = 8.0;

/// The time of a hold on a cell of the tool strip that opens the flyout of
/// its modes, in seconds. A shorter hold shows the tooltip.
pub const MODES_TIME: f64 = 0.8;
/// The text of the tooltip of a tool with modes.
pub const HOLD_HINT: &str = "Hold to change mode";

/// The side of a cell where its tooltip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// At the right of the tool strip, or above the strip in the row
    /// layout.
    Strip,
    Above,
    Below,
}

/// The tooltip of a cell that a finger holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    /// The name of the tool or of the button.
    pub name: String,
    /// The tool has modes, so the tooltip also shows `HOLD_HINT`.
    pub modes: bool,
    pub cell: Rect,
    pub place: Place,
}

/// The flyouts of the iPad layout.
#[derive(Default)]
pub struct Flyouts {
    /// The open flyout.
    pub open: Option<Flyout>,
    /// The flyout in the last frame.
    pub rect: Option<Rect>,
    /// The tooltip of this frame.
    pub tip: Option<Tip>,
    /// The tooltip in the last frame.
    pub tip_rect: Option<Rect>,
    /// A hold on the cell with this name showed a tooltip or opened a
    /// flyout, so the end of the press is not a tap.
    held: Option<String>,
    /// The cells of this frame.
    cells: Vec<(Flyout, Rect)>,
    /// The rows of the flyout in this frame.
    rows: Vec<Rect>,
    /// The submenu of the flyout in this frame.
    pub sub_rect: Option<Rect>,
    /// The submenu in the last frame.
    sub_last: Option<Rect>,
    /// The reason that a tap on an off cell shows. It stays for `WHY_TIME`.
    why: Option<Why>,
}

/// How long the reason of an off cell shows, in seconds.
pub const WHY_TIME: f64 = 3.0;

/// The reason that a tap on an off cell shows, beside the cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Why {
    pub block: Block,
    pub cell: Rect,
    /// The time when the reason goes.
    until: f64,
}

impl Flyouts {
    /// Forgets the cells and the tooltip of the last frame.
    pub fn begin_frame(&mut self) {
        self.cells.clear();
        self.rows.clear();
        self.sub_last = self.sub_rect.take();
        self.rect = None;
        self.tip = None;
        self.tip_rect = None;
    }

    /// Shows why the cell at `cell` is off.
    pub fn tell(&mut self, ctx: &egui::Context, block: Block, cell: Rect) {
        let until = ctx.input(|i| i.time) + WHY_TIME;
        self.why = Some(Why { block, cell, until });
        self.open = None;
        ctx.request_repaint();
    }

    /// The reason that shows now. It goes after `WHY_TIME`, or at a press
    /// on another place.
    pub fn why(&mut self, ctx: &egui::Context) -> Option<Why> {
        let why = self.why?;
        let (time, elsewhere) = ctx.input(|i| {
            let press = i.pointer.any_pressed().then(|| i.pointer.press_origin());
            let elsewhere = press.flatten().is_some_and(|p| !why.cell.contains(p));
            (i.time, elsewhere)
        });
        if time >= why.until || elsewhere {
            self.why = None;
            return None;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(why.until - time));
        Some(why)
    }

    /// Opens the flyout, or closes it when it is open.
    pub fn toggle(&mut self, key: Flyout) {
        self.open = (self.open != Some(key)).then_some(key);
    }
}

/// A tool cell with a mark in its corner. A hold opens the flyout. Returns
/// true for a tap that is not the end of a hold.
#[allow(clippy::too_many_arguments)]
pub fn cell(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    key: Flyout,
    name: &str,
    label: &str,
    icon: Icon,
    active: bool,
    enabled: bool,
) -> bool {
    let cell = widgets::tool_cell_with(ui, controls, name, label, icon, active, enabled, false);
    flyouts.cells.push((key, cell.rect));
    paint_mark(ui, cell.rect, active, enabled);
    hold(ui, flyouts, &cell, name, None, Some(key), Place::Strip)
}

/// A cell of the tool strip: an icon with no name. A hold shows a tooltip
/// with `label`, the name of the tool. For a cell with `modes`, a longer
/// hold opens their flyout and hides the tooltip. Returns true for a tap
/// that is not the end of a hold. With a `block`, the cell is off, and a
/// tap shows the reason.
#[allow(clippy::too_many_arguments)]
pub fn tool(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    modes: Option<Flyout>,
    name: &str,
    label: &str,
    icon: Icon,
    active: bool,
    block: Option<Block>,
) -> bool {
    let enabled = block.is_none();
    let cell = widgets::icon_cell(ui, controls, name, icon, active, enabled);
    if let Some(key) = modes {
        flyouts.cells.push((key, cell.rect));
        paint_mark(ui, cell.rect, active, enabled);
    }
    if let Some(block) = block {
        if widgets::tapped_off(ui, cell.rect) {
            flyouts.tell(ui.ctx(), block, cell.rect);
        }
        return false;
    }
    hold(ui, flyouts, &cell, name, Some(label), modes, Place::Strip)
}

/// An icon button at `rect`. A hold shows a tooltip with `label` at the
/// `place` side of the button. Returns true for a tap. As with the large
/// content viewer of iPadOS, the end of a hold is a tap too.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &egui::Ui,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    rect: Rect,
    (name, label): (&str, &str),
    icon: Icon,
    active: bool,
    enabled: bool,
    place: Place,
) -> bool {
    let cell = widgets::icon_button_at(ui, controls, rect, name, icon, active, enabled);
    hold(ui, flyouts, &cell, name, Some(label), None, place);
    cell.clicked()
}

/// What a press on a cell did.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Press {
    None,
    /// A tap that is not the end of a hold.
    Tap,
    /// The press became a hold of `HOLD_TIME` in this frame.
    Long,
}

/// Follows a press on a cell that shows no tooltip.
pub fn press(ui: &egui::Ui, flyouts: &mut Flyouts, cell: &egui::Response, name: &str) -> Press {
    let was = flyouts.held.as_deref() == Some(name);
    let tapped = hold(ui, flyouts, cell, name, None, None, Place::Strip);
    if !was && flyouts.held.as_deref() == Some(name) {
        Press::Long
    } else if tapped {
        Press::Tap
    } else {
        Press::None
    }
}

/// Follows a press on a cell. With a `label`, a hold of `HOLD_TIME` shows
/// the tooltip, and a hold of `MODES_TIME` opens the flyout of `modes`.
/// With no label, a hold of `HOLD_TIME` opens the flyout. Returns true for
/// a tap that is not the end of a hold.
fn hold(
    ui: &egui::Ui,
    flyouts: &mut Flyouts,
    cell: &egui::Response,
    name: &str,
    label: Option<&str>,
    modes: Option<Flyout>,
    place: Place,
) -> bool {
    let held = flyouts.held.as_deref() == Some(name);
    let tapped = cell.clicked() && !held;
    // A press that is too long for a click no longer counts as a press on
    // a control that takes clicks only, so a held press is followed here.
    let still = held
        && ui.input(|i| {
            i.pointer.primary_down()
                && i.pointer
                    .press_origin()
                    .is_some_and(|p| cell.rect.contains(p))
        });
    if !cell.is_pointer_button_down_on() && !still {
        if held {
            flyouts.held = None;
        }
        return tapped;
    }
    let press = ui.input(|i| {
        let (start, origin) = (i.pointer.press_start_time()?, i.pointer.press_origin()?);
        let pos = i.pointer.interact_pos()?;
        Some((i.time - start, origin.distance(pos)))
    });
    let Some((time, _)) = press.filter(|&(_, moved)| moved <= HOLD_SLOP) else {
        return tapped;
    };
    let open_at = if label.is_some() {
        MODES_TIME
    } else {
        HOLD_TIME
    };
    let wait = |until: f64| {
        let wait = std::time::Duration::from_secs_f64((until - time).max(0.0));
        ui.ctx().request_repaint_after(wait);
    };
    if time < HOLD_TIME {
        wait(HOLD_TIME);
        return tapped;
    }
    if !held {
        flyouts.held = Some(name.to_owned());
        ui.ctx().request_repaint();
    }
    match (modes, label) {
        (Some(key), _) if time >= open_at => flyouts.open = Some(key),
        (modes, Some(label)) => {
            flyouts.tip = Some(Tip {
                name: label.to_owned(),
                modes: modes.is_some(),
                cell: cell.rect,
                place,
            });
            if modes.is_some() {
                wait(open_at);
            }
        }
        _ => {}
    }
    tapped
}

/// The width of the space between a tooltip and the tool strip.
const TIP_GAP: f32 = 8.0;
/// The height of a tooltip.
const TIP_HEIGHT: f32 = 40.0;

/// The tooltip of the held cell or button: at the right of the tool
/// strip, above the strip in the row layout, or above or below a button.
/// With no such cell, the tooltip of a held cell of the controls of the
/// tool column.
pub fn tooltip(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    flyouts: &mut Flyouts,
    rects: &Rects,
) {
    let held = widgets::take_hold_label(ctx).map(|(name, cell)| Tip {
        name,
        modes: false,
        cell,
        place: Place::Strip,
    });
    let why = flyouts.why(ctx).map(|why| Tip {
        name: why.block.text().to_owned(),
        modes: false,
        cell: why.cell,
        place: Place::Strip,
    });
    let Some(tip) = flyouts.tip.clone().or(held).or(why) else {
        return;
    };
    let width = |text: &str, font: egui::FontId| {
        let galley =
            ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, theme::text_color()));
        galley.size().x.ceil()
    };
    let name = width(&tip.name, theme::body());
    let hint = if tip.modes {
        10.0 + width(HOLD_HINT, theme::hint())
    } else {
        0.0
    };
    let size = vec2(14.0 + name + hint + 14.0, TIP_HEIGHT);
    let screen = rects.screen.shrink2(vec2(geometry::MARGIN, 0.0));
    let centered = |y: f32| {
        let left = (tip.cell.center().x - size.x / 2.0)
            .min(screen.right() - size.x)
            .max(screen.left());
        Rect::from_min_size(pos2(left, y), size)
    };
    let rect = match tip.place {
        Place::Strip if rects.row => {
            centered(rects.bar.unwrap_or(rects.tools).top() - TIP_GAP - size.y)
        }
        // The tooltip of a cell of the rail is at the left of the rail.
        Place::Strip if rects.rail => {
            let min = pos2(
                rects.tools.left() - TIP_GAP - size.x,
                tip.cell.center().y - size.y / 2.0,
            );
            Rect::from_min_size(min, size)
        }
        Place::Strip => {
            let min = pos2(
                rects.tools.right() + TIP_GAP,
                tip.cell.center().y - size.y / 2.0,
            );
            Rect::from_min_size(min, size)
        }
        Place::Above => centered(tip.cell.top() - TIP_GAP - size.y),
        Place::Below => centered(tip.cell.bottom() + TIP_GAP),
    };
    let rect = geometry::off_fold(rect, tip.cell, rects.fold, rects.screen);
    flyouts.tip_rect = Some(rect);
    let radius = theme::CARD_RADIUS.into();
    widgets::card(
        ctx,
        backdrop,
        "pad-tooltip",
        rect,
        Order::Tooltip,
        radius,
        |ui| {
            let painter = ui.painter();
            let at = pos2(rect.left() + 14.0, rect.center().y);
            painter.text(
                at,
                Align2::LEFT_CENTER,
                &tip.name,
                theme::body(),
                theme::text_color(),
            );
            if tip.modes {
                let at = at + vec2(name + 10.0, 0.0);
                painter.text(
                    at,
                    Align2::LEFT_CENTER,
                    HOLD_HINT,
                    theme::hint(),
                    theme::mute(),
                );
            }
        },
    );
}

/// The mark in the corner of a cell with a flyout. On glass cards, the
/// highlight of the cell is a circle, and the mark is inside it.
fn paint_mark(ui: &egui::Ui, cell: Rect, active: bool, enabled: bool) {
    let color = widgets::fade(
        if active {
            theme::text_color()
        } else {
            theme::mute()
        },
        enabled,
    );
    let corner = match widgets::is_glass(ui.ctx()) {
        true => cell.center() + vec2(12.0, 12.0),
        false => cell.right_bottom() - vec2(6.0, 6.0),
    };
    let points = vec![corner, corner - vec2(6.0, 0.0), corner - vec2(0.0, 6.0)];
    let shape = egui::Shape::convex_polygon(points, color, egui::Stroke::NONE);
    ui.painter().add(shape);
}

/// The room of a card that a cell opens beside it.
#[derive(Copy, Clone)]
pub enum Room<'a> {
    /// The places of the iPad layout.
    Pad(&'a Rects),
    /// Beside the rail of the desktop layout.
    Desk(crate::ui::desk::rail::Room),
}

impl Room<'_> {
    /// The cards of the room are the menus of the desktop layout.
    pub fn desk(&self) -> bool {
        matches!(self, Room::Desk(_))
    }

    /// The height of a row of a card.
    pub fn row(&self) -> f32 {
        match self {
            Room::Pad(_) => panel_row(),
            Room::Desk(_) => widgets::MENU_ITEM,
        }
    }

    /// The space between the edge of a card and its rows.
    pub fn inset(&self) -> egui::Vec2 {
        match self {
            Room::Pad(_) => widgets::menu_inset(),
            Room::Desk(_) => egui::Vec2::splat(widgets::MENU_PAD),
        }
    }

    /// The corner radius of a card.
    pub fn radius(&self) -> egui::CornerRadius {
        match self {
            Room::Pad(_) => theme::CARD_RADIUS.into(),
            Room::Desk(_) => crate::ui::desk::geometry::SURFACE_RADIUS.into(),
        }
    }

    /// Draws the rows of a card in `add`.
    pub fn rows<R>(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        match self {
            Room::Pad(_) => add(ui),
            Room::Desk(_) => widgets::menu_rows(ui, add),
        }
    }
}

impl<'a> From<&'a Rects> for Room<'a> {
    fn from(rects: &'a Rects) -> Room<'a> {
        Room::Pad(rects)
    }
}

/// The open flyout, at the right of the tool column, next to its cell, or
/// above the row of its cell in the row layout. In the desktop layout, it
/// is beside the rail. A tick marks the row of
/// `current`. Returns the row that the user chose. A choice or a press
/// outside the flyout and its cell closes it.
#[allow(clippy::too_many_arguments)]
pub fn show<'a>(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    room: impl Into<Room<'a>>,
    choices: &[Choice],
    current: Option<usize>,
) -> Option<usize> {
    let room = room.into();
    let full = 2.0 * room.inset().y + choices.len() as f32 * room.row();
    let size = vec2(geometry::MODES_WIDTH, full);
    let (key, cell, rect) = frame(ctx, flyouts, room, size)?;
    let mut chosen = None;
    let rows = &mut flyouts.rows;
    let radius = room.radius();
    widgets::card_from(
        ctx,
        backdrop,
        &key.id(),
        rect,
        Order::Foreground,
        radius,
        cell.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(room.inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            // A row highlight reaches past the sides of the rows.
            ui.set_clip_rect(rect.shrink2(vec2(0.0, inner.top() - rect.top())));
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut ui, |ui| {
                    room.rows(ui, |ui| {
                        chosen = list(ui, controls, choices, current, rows);
                    });
                });
        },
    );
    if chosen.is_some() {
        flyouts.open = None;
    }
    chosen
}

/// Places the open flyout with this size: at the right of the tool strip
/// beside its cell, at the left of the rail, or above the row of its cell
/// in the row layout. A press outside the flyout, its cell, and its
/// submenu closes it. Returns the flyout, its cell, and its place.
fn frame(
    ctx: &egui::Context,
    flyouts: &mut Flyouts,
    room: Room,
    size: egui::Vec2,
) -> Option<(Flyout, Rect, Rect)> {
    let key = flyouts.open?;
    let Some(&(_, cell)) = flyouts.cells.iter().find(|(k, _)| *k == key) else {
        flyouts.open = None;
        return None;
    };
    let rect = match room {
        Room::Pad(rects) => pad_place(rects, cell, size),
        Room::Desk(room) => room.beside(cell, size),
    };
    flyouts.rect = Some(rect);
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    let sub = flyouts.sub_last;
    let inside = |pos: egui::Pos2| {
        rect.contains(pos) || cell.contains(pos) || sub.is_some_and(|r| r.contains(pos))
    };
    if pressed.is_some_and(|pos| !inside(pos)) {
        flyouts.open = None;
    }
    Some((key, cell, rect))
}

/// The place of a flyout of `size` for `cell` in the iPad layout.
fn pad_place(rects: &Rects, cell: Rect, size: egui::Vec2) -> Rect {
    let rect = if rects.row {
        // The list is above the card of the tools, so it does not cover
        // the control row.
        let card = rects.bar.unwrap_or(rects.tools);
        let bottom = card.top() - geometry::GAP;
        let size = vec2(size.x, size.y.min(bottom - rects.column_top));
        let screen = rects.screen.shrink2(vec2(geometry::MARGIN, 0.0));
        let left = cell.left().min(screen.right() - size.x).max(screen.left());
        Rect::from_min_size(pos2(left, bottom - size.y), size)
    } else {
        let room = rects.panel_bottom - rects.tools.top();
        let size = vec2(size.x, size.y.min(room));
        let top = cell
            .top()
            .min(rects.panel_bottom - size.y)
            .max(rects.tools.top());
        let x = match rects.rail {
            true => rects.tools.left() - geometry::GAP - size.x,
            false => rects.tools.right() + geometry::GAP,
        };
        Rect::from_min_size(pos2(x, top), size)
    };
    // On a partially folded device, the list is in the part of its cell,
    // and it scrolls if it does not fit.
    let room = Rect::from_x_y_ranges(
        rects.screen.x_range(),
        rects.column_top..=rects.panel_bottom,
    );
    geometry::off_fold(rect, cell, rects.fold, room)
}

/// The open flyout as a column of icon cells, or a row of them in the row
/// layout. The cell of `open` is on, and the cell of `marked` has a dot
/// below its icon. A hold on a cell shows its name. Returns the cell that
/// the user tapped, and a tap leaves the flyout open.
#[allow(clippy::too_many_arguments)]
pub fn icons(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    rects: &Rects,
    choices: &[IconChoice],
    open: Option<usize>,
    marked: Option<usize>,
) -> Option<usize> {
    let cell_size = vec2(geometry::CELL.0, geometry::CELL.1);
    let count = choices.len() as f32;
    let size = match rects.row {
        true => vec2(count * cell_size.x, cell_size.y),
        false => vec2(cell_size.x, count * cell_size.y),
    } + vec2(2.0 * ICONS_INSET, 2.0 * ICONS_INSET);
    let (key, cell, rect) = frame(ctx, flyouts, Room::Pad(rects), size)?;
    let mut chosen = None;
    let radius = theme::CARD_RADIUS.into();
    let origin = cell.center().clamp(rect.min, rect.max);
    widgets::card_from(
        ctx,
        backdrop,
        &key.id(),
        rect,
        Order::Foreground,
        radius,
        origin,
        |ui| {
            for (index, &(label, name, icon)) in choices.iter().enumerate() {
                let step = index as f32;
                let offset = match rects.row {
                    true => vec2(step * cell_size.x, 0.0),
                    false => vec2(0.0, step * cell_size.y),
                };
                let at = rect.min + vec2(ICONS_INSET, ICONS_INSET) + offset;
                let cell = Rect::from_min_size(at, cell_size);
                flyouts.rows.push(cell);
                let on = open == Some(index);
                let names = (name, label);
                if button(
                    ui,
                    controls,
                    flyouts,
                    cell,
                    names,
                    icon,
                    on,
                    true,
                    Place::Above,
                ) {
                    chosen = Some(index);
                }
                if marked == Some(index) {
                    let at = pos2(cell.center().x, cell.center().y + 16.0);
                    ui.painter().circle_filled(at, 2.0, theme::accent());
                }
            }
        },
    );
    chosen
}

/// The submenu of the row `parent` of the open flyout, beside the flyout,
/// with its first row at the height of the parent row. Returns the row
/// that the user chose, and a choice closes the flyout.
#[allow(clippy::too_many_arguments)]
pub fn submenu(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    rects: &Rects,
    parent: usize,
    choices: &[Choice],
    current: Option<usize>,
) -> Option<usize> {
    let key = flyouts.open?;
    let main = flyouts.rect?;
    let row = *flyouts.rows.get(parent)?;
    let inset = widgets::menu_inset();
    let full = 2.0 * inset.y + choices.len() as f32 * panel_row();
    let screen = rects.screen.shrink2(vec2(geometry::MARGIN, 0.0));
    // In the row layout, the submenu is above the flyout.
    if rects.row {
        let bottom = main.top() - geometry::GAP;
        let size = vec2(geometry::MODES_WIDTH, full.min(bottom - rects.column_top));
        let left = (row.center().x - size.x / 2.0)
            .min(screen.right() - size.x)
            .max(screen.left());
        let rect = Rect::from_min_size(pos2(left, bottom - size.y), size);
        return sub_card(
            ctx,
            backdrop,
            controls,
            flyouts,
            (key, parent, row),
            rect,
            choices,
            current,
        );
    }
    let room = rects.panel_bottom - rects.column_top;
    let size = vec2(geometry::MODES_WIDTH, full.min(room));
    let right = main.right() + geometry::GAP;
    let left = main.left() - geometry::GAP - size.x;
    // The submenu is on the far side of the flyout from the tool strip,
    // and on the other side where it does not fit.
    let x = match rects.rail || right + size.x > screen.right() {
        true if left >= screen.left() => left,
        _ => right.min(screen.right() - size.x),
    };
    let top = (row.top() - inset.y)
        .min(rects.panel_bottom - size.y)
        .max(rects.column_top);
    let rect = Rect::from_min_size(pos2(x, top), size);
    sub_card(
        ctx,
        backdrop,
        controls,
        flyouts,
        (key, parent, row),
        rect,
        choices,
        current,
    )
}

/// The card of a submenu at `rect`, for the row `parent` of the flyout
/// `key` at `row`.
#[allow(clippy::too_many_arguments)]
fn sub_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    controls: &mut Controls,
    flyouts: &mut Flyouts,
    (key, parent, row): (Flyout, usize, Rect),
    rect: Rect,
    choices: &[Choice],
    current: Option<usize>,
) -> Option<usize> {
    flyouts.sub_rect = Some(rect);
    let inset = widgets::menu_inset();
    let mut chosen = None;
    let mut rows = Vec::new();
    let id = format!("{}-{parent}", key.id());
    let origin = row.center().clamp(rect.min, rect.max);
    let radius = theme::CARD_RADIUS.into();
    widgets::card_from(
        ctx,
        backdrop,
        &id,
        rect,
        Order::Foreground,
        radius,
        origin,
        |ui| {
            let inner = rect.shrink2(inset);
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            // A row highlight reaches past the sides of the rows.
            ui.set_clip_rect(rect.shrink2(vec2(0.0, inner.top() - rect.top())));
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut ui, |ui| {
                    chosen = list(ui, controls, choices, current, &mut rows);
                });
        },
    );
    if chosen.is_some() {
        flyouts.open = None;
    }
    chosen
}

/// The rows of a flyout. A tick marks the row of `current`. Returns the
/// row that the user chose, and puts the place of each row in `rects`.
fn list(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    choices: &[Choice],
    current: Option<usize>,
    rects: &mut Vec<Rect>,
) -> Option<usize> {
    let mut chosen = None;
    for (index, choice) in choices.iter().enumerate() {
        let (name, enabled) = (choice.name, choice.enabled);
        let row = widgets::text_row(ui, controls, name, 32.0, false, enabled);
        rects.push(row.rect);
        let lead = widgets::row_lead(ui.ctx());
        let at = pos2(row.rect.left() + lead + 11.0, row.rect.center().y);
        let icon_rect = Rect::from_center_size(at, vec2(widgets::ICON, widgets::ICON));
        let color = widgets::fade(theme::text_color(), enabled);
        icons::paint(ui.painter(), icon_rect, choice.icon, widgets::ICON, color);
        if current == Some(index) {
            let tick = Rect::from_center_size(
                pos2(row.rect.right() - lead - 14.0, row.rect.center().y),
                vec2(18.0, 18.0),
            );
            icons::paint(ui.painter(), tick, Icon::Tick, 18.0, theme::accent());
        }
        if row.clicked() {
            chosen = Some(index);
        }
    }
    chosen
}
