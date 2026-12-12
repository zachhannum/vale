//! The drag of a panel tab to another dock, into the tabs of another panel,
//! to a split of a dock, or over the canvas, where the panel floats.
//!
//! During the drag, the docks show the model without the dragged panel, each
//! target shows, and the target under the pointer is lit. The drop moves the
//! panel in the model.

use eframe::egui::{self, Align2, Pos2, Rect, pos2, vec2};

use super::docks::{self, FLOAT_SIZE, PanelId, Placed, Side, TAB_STRIP, TARGET_RADIUS};
use super::geometry::{GROUP_INSET, MARGIN, Rects, SURFACE_RADIUS};
use crate::ui::AppState;
use vale_shell::pad::icons::Icon;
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

impl Aim {
    fn matches(self, drop: &Drop) -> bool {
        matches!(
            (self, drop),
            (Aim::Left, Drop::Dock(Side::Left))
                | (Aim::Right, Drop::Dock(Side::Right))
                | (Aim::Bottom, Drop::Dock(Side::Bottom))
                | (Aim::LeftTabs, Drop::Tabs(Side::Left, _))
                | (Aim::RightTabs, Drop::Tabs(Side::Right, _))
                | (Aim::LeftSplit, Drop::Split(Side::Left, _))
                | (Aim::RightSplit, Drop::Split(Side::Right, _))
                | (Aim::BottomSplit, Drop::Split(Side::Bottom, _))
                | (Aim::Float, Drop::Float(_))
        )
    }
}

/// A drag of a panel.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Drag {
    pub panel: PanelId,
    /// A drag that a screenshot holds over a target, with no pointer.
    pub hold: Option<Aim>,
}

/// The state of the drag of a panel.
#[derive(Default)]
pub struct DockingState {
    pub drag: Option<Drag>,
    /// The places of the stacks in the last frame.
    pub placed: Placed,
    /// The target under the pointer in the last frame.
    pub lit: Option<Drop>,
}

impl DockingState {
    /// The dragged panel.
    pub fn panel(&self) -> Option<PanelId> {
        self.drag.map(|d| d.panel)
    }

    /// Starts a drag of `panel`.
    pub fn start(&mut self, panel: PanelId) {
        self.drag = Some(Drag { panel, hold: None });
    }

    /// Holds a drag of `panel` over the first target of `aim`.
    pub fn hold(&mut self, panel: PanelId, aim: Aim) {
        self.drag = Some(Drag {
            panel,
            hold: Some(aim),
        });
    }
}

/// The width of the target that joins the tabs of a stack.
const TAB_TARGET: f32 = 44.0;
/// The thickness of the target of a closed dock.
const DOCK_TARGET: f32 = 40.0;
/// The size of the target of a float.
const FLOAT_TARGET: egui::Vec2 = vec2(300.0, 180.0);

/// The targets of a drag, with their rectangles, from the places of the
/// stacks in the docks. The float target is not in the list.
pub fn targets(placed: &Placed, rects: &Rects) -> Vec<(Drop, Rect)> {
    let mut out = Vec::new();
    for &(side, i, _, after) in &placed.stacks {
        let r = Rect::from_min_size(pos2(after.x + 4.0, after.y - 11.0), vec2(TAB_TARGET, 22.0));
        out.push((Drop::Tabs(side, i), r));
    }
    for &(i, _, after) in &placed.floats {
        let r = Rect::from_min_size(pos2(after.x + 4.0, after.y - 11.0), vec2(TAB_TARGET, 22.0));
        out.push((Drop::FloatTabs(i), r));
    }
    for &(side, i, r) in &placed.splits {
        out.push((Drop::Split(side, i), r.shrink(GROUP_INSET)));
    }
    let s = rects.canvas;
    let top = rects.title_bar.bottom();
    let bottom = s.bottom() - MARGIN;
    // A dock that the drag empties keeps its room, and it is a target as a
    // closed dock is.
    let holds = |side| placed.stacks.iter().any(|s| s.0 == side);
    let left_dock = rects.left_dock.filter(|_| holds(Side::Left));
    let right_dock = rects.right_dock.filter(|_| holds(Side::Right));
    if left_dock.is_none() {
        let x = s.left() + MARGIN;
        let r = Rect::from_min_max(pos2(x, top), pos2(x + DOCK_TARGET, bottom));
        out.push((Drop::Dock(Side::Left), r));
    }
    if right_dock.is_none() {
        let x = s.right() - MARGIN;
        let r = Rect::from_min_max(pos2(x - DOCK_TARGET, top), pos2(x, bottom));
        out.push((Drop::Dock(Side::Right), r));
    }
    if rects.bottom_dock.filter(|_| holds(Side::Bottom)).is_none() {
        let left = left_dock.map_or(s.left() + MARGIN + DOCK_TARGET, |r| r.right()) + MARGIN;
        let right = right_dock.map_or(s.right() - MARGIN - DOCK_TARGET, |r| r.left()) - MARGIN;
        let r = Rect::from_min_max(pos2(left, bottom - DOCK_TARGET), pos2(right, bottom));
        out.push((Drop::Dock(Side::Bottom), r));
    }
    out
}

/// The rectangle of a float that the pointer drops at `pos`.
pub fn float_rect(pos: Pos2, rects: &Rects) -> Rect {
    let r = Rect::from_min_size(pos - vec2(40.0, TAB_STRIP / 2.0), FLOAT_SIZE);
    let free = rects.free;
    let dx = (free.right() - r.right()).min(0.0) + (free.left() - r.left()).max(0.0);
    let dy = (free.bottom() - r.bottom()).min(0.0) + (free.top() - r.top()).max(0.0);
    r.translate(vec2(dx, dy))
}

/// The target under the pointer at `pos`: a listed target, or a float over
/// the free part of the canvas.
pub fn hit(targets: &[(Drop, Rect)], pos: Pos2, rects: &Rects) -> Option<Drop> {
    if let Some((drop, _)) = targets.iter().find(|(_, r)| r.contains(pos)) {
        return Some(*drop);
    }
    let over_dock = [rects.left_dock, rects.right_dock, rects.bottom_dock]
        .into_iter()
        .flatten()
        .any(|r| r.contains(pos));
    (rects.free.contains(pos) && !over_dock).then(|| Drop::Float(float_rect(pos, rects)))
}

/// Applies a drop to the state: the panel moves, and its dock opens.
pub fn apply(state: &mut AppState, panel: PanelId, drop: Drop) {
    state.desk.docks.model.drop(panel, drop);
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

/// Draws the targets of a drag of a panel, if one runs, and drops the
/// panel when the pointer is released.
pub fn draw(ctx: &egui::Context, state: &mut AppState, rects: &Rects) {
    let Some(drag) = state.desk.docking.drag else {
        state.desk.docking.lit = None;
        return;
    };
    let targets = targets(&state.desk.docking.placed, rects);
    let float_home = Rect::from_center_size(rects.free.center(), FLOAT_TARGET);
    let pos = match drag.hold {
        Some(Aim::Float) => Some(float_home.center()),
        Some(aim) => targets
            .iter()
            .find(|(d, _)| aim.matches(d))
            .map(|(_, r)| r.center()),
        None => ctx.input(|i| i.pointer.latest_pos()),
    };
    let lit = pos.and_then(|p| hit(&targets, p, rects));
    state.desk.docking.lit = lit;
    if drag.hold.is_none() && !ctx.input(|i| i.pointer.primary_down()) {
        state.desk.docking.drag = None;
        if let Some(drop) = lit {
            apply(state, drag.panel, drop);
        }
        ctx.request_repaint();
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("desk_docking"));
    let painter = ctx.layer_painter(layer);
    for (drop, rect) in &targets {
        let on = lit == Some(*drop);
        match drop {
            Drop::Tabs(..) | Drop::FloatTabs(_) => {
                docks::paint_target(&painter, *rect, theme::capsule(*rect), on);
                let color = if on { theme::accent() } else { theme::mute() };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Tab",
                    theme::font(12.0),
                    color,
                );
            }
            Drop::Split(..) => {
                docks::paint_target(&painter, *rect, TARGET_RADIUS, on);
                if on {
                    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP));
                    let tab = Rect::from_min_size(
                        pos2(strip.left() + 4.0, strip.center().y - 12.0),
                        vec2(90.0, docks::TAB),
                    );
                    docks::paint_tab(&painter, tab, drag.panel.name(), true);
                }
            }
            Drop::Dock(side) => {
                docks::paint_target(&painter, *rect, theme::capsule(*rect), on);
                let icon = match side {
                    Side::Bottom => Icon::Panels,
                    _ => Icon::Layers,
                };
                let color = if on { theme::accent() } else { theme::mute() };
                docks::paint_icon(&painter, *rect, icon, color);
            }
            Drop::Float(_) => {}
        }
    }
    // The float target is at the pointer when the pointer is over the canvas.
    let (float, on) = match lit {
        Some(Drop::Float(r)) if drag.hold.is_none() => (r, true),
        Some(Drop::Float(_)) => (float_home, true),
        _ => (float_home, false),
    };
    let float = Rect::from_min_size(float.min, FLOAT_TARGET);
    // Over the canvas, the target is light on a dim fill, as text on a map.
    let radius = SURFACE_RADIUS - GROUP_INSET / 2.0;
    if on {
        docks::paint_target(&painter, float, radius, true);
    } else {
        painter.rect_filled(float, radius, egui::Color32::from_black_alpha(46));
        let stroke = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(180));
        docks::dashed(&painter, float.shrink(0.75), radius, stroke);
    }
    let color = if on {
        theme::accent()
    } else {
        egui::Color32::WHITE
    };
    painter.text(
        float.center(),
        Align2::CENTER_CENTER,
        "Float",
        theme::font(13.0),
        color,
    );
    // The tab of the panel follows the pointer.
    if let Some(p) = pos {
        let w = painter
            .layout_no_wrap(
                drag.panel.name().to_owned(),
                theme::semibold(ctx, 12.0),
                theme::text_color(),
            )
            .size()
            .x
            + 24.0;
        let ghost = Rect::from_min_size(p + vec2(12.0, 8.0), vec2(w, 30.0));
        painter.add(theme::shadow().as_shape(ghost, theme::capsule(ghost)));
        painter.rect_filled(ghost, theme::capsule(ghost), theme::menu());
        painter.text(
            ghost.center(),
            Align2::CENTER_CENTER,
            drag.panel.name(),
            theme::semibold(ctx, 12.0),
            theme::text_color(),
        );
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
        assert_eq!(m.right[0].tabs, [Style, Layer, Attributes, Frame]);
        assert_eq!(m.right[1].tabs, [Tool]);
    }

    #[test]
    fn drop_over_the_canvas() {
        let mut m = DockModel::default();
        let rect = Rect::from_min_size(pos2(400.0, 300.0), FLOAT_SIZE);
        m.drop(Style, Drop::Float(rect));
        let float = Float {
            stack: Stack::new(&[Style]),
            rect,
        };
        assert_eq!(m.floats, [float]);
        m.drop(Layer, Drop::FloatTabs(0));
        assert_eq!(m.floats[0].stack.tabs, [Style, Layer]);
        // The float goes away with its last panel.
        m.drop(Style, Drop::Tabs(Side::Left, 0));
        m.drop(Layer, Drop::Tabs(Side::Left, 0));
        assert!(m.floats.is_empty());
        assert_eq!(m.left[0].tabs, [Layers, Pages, Style, Layer]);
    }

    #[test]
    fn hit_prefers_a_target_and_floats_over_the_free_canvas() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
        let rects = crate::ui::desk::geometry::layout(&crate::ui::desk::geometry::Input {
            screen,
            left_open: false,
            right_open: true,
            bottom: None,
        });
        let targets = targets(&Placed::default(), &rects);
        let left = targets
            .iter()
            .find(|(d, _)| *d == Drop::Dock(Side::Left))
            .unwrap()
            .1;
        assert_eq!(
            hit(&targets, left.center(), &rects),
            Some(Drop::Dock(Side::Left))
        );
        let free = rects.free.center();
        assert!(matches!(hit(&targets, free, &rects), Some(Drop::Float(_))));
        let dock = rects.right_dock.unwrap().center();
        assert_eq!(hit(&targets, dock, &rects), None);
    }
}
