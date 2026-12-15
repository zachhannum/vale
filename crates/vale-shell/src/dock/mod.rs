//! The dock: the panes of the panels in one card on the right edge, with
//! their headers, the bars that set their heights, and the handle that sets
//! the width. A long press on a tab opens the menu of its panel. The app
//! owns the panels: their ids, titles, icons, summaries, and bodies.

use std::collections::HashMap;

use eframe::egui::{self, Align2, Order, Pos2, Rect, Sense, Stroke, pos2, vec2};
use eframe::egui_wgpu::wgpu;

use crate::backdrop::{VEIL_BAND, card_shape, marker};
use crate::pad::icons::{self, Icon};
use crate::pad::metrics::{HOLD_SLOP, HOLD_TIME, PAD, ROW, TOUCH};
use crate::pad::widgets::{self, BODY_PAD, Controls, ICON};
use crate::pad::{motion, theme};

pub mod menu;
pub mod model;

pub use model::{
    BAR, Dock, Drop, Group, MAX_WIDTH, MIN_WIDTH, NAMES_WIDTH, PANE_MIN, Pane, PanelId, WIDTH, fit,
};

/// The handle that changes the width of the dock.
pub const DOCK_WIDTH: &str = "Dock width";
/// The height of the part of a bar that takes a drag.
const BAR_TOUCH: f32 = TOUCH;
/// The extra height of the last bar, so its touch area is in the dock.
const FOOT: f32 = (BAR_TOUCH - BAR) / 2.0;
/// The size of the handle at the left edge of the dock.
pub const HANDLE: (f32, f32) = (TOUCH, 120.0);
/// The part of the touch area of the handle in the dock.
const HANDLE_IN: f32 = 20.0;
/// The padding at each side of the name of a tab.
const TAB_PAD: f32 = 12.0;
/// A drag of the width handle this far past the narrowest dock collapses
/// the dock.
pub const COLLAPSE_DRAG: f32 = 40.0;
/// The size of the glass capsule of the handle of the dock.
const GLASS_HANDLE: (f32, f32) = (20.0, 80.0);
/// The space from the dock to the folding region.
const FOLD_GAP: f32 = 8.0;
/// The tab at the right edge that shows a collapsed dock.
pub const SHOW_DOCK: &str = "Show dock";
/// The text of a drag of the width handle that collapses the dock.
pub const HIDE_DOCK: &str = "Hide dock";
/// The touch area of the grip of a collapsed dock.
const EDGE_TAB: (f32, f32) = (TOUCH, 72.0);
/// The distance of the middle of the grip of a hidden dock from the right
/// edge of the screen.
const GRIP_INSET: f32 = 10.0;
/// The row of the menu of a tab that moves the tab to a new pane.
pub const MOVE_TO_NEW_PANE: &str = "Move to new pane";
/// The width of the menu of a tab.
const MENU_WIDTH: f32 = 240.0;
/// The row of the menu of a tab that folds the pane to its header.
pub const COLLAPSE_PANE: &str = "Collapse pane";
/// The row of the menu of a tab that opens a folded pane.
pub const EXPAND_PANE: &str = "Expand pane";
/// The deceleration rate of a scroll view of UIKit. A swipe that ends at a
/// speed coasts on by `speed * COAST` points, as a throw in UIKit does.
const COAST: f32 = 0.998 / (1.0 - 0.998) / 1000.0;
/// The time of the last places of the finger that give the speed of a
/// swipe, in seconds.
const SPEED_TIME: f64 = 0.1;

/// A pull of the grip of a hidden dock to the left. `lock` is the distance
/// of the finger when the drag started, so the dock does not jump by the
/// slop, and `dx` is the distance from there.
#[derive(Clone, Copy, Debug)]
struct Pull {
    lock: f32,
    dx: f32,
}

/// The distance to the left of a pull of the dock from its grip, while the
/// finger is on the screen.
fn pulling(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<Pull>(pull_id())).map(|p| p.dx)
}

fn pull_id() -> egui::Id {
    egui::Id::new("pad-dock-pull")
}

/// What a finger moves in the dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DockDrag<P> {
    /// The pane with this index, by the empty part of its header.
    Pane { pane: usize, pos: Pos2 },
    /// A tab, or a pane with one tab.
    Tab { panel: P, pos: Pos2 },
    /// The handle of the width.
    Width,
    /// The whole dock, by a header, sideways to the right. `dx` is the
    /// distance to the right, and `speed` the speed of the finger.
    Swipe { dx: f32, speed: f32 },
}

/// The control name of the empty part of the header of a pane.
pub fn move_name(name: &str) -> String {
    format!("Move {name}")
}

/// The control name of a tab.
pub fn tab_name(name: &str) -> String {
    format!("{name} tab")
}

/// The control name of the chevron at the right of the header of a pane.
pub fn fold_name(name: &str, folded: bool) -> String {
    match folded {
        true => format!("Expand {name}"),
        false => format!("Collapse {name}"),
    }
}

/// The row of the menu of a tab, and the button of a sheet, that close a
/// panel.
pub fn close_name(name: &str) -> String {
    format!("Close {name}")
}

/// The menu of a tab, which a long press opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneMenu<P> {
    pub panel: P,
    /// The tab or the title that the menu points at.
    pub anchor: Rect,
    /// The menu is the menu of a sheet, which has no Move row.
    sheet: bool,
    /// The press that opened the menu goes on. Its release is not a tap.
    held: bool,
}

/// The places of a pane in the last frame, for a drop.
struct Placed {
    rect: Rect,
    /// The part of the header that holds the tabs.
    tabs: Rect,
    /// The middle of each tab, along the header.
    centers: Vec<f32>,
}

/// Where a pane shows: in the dock, or as the sheet of a compact screen.
/// The sheet is one pane with the panels of all panes as its tabs, and a
/// Close button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneMode {
    Dock,
    Sheet,
}

/// What the user did with the header of a pane.
pub struct HeaderOut<P> {
    /// The Close button of a sheet.
    pub close: bool,
    /// The chevron, or the title of a pane with one tab, folds or opens
    /// the pane.
    pub fold: bool,
    /// The tab that the user chose.
    pub focus: Option<usize>,
    /// The empty part of the header.
    pub bar: Option<egui::Response>,
    /// The tabs of a sheet, which move the sheet with a drag.
    pub tab_drags: Vec<egui::Response>,
    /// A drag of a tab, or of the header, that started or that ended.
    drag: Option<(DockDrag<P>, DragPhase)>,
    tabs: Rect,
    centers: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum DragPhase {
    Moving,
    Stopped,
}

/// The state of the dock on the screen, which the app does not save.
#[derive(Clone, Debug)]
pub struct DockUi<P> {
    /// What the dock does with a finger in the last frame.
    pub drag: Option<DockDrag<P>>,
    /// The dock in the last frame.
    pub rect: Option<Rect>,
    /// The open menu of a tab.
    pub menu: Option<PaneMenu<P>>,
    /// The width of the dock at the start of a drag of the width handle,
    /// and the width that the drag asks for, which can be below the
    /// narrowest dock.
    pub width_drag: Option<(f32, f32)>,
    /// The height of the contents of each page, by the key of the page.
    pub heights: HashMap<&'static str, f32>,
    /// The key of a page that opens at the top in the next frame.
    pub scroll_top: Option<&'static str>,
    /// The dock is away for a moment: it slides off the edge as a hidden
    /// dock does, with no grip, and keeps its state.
    pub away: bool,
}

impl<P> Default for DockUi<P> {
    fn default() -> DockUi<P> {
        DockUi {
            drag: None,
            rect: None,
            menu: None,
            width_drag: None,
            heights: HashMap::new(),
            scroll_top: None,
            away: false,
        }
    }
}

/// What a tap on the button with this name does.
pub type ButtonAction<H> = Box<dyn FnOnce(&mut H, &'static str)>;

/// The icon buttons of a page, with their names, and what a tap on one of
/// them does. A first page shows them in the header of a pane with one
/// tab, and else at the right of the back row.
pub struct PageButtons<H> {
    pub buttons: Vec<(&'static str, Icon)>,
    pub act: ButtonAction<H>,
}

/// The page of a panel that its pane shows, with the parts of its header.
pub struct Head<H: DockHost> {
    /// The name of the page. The dock keeps the height of the page under
    /// this name.
    pub key: &'static str,
    pub panel: H::Panel,
    /// The title of the page in its back row.
    pub title: String,
    /// The name of the page that the back button opens. `None`: the page
    /// is the first page of the panel, with no back row.
    pub back: Option<String>,
    /// The action button of the header: its name, its icon, and its state.
    pub action: Option<(&'static str, Icon, bool)>,
    pub scroll: egui::scroll_area::ScrollSource,
    /// The text at the right of the title of a pane with one tab, which
    /// says what the panel shows while its pane is collapsed.
    pub summary: Option<String>,
    pub buttons: Option<PageButtons<H>>,
    /// The parts of the page that the app keeps.
    pub page: H::Page,
}

impl<H: DockHost> Head<H> {
    /// The first page of a panel, with no back row and no buttons.
    pub fn new(key: &'static str, panel: H::Panel, page: H::Page) -> Head<H> {
        Head {
            key,
            panel,
            title: String::new(),
            back: None,
            action: None,
            scroll: egui::scroll_area::ScrollSource::default(),
            summary: None,
            buttons: None,
            page,
        }
    }
}

/// The app that owns the panels of a dock.
pub trait DockHost: Sized + 'static {
    /// The id of a panel.
    type Panel: PanelId;
    /// The parts of a page of a panel that the app keeps in its head.
    type Page;

    fn dock(&self) -> &Dock<Self::Panel>;
    fn dock_mut(&mut self) -> &mut Dock<Self::Panel>;
    fn dock_ui(&self) -> &DockUi<Self::Panel>;
    fn dock_ui_mut(&mut self) -> &mut DockUi<Self::Panel>;

    /// The title of a panel in its header and its tab.
    fn title(&self, panel: Self::Panel) -> String;
    fn icon(&self, panel: Self::Panel) -> Icon;
    /// The page that a panel shows.
    fn head(&mut self, panel: Self::Panel) -> Head<Self>;
    /// The body of a page, which scrolls.
    fn body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head<Self>);

    /// The rows of a page between its header and its body, which do not
    /// scroll.
    fn top(&mut self, _ui: &mut egui::Ui, _controls: &mut Controls, _head: &mut Head<Self>) {}
    /// A tap on the back button of a page.
    fn back(&mut self, _head: &mut Head<Self>) {}
    /// The action button of a page in this frame.
    fn action(&mut self, _head: &Head<Self>, _button: &egui::Response) {}
    /// More buttons in the header of a page, from the right. `slot` gives
    /// the place of the next button.
    fn header_buttons(
        &mut self,
        _ui: &mut egui::Ui,
        _controls: &mut Controls,
        _head: &Head<Self>,
        _slot: &mut dyn FnMut() -> Rect,
    ) {
    }
    /// Closes a panel at the request of the user.
    fn close(&mut self, panel: Self::Panel) {
        self.dock_mut().close(panel);
    }
    /// The place of the pane of an open panel in this frame.
    fn placed(&mut self, _panel: Self::Panel, _rect: Rect) {}
    /// A popover `width` points wide at `anchor`, with `contents`. Returns
    /// true if the user pressed outside it.
    fn popover(
        &self,
        ctx: &egui::Context,
        key: &str,
        anchor: Rect,
        width: f32,
        contents: &mut dyn FnMut(&mut egui::Ui),
    ) -> bool;
    /// The format of the backdrop of the glass cards.
    fn backdrop(&self) -> Option<wgpu::TextureFormat> {
        None
    }
    /// A number that keeps the springs of each dock of the app apart.
    fn salt(&self) -> u64 {
        0
    }
    /// The bodies do not scroll in this frame, for a drag in a body.
    fn scroll_locked(&self, _ctx: &egui::Context) -> bool {
        false
    }
    /// Writes a line to the log of the app.
    fn log(&self, _text: &str) {}
}

/// The places on the screen that the dock uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockArea {
    pub screen: Rect,
    /// The room of the dock, at the right edge.
    pub dock: Rect,
    /// The width of the band of the system at the left edge of the screen.
    pub band_left: f32,
    /// The width of the band of the system at the right edge of the screen.
    pub band_right: f32,
    /// The folding region of a partially folded device.
    pub fold: Option<Rect>,
    /// The left end of the space that the dock can take.
    pub column_right: f32,
}

impl DockArea {
    /// The distance that the dock slides to leave the screen: its width,
    /// and the margin at its right.
    pub fn travel(&self) -> f32 {
        self.screen.right() - self.dock.left()
    }

    /// The part of a card that holds its controls: a card that touches a
    /// side edge of the screen leaves out the band of the system there.
    pub fn content(&self, rect: Rect) -> Rect {
        edge_content(rect, self.screen, self.band_left, self.band_right)
    }
}

/// The corners of a card that touches a side edge of `screen`. Only the
/// inner corners are round.
pub fn edge_radius(rect: Rect, screen: Rect) -> egui::CornerRadius {
    let r = theme::CARD_RADIUS as u8;
    let left = if rect.left() <= screen.left() { 0 } else { r };
    let right = if rect.right() >= screen.right() { 0 } else { r };
    egui::CornerRadius {
        nw: left,
        sw: left,
        ne: right,
        se: right,
    }
}

/// The part of a card that holds its controls: a card that touches a side
/// edge of `screen` leaves out the band of the system at that edge, `left`
/// or `right` points wide.
pub fn edge_content(rect: Rect, screen: Rect, left: f32, right: f32) -> Rect {
    let mut inner = rect;
    if rect.left() <= screen.left() {
        inner.min.x += left;
    }
    if rect.right() >= screen.right() {
        inner.max.x -= right;
    }
    inner
}

/// The dock at the right edge, and the grip of a collapsed dock unless
/// `grip` is false. Returns true if the dock is on the screen.
pub fn show<H: DockHost>(
    ctx: &egui::Context,
    host: &mut H,
    controls: &mut Controls,
    area: &DockArea,
    grip: bool,
) -> bool {
    if !begin(ctx, host) {
        return false;
    }
    let away = host.dock_ui().away;
    if away {
        host.dock_ui_mut().menu = None;
    } else {
        track_swipe(ctx, host, area.travel());
    }
    let slide = slide(ctx, host, area.travel());
    if slide < 1.0 {
        show_dock(ctx, host, controls, area, slide);
    }
    if host.dock().collapsed {
        host.dock_ui_mut().menu = None;
        if grip && !away {
            edge_tab(ctx, host, controls, area, slide);
        }
    }
    pane_menu(ctx, host, controls);
    slide < 1.0
}

/// The start of a frame of the dock. Returns false if the dock has no
/// panes.
pub fn begin<H: DockHost>(ctx: &egui::Context, host: &mut H) -> bool {
    host.dock_ui_mut().rect = None;
    if let Some(menu) = &mut host.dock_ui_mut().menu
        && !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
    {
        menu.held = false;
    }
    if host.dock().panes.is_empty() {
        let ui = host.dock_ui_mut();
        ui.drag = None;
        ui.menu = None;
        return false;
    }
    true
}

/// How far the dock is off the right edge, from 0 on the screen to 1 off
/// it. During a swipe, the dock moves with the finger, and after the swipe
/// it springs on from there with the speed of the finger. A dock that is
/// away slides off. `width` is the width of the dock.
fn slide<H: DockHost>(ctx: &egui::Context, host: &H, width: f32) -> f32 {
    let id = slide_id(host);
    if host.dock_ui().away {
        return motion::value(ctx, id, 1.0, motion::SNAPPY);
    }
    let collapsed = host.dock().collapsed;
    if let Some(DockDrag::Swipe { dx, .. }) = host.dock_ui().drag {
        // The header stays under the finger, so the dock keeps the drag.
        let at = swipe_at(dx, width);
        motion::set(ctx, id, at);
        return at;
    }
    if let Some(dx) = pulling(ctx) {
        let at = pull_at(dx, width);
        motion::set(ctx, id, at);
        return at;
    }
    motion::value(ctx, id, f32::from(u8::from(collapsed)), motion::SNAPPY)
}

/// A distance `over` past the end of a drag, as the finger moves it. The
/// distance shrinks more the farther it goes, as a scroll view of UIKit
/// does past its end. `range` is the size of the view.
fn rubber(over: f32, range: f32) -> f32 {
    let range = range.max(1.0);
    (1.0 - 1.0 / (over.max(0.0) * 0.55 / range + 1.0)) * range
}

/// The slide of a dock `width` points wide during a swipe of `dx` points
/// to the right. A swipe to the left pulls against the edge of the screen.
fn swipe_at(dx: f32, width: f32) -> f32 {
    let x = if dx < 0.0 { -rubber(-dx, width) } else { dx };
    (x / width.max(1.0)).min(1.0)
}

/// The slide of a dock `width` points wide during a pull of `dx` points to
/// the left from the edge tab.
fn pull_at(dx: f32, width: f32) -> f32 {
    let x = if dx > width {
        width + rubber(dx - width, width)
    } else {
        dx
    };
    (1.0 - x / width.max(1.0)).min(1.0)
}

/// The heights of the panes on the screen. Each one follows the height of
/// its pane on a spring, so the panes move when a panel opens, closes, or
/// folds. A new pane grows from zero. During a drag of a bar, the heights
/// follow the finger.
fn shown_heights<H: DockHost>(
    ctx: &egui::Context,
    host: &H,
    heights: &[f32],
    folded: &[bool],
) -> Vec<f32> {
    let pass = ctx.cumulative_pass_nr();
    let resized: Option<u64> = ctx.data(|d| d.get_temp(resize_id()));
    let resizing = resized.is_some_and(|p| p + 2 >= pass);
    let workspace = host.salt();
    (host.dock().panes.iter().zip(heights).zip(folded))
        .map(|((pane, &height), &folded)| {
            let target = if folded { ROW } else { height };
            let id = egui::Id::new(("pad-pane-height", workspace, pane.tabs[0]));
            if resizing {
                motion::set(ctx, id, target);
                return target;
            }
            motion::points_from(ctx, id, 0.0, target, motion::SNAPPY).max(0.0)
        })
        .collect()
}

/// The pass of the last drag of a bar of the dock.
fn resize_id() -> egui::Id {
    egui::Id::new("pad-dock-resize")
}

/// The spring of the slide of the dock.
fn slide_id<H: DockHost>(host: &H) -> egui::Id {
    egui::Id::new(("pad-dock-slide", host.salt()))
}

/// The tab at the middle of the right edge that shows a collapsed dock,
/// with a tap or a drag to the left.
fn edge_tab<H: DockHost>(
    ctx: &egui::Context,
    host: &mut H,
    controls: &mut Controls,
    area: &DockArea,
    slide: f32,
) {
    let right = area.screen.right() - area.band_right;
    // The grip is at the height that it had on the dock.
    let y: f32 = ctx
        .data(|d| d.get_temp(handle_y_id()))
        .unwrap_or(area.dock.center().y)
        .min(area.dock.bottom() - EDGE_TAB.1 / 2.0)
        .max(area.dock.top() + EDGE_TAB.1 / 2.0);
    let rect = Rect::from_min_size(
        pos2(right - EDGE_TAB.0, y - EDGE_TAB.1 / 2.0),
        vec2(EDGE_TAB.0, EDGE_TAB.1),
    );
    let live = slide >= 1.0;
    let pulled = pulling(ctx).is_some();
    let dock_left = area.dock.left() + slide * area.travel();
    let mut show = false;
    egui::Area::new(egui::Id::new("pad-dock-edge-tab"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain_to(ctx.viewport_rect())
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let mut scratch = Controls::new();
            let controls = if live { &mut *controls } else { &mut scratch };
            let resp = widgets::drag_area(ui, controls, rect, SHOW_DOCK);
            let active = pulled || resp.is_pointer_button_down_on();
            let painter = ui.painter().with_clip_rect(area.screen);
            // While the dock slides away, the dock draws the capsule.
            let alone = slide >= 1.0;
            paint_grip(&painter, pos2(grip_x(dock_left, right), y), active, alone);
            show = live && resp.clicked();
            pull(ui, host, &resp, area.travel());
        });
    if show {
        host.dock_mut().collapsed = false;
    }
}

/// Follows a drag of the grip of a hidden dock. While the drag goes, the
/// dock comes out with the finger. At its end, the dock shows by the rule
/// of `pull_shows`, and else it slides back. `width` is the width of the
/// dock.
fn pull<H: DockHost>(ui: &egui::Ui, host: &mut H, resp: &egui::Response, width: f32) {
    let ctx = ui.ctx();
    let left = ui.input(|i| Some(i.pointer.press_origin()?.x - i.pointer.interact_pos()?.x));
    let kept: Option<Pull> = ctx.data(|d| d.get_temp(pull_id()));
    if resp.dragged()
        && let Some(left) = left
    {
        let mut pull = kept.unwrap_or_else(|| {
            host.log(&format!("dock pull starts at {left:.0} pt"));
            Pull {
                lock: left,
                dx: 0.0,
            }
        });
        pull.dx = left - pull.lock;
        ctx.data_mut(|d| d.insert_temp(pull_id(), pull));
        ctx.request_repaint();
        return;
    }
    let Some(pull) = kept else {
        return;
    };
    ctx.data_mut(|d| d.remove::<Pull>(pull_id()));
    let (dx, speed) = (pull.dx, -ui.input(|i| i.pointer.velocity().x));
    let shows = pull_shows(dx, speed, width);
    if shows {
        host.dock_mut().collapsed = false;
    }
    host.log(&format!(
        "dock pull: {dx:.0} pt at {speed:.0} pt/s of {width:.0} pt, shows {shows}"
    ));
    motion::kick(
        ctx,
        slide_id(host),
        pull_at(dx, width),
        -speed / width.max(1.0),
    );
    ctx.request_repaint();
}

/// The middle of the grip of a dock whose left edge is at `dock_left`. The
/// grip rides on the edge of the dock, and it stops at the right edge of
/// the screen, at `right`, so it stays in view while the dock is hidden.
fn grip_x(dock_left: f32, right: f32) -> f32 {
    dock_left.min(right - GRIP_INSET)
}

/// The menu of a tab after a long press: "Close <panel>", and in a dock
/// pane with more than one tab, "Move to new pane".
pub fn pane_menu<H: DockHost>(ctx: &egui::Context, host: &mut H, controls: &mut Controls) {
    let Some(menu) = host.dock_ui().menu else {
        return;
    };
    let Some((i, _)) = host.dock().find(menu.panel) else {
        host.dock_ui_mut().menu = None;
        return;
    };
    let split = !menu.sheet && host.dock().panes[i].tabs.len() > 1;
    let fold = match host.dock().panes[i].folded {
        true => EXPAND_PANE,
        false => COLLAPSE_PANE,
    };
    let close = close_name(&host.title(menu.panel));
    let (mut closed, mut moved, mut folded) = (false, false, false);
    let outside = host.popover(ctx, "pad-pane-menu", menu.anchor, MENU_WIDTH, &mut |ui| {
        closed = widgets::text_row(ui, controls, &close, 0.0, false, true).clicked();
        if !menu.sheet {
            widgets::popover_divider(ui);
            folded = widgets::text_row(ui, controls, fold, 0.0, false, true).clicked();
        }
        if split {
            moved = widgets::text_row(ui, controls, MOVE_TO_NEW_PANE, 0.0, false, true).clicked();
        }
    });
    if closed {
        host.close(menu.panel);
    }
    if folded {
        host.dock_mut().fold(i);
    }
    if moved {
        host.dock_mut().split_tab(menu.panel);
    }
    if closed || moved || folded || (outside && !menu.held) {
        host.dock_ui_mut().menu = None;
    }
}

/// True if a press on `resp` is a long press: it lasts `HOLD_TIME` and
/// moves no more than `HOLD_SLOP`.
fn long_press(ui: &egui::Ui, resp: &egui::Response) -> bool {
    // The frame of the release is not part of the press.
    if !resp.is_pointer_button_down_on() || !ui.input(|i| i.pointer.primary_down()) {
        return false;
    }
    let press = ui.input(|i| {
        let (start, origin) = (i.pointer.press_start_time()?, i.pointer.press_origin()?);
        let pos = i.pointer.interact_pos()?;
        Some((i.time - start, origin.distance(pos)))
    });
    match press {
        Some((time, moved)) if moved <= HOLD_SLOP && time >= HOLD_TIME => true,
        Some((time, moved)) if moved <= HOLD_SLOP => {
            let wait = std::time::Duration::from_secs_f64(HOLD_TIME - time);
            ui.ctx().request_repaint_after(wait);
            false
        }
        _ => false,
    }
}

fn show_dock<H: DockHost>(
    ctx: &egui::Context,
    host: &mut H,
    controls: &mut Controls,
    area: &DockArea,
    slide: f32,
) {
    let room = area.dock;
    host.dock_mut().keep_in(room.height());
    let mut heads: Vec<Head<H>> = (0..host.dock().panes.len())
        .map(|i| {
            let panel = host.dock().panes[i].panel();
            host.head(panel)
        })
        .collect();
    // A pane shows its content, up to the height that the user gave it.
    // A folded pane shows only its header.
    let natural: Vec<f32> = (heads.iter().zip(&host.dock().panes))
        .map(|(head, pane)| match pane.folded {
            true => ROW,
            false => (host.dock_ui().heights.get(head.key).copied()).unwrap_or(room.height()),
        })
        .collect();
    let folded: Vec<bool> = host.dock().panes.iter().map(|p| p.folded).collect();
    let wanted: Vec<f32> = (host.dock().panes.iter().zip(&natural))
        .map(|(pane, &natural)| pane.height.map_or(natural, |h| h.min(natural)))
        .collect();
    let space = room.height() - FOOT;
    let heights = fit(&wanted, space);
    let shown = shown_heights(ctx, host, &heights, &folded);
    let total = shown.iter().sum::<f32>() + BAR * shown.len() as f32 + FOOT;
    let rect = Rect::from_min_size(room.min, vec2(room.width(), total.min(room.height())));
    // A collapsing dock slides off the right edge. Where the spring of the
    // slide springs past the place of the dock, the dock grows to the left
    // and keeps its right side, so that a dock at the edge keeps its
    // square corners there.
    let shift = (slide * area.travel()).round();
    let mut rect = rect.translate(vec2(shift.max(0.0), 0.0));
    rect.min.x += shift.min(0.0);
    ctx.data_mut(|d| d.insert_temp(handle_y_id(), rect.center().y));
    let radius = edge_radius(rect, area.screen);
    let names = area.content(rect).width() >= NAMES_WIDTH;
    let backdrop = host.backdrop();
    let mut placed = Vec::new();
    let mut drag = None;
    let mut bars = Vec::new();
    let mut actions: Vec<(usize, HeaderOut<H::Panel>)> = Vec::new();
    // On glass, the handle is a part of the dock: a capsule on its left
    // edge that joins the dock with a smooth outline.
    let right = area.screen.right() - area.band_right;
    let handle = widgets::is_glass(ctx).then(|| {
        let center = pos2(grip_x(rect.left(), right), rect.center().y);
        Rect::from_center_size(center, vec2(GLASS_HANDLE.0, GLASS_HANDLE.1))
    });
    widgets::card_with_blob(
        ctx,
        backdrop,
        "pad-dock",
        rect,
        Order::Middle,
        radius,
        handle,
        |ui| {
            let mut top = rect.top();
            for (i, head) in heads.iter_mut().enumerate() {
                let pane_rect =
                    Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), shown[i]));
                let inner = area.content(pane_rect);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min))
                        .id_salt(("pad-pane", i)),
                );
                child.set_clip_rect(inner.intersect(rect));
                let out = pane(&mut child, host, controls, i, head, inner, names);
                placed.push(Placed {
                    rect: pane_rect,
                    tabs: out.tabs,
                    centers: out.centers.clone(),
                });
                host.placed(head.panel, pane_rect);
                if out.drag.is_some() {
                    drag = out.drag;
                }
                actions.push((i, out));
                // Each pane has a bar below it that sets its height.
                let bar = Rect::from_min_size(
                    pos2(rect.left(), pane_rect.bottom()),
                    vec2(rect.width(), BAR),
                );
                bars.push(bar);
                top = bar.bottom();
            }
            // The bars take a drag after the panes, so they win at the edges.
            let last = bars.len().saturating_sub(1);
            for (i, bar) in bars.iter().enumerate() {
                let line = area.content(*bar);
                if i < last {
                    ui.painter().hline(
                        line.x_range(),
                        bar.center().y,
                        Stroke::new(1.0, theme::divider()),
                    );
                }
                // The bar of a folded pane does not change its height.
                if folded[i] {
                    continue;
                }
                let pill = Rect::from_center_size(bar.center(), vec2(36.0, 4.0));
                let pill = pill.translate(vec2((line.center().x - bar.center().x).round(), 0.0));
                let touch = Rect::from_center_size(bar.center(), vec2(bar.width(), BAR_TOUCH));
                let sense = Sense::click_and_drag();
                let resp = ui.interact(touch, ui.id().with(("pad-bar", i)), sense);
                let color = if resp.dragged() {
                    theme::accent()
                } else {
                    theme::mute().gamma_multiply(0.6)
                };
                ui.painter().rect_filled(pill, theme::capsule(pill), color);
                if resp.dragged() && resp.drag_delta().y != 0.0 {
                    let delta = resp.drag_delta().y;
                    let dock = host.dock_mut();
                    dock.resize(i, delta, &heights, &natural, space);
                    let pass = ctx.cumulative_pass_nr();
                    ctx.data_mut(|d| d.insert_temp(resize_id(), pass));
                    ctx.request_repaint();
                }
                if resp.double_clicked() {
                    let dock = host.dock_mut();
                    dock.grow(i, &heights, &natural, space);
                }
            }
        },
    );
    // The headers take the press of a swipe in the next frame.
    let headers: Vec<Rect> = (placed.iter())
        .map(|p| Rect::from_min_size(p.rect.min, vec2(p.rect.width(), ROW)))
        .collect();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(HEADERS), headers));
    if !host.dock().collapsed && !host.dock_ui().away {
        host.dock_ui_mut().rect = Some(rect);
    }
    for (i, out) in actions.into_iter().rev() {
        if let Some(tab) = out.focus {
            host.dock_mut().tap_tab(i, tab);
        }
        if out.fold {
            host.dock_mut().fold(i);
        }
    }
    match drag {
        Some((drag, DragPhase::Moving)) => {
            host.dock_ui_mut().drag = Some(drag);
            paint_drop(ctx, host, rect, &placed, drag);
            ctx.request_repaint();
        }
        // A drag that did not move is no drop.
        Some((_, DragPhase::Stopped)) if host.dock_ui().drag.is_none() => {}
        Some((drag, DragPhase::Stopped)) => {
            // The finger is gone at the end of the drag, so the drop is at
            // its last place.
            let drag = match (drag, host.dock_ui().drag) {
                (DockDrag::Pane { pane, .. }, Some(DockDrag::Pane { pos, .. })) => {
                    DockDrag::Pane { pane, pos }
                }
                (DockDrag::Tab { panel, .. }, Some(DockDrag::Tab { pos, .. })) => {
                    DockDrag::Tab { panel, pos }
                }
                (drag, _) => drag,
            };
            if let Some(target) = drop_of(host.dock(), rect, &placed, drag) {
                let dock = host.dock_mut();
                match (drag, target) {
                    (DockDrag::Pane { pane, .. }, Target::Gap(at)) => {
                        dock.move_pane(pane, at);
                    }
                    (DockDrag::Tab { panel, .. }, Target::Gap(at)) => {
                        dock.move_tab(panel, Drop::Split { at });
                    }
                    (DockDrag::Tab { panel, .. }, Target::Tabs(pane, index)) => {
                        let drop = Drop::Merge { pane, index };
                        dock.move_tab(panel, drop);
                    }
                    _ => {}
                }
            }
            host.dock_ui_mut().drag = None;
        }
        None if host.dock_ui().drag != Some(DockDrag::Width) => host.dock_ui_mut().drag = None,
        None => {}
    }
}

/// Where a drag ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// The place before the pane with this index.
    Gap(usize),
    /// The tab row of the pane with this index, before the tab with this
    /// index.
    Tabs(usize, usize),
}

/// The target of a drag at its present place. A drop outside the dock
/// does nothing.
fn drop_of<P: PanelId>(
    dock: &Dock<P>,
    rect: Rect,
    placed: &[Placed],
    drag: DockDrag<P>,
) -> Option<Target> {
    let (pos, from) = match drag {
        DockDrag::Pane { pane, pos } => (pos, Some(pane)),
        DockDrag::Tab { panel, pos } => (pos, dock.find(panel).map(|(i, _)| i)),
        DockDrag::Width | DockDrag::Swipe { .. } => return None,
    };
    let area = rect.expand2(vec2(0.0, ROW));
    if !(area.x_range().contains(pos.x) && area.y_range().contains(pos.y)) {
        return None;
    }
    if let DockDrag::Tab { .. } = drag {
        for (i, p) in placed.iter().enumerate() {
            if Some(i) != from && p.tabs.contains(pos) {
                let index = p.centers.iter().filter(|c| **c < pos.x).count();
                return Some(Target::Tabs(i, index));
            }
        }
    }
    let at = placed.iter().filter(|p| p.rect.center().y < pos.y).count();
    Some(Target::Gap(at))
}

/// The ghost of the pane or the tab under the finger, and the line or the
/// outline of its drop target.
fn paint_drop<H: DockHost>(
    ctx: &egui::Context,
    host: &H,
    rect: Rect,
    placed: &[Placed],
    drag: DockDrag<H::Panel>,
) {
    let (pos, name, icon) = match drag {
        DockDrag::Pane { pane, pos } => {
            let panel = host.dock().panes[pane].panel();
            (pos, &host.title(panel), host.icon(panel))
        }
        DockDrag::Tab { panel, pos } => (pos, &host.title(panel), host.icon(panel)),
        DockDrag::Width | DockDrag::Swipe { .. } => return,
    };
    let target = drop_of(host.dock(), rect, placed, drag);
    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        "pad-dock-drop".into(),
    ));
    match target {
        Some(Target::Gap(at)) => {
            let y = match placed.get(at) {
                Some(p) if at == 0 => p.rect.top() + 2.0,
                Some(p) => p.rect.top() - BAR / 2.0,
                None => placed.last().map_or(rect.top(), |p| p.rect.bottom() - 2.0),
            };
            let x = rect.x_range().shrink(BODY_PAD);
            painter.hline(x, y, Stroke::new(3.0, theme::accent()));
        }
        Some(Target::Tabs(i, _)) => {
            let tabs = placed[i].tabs;
            painter.rect_stroke(
                tabs,
                widgets::tab_radius(tabs),
                Stroke::new(2.0, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        None => {}
    }
    let ghost = Rect::from_min_size(pos - vec2(40.0, ROW / 2.0), vec2(220.0, ROW));
    let identity = egui::emath::TSTransform::IDENTITY;
    let radius = theme::capsule(ghost);
    widgets::paint_card(&painter, Order::Foreground, ghost, radius, identity);
    let icon_rect = Rect::from_center_size(
        pos2(ghost.left() + BODY_PAD + ICON / 2.0, ghost.center().y),
        vec2(ICON, ICON),
    );
    icons::paint(&painter, icon_rect, icon, ICON, theme::text_color());
    let at = pos2(icon_rect.right() + 10.0, ghost.center().y);
    painter.text(
        at,
        Align2::LEFT_CENTER,
        name,
        theme::title(),
        theme::text_color(),
    );
}

/// The handle at the middle of the left edge of the dock, and the label of
/// the width during its drag. A card or a menu that covers the place of the
/// handle hides it.
pub fn handle<H: DockHost>(
    ctx: &egui::Context,
    host: &mut H,
    controls: &mut Controls,
    area: &DockArea,
) {
    // The edge tab paints the grip of a hidden dock.
    let Some(dock) = host.dock_ui().rect else {
        return;
    };
    // The touch area of the handle is on the edge of the dock, as the
    // resize handles of iPadOS are, so a finger on the edge takes it. It
    // takes only a drag, so a tap at the left end of a row of a pane still
    // reaches the row.
    let mut rect = Rect::from_min_size(
        pos2(
            dock.left() + HANDLE_IN - HANDLE.0,
            dock.center().y - HANDLE.1 / 2.0,
        ),
        vec2(HANDLE.0, HANDLE.1),
    );
    // At a vertical fold, the handle is at the right of the fold.
    if let Some(fold) = area.fold.filter(|f| f.intersects(rect)) {
        rect = rect.translate(vec2(fold.right() - rect.left(), 0.0));
    }
    let dragging = host.dock_ui().drag == Some(DockDrag::Width);
    // A control on the canvas under the handle hides it. The controls of
    // the dock do not.
    if !dragging
        && controls
            .iter()
            .filter(|c| !dock.contains_rect(c.rect))
            .any(|c| c.rect.intersect(rect).is_positive())
    {
        return;
    }
    let right = area.content(area.dock).right();
    let mut most = right - area.column_right;
    if let Some(fold) = area.fold.filter(|f| f.width() <= f.height()) {
        most = most.min(right - fold.right() - FOLD_GAP);
    }
    let most = most.max(MIN_WIDTH);
    // A touch on the dock brings the dock to the top of its order, so the
    // grip comes back on top in each frame.
    let id = egui::Id::new("pad-dock-handle");
    ctx.move_to_top(egui::LayerId::new(Order::Middle, id));
    egui::Area::new(id)
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain_to(ctx.viewport_rect())
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            let sense = Sense::drag();
            let resp = widgets::hit(ui, controls, rect, DOCK_WIDTH, sense, true, None);
            let active = resp.dragged();
            // The width that the finger asks for, which can be below the
            // narrowest dock.
            if !active {
                // The collapsed dock keeps the width of the start of the
                // drag.
                if let Some((start, width)) = host.dock_ui_mut().width_drag.take()
                    && resp.drag_stopped()
                    && width <= MIN_WIDTH - COLLAPSE_DRAG
                {
                    let dock = host.dock_mut();
                    dock.collapsed = true;
                    dock.width = start;
                }
            }
            let right = area.screen.right() - area.band_right;
            let painter = ui.painter().with_clip_rect(area.screen);
            paint_grip(
                &painter,
                pos2(grip_x(dock.left(), right), rect.center().y),
                active,
                false,
            );
            if active {
                let (start, width) =
                    (host.dock_ui().width_drag).unwrap_or((host.dock().width, host.dock().width));
                let width = width - resp.drag_delta().x;
                host.dock_ui_mut().width_drag = Some((start, width));
                let dock = host.dock_mut();
                dock.set_width(width);
                dock.width = dock.width.min(most);
                host.dock_ui_mut().drag = Some(DockDrag::Width);
                // Past the narrowest dock, a label says that the release
                // hides the dock.
                if width <= MIN_WIDTH - COLLAPSE_DRAG {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        Order::Foreground,
                        "pad-dock-width".into(),
                    ));
                    let galley = painter.layout_no_wrap(
                        HIDE_DOCK.to_owned(),
                        theme::body(),
                        theme::text_color(),
                    );
                    let size = galley.size() + vec2(24.0, 14.0);
                    let label = Rect::from_min_size(
                        pos2(rect.left() - 8.0 - size.x, rect.center().y - size.y / 2.0),
                        size,
                    );
                    let identity = egui::emath::TSTransform::IDENTITY;
                    let radius = theme::capsule(label);
                    widgets::paint_card(&painter, Order::Foreground, label, radius, identity);
                    painter.galley(
                        label.center() - galley.size() / 2.0,
                        galley,
                        theme::text_color(),
                    );
                }
                ctx.request_repaint();
            } else if host.dock_ui().drag == Some(DockDrag::Width) {
                host.dock_ui_mut().drag = None;
            }
        });
}

/// Paints the grip of the width handle at `center`. A grip on a dark
/// capsule shows over a white page and over the dark canvas. On glass,
/// the dock draws the capsule of a grip on the dock, and a grip with
/// `alone` has a glass capsule of its own.
fn paint_grip(painter: &egui::Painter, center: Pos2, active: bool, alone: bool) {
    let ctx = painter.ctx();
    match widgets::backdrop(ctx) {
        Some(format) => {
            if alone {
                let capsule = Rect::from_center_size(center, vec2(GLASS_HANDLE.0, GLASS_HANDLE.1));
                let radius = egui::CornerRadius::same((GLASS_HANDLE.0 / 2.0) as u8);
                painter.add(marker(Order::Middle, capsule));
                painter.add(theme::shadow().as_shape(capsule, radius));
                let pixels = ctx.pixels_per_point();
                painter.add(card_shape(format, capsule, radius, pixels, None));
            }
        }
        None => {
            let capsule = Rect::from_center_size(center, vec2(12.0, 64.0));
            painter.rect_filled(capsule, theme::capsule(capsule), theme::card().to_opaque());
        }
    }
    let pill = Rect::from_center_size(center, vec2(4.0, 48.0));
    let color = if active {
        theme::accent()
    } else {
        theme::text_color()
    };
    painter.rect_filled(pill, theme::capsule(pill), color);
}

/// A pane of the dock: its header, its back row, and its body.
#[allow(clippy::too_many_arguments)]
fn pane<H: DockHost>(
    ui: &mut egui::Ui,
    host: &mut H,
    controls: &mut Controls,
    i: usize,
    head: &mut Head<H>,
    rect: Rect,
    names: bool,
) -> HeaderOut<H::Panel> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), ROW));
    let mut over = Over::new(ui, head.key);
    let out = pane_header(
        &mut over.ui,
        host,
        controls,
        i,
        head,
        header,
        PaneMode::Dock,
        names,
    );
    over.ui.advance_cursor_after_rect(header);
    if !host.dock().panes[i].folded {
        contents(ui, &mut over, host, controls, head, rect.bottom());
    }
    out
}

/// The scroll offset at which the veil shows in full.
const VEIL_FADE_IN: f32 = 12.0;
/// How much of the content the veil hides at the top edge of the pane.
const VEIL_DIM: f32 = 1.0;

/// The fade of the veil at the scroll offset `offset`: 0 at the top of the
/// body, and 1 from `VEIL_FADE_IN`.
pub fn veil_fade(offset: f32) -> f32 {
    (offset / VEIL_FADE_IN).clamp(0.0, 1.0)
}

/// The layer above the body of a pane. It holds the header, the back row,
/// and the rows that do not scroll. The body scrolls up under them, and the
/// veil below them blurs and fades it.
pub struct Over {
    pub ui: egui::Ui,
    /// The place of the fade below the rows without glass.
    gradient: egui::layers::ShapeIdx,
    /// The painter of the layer of the body, and the place of the marker
    /// that starts the layer of the body, before the body.
    body: (egui::Painter, egui::layers::ShapeIdx),
    /// The tag of the layer of the body.
    tag: u32,
    /// The top of the pane.
    top: f32,
    /// The rounded rectangle of the card of the pane.
    card: Option<(Rect, egui::CornerRadius)>,
}

impl Over {
    /// The layer above the body of the pane `key`, in `ui`.
    pub fn new(ui: &mut egui::Ui, key: &'static str) -> Over {
        let ctx = ui.ctx().clone();
        let layer = egui::LayerId::new(ui.layer_id().order, egui::Id::new(("pane-over", key)));
        ctx.set_sublayer(ui.layer_id(), layer);
        if let Some(transform) = ctx.layer_transform_to_global(ui.layer_id()) {
            ctx.set_transform_layer(layer, transform);
        }
        let mut over = ui.new_child(
            egui::UiBuilder::new()
                .layer_id(layer)
                .max_rect(ui.max_rect())
                .layout(egui::Layout::top_down(egui::Align::Min))
                .id_salt(("pane-over", key)),
        );
        over.set_clip_rect(ui.clip_rect());
        over.spacing_mut().item_spacing.y = 0.0;
        let gradient = over.painter().add(egui::Shape::Noop);
        let body = ui.painter().clone();
        let start = body.add(egui::Shape::Noop);
        // The rows take each touch in their place, before the body below
        // them. The place is from the last frame.
        let rows = rows_id(key);
        if let Some(rect) = ctx.data(|d| d.get_temp::<Rect>(rows)) {
            over.interact(rect, rows, Sense::click_and_drag());
        }
        let card = widgets::card_at(&ctx, ui.layer_id(), ui.max_rect().center_top());
        Over {
            card,
            top: ui.max_rect().top(),
            ui: over,
            gradient,
            body: (body, start),
            tag: crate::backdrop::layer_tag(key),
        }
    }

    /// Paints the veil of the body below the rows that end at `rows`, at the
    /// scroll offset `offset`, down to `bottom`. On glass, the body is a
    /// layer, and the veil draws it.
    fn paint_veil(&self, rows: f32, offset: f32, bottom: f32) {
        let fade = veil_fade(offset);
        if fade <= 0.0 {
            return;
        }
        let max = self.ui.max_rect();
        let band = Rect::from_min_max(
            pos2(max.left(), self.top),
            pos2(max.right(), (rows + VEIL_BAND).min(bottom)),
        );
        let ctx = self.ui.ctx();
        if let Some(format) = widgets::backdrop(ctx) {
            let (painter, start) = &self.body;
            let body = Rect::from_x_y_ranges(max.x_range(), self.top..=bottom.max(self.top));
            let body = body.intersect(painter.clip_rect());
            let ppp = ctx.pixels_per_point();
            painter.set(*start, crate::backdrop::layer_start_shape(self.tag, body));
            let shapes = crate::backdrop::veil_shapes(
                format, self.tag, body, band, ppp, fade, VEIL_DIM, self.card,
            );
            for shape in shapes {
                painter.add(shape);
            }
        } else {
            // Without glass, the body ends at the rows, and fades in below
            // them.
            let band = Rect::from_x_y_ranges(band.x_range(), rows..=band.bottom().max(rows));
            let gradient = veil_gradient(band, fade, theme::card());
            self.ui.painter().set(self.gradient, gradient);
        }
    }
}

fn rows_id(key: &'static str) -> egui::Id {
    egui::Id::new(("pane-rows", key))
}

/// The fade of the veil without the glass: `fill` from the top of `band` to
/// none at its bottom.
fn veil_gradient(band: Rect, fade: f32, fill: egui::Color32) -> egui::Shape {
    const STEPS: usize = 12;
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let y = egui::lerp(band.top()..=band.bottom(), t);
        let s = 1.0 - t;
        let alpha = fade * s * s * (3.0 - 2.0 * s);
        let color = fill.gamma_multiply(alpha);
        mesh.colored_vertex(pos2(band.left(), y), color);
        mesh.colored_vertex(pos2(band.right(), y), color);
        if i > 0 {
            let n = (2 * i) as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n + 1, n);
        }
    }
    egui::Shape::mesh(mesh)
}

/// The back row, the rows that do not scroll, and the body of a pane, down
/// to `bottom`. The rows go in `over`, and the body scrolls up under them.
/// Keeps the height of the content.
pub fn contents<H: DockHost>(
    body_ui: &mut egui::Ui,
    over: &mut Over,
    host: &mut H,
    controls: &mut Controls,
    head: &mut Head<H>,
    bottom: f32,
) {
    let ui = &mut over.ui;
    let start = ui.cursor().top();
    if head.back.is_some() || head.buttons.is_some() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let button =
            Rect::from_min_size(pos2(row.left() + PAD, row.top() + PAD), vec2(TOUCH, TOUCH));
        let tap = head.back.as_ref().map(|back| {
            let name = format!("Back to {back}");
            widgets::icon_button_at(ui, controls, button, &name, Icon::Back, false, true)
        });
        let mut right = row.right() - PAD;
        if let Some(page) = head.buttons.take() {
            let mut tapped = None;
            for (name, icon) in page.buttons.iter().rev() {
                let at =
                    Rect::from_min_size(pos2(right - TOUCH, row.top() + PAD), vec2(TOUCH, TOUCH));
                if widgets::icon_button_at(ui, controls, at, name, *icon, false, true).clicked() {
                    tapped = Some(*name);
                }
                right = at.left();
            }
            if let Some(name) = tapped {
                (page.act)(host, name);
            }
        }
        // Without a back row, the row holds only the group buttons of a pane
        // with more than one tab.
        if let Some(tap) = tap {
            let clip = Rect::from_min_max(
                pos2(button.right() + 4.0, row.top()),
                pos2(right, row.bottom()),
            );
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .text(
                    pos2(clip.left(), row.center().y),
                    Align2::LEFT_CENTER,
                    &head.title,
                    theme::title(),
                    theme::text_color(),
                );
            if tap.clicked() {
                host.back(head);
            }
        }
    }
    let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
    let top_start = ui.cursor().top();
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.set_max_height((bottom - ui.cursor().top()).max(0.0));
        host.top(ui, controls, head);
    });
    let fixed = ui.cursor().top() - top_start;
    let rows = ui.cursor().top();
    let rows_rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), over.top..=rows);
    ui.ctx()
        .data_mut(|d| d.insert_temp(rows_id(head.key), rows_rect));
    // The body starts below the rows, which are in the layer `over`.
    let body = Rect::from_x_y_ranges(body_ui.max_rect().x_range(), rows..=bottom.max(rows));
    let ui = &mut body_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let most = body.height();
    // On glass, the body paints up under the rows, to the top of the pane.
    let glass = widgets::backdrop(ui.ctx()).is_some();
    let under = over.top.max(ui.clip_rect().top());
    let scroll = match host.dock_ui().drag {
        Some(_) => egui::scroll_area::ScrollSource::NONE,
        None if host.scroll_locked(ui.ctx()) => egui::scroll_area::ScrollSource::NONE,
        None => head.scroll,
    };
    let mut area = egui::ScrollArea::vertical();
    if host.dock_ui().scroll_top == Some(head.key) {
        host.dock_ui_mut().scroll_top = None;
        area = area.vertical_scroll_offset(0.0);
    }
    widgets::set_cover(ui.ctx(), Some((ui.layer_id(), rows_rect)));
    let out = area
        .id_salt(("pad-pane", head.key))
        .scroll_source(scroll)
        .max_height(most)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            // The scroll area reads the clip of the body at its end, to
            // scroll a control into the part below the rows.
            let clip = ui.clip_rect();
            if glass {
                let top = under.min(clip.top());
                ui.set_clip_rect(Rect::from_x_y_ranges(clip.x_range(), top..=clip.bottom()));
            }
            let margin = egui::Margin {
                left: BODY_PAD as i8,
                right: BODY_PAD as i8,
                top: 0,
                bottom: 10,
            };
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                host.body(ui, controls, head);
            });
            ui.set_clip_rect(clip);
        });
    widgets::set_cover(ui.ctx(), None);
    over.paint_veil(rows, out.state.offset.y, bottom);
    let back = top_start - start;
    let height = ROW + back + fixed + out.content_size.y;
    host.dock_ui_mut().heights.insert(head.key, height);
}

/// The width of a tab, with or without its name.
fn tab_width(ui: &egui::Ui, name: &str, named: bool) -> f32 {
    if !named {
        return TOUCH;
    }
    let galley = ui
        .painter()
        .layout_no_wrap(name.to_owned(), theme::body(), theme::text_color());
    TAB_PAD + ICON + 8.0 + galley.size().x.ceil() + TAB_PAD
}

/// The header of a pane: the title or the tabs, and the action button. A
/// sheet has the Close button too. A long press on a tab or on the title
/// opens the menu of its panel.
#[allow(clippy::too_many_arguments)]
pub fn pane_header<H: DockHost>(
    ui: &mut egui::Ui,
    host: &mut H,
    controls: &mut Controls,
    i: usize,
    head: &mut Head<H>,
    rect: Rect,
    mode: PaneMode,
    names: bool,
) -> HeaderOut<H::Panel> {
    // A sheet is one pane with the panels of all panes as its tabs.
    let dock = host.dock();
    let pane = match mode {
        PaneMode::Sheet => dock.sheet().unwrap_or_else(|| dock.panes[i].clone()),
        PaneMode::Dock => dock.panes[i].clone(),
    };
    let name = &host.title(pane.panel());
    // The press that opened a menu does not choose or move a tab.
    let holding = host.dock_ui().menu.is_some_and(|m| m.held);
    let mut menu = None;
    let button = |x: f32| Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(TOUCH, TOUCH));
    let mut left_of = rect.right() - PAD;
    let mut close = false;
    if mode == PaneMode::Sheet {
        let close_rect = button(left_of - TOUCH);
        left_of = close_rect.left();
        let tap = widgets::icon_button_at(
            ui,
            controls,
            close_rect,
            &close_name(name),
            Icon::Close,
            false,
            true,
        );
        close = tap.clicked();
    }
    if let Some((action, icon, active)) = head.action {
        let at = button(left_of - TOUCH);
        left_of = at.left();
        let resp = widgets::icon_button_at(ui, controls, at, action, icon, active, true);
        host.action(head, &resp);
    }
    let mut slot = || {
        let at = button(left_of - TOUCH);
        left_of = at.left();
        at
    };
    host.header_buttons(ui, controls, head, &mut slot);
    // The chevron of a dock pane points right while the pane is folded, and
    // down while it is open.
    let mut fold = false;
    if mode == PaneMode::Dock {
        let at = button(left_of - TOUCH);
        left_of = at.left();
        let (chevron, icon) = match pane.folded {
            true => (fold_name(name, true), Icon::Open),
            false => (fold_name(name, false), Icon::Down),
        };
        fold = widgets::icon_button_at(ui, controls, at, &chevron, icon, false, true).clicked();
    }
    // A first page with no back row shows its buttons in the header, if the
    // pane has one tab. With more tabs, the buttons get a row of their own.
    if head.back.is_none()
        && pane.tabs.len() == 1
        && let Some(page) = head.buttons.take()
    {
        let mut tapped = None;
        for (name, icon) in page.buttons.iter().rev() {
            let at = button(left_of - TOUCH);
            left_of = at.left();
            if widgets::icon_button_at(ui, controls, at, name, *icon, false, true).clicked() {
                tapped = Some(*name);
            }
        }
        if let Some(name) = tapped {
            (page.act)(host, name);
        }
    }
    let tabs_area = Rect::from_min_max(
        pos2(rect.left() + PAD, rect.top()),
        pos2(left_of, rect.bottom()),
    );
    let drag_sense = Sense::click_and_drag();
    let mut tab_drags = Vec::new();
    let mut focus = None;
    let mut drag = None;
    let mut centers = Vec::new();
    let mut end = tabs_area.left();
    let mut title_rect = tabs_area;
    let painter = ui
        .painter()
        .with_clip_rect(tabs_area.intersect(ui.clip_rect()));
    if pane.tabs.len() == 1 {
        // In a sheet, the icon is on the column of the first control, under
        // the first button of the top row.
        let x = match mode {
            PaneMode::Sheet => PAD + TOUCH / 2.0,
            PaneMode::Dock => BODY_PAD + ICON / 2.0,
        };
        let icon = Rect::from_center_size(pos2(rect.left() + x, rect.center().y), vec2(ICON, ICON));
        icons::paint(&painter, icon, host.icon(pane.panel()), ICON, theme::mute());
        let at = pos2(icon.right() + 10.0, rect.center().y);
        let title = painter.text(
            at,
            Align2::LEFT_CENTER,
            name,
            theme::title(),
            theme::text_color(),
        );
        title_rect = Rect::from_min_max(
            pos2(rect.left(), rect.top() + PAD),
            pos2(title.right().min(left_of), rect.bottom() - PAD),
        );
        if let Some(summary) = &head.summary {
            let at = pos2(left_of - 8.0, rect.center().y);
            let galley = painter.layout_no_wrap(summary.clone(), theme::body(), theme::mute());
            // The summary shows only where it does not cover the title.
            if at.x - galley.size().x > title.right() + 12.0 {
                let min = pos2(at.x - galley.size().x, at.y - galley.size().y / 2.0);
                painter.galley(min, galley, theme::mute());
            }
        }
        centers.push(tabs_area.center().x);
    } else {
        // Tabs that do not fit drop their names: first the names of the
        // tabs behind, then the name of the open tab.
        let labels: Vec<String> = pane.tabs.iter().map(|p| host.title(*p)).collect();
        let total = |names: bool, open: bool| -> f32 {
            (labels.iter().enumerate())
                .map(|(t, l)| tab_width(ui, l, (t == pane.active && open) || names))
                .sum()
        };
        let names = names && total(true, true) <= tabs_area.width();
        let open_name = total(names, true) <= tabs_area.width();
        for (t, panel) in pane.tabs.iter().enumerate() {
            let tab_label = labels[t].as_str();
            let active = t == pane.active;
            let named = (active && open_name) || names;
            let width = tab_width(ui, tab_label, named);
            let tab = Rect::from_min_size(pos2(end, rect.top() + PAD), vec2(width, TOUCH));
            end = tab.right();
            centers.push(tab.center().x);
            let resp = widgets::hit(
                ui,
                controls,
                tab.intersect(tabs_area),
                &tab_name(tab_label),
                drag_sense,
                true,
                Some(active),
            );
            if active {
                let back = tab.shrink(widgets::HIGHLIGHT_INSET);
                let radius = widgets::tab_radius(back);
                painter.rect_filled(back, radius, theme::raise());
            }
            let color = if active {
                theme::text_color()
            } else {
                theme::mute()
            };
            let icon_x = if named {
                tab.left() + TAB_PAD + ICON / 2.0
            } else {
                tab.center().x
            };
            let icon = Rect::from_center_size(pos2(icon_x, tab.center().y), vec2(ICON, ICON));
            icons::paint(&painter, icon, host.icon(*panel), ICON, color);
            if named {
                let at = pos2(icon.right() + 8.0, tab.center().y);
                painter.text(at, Align2::LEFT_CENTER, tab_label, theme::body(), color);
            }
            if holding {
                continue;
            }
            if long_press(ui, &resp) {
                menu = Some((*panel, tab.intersect(tabs_area)));
                continue;
            }
            if resp.clicked() {
                focus = Some(t);
            }
            if mode == PaneMode::Sheet {
                tab_drags.push(resp);
                continue;
            }
            let kind = DockDrag::Tab {
                panel: *panel,
                pos: Pos2::ZERO,
            };
            drag = drag.or_else(|| tab_drag(ui, &resp, kind, host.dock_ui().drag));
        }
    }
    // The empty part of the header. In a pane with one tab, it holds the
    // title too.
    let empty = Rect::from_min_max(
        pos2(end.max(rect.left()), rect.top() + PAD),
        pos2(left_of, rect.bottom() - PAD),
    );
    let empty = if pane.tabs.len() == 1 {
        Rect::from_min_max(pos2(rect.left(), rect.top() + PAD), empty.max)
    } else {
        empty
    };
    let bar = (empty.width() >= TOUCH).then(|| {
        let sense = Sense::click_and_drag();
        widgets::hit(ui, controls, empty, &move_name(name), sense, true, None)
    });
    if let Some(bar) = &bar
        && !holding
    {
        if pane.tabs.len() == 1 && long_press(ui, bar) {
            menu = Some((pane.panel(), title_rect));
        } else if mode == PaneMode::Dock {
            // A tap on the title of a pane with one tab folds or opens it.
            fold |= pane.tabs.len() == 1 && bar.clicked();
            let kind = if pane.tabs.len() == 1 {
                DockDrag::Tab {
                    panel: pane.panel(),
                    pos: Pos2::ZERO,
                }
            } else {
                DockDrag::Pane {
                    pane: i,
                    pos: Pos2::ZERO,
                }
            };
            drag = drag.or_else(|| tab_drag(ui, bar, kind, host.dock_ui().drag));
        }
    }
    if let Some((panel, anchor)) = menu {
        host.dock_ui_mut().menu = Some(PaneMenu {
            panel,
            anchor,
            sheet: mode == PaneMode::Sheet,
            held: true,
        });
        ui.ctx().request_repaint();
    }
    let tabs = Rect::from_min_max(
        tabs_area.min,
        pos2(
            end.max(tabs_area.left() + TOUCH).min(left_of),
            tabs_area.max.y,
        ),
    );
    let tabs = if pane.tabs.len() == 1 {
        tabs_area
    } else {
        tabs
    };
    HeaderOut {
        close,
        fold,
        focus,
        bar: if holding { None } else { bar },
        tab_drags,
        drag,
        tabs,
        centers,
    }
}

/// The drag of a response, with the place of the finger. `now` is the
/// drag of the dock in the last frame. A drag that starts sideways to the
/// right is a swipe of the dock.
fn tab_drag<P: Copy>(
    ui: &egui::Ui,
    resp: &egui::Response,
    kind: DockDrag<P>,
    now: Option<DockDrag<P>>,
) -> Option<(DockDrag<P>, DragPhase)> {
    let delta = ui.input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?));
    // A press that stays in place is no drag, even when it is long.
    let phase = if resp.drag_stopped() {
        DragPhase::Stopped
    } else if resp.dragged() && delta.is_some_and(|d| d.length() > HOLD_SLOP) {
        DragPhase::Moving
    } else {
        return None;
    };
    // A swipe of the dock is no drag of a tab or a pane. `track_swipe`
    // follows it.
    let sideways = delta.is_some_and(|d| d.x > d.y.abs());
    if matches!(now, Some(DockDrag::Swipe { .. })) || (now.is_none() && sideways) {
        return None;
    }
    let pos = ui
        .ctx()
        .pointer_interact_pos()
        .or(resp.interact_pointer_pos())
        .unwrap_or(resp.rect.center());
    let kind = match kind {
        DockDrag::Pane { pane, .. } => DockDrag::Pane { pane, pos },
        DockDrag::Tab { panel, .. } => DockDrag::Tab { panel, pos },
        other => other,
    };
    Some((kind, phase))
}

/// The speed of a swipe, in points per second, from the places of the
/// finger in the last `SPEED_TIME`. Each place is a time and a distance.
/// The places before that time go, but one stays as the start.
fn swipe_speed(places: &mut Vec<(f64, f32)>) -> f32 {
    let Some(&(now, x)) = places.last() else {
        return 0.0;
    };
    let keep = places
        .iter()
        .rposition(|p| now - p.0 >= SPEED_TIME - 1e-6)
        .unwrap_or(0);
    places.drain(..keep);
    let (then, from) = places[0];
    let time = (now - then) as f32;
    if time > 0.0 { (x - from) / time } else { 0.0 }
}

/// The share of the width of the dock that a pull from the grip must reach,
/// with its throw, to show the dock.
const PULL_SHOWS: f32 = 0.3;
/// The speed to the right, in points per second, of a flick back that
/// leaves the dock hidden after a pull.
const FLICK_BACK: f32 = 300.0;

/// A pull of `dx` points from the grip of a hidden dock that ends at
/// `speed` shows a dock `width` points wide if its throw would reach
/// `PULL_SHOWS` of the dock. A flick back to the right leaves it hidden.
fn pull_shows(dx: f32, speed: f32, width: f32) -> bool {
    speed > -FLICK_BACK && dx + speed.max(0.0) * COAST >= width * PULL_SHOWS
}

/// A swipe of `dx` points that ends at `speed` hides a dock `width`
/// points wide if its throw would end past the middle of the dock.
fn swipe_hides(dx: f32, speed: f32, width: f32) -> bool {
    dx + speed.max(0.0) * COAST > width / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_veil_shows_as_the_body_scrolls() {
        assert_eq!(veil_fade(0.0), 0.0);
        assert_eq!(veil_fade(-5.0), 0.0);
        assert_eq!(veil_fade(VEIL_FADE_IN * 0.5), 0.5);
        assert_eq!(veil_fade(VEIL_FADE_IN * 4.0), 1.0);
    }

    #[test]
    fn the_veil_without_glass_fades_from_the_top_of_its_band() {
        let band = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 60.0));
        let egui::Shape::Mesh(mesh) = veil_gradient(band, 1.0, egui::Color32::WHITE) else {
            panic!("not a mesh");
        };
        let top = mesh.vertices.first().unwrap();
        let bottom = mesh.vertices.last().unwrap();
        assert_eq!(top.pos.y, 0.0);
        assert_eq!(bottom.pos.y, 60.0);
        assert_eq!(top.color.a(), 255);
        assert_eq!(bottom.color.a(), 0);
        let half = veil_gradient(band, 0.5, egui::Color32::WHITE);
        let egui::Shape::Mesh(half) = half else {
            panic!("not a mesh");
        };
        assert!(half.vertices[0].color.a() < top.color.a());
    }

    #[test]
    fn the_speed_comes_from_the_last_places_of_the_finger() {
        // A slow start and then a quick end.
        let mut places = vec![(0.0, 0.0), (0.5, 10.0), (0.55, 30.0), (0.6, 60.0)];
        let speed = swipe_speed(&mut places);
        assert!((speed - 500.0).abs() < 1.0, "{speed}");
        assert_eq!(places.len(), 3);
        // One place gives no speed.
        assert_eq!(swipe_speed(&mut vec![(1.0, 5.0)]), 0.0);
    }

    #[test]
    fn a_swipe_past_the_open_dock_pulls_against_the_edge() {
        assert_eq!(swipe_at(170.0, 340.0), 0.5);
        assert_eq!(swipe_at(500.0, 340.0), 1.0);
        let back = swipe_at(-100.0, 340.0);
        assert!(back < 0.0 && back > -100.0 / 340.0, "{back}");
        assert!(swipe_at(-400.0, 340.0) > -0.55);
        // A pull from the edge tab is the mirror of a swipe.
        assert_eq!(pull_at(170.0, 340.0), 0.5);
        assert_eq!(pull_at(-50.0, 340.0), 1.0);
        let far = pull_at(440.0, 340.0);
        assert!(far < 0.0 && far > -100.0 / 340.0, "{far}");
    }

    #[test]
    fn the_grip_rides_the_dock_and_stops_at_the_edge() {
        assert_eq!(grip_x(854.0, 1194.0), 854.0);
        assert_eq!(grip_x(1190.0, 1194.0), 1184.0);
        assert_eq!(grip_x(1194.0, 1194.0), 1184.0);
    }

    #[test]
    fn a_pull_of_a_third_of_the_dock_shows_it() {
        // A slow pull shows the dock past 30 percent of its width.
        assert!(!pull_shows(90.0, 0.0, 340.0));
        assert!(pull_shows(110.0, 0.0, 340.0));
        // A quick short flick coasts on.
        assert!(pull_shows(30.0, 400.0, 340.0));
        // A flick back to the right leaves the dock hidden.
        assert!(!pull_shows(200.0, -600.0, 340.0));
    }

    #[test]
    fn a_throw_past_the_middle_hides_the_dock() {
        // A slow swipe hides the dock past half its width.
        assert!(!swipe_hides(160.0, 0.0, 340.0));
        assert!(swipe_hides(180.0, 0.0, 340.0));
        // A quick short flick coasts on past the middle.
        assert!(swipe_hides(40.0, 600.0, 340.0));
        // A flick back to the left keeps the dock.
        assert!(!swipe_hides(160.0, -600.0, 340.0));
    }
}

/// The key of the places of the headers of the dock in the last frame.
const HEADERS: &str = "pad-dock-headers";

/// The key of the height of the handle of the dock in the last frame that
/// drew the dock.
fn handle_y_id() -> egui::Id {
    egui::Id::new("pad-dock-handle-y")
}

/// A swipe of the dock that a finger makes on a header.
#[derive(Clone, Debug, Default)]
struct SwipeTrack {
    origin: Pos2,
    /// The times and the distances to the right of the finger.
    places: Vec<(f64, f32)>,
    /// `Some(true)` once the finger moved past `HOLD_SLOP` and more to the
    /// right than up or down, `Some(false)` for another way.
    sideways: Option<bool>,
    /// The distance of the finger when the swipe started. The dock moves
    /// from there, so it does not jump by the slop.
    lock: f32,
}

/// Follows a swipe on a header of the dock in the events of the frame, in
/// their order. A quick flick can start, move, and end in one frame, and
/// then egui sees no drag, so the swipe does not wait for one. While the
/// swipe goes, the dock moves with the finger. At its end, the dock hides
/// if a throw from the release would end past the middle of the dock, and
/// else it slides back.
fn track_swipe<H: DockHost>(ctx: &egui::Context, host: &mut H, width: f32) {
    let id = egui::Id::new("pad-dock-swipe");
    let mut track: Option<SwipeTrack> = ctx.data(|d| d.get_temp(id));
    let headers: Vec<Rect> = ctx
        .data(|d| d.get_temp(egui::Id::new(HEADERS)))
        .unwrap_or_default();
    let open = !host.dock().collapsed && host.dock_ui().menu.is_none();
    let (time, events) = ctx.input(|i| (i.time, i.events.clone()));
    let mut end = None;
    for event in events {
        match event {
            egui::Event::PointerButton {
                pos, pressed: true, ..
            } => {
                track = (open && headers.iter().any(|h| h.contains(pos))).then(|| SwipeTrack {
                    origin: pos,
                    places: vec![(time, 0.0)],
                    sideways: None,
                    lock: 0.0,
                });
            }
            egui::Event::PointerMoved(pos) => {
                if let Some(t) = &mut track {
                    let d = pos - t.origin;
                    if t.sideways.is_none() && d.length() > HOLD_SLOP {
                        t.sideways = Some(d.x > d.y.abs());
                        t.lock = d.x;
                        t.places.clear();
                    }
                    t.places.push((time, d.x - t.lock));
                }
            }
            egui::Event::PointerButton {
                pos,
                pressed: false,
                ..
            } => {
                if let Some(t) = &mut track {
                    t.places.push((time, (pos - t.origin).x - t.lock));
                }
                if let Some(mut t) = track.take()
                    && t.sideways == Some(true)
                {
                    let dx = t.places.last().map_or(0.0, |p| p.1);
                    end = Some((dx, swipe_speed(&mut t.places)));
                }
            }
            egui::Event::PointerGone => {
                if let Some(mut t) = track.take()
                    && t.sideways == Some(true)
                {
                    let dx = t.places.last().map_or(0.0, |p| p.1);
                    end = Some((dx, swipe_speed(&mut t.places)));
                }
            }
            _ => {}
        }
    }
    match &mut track {
        Some(t) if t.sideways == Some(true) => {
            let dx = t.places.last().map_or(0.0, |p| p.1);
            let speed = swipe_speed(&mut t.places);
            host.dock_ui_mut().drag = Some(DockDrag::Swipe { dx, speed });
            ctx.request_repaint();
        }
        Some(_) => {}
        None if matches!(host.dock_ui().drag, Some(DockDrag::Swipe { .. })) => {
            host.dock_ui_mut().drag = None;
        }
        None => {}
    }
    ctx.data_mut(|d| match &track {
        Some(t) => {
            d.insert_temp(id, t.clone());
        }
        None => d.remove::<SwipeTrack>(id),
    });
    if let Some((dx, speed)) = end {
        if swipe_hides(dx, speed, width) {
            host.dock_mut().collapsed = true;
            host.dock_ui_mut().menu = None;
        }
        let at = swipe_at(dx, width);
        motion::kick(ctx, slide_id(host), at, speed / width.max(1.0));
        host.dock_ui_mut().drag = None;
        ctx.request_repaint();
    }
}
