//! The drag of a panel tab or a panel group to another dock, into the tabs
//! of another group, to a split of a dock, or over the canvas, where the
//! panel floats.
//!
//! During the drag, the docks show the model without the dragged panels,
//! and the dragged panels follow the pointer at their full size. The pointer
//! picks the target, and only that target shows: an accent line at the edge
//! where the panels dock, or an accent outline around the group that they
//! join as tabs. The drop moves the panels in the model.

use eframe::egui::{self, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use super::docks::{FLOAT_SIZE, PanelId, Placed, Side, Stack, TAB_STRIP};
use super::geometry::{GROUP_INSET, GROUP_RADIUS, MARGIN, Rects};
use crate::ui::AppState;
use vale_shell::pad::theme;

/// A place where a dragged panel can go. The indices are those of the model
/// without the panel.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Drop {
    /// A new stack in a dock that is closed or holds no panel.
    Dock(Side),
    /// The tabs of a stack in a dock.
    Tabs(Side, usize),
    /// The tabs of a floating stack.
    FloatTabs(usize),
    /// A new stack at this index of a dock.
    Split(Side, usize),
    /// A new stack that floats over the canvas in this rectangle.
    Float(Rect),
}

/// A target of a drag, for a screenshot of a drag.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Aim {
    Left,
    Right,
    Bottom,
    LeftTabs,
    RightTabs,
    LeftSplit,
    RightSplit,
    BottomSplit,
    Float,
}

/// A drag of a panel, or of the panels of a group.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// The dragged panels, as the group that they make after the drop.
    pub stack: Stack,
    /// The place of the pointer in the dragged panel.
    pub grab: egui::Vec2,
    /// The size of the dragged panel.
    pub size: egui::Vec2,
    /// A drag that a screenshot holds over a target, with no pointer.
    pub hold: Option<Aim>,
}

/// The state of the drag of a panel.
#[derive(Default)]
pub struct DockingState {
    pub drag: Option<Drag>,
    /// The places of the stacks in this frame.
    pub placed: Placed,
    /// The target under the pointer in the last frame.
    pub lit: Option<Drop>,
}

impl DockingState {
    /// The first dragged panel.
    pub fn panel(&self) -> Option<PanelId> {
        self.drag
            .as_ref()
            .and_then(|d| d.stack.tabs.first().copied())
    }

    /// Starts a drag of the panels of `stack`, which show in `rect`, with the
    /// pointer at `pointer`.
    pub fn start(&mut self, stack: Stack, rect: Rect, pointer: Pos2) {
        self.drag = Some(Drag {
            stack,
            grab: pointer - rect.min,
            size: rect.size(),
            hold: None,
        });
    }

    /// Holds a drag of `panel` over the target of `aim`.
    pub fn hold(&mut self, panel: PanelId, aim: Aim) {
        self.drag = Some(Drag {
            stack: Stack::new(&[panel]),
            grab: vec2(40.0, TAB_STRIP / 2.0),
            size: FLOAT_SIZE,
            hold: Some(aim),
        });
    }
}

/// The length of the band at each end of a stack where the panel docks in a
/// split beside the stack.
const EDGE: f32 = 24.0;
/// The length of the band at the top of a stack in a side dock where the
/// panel docks in a split above the stack.
const TOP_EDGE: f32 = 6.0;
/// The width of the band at an edge of the canvas where the panel docks in a
/// closed dock.
const DOCK_EDGE: f32 = 40.0;
/// The thickness of the accent line of a target.
const LINE: f32 = 3.0;

/// The place of the pointer that holds a drag over the target of `aim`.
fn aim_pos(aim: Aim, placed: &Placed, rects: &Rects) -> Option<Pos2> {
    let s = rects.canvas;
    let mid = rects.free.center();
    let first = |side| placed.stacks.iter().find(|p| p.0 == side).map(|p| p.2);
    let last = |side| {
        placed
            .stacks
            .iter()
            .rev()
            .find(|p| p.0 == side)
            .map(|p| p.2)
    };
    Some(match aim {
        Aim::Left => pos2(s.left() + MARGIN + 4.0, mid.y),
        Aim::Right => pos2(s.right() - MARGIN - 4.0, mid.y),
        Aim::Bottom => pos2(mid.x, s.bottom() - MARGIN - 4.0),
        Aim::LeftTabs => first(Side::Left)?.center_top() + vec2(0.0, TAB_STRIP / 2.0),
        Aim::RightTabs => first(Side::Right)?.center_top() + vec2(0.0, TAB_STRIP / 2.0),
        Aim::LeftSplit => last(Side::Left)?.center_bottom() - vec2(0.0, 4.0),
        Aim::RightSplit => last(Side::Right)?.center_bottom() - vec2(0.0, 4.0),
        Aim::BottomSplit => last(Side::Bottom)?.right_center() - vec2(4.0, 0.0),
        Aim::Float => mid,
    })
}

/// The rectangle of the dragged panels in this frame, at the pointer, or
/// `None` while no drag runs.
pub fn drag_rect(ctx: &egui::Context, state: &AppState, rects: &Rects) -> Option<Rect> {
    let drag = state.desk.docking.drag.as_ref()?;
    let pos = pointer(ctx, drag, &state.desk.docking.placed, rects)?;
    Some(Rect::from_min_size(pos - drag.grab, drag.size))
}

/// The place of the pointer of a drag.
fn pointer(ctx: &egui::Context, drag: &Drag, placed: &Placed, rects: &Rects) -> Option<Pos2> {
    match drag.hold {
        Some(aim) => aim_pos(aim, placed, rects),
        None => ctx.input(|i| i.pointer.latest_pos()),
    }
}

/// The rectangle of a float of the dragged panels at `rect`, inside the
/// free part of the canvas.
pub fn float_rect(rect: Rect, rects: &Rects) -> Rect {
    let free = rects.free;
    let dx = (free.right() - rect.right()).min(0.0) + (free.left() - rect.left()).max(0.0);
    let dy = (free.bottom() - rect.bottom()).min(0.0) + (free.top() - rect.top()).max(0.0);
    rect.translate(vec2(dx, dy))
}

/// The target under the pointer at `pos`. `rect` is the rectangle of the
/// dragged panels. Over a group, the ends of the group dock the panels
/// beside it, and the rest joins the group. Over the free canvas, the
/// panels float.
pub fn hit(placed: &Placed, pos: Pos2, rect: Rect, rects: &Rects) -> Option<Drop> {
    if let Some(&(i, _, _)) = placed.floats.iter().rev().find(|f| f.1.contains(pos)) {
        return Some(Drop::FloatTabs(i));
    }
    let gap = GROUP_INSET / 2.0;
    for &(side, i, r, _) in &placed.stacks {
        let (along, lo, hi, pad) = match side {
            Side::Bottom => (pos.x, r.left(), r.right(), vec2(gap, 0.0)),
            _ => (pos.y, r.top(), r.bottom(), vec2(0.0, gap)),
        };
        if !r.expand2(pad).contains(pos) {
            continue;
        }
        let edge = EDGE.min((hi - lo) / 4.0);
        // In a side dock, the tab strip is at the top of a group, so the
        // band at the top is only the gap above the strip.
        let top = match side {
            Side::Bottom => edge,
            _ => TOP_EDGE,
        };
        return Some(if along < lo + top {
            Drop::Split(side, i)
        } else if along > hi - edge {
            Drop::Split(side, i + 1)
        } else {
            Drop::Tabs(side, i)
        });
    }
    let holds = |side| placed.stacks.iter().any(|s| s.0 == side);
    let docks = [
        (Side::Left, rects.left_dock),
        (Side::Right, rects.right_dock),
        (Side::Bottom, rects.bottom_dock),
    ];
    for (side, dock) in docks {
        if let Some(dock) = dock
            && dock.contains(pos)
        {
            return (!holds(side)).then_some(Drop::Dock(side));
        }
    }
    let s = rects.canvas;
    let below_bar = pos.y > rects.title_bar.bottom();
    if below_bar && pos.x < s.left() + DOCK_EDGE && !holds(Side::Left) {
        return Some(Drop::Dock(Side::Left));
    }
    if below_bar && pos.x > s.right() - DOCK_EDGE && !holds(Side::Right) {
        return Some(Drop::Dock(Side::Right));
    }
    if pos.y > s.bottom() - DOCK_EDGE && !holds(Side::Bottom) {
        return Some(Drop::Dock(Side::Bottom));
    }
    rects
        .free
        .contains(pos)
        .then(|| Drop::Float(float_rect(rect, rects)))
}

/// The accent of a target: a line at the edge where the panels dock, or an
/// outline around the group that they join, with its tab strip lit.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Preview {
    Line(Rect),
    Group(Rect),
}

/// The accent of `drop`, or `None` for a float, which shows only the
/// dragged panels.
pub fn preview(drop: Drop, placed: &Placed, rects: &Rects) -> Option<Preview> {
    let gap = GROUP_INSET / 2.0;
    let line = |a: Pos2, b: Pos2| Preview::Line(Rect::from_two_pos(a, b).expand(LINE / 2.0));
    let stack = |side, i| placed.stacks.iter().find(|p| p.0 == side && p.1 == i);
    match drop {
        Drop::Tabs(side, i) => stack(side, i).map(|p| Preview::Group(p.2)),
        Drop::FloatTabs(i) => placed
            .floats
            .iter()
            .find(|f| f.0 == i)
            .map(|f| Preview::Group(f.1)),
        Drop::Split(side, i) => {
            let before = stack(side, i);
            let after = placed.stacks.iter().rev().find(|p| p.0 == side && p.1 < i);
            let inset = GROUP_INSET;
            let dock = match side {
                Side::Left => rects.left_dock,
                Side::Right => rects.right_dock,
                Side::Bottom => rects.bottom_dock,
            }?;
            Some(match side {
                Side::Bottom => {
                    let x = match (after, before) {
                        (Some(a), _) => a.2.right() + gap,
                        (None, Some(b)) => b.2.left(),
                        _ => return None,
                    };
                    let x = x.clamp(dock.left() + LINE, dock.right() - LINE);
                    line(pos2(x, dock.top() + inset), pos2(x, dock.bottom() - inset))
                }
                _ => {
                    let y = match (after, before) {
                        (Some(a), _) => a.2.bottom() + gap,
                        (None, Some(b)) => b.2.top(),
                        _ => return None,
                    };
                    let y = y.clamp(dock.top() + LINE, dock.bottom() - LINE);
                    line(pos2(dock.left() + inset, y), pos2(dock.right() - inset, y))
                }
            })
        }
        Drop::Dock(side) => {
            let s = rects.canvas;
            let top = rects.title_bar.bottom() + MARGIN;
            let bottom = s.bottom() - MARGIN;
            Some(match side {
                Side::Left => {
                    let x = s.left() + MARGIN + LINE;
                    line(pos2(x, top), pos2(x, bottom))
                }
                Side::Right => {
                    let x = s.right() - MARGIN - LINE;
                    line(pos2(x, top), pos2(x, bottom))
                }
                Side::Bottom => {
                    let y = bottom - LINE;
                    let free = rects.free;
                    line(pos2(free.left(), y), pos2(free.right(), y))
                }
            })
        }
        Drop::Float(_) => None,
    }
}

/// Paints the accent of a target.
fn paint_preview(painter: &egui::Painter, preview: Preview) {
    match preview {
        Preview::Line(r) => {
            painter.rect_filled(r, theme::capsule(r), theme::accent());
        }
        Preview::Group(r) => {
            let r = r.shrink(1.0);
            let strip = Rect::from_min_size(r.min, vec2(r.width(), TAB_STRIP)).shrink(4.0);
            painter.rect_filled(
                strip,
                theme::capsule(strip),
                theme::accent().gamma_multiply(0.18),
            );
            painter.rect_stroke(
                r,
                GROUP_RADIUS,
                Stroke::new(2.0, theme::accent()),
                StrokeKind::Inside,
            );
        }
    }
}

/// Applies a drop to the state: the panels move, and their dock opens.
pub fn apply(state: &mut AppState, stack: Stack, drop: Drop) {
    state.desk.docks.model.drop_stack(stack, drop);
    match drop {
        Drop::Dock(Side::Left) | Drop::Tabs(Side::Left, _) | Drop::Split(Side::Left, _) => {
            state.desk.docks.left_open = true
        }
        Drop::Dock(Side::Right) | Drop::Tabs(Side::Right, _) | Drop::Split(Side::Right, _) => {
            state.desk.docks.right_open = true
        }
        _ => {}
    }
}

/// Shows the target under the pointer during a drag of a panel, and drops
/// the panel when the pointer is released.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let Some(drag) = state.desk.docking.drag.clone() else {
        state.desk.docking.lit = None;
        return;
    };
    let placed = &state.desk.docking.placed;
    let pos = pointer(ctx, &drag, placed, rects);
    let lit = pos.and_then(|p| {
        hit(
            placed,
            p,
            Rect::from_min_size(p - drag.grab, drag.size),
            rects,
        )
    });
    let accent = lit.and_then(|d| preview(d, placed, rects));
    state.desk.docking.lit = lit;
    if drag.hold.is_none() && !ctx.input(|i| i.pointer.primary_down()) {
        state.desk.docking.drag = None;
        if let Some(drop) = lit {
            apply(state, drag.stack, drop);
        }
        ctx.request_repaint();
        return;
    }
    if let Some(accent) = accent {
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("desk_docking"));
        paint_preview(&ctx.layer_painter(layer), accent);
    }
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::desk::docks::{DockModel, Float, Stack};
    use PanelId::*;

    #[test]
    fn drop_to_another_dock() {
        let mut m = DockModel::default();
        m.drop(Layers, Drop::Dock(Side::Bottom));
        assert_eq!(m.find(Layers), Some((Side::Bottom, 1)));
        assert_eq!(m.left[0].tabs, [Pages]);
    }

    #[test]
    fn drop_into_tabs() {
        let mut m = DockModel::default();
        m.drop(Layers, Drop::Tabs(Side::Right, 0));
        assert_eq!(m.right[0].tabs, [Tool, Layers]);
        assert_eq!(m.right[0].active, 1);
    }

    #[test]
    fn drop_to_a_split() {
        let mut m = DockModel::default();
        m.drop(Tool, Drop::Split(Side::Left, 1));
        assert_eq!(m.right.len(), 1);
        assert_eq!(m.left[1], Stack::new(&[Tool]));
        // The index is that of the model without the panel.
        let mut m = DockModel::default();
        m.drop(Tool, Drop::Split(Side::Right, 1));
        assert_eq!(m.right[0].tabs, [Attributes, Frame]);
        assert_eq!(m.right[1].tabs, [Tool]);
    }

    #[test]
    fn drop_over_the_canvas() {
        let mut m = DockModel::default();
        let rect = Rect::from_min_size(pos2(400.0, 300.0), FLOAT_SIZE);
        m.drop(Attributes, Drop::Float(rect));
        let float = Float {
            stack: Stack::new(&[Attributes]),
            rect,
        };
        assert_eq!(m.floats, [float]);
        m.drop(Frame, Drop::FloatTabs(0));
        assert_eq!(m.floats[0].stack.tabs, [Attributes, Frame]);
        // The float goes away with its last panel.
        m.drop(Attributes, Drop::Tabs(Side::Left, 0));
        m.drop(Frame, Drop::Tabs(Side::Left, 0));
        assert!(m.floats.is_empty());
        assert_eq!(m.left[0].tabs, [Layers, Pages, Attributes, Frame]);
    }

    #[test]
    fn the_pointer_picks_the_target() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
        let rects = crate::ui::desk::geometry::layout(&crate::ui::desk::geometry::Input {
            left: crate::ui::desk::geometry::DockIn::closed(280.0),
            ..crate::ui::desk::geometry::Input::new(screen)
        });
        let dock = rects.right_dock.unwrap();
        let (top, bottom) = dock.split_top_bottom_at_y(dock.center().y - 4.0);
        let placed = Placed {
            stacks: vec![
                (Side::Right, 0, top, top.min),
                (
                    Side::Right,
                    1,
                    bottom.with_min_y(bottom.top() + 8.0),
                    bottom.min,
                ),
            ],
            floats: Vec::new(),
        };
        let rect = Rect::from_min_size(Pos2::ZERO, FLOAT_SIZE);
        let at = |p| hit(&placed, p, rect, &rects);
        assert_eq!(at(top.center()), Some(Drop::Tabs(Side::Right, 0)));
        assert_eq!(
            at(top.center_top() + vec2(0.0, 3.0)),
            Some(Drop::Split(Side::Right, 0))
        );
        assert_eq!(
            at(top.center_top() + vec2(0.0, 12.0)),
            Some(Drop::Tabs(Side::Right, 0))
        );
        assert_eq!(
            at(top.center_bottom() - vec2(0.0, 4.0)),
            Some(Drop::Split(Side::Right, 1))
        );
        assert_eq!(at(pos2(10.0, 450.0)), Some(Drop::Dock(Side::Left)));
        assert!(matches!(at(rects.free.center()), Some(Drop::Float(_))));
        assert_eq!(at(pos2(700.0, 10.0)), None);
        // A split shows a line, and a group an outline.
        let line = preview(Drop::Split(Side::Right, 1), &placed, &rects);
        assert!(matches!(line, Some(Preview::Line(r)) if r.height() <= LINE + 0.01));
        let group = preview(Drop::Tabs(Side::Right, 0), &placed, &rects);
        assert_eq!(group, Some(Preview::Group(top)));
        assert_eq!(preview(Drop::Float(rect), &placed, &rects), None);
    }
}
