//! The window frame and the clear title bar: the window buttons, the button
//! of the left dock, the world menu, the switch between World and Atlas, and
//! the button of the right dock.
//!
//! On macOS, the system draws the window buttons and the corners. On
//! Windows and Linux, the window has no decorations, and the app draws the
//! window buttons and handles the drag and the resize of the window. On
//! Linux, [`super::frame_mask`] also cuts the corners.

use eframe::egui::{
    self, Color32, CursorIcon, FontId, Pos2, Rect, ResizeDirection, Sense, ViewportBuilder,
    ViewportCommand, pos2, vec2,
};
use vale_shell::pad::icons;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::geometry::WINDOW_RADIUS;
use super::{Platform, frame_mask};
use crate::ui::{AppState, Layout, Workspace};

/// The side of a small button of the title bar.
const BUTTON: f32 = 24.0;
/// The gap between the items of the title bar.
const GAP: f32 = 4.0;
/// The width that the traffic lights of macOS take, with their margins.
const TRAFFIC_LIGHTS: f32 = 76.0;
/// The size of a window button on Windows and Linux.
const WINDOW_BUTTON: egui::Vec2 = vec2(44.0, 40.0);
/// The height of a capsule of glass below the controls.
const GROUP: f32 = 32.0;
/// The height of the switch between World and Atlas.
const SWITCH: f32 = 26.0;
/// The size of the text of the world menu.
const WORLD_TEXT: f32 = 13.0;
/// The width of the band at the window edge that starts a resize.
pub const RESIZE_BAND: f32 = 6.0;

/// The names of the controls of the title bar.
pub const LEFT_DOCK: &str = "Left dock";
pub const RIGHT_DOCK: &str = "Right dock";
pub const MENU: &str = "Menu";
pub const WORLD_MENU: &str = "World menu";
pub const WORKSPACES: [&str; 2] = ["World", "Atlas"];
pub const MINIMIZE: &str = "Minimize";
pub const MAXIMIZE: &str = "Maximize";
pub const CLOSE: &str = "Close";

/// The state of the window frame. The menus read the flags and the places
/// of the menu buttons.
#[derive(Default)]
pub struct FrameState {
    /// True in the frame in which the world menu was clicked.
    pub world_menu_clicked: bool,
    /// The place of the world menu in the last frame.
    pub world_menu_rect: Option<Rect>,
    /// True in the frame in which the menu button of Windows and Linux was
    /// clicked.
    pub menu_clicked: bool,
    /// The place of the menu button in the last frame.
    pub menu_rect: Option<Rect>,
}

/// Sets up the window of the layout before it opens.
pub fn setup_viewport(
    builder: ViewportBuilder,
    layout: Layout,
    platform: Platform,
) -> ViewportBuilder {
    if layout != Layout::Desktop {
        return builder;
    }
    match platform {
        Platform::Mac => builder
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_titlebar_buttons_shown(true)
            .with_transparent(true),
        Platform::Win => builder.with_decorations(false),
        Platform::Linux => builder.with_decorations(false).with_transparent(true),
    }
}

/// Sets up the frame after the window opens.
pub fn install(cc: &eframe::CreationContext<'_>, state: &mut AppState) {
    if let Some(render_state) = &cc.wgpu_render_state {
        vale_shell::compile::timed("window frame", || frame_mask::attach(render_state));
    }
    let _ = state;
    #[cfg(target_os = "macos")]
    if state.desk.platform == Platform::Mac {
        super::platform_mac::install(cc);
    }
    #[cfg(target_os = "windows")]
    if state.desk.platform == Platform::Win {
        super::platform_win::install(cc);
    }
}

/// The places of the controls of the title bar in `rect`.
#[derive(Copy, Clone, Debug)]
struct Places {
    menu: Option<Rect>,
    left_dock: Rect,
    world: Rect,
    switch: Rect,
    right_dock: Rect,
}

impl Places {
    /// The capsules of glass below the controls: one below the controls at
    /// the left, and one below the button of the right dock.
    fn groups(&self) -> [Rect; 2] {
        let mut left = self.left_dock.union(self.world).union(self.switch);
        if let Some(menu) = self.menu {
            left = left.union(menu);
        }
        let pad = (GROUP - BUTTON) / 2.0;
        let left = Rect::from_min_max(
            pos2(left.left() - pad, left.center().y - GROUP / 2.0),
            pos2(left.right() + pad, left.center().y + GROUP / 2.0),
        );
        [left, self.right_dock.expand(pad)]
    }
}

fn places(ui: &egui::Ui, platform: Platform, rect: Rect, name: &str) -> Places {
    let mid = rect.center().y;
    let button =
        |left: f32| Rect::from_center_size(pos2(left + BUTTON / 2.0, mid), vec2(BUTTON, BUTTON));
    let (menu, mut x) = match platform {
        Platform::Mac => (None, rect.left() + TRAFFIC_LIGHTS),
        _ => {
            let menu = button(rect.left() + 12.0);
            (Some(menu), menu.right() + GAP)
        }
    };
    let left_dock = button(x);
    x = left_dock.right() + GAP;
    let text = widgets::text_width(ui, name, world_font(ui.ctx()));
    let world = Rect::from_min_size(
        pos2(x, mid - BUTTON / 2.0),
        vec2(6.0 + text + GAP + 16.0 + 8.0, BUTTON),
    );
    x = world.right() + GAP;
    let width = widgets::small_segments_width(ui, &WORKSPACES);
    let switch = Rect::from_min_size(pos2(x, mid - SWITCH / 2.0), vec2(width, SWITCH));
    let right = match platform {
        Platform::Mac => rect.right() - 14.0,
        _ => rect.right() - 3.0 * WINDOW_BUTTON.x - 10.0,
    };
    let right_dock = button(right - BUTTON);
    Places {
        menu,
        left_dock,
        world,
        switch,
        right_dock,
    }
}

fn world_font(ctx: &egui::Context) -> FontId {
    FontId {
        size: theme::text(WORLD_TEXT),
        ..theme::heading(ctx)
    }
}

/// The name of the world: the name of its file.
fn world_name(state: &AppState) -> String {
    state
        .session
        .as_ref()
        .and_then(|s| {
            s.path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Untitled".to_owned())
}

/// Draws the title bar in `rect`.
pub fn draw(ui: &mut egui::Ui, state: &mut AppState, rect: Rect) {
    let ctx = ui.ctx().clone();
    let platform = state.desk.platform;
    let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
    let frame = &mut state.desk.frame;
    frame.world_menu_clicked = false;
    frame.menu_clicked = false;
    let name = world_name(state);
    let places = places(ui, platform, rect, &name);
    let mut controls = Controls::new();
    window_bar(ui, platform, rect, maximized);
    for group in places.groups() {
        super::glass::paint(ui.painter(), group, group.height() / 2.0);
    }
    if let Some(menu) = places.menu {
        let resp = small_button(ui, &mut controls, menu, MENU, Glyph::List);
        let frame = &mut state.desk.frame;
        frame.menu_rect = Some(menu);
        frame.menu_clicked = resp.clicked();
    }

    let docks = &mut state.desk.docks;
    if small_button(
        ui,
        &mut controls,
        places.left_dock,
        LEFT_DOCK,
        Glyph::PanelLeft,
    )
    .clicked()
    {
        docks.left_open = !docks.left_open;
    }
    if small_button(
        ui,
        &mut controls,
        places.right_dock,
        RIGHT_DOCK,
        Glyph::PanelRight,
    )
    .clicked()
    {
        docks.right_open = !docks.right_open;
    }

    let world = world_menu(ui, &mut controls, places.world, &name);
    let frame = &mut state.desk.frame;
    frame.world_menu_rect = Some(places.world);
    frame.world_menu_clicked = world.clicked();

    let active = usize::from(state.workspace == Workspace::Atlas);
    if let Some(chosen) =
        widgets::small_segments(ui, &mut controls, places.switch, &WORKSPACES, active)
    {
        state.workspace = [Workspace::Globe, Workspace::Atlas][chosen];
    }

    window_edges(ui, &mut controls, platform, rect, maximized);
}

/// Draws the title bar of the start screen in `rect`: only the window
/// buttons.
pub fn draw_start(ui: &mut egui::Ui, state: &AppState, rect: Rect) {
    let platform = state.desk.platform;
    let maximized = ui.ctx().input(|i| i.viewport().maximized).unwrap_or(false);
    let mut controls = Controls::new();
    window_bar(ui, platform, rect, maximized);
    window_edges(ui, &mut controls, platform, rect, maximized);
}

/// The empty title bar, which moves the window. It comes first, so each
/// control takes the pointer before it. On a Mac that is not the host, it
/// paints the traffic lights.
fn window_bar(ui: &mut egui::Ui, platform: Platform, rect: Rect, maximized: bool) {
    let bar = ui.interact(rect, ui.id().with("title_bar"), Sense::click_and_drag());
    if platform != Platform::Mac {
        if bar.double_clicked() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if bar.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
    if platform == Platform::Mac && !cfg!(target_os = "macos") {
        paint_traffic_lights(ui, rect);
    }
}

/// The window buttons, the resize edges, and the round corners of the
/// window on Windows and Linux.
fn window_edges(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    platform: Platform,
    rect: Rect,
    maximized: bool,
) {
    let ctx = ui.ctx().clone();
    if platform != Platform::Mac {
        let size = vec2(3.0 * WINDOW_BUTTON.x, WINDOW_BUTTON.y);
        let buttons = Rect::from_min_size(pos2(rect.right() - size.x, rect.top()), size);
        window_buttons(ui, controls, buttons, maximized);
        resize_edges(&ctx, ctx.viewport_rect(), maximized);
    }
    if platform == Platform::Linux && !maximized {
        frame_mask::paint(&ctx, ctx.viewport_rect(), WINDOW_RADIUS);
    }
}

/// The world menu: the name of the world and an arrow.
fn world_menu(ui: &egui::Ui, controls: &mut Controls, rect: Rect, name: &str) -> egui::Response {
    let resp = widgets::hit(ui, controls, rect, WORLD_MENU, Sense::click(), true, None);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, theme::raise());
    }
    let painter = ui.painter();
    let text = painter.text(
        pos2(rect.left() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        world_font(ui.ctx()),
        theme::text_color(),
    );
    let arrow = Rect::from_min_size(
        pos2(text.right() + GAP, rect.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    paint_glyph(painter, arrow, Glyph::Down, 12.0, theme::mute());
    resp
}

/// A small button of the title bar, with a glyph of the mockups.
fn small_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    glyph: Glyph,
) -> egui::Response {
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), true, None);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, theme::raise());
    }
    paint_glyph(ui.painter(), rect, glyph, 16.0, theme::mute());
    resp
}

/// The buttons that minimize, maximize, and close the window, in `rect`.
fn window_buttons(ui: &egui::Ui, controls: &mut Controls, rect: Rect, maximized: bool) {
    let ctx = ui.ctx();
    let buttons = [
        (MINIMIZE, Glyph::Minimize),
        (
            MAXIMIZE,
            if maximized {
                Glyph::Restore
            } else {
                Glyph::Maximize
            },
        ),
        (CLOSE, Glyph::Close),
    ];
    for (index, (name, glyph)) in buttons.into_iter().enumerate() {
        let at = pos2(rect.left() + index as f32 * WINDOW_BUTTON.x, rect.top());
        let button = Rect::from_min_size(at, WINDOW_BUTTON);
        let resp = widgets::hit(ui, controls, button, name, Sense::click(), true, None);
        let hot = resp.hovered() || resp.is_pointer_button_down_on();
        let mut color = theme::mute();
        if hot && name == CLOSE {
            ui.painter()
                .rect_filled(button, 0.0, Color32::from_rgb(0xc4, 0x2b, 0x1c));
            color = Color32::WHITE;
        } else if hot {
            ui.painter().rect_filled(button, 0.0, theme::raise());
        }
        paint_glyph(ui.painter(), button, glyph, 16.0, color);
        if resp.clicked() {
            ctx.send_viewport_cmd(match name {
                MINIMIZE => ViewportCommand::Minimized(true),
                MAXIMIZE => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Close,
            });
        }
    }
}

/// The direction of a resize at `pos`, if `pos` is in the band at the edge
/// of `screen`.
pub fn resize_direction(screen: Rect, pos: Pos2) -> Option<ResizeDirection> {
    let left = pos.x - screen.left() < RESIZE_BAND;
    let right = screen.right() - pos.x < RESIZE_BAND;
    let top = pos.y - screen.top() < RESIZE_BAND;
    let bottom = screen.bottom() - pos.y < RESIZE_BAND;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (.., true) => ResizeDirection::South,
        _ => return None,
    })
}

/// Starts a resize of the window when a press is in the band at its edge.
fn resize_edges(ctx: &egui::Context, screen: Rect, maximized: bool) {
    if maximized {
        return;
    }
    let (pos, pressed) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(direction) = pos.and_then(|pos| resize_direction(screen, pos)) else {
        return;
    };
    ctx.set_cursor_icon(match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    });
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

/// The traffic lights of macOS, for a picture of the Mac title bar on
/// another platform. On macOS, the system draws them.
fn paint_traffic_lights(ui: &egui::Ui, rect: Rect) {
    let colors = [0xff5f57, 0xfebc2e, 0x28c840];
    for (index, color) in colors.into_iter().enumerate() {
        let [_, r, g, b] = u32::to_be_bytes(color);
        let center = pos2(rect.left() + 20.0 + index as f32 * 20.0, rect.center().y);
        ui.painter()
            .circle_filled(center, 6.0, Color32::from_rgb(r, g, b));
    }
}

/// The glyphs of the title bar, in the 16-unit box of the mockups.
#[derive(Copy, Clone)]
enum Glyph {
    List,
    PanelLeft,
    PanelRight,
    Down,
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Glyph {
    fn path(self) -> &'static str {
        match self {
            Glyph::List => "M5.5 4h8M5.5 8h8M5.5 12h8M2.5 4h.01M2.5 8h.01M2.5 12h.01",
            Glyph::PanelLeft => "M2 3h12v10H2zM6 3v10",
            Glyph::PanelRight => "M2 3h12v10H2zM10 3v10",
            Glyph::Down => "M4.5 6.5L8 10l3.5-3.5",
            Glyph::Minimize => "M3 8h10",
            Glyph::Maximize => "M3.5 3.5h9v9h-9z",
            Glyph::Restore => "M5 3h8v8M3 5h8v8H3z",
            Glyph::Close => "M4 4l8 8M12 4l-8 8",
        }
    }
}

/// Paints a glyph of `size` points at the center of `rect`.
fn paint_glyph(painter: &egui::Painter, rect: Rect, glyph: Glyph, size: f32, color: Color32) {
    let scale = size / 16.0;
    let origin = rect.center() - vec2(size, size) / 2.0;
    let width = 1.3 * scale;
    let stroke = egui::Stroke::new(width, color);
    for line in icons::parse(glyph.path()) {
        let points: Vec<Pos2> = line
            .into_iter()
            .map(|p| origin + p.to_vec2() * scale)
            .collect();
        // A dot of the list glyph is a line of almost no length.
        if let [first, last] = points[..]
            && first.distance(last) < 0.1
        {
            painter.circle_filled(first, width, color);
            continue;
        }
        painter.add(egui::Shape::line(points, stroke));
    }
}
