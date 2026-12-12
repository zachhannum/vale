//! The sizes, the insets, and the radii of the desktop layout, and the places
//! of its parts in the window.
//!
//! The corners are concentric: a surface inside another surface has the
//! radius of the outer surface less its inset.

use eframe::egui::{Rect, pos2, vec2};

/// The height of the title bar.
pub const TITLE_BAR: f32 = 40.0;
/// The gap between a dock, the rail, or the view control and the window edge
/// or another of them.
pub const MARGIN: f32 = 6.0;
/// The width of the left dock.
pub const LEFT_DOCK: f32 = 248.0;
/// The width of the right dock.
pub const RIGHT_DOCK: f32 = 300.0;
/// The width of the rail.
pub const RAIL: f32 = 40.0;
/// The height of the view control.
pub const VIEW_CONTROL: f32 = 40.0;
/// The radius of the window that the app draws, on Linux.
pub const WINDOW_RADIUS: f32 = 26.0;
/// The radius of the docks, the rail, the view control, the mode list, and
/// the menus.
pub const SURFACE_RADIUS: f32 = WINDOW_RADIUS - MARGIN;
/// The inset of a group in a dock.
pub const GROUP_INSET: f32 = 8.0;
/// The radius of a group in a dock.
pub const GROUP_RADIUS: f32 = SURFACE_RADIUS - GROUP_INSET;
/// The height of the track of a slider.
pub const SLIDER_TRACK: f32 = 22.0;

/// The input of [`layout`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Input {
    /// The rectangle of the window.
    pub screen: Rect,
    pub left_open: bool,
    pub right_open: bool,
    /// The height of the bottom dock, if it is open.
    pub bottom: Option<f32>,
}

/// The places of the parts of the desktop layout.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rects {
    /// The canvas fills the window.
    pub canvas: Rect,
    pub title_bar: Rect,
    pub left_dock: Option<Rect>,
    pub right_dock: Option<Rect>,
    pub bottom_dock: Option<Rect>,
    /// The part of the canvas that no dock and no title bar covers.
    pub free: Rect,
    /// The room of the rail, at the left edge of the free part. The rail is
    /// as long as its cells.
    pub rail: Rect,
    /// The room of the view control, at the lower right of the free part.
    /// The control is as wide as its cells, from the right edge.
    pub view_control: Rect,
}

/// Places the parts of the layout in the window.
pub fn layout(input: &Input) -> Rects {
    let s = input.screen;
    let top = s.top() + TITLE_BAR;
    let bottom = s.bottom() - MARGIN;
    let left_dock = input.left_open.then(|| {
        let x = s.left() + MARGIN;
        Rect::from_min_max(pos2(x, top), pos2(x + LEFT_DOCK, bottom))
    });
    let right_dock = input.right_open.then(|| {
        let x = s.right() - MARGIN;
        Rect::from_min_max(pos2(x - RIGHT_DOCK, top), pos2(x, bottom))
    });
    let left = left_dock.map_or(s.left(), |r| r.right()) + MARGIN;
    let right = (right_dock.map_or(s.right(), |r| r.left()) - MARGIN).max(left);
    let bottom_dock = input
        .bottom
        .map(|h| Rect::from_min_max(pos2(left, bottom - h), pos2(right, bottom)));
    let free_bottom = bottom_dock.map_or(s.bottom(), |r| r.top() - MARGIN);
    let free = Rect::from_min_max(pos2(left, top), pos2(right, free_bottom.max(top)));
    let rail = Rect::from_min_size(free.min, vec2(RAIL, (free.height() - MARGIN).max(0.0)));
    let view_bottom = if bottom_dock.is_some() {
        free.bottom()
    } else {
        free.bottom() - MARGIN
    };
    let view_control = Rect::from_min_max(
        pos2(free.left(), view_bottom - VIEW_CONTROL),
        pos2(free.right(), view_bottom),
    );
    Rects {
        canvas: s,
        title_bar: Rect::from_min_size(s.min, vec2(s.width(), TITLE_BAR)),
        left_dock,
        right_dock,
        bottom_dock,
        free,
        rail,
        view_control,
    }
}
