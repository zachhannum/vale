//! Tests of the docks: the drag of a panel, the resize of a dock and of a
//! panel, the fold, the close button, the Panels menu, the file of the
//! docks, and the slide of a dock.

use eframe::egui::{self, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use vale_app::ui::desk::command::{Command, Item, Menu};
use vale_app::ui::desk::docking::{self, Drop, Preview};
use vale_app::ui::desk::docks::{self, MAX_WIDTH, PanelId, Side, Stack, TAB_STRIP};
use vale_app::ui::{AppState, Workspace, draw};

use crate::{Desk, WINDOW, desk, desk_with, state};

fn pointer(h: &mut Desk, event: egui::Event) {
    h.input_mut().events.push(event);
    h.run_steps(2);
}

fn button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Presses at `from` and moves the pointer to `to` in steps, with the
/// button down.
fn drag_to(h: &mut Desk, from: Pos2, to: Pos2) {
    pointer(h, egui::Event::PointerMoved(from));
    pointer(h, button(from, true));
    for k in 1..=4 {
        let pos = from + (to - from) * (k as f32 / 4.0);
        pointer(h, egui::Event::PointerMoved(pos));
    }
}

fn release(h: &mut Desk, at: Pos2) {
    pointer(h, button(at, false));
    h.run_steps(2);
}

/// The rectangle of the stack at index `i` of the dock at `side`.
fn stack(h: &Desk, side: Side, i: usize) -> Rect {
    let placed = &h.state().desk.docking.placed.stacks;
    placed
        .iter()
        .find(|p| p.0 == side && p.1 == i)
        .expect("a stack")
        .2
}

/// A desk with Layers over Attributes in the right dock, and nothing in the
/// left dock.
fn two_in_the_right_dock() -> Desk {
    let mut s = state();
    let model = &mut s.desk.docks.model;
    model.left.clear();
    model.right = vec![
        Stack::new(&[PanelId::Layers]),
        Stack::new(&[PanelId::Attributes]),
    ];
    desk_with(s, WINDOW)
}

#[test]
fn a_drag_shows_only_the_target_under_the_pointer_and_the_panel_at_full_size() {
    let mut h = desk();
    let layers = stack(&h, Side::Left, 0);
    let tab = layers.min + vec2(24.0, TAB_STRIP / 2.0);
    let free = h.state().desk.rects.unwrap().free.center();
    drag_to(&mut h, tab, free);
    let drag = h.state().desk.docking.drag.clone().expect("a drag");
    assert_eq!(drag.stack.tabs, [PanelId::Layers]);
    assert_eq!(drag.size, layers.size(), "the panel keeps its size");
    // Over the free canvas, the panel floats, and no target shows.
    assert!(matches!(h.state().desk.docking.lit, Some(Drop::Float(_))));
    let rects = h.state().desk.rects.unwrap();
    let placed = h.state().desk.docking.placed.clone();
    let lit = h.state().desk.docking.lit.unwrap();
    assert_eq!(docking::preview(lit, &placed, &rects), None);

    // At the lower end of the last stack of the right dock, a line shows
    // where the panel docks.
    let last = placed.stacks.iter().rfind(|p| p.0 == Side::Right).unwrap();
    let edge = last.2.center_bottom() - vec2(0.0, 4.0);
    pointer(&mut h, egui::Event::PointerMoved(edge));
    let lit = h.state().desk.docking.lit;
    assert_eq!(lit, Some(Drop::Split(Side::Right, last.1 + 1)));
    let preview = docking::preview(lit.unwrap(), &placed, &rects);
    assert!(matches!(preview, Some(Preview::Line(_))));
    release(&mut h, edge);
    let model = &h.state().desk.docks.model;
    assert_eq!(h.state().desk.docking.drag, None);
    assert_eq!(model.find(PanelId::Layers), Some((Side::Right, last.1 + 1)));
}

#[test]
fn a_drag_over_a_group_outlines_it_and_the_drop_adds_a_tab() {
    let mut h = desk();
    let layers = stack(&h, Side::Left, 0);
    let tab = layers.min + vec2(24.0, TAB_STRIP / 2.0);
    let tool = stack(&h, Side::Right, 0);
    let over = tool.center_top() + vec2(0.0, TAB_STRIP / 2.0);
    drag_to(&mut h, tab, over);
    let lit = h.state().desk.docking.lit;
    assert_eq!(lit, Some(Drop::Tabs(Side::Right, 0)));
    let rects = h.state().desk.rects.unwrap();
    let placed = h.state().desk.docking.placed.clone();
    let preview = docking::preview(lit.unwrap(), &placed, &rects);
    assert_eq!(preview, Some(Preview::Group(tool)));
    release(&mut h, over);
    assert_eq!(
        h.state().desk.docks.model.right[0].tabs,
        [PanelId::Tool, PanelId::Layers]
    );
}

#[test]
fn a_drag_of_a_floating_panel_moves_the_panel_and_docks_it_over_a_target() {
    let mut s = state();
    let rect = Rect::from_min_size(pos2(600.0, 200.0), docks::FLOAT_SIZE);
    s.desk.docks.model.drop(PanelId::Snap, Drop::Float(rect));
    let mut h = desk_with(s, WINDOW);
    // The empty part of the header moves the whole float.
    let head = pos2(rect.right() - 60.0, rect.top() + TAB_STRIP / 2.0);
    let to = head + vec2(-120.0, 80.0);
    drag_to(&mut h, head, to);
    let drag = h.state().desk.docking.drag.clone().expect("a drag");
    assert_eq!(drag.size, rect.size(), "the float itself moves");
    assert!(h.state().desk.docking.placed.floats.is_empty(), "no ghost");
    release(&mut h, to);
    let floats = &h.state().desk.docks.model.floats;
    assert_eq!(floats.len(), 1);
    assert_eq!(floats[0].rect.min, rect.min + vec2(-120.0, 80.0));

    // Over the tabs of a group, it docks there.
    let head = floats[0].rect.min + vec2(24.0, TAB_STRIP / 2.0);
    let layers = stack(&h, Side::Left, 0);
    let over = layers.center_top() + vec2(0.0, TAB_STRIP / 2.0);
    drag_to(&mut h, head, over);
    release(&mut h, over);
    let model = &h.state().desk.docks.model;
    assert!(model.floats.is_empty());
    assert_eq!(model.find(PanelId::Snap), Some((Side::Left, 0)));
}

#[test]
fn a_drag_of_the_inner_edge_sets_the_width_of_a_dock() {
    let mut h = desk();
    let left = h.state().desk.rects.unwrap().left_dock.unwrap();
    let edge = left.right_center();
    pointer(&mut h, egui::Event::PointerMoved(edge));
    h.run_steps(1);
    let cursor = h.output().platform_output.cursor_icon;
    assert_eq!(cursor, egui::CursorIcon::ResizeHorizontal);
    drag_to(&mut h, edge, edge + vec2(60.0, 0.0));
    release(&mut h, edge + vec2(60.0, 0.0));
    let width = h.state().desk.docks.left_width;
    assert!((width - (left.width() + 60.0)).abs() < 1.0, "{width}");
    assert_eq!(
        h.state().desk.rects.unwrap().left_dock.unwrap().width(),
        width
    );

    let right = h.state().desk.rects.unwrap().right_dock.unwrap();
    let edge = right.left_center();
    drag_to(&mut h, edge, edge - vec2(900.0, 0.0));
    release(&mut h, edge - vec2(900.0, 0.0));
    assert_eq!(h.state().desk.docks.right_width, MAX_WIDTH);
}

#[test]
fn a_drag_of_the_line_between_two_panels_sets_their_heights() {
    let mut h = two_in_the_right_dock();
    let (top, bottom) = (stack(&h, Side::Right, 0), stack(&h, Side::Right, 1));
    let line = pos2(top.center().x, (top.bottom() + bottom.top()) / 2.0);
    pointer(&mut h, egui::Event::PointerMoved(line));
    h.run_steps(1);
    let cursor = h.output().platform_output.cursor_icon;
    assert_eq!(cursor, egui::CursorIcon::ResizeVertical);
    drag_to(&mut h, line, line + vec2(0.0, 100.0));
    release(&mut h, line + vec2(0.0, 100.0));
    let (a, b) = (stack(&h, Side::Right, 0), stack(&h, Side::Right, 1));
    assert!((a.height() - (top.height() + 100.0)).abs() < 2.0);
    assert!((b.height() - (bottom.height() - 100.0)).abs() < 2.0);
}

#[test]
fn a_click_on_the_header_folds_a_panel_and_opens_it_again() {
    let mut h = two_in_the_right_dock();
    let top = stack(&h, Side::Right, 0);
    let head = pos2(top.center().x, top.top() + TAB_STRIP / 2.0);
    pointer(&mut h, egui::Event::PointerMoved(head));
    pointer(&mut h, button(head, true));
    release(&mut h, head);
    assert!(h.state().desk.docks.model.right[0].folded);
    assert_eq!(stack(&h, Side::Right, 0).height(), TAB_STRIP);
    // A click on the active tab opens it again.
    h.get_by_label("Layers").click();
    h.run_steps(2);
    assert!(!h.state().desk.docks.model.right[0].folded);
    assert!(stack(&h, Side::Right, 0).height() > TAB_STRIP);
}

#[test]
fn each_panel_closes_and_the_panels_menu_opens_it_again() {
    let mut h = desk();
    h.get_by_label("Close Layers").click();
    h.run_steps(2);
    assert!(!docks::is_open(h.state(), PanelId::Layers));
    assert!(!Command::Panel(PanelId::Layers).checked(h.state()));

    let items = Menu::Panels.items(Workspace::Globe);
    assert!(Menu::ALL.contains(&Menu::Panels));
    assert!(items.contains(&Item::Command(Command::Panel(PanelId::Layers))));
    assert!(vale_app::ui::desk::command::all().contains(&Command::Panel(PanelId::Layers)));
    assert!(Command::Panel(PanelId::Layers).run(h.state_mut()));
    h.run_steps(2);
    assert!(docks::is_open(h.state(), PanelId::Layers));
    assert_eq!(
        h.state().desk.docks.model.find(PanelId::Layers),
        Some((Side::Left, 1))
    );

    // A floating panel has a close button too.
    let rect = Rect::from_min_size(pos2(600.0, 200.0), docks::FLOAT_SIZE);
    h.state_mut()
        .desk
        .docks
        .model
        .drop(PanelId::Snap, Drop::Float(rect));
    h.run_steps(2);
    h.get_by_label("Close Snap").click();
    h.run_steps(2);
    assert!(h.state().desk.docks.model.floats.is_empty());
}

#[test]
fn the_docks_are_saved_for_the_next_start() {
    let mut s = state();
    s.desk.docks.left_width = 360.0;
    s.desk.docks.model.right[1].folded = true;
    s.desk.docks.model.right[0].size = 2.0;
    s.desk.docks.model.close(PanelId::Layers);
    let dir = tempfile::tempdir().unwrap();
    s.projects = vale_app::projects::Locations::single(dir.path());
    s.save_resume();
    let mut next = state();
    next.projects = vale_app::projects::Locations::single(dir.path());
    next.restore();
    assert_eq!(next.desk.docks.left_width, 360.0);
    assert_eq!(next.desk.docks.model, s.desk.docks.model);
}

#[test]
fn a_dock_slides_and_fades_and_with_reduce_motion_only_fades() {
    for reduce in [false, true] {
        let mut s = state();
        s.headless = false;
        s.reduce_motion = reduce;
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(WINDOW.0, WINDOW.1))
            .with_pixels_per_point(1.0)
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(|ui, state: &mut AppState| draw(ui, state), s);
        h.run_steps(30);
        h.state_mut().desk.docks.left_open = false;
        h.run_steps(3);
        let docks = &h.state().desk.docks;
        let fade = docks.fade[0];
        assert!(fade > 0.0 && fade < 1.0, "{fade}");
        let shown = docks.shown[0];
        match reduce {
            false => assert!(shown > 0.0 && shown < 1.0, "{shown}"),
            true => assert_eq!(shown, 1.0),
        }
        // About 200 ms later, the dock is gone.
        h.run_steps(12);
        assert_eq!(h.state().desk.docks.fade[0], 0.0);
        assert!(h.state().desk.rects.unwrap().left_dock.is_none());
    }
}

#[test]
fn a_resize_does_not_turn_the_globe() {
    let mut h = two_in_the_right_dock();
    let view = h.state().globe.view;
    // The inner edge of the right dock, away from the line between the
    // panels.
    let right = h.state().desk.rects.unwrap().right_dock.unwrap();
    let edge = right.left_center() - vec2(0.0, 150.0);
    drag_to(&mut h, edge, edge - vec2(80.0, 0.0));
    release(&mut h, edge - vec2(80.0, 0.0));
    assert_eq!(h.state().globe.view, view, "the edge of the dock");
    // The line between two panels.
    let (top, bottom) = (stack(&h, Side::Right, 0), stack(&h, Side::Right, 1));
    let line = pos2(top.center().x, (top.bottom() + bottom.top()) / 2.0);
    drag_to(&mut h, line, line + vec2(-60.0, 100.0));
    release(&mut h, line + vec2(-60.0, 100.0));
    assert_eq!(h.state().globe.view, view, "the line between two panels");
}

#[test]
fn a_drag_of_an_edge_or_a_corner_resizes_a_floating_panel() {
    let mut s = state();
    let rect = Rect::from_min_size(pos2(600.0, 200.0), docks::FLOAT_SIZE);
    s.desk.docks.model.drop(PanelId::Snap, Drop::Float(rect));
    let mut h = desk_with(s, WINDOW);
    let view = h.state().globe.view;
    let corner = rect.right_bottom() - vec2(3.0, 3.0);
    pointer(&mut h, egui::Event::PointerMoved(corner));
    h.run_steps(1);
    let cursor = h.output().platform_output.cursor_icon;
    assert_eq!(cursor, egui::CursorIcon::ResizeNwSe);
    drag_to(&mut h, corner, corner + vec2(60.0, 40.0));
    release(&mut h, corner + vec2(60.0, 40.0));
    let r = h.state().desk.docks.model.floats[0].rect;
    assert_eq!(r.min, rect.min);
    assert!((r.width() - (rect.width() + 60.0)).abs() < 1.0, "{r:?}");
    assert!((r.height() - (rect.height() + 40.0)).abs() < 1.0, "{r:?}");

    let left = pos2(r.left() + 2.0, r.center().y);
    drag_to(&mut h, left, left - vec2(50.0, 0.0));
    release(&mut h, left - vec2(50.0, 0.0));
    let after = h.state().desk.docks.model.floats[0].rect;
    assert!((after.left() - (r.left() - 50.0)).abs() < 1.0, "{after:?}");
    assert_eq!(after.right(), r.right());
    assert_eq!(h.state().globe.view, view, "the globe stays");
    assert_eq!(h.state().desk.docking.drag, None, "a resize is not a move");
}

/// A desk with the brush on a height layer. The brush paints only with a
/// texture format.
fn brushing() -> Desk {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = vale_app::globe::Tool::Brush;
    h.state_mut().globe.format = Some(eframe::wgpu::TextureFormat::Bgra8Unorm);
    h.run_steps(3);
    assert!(h.state().globe.brushing());
    h
}

/// Drags from `from` across the globe to `to`, and returns true if the brush
/// painted on the way.
fn paints_on_the_way(h: &mut Desk, from: Pos2, to: Pos2) -> bool {
    let mut painted = false;
    pointer(h, egui::Event::PointerMoved(from));
    pointer(h, button(from, true));
    for k in 1..=8 {
        let pos = from + (to - from) * (k as f32 / 8.0);
        pointer(h, egui::Event::PointerMoved(pos));
        painted |= h.state().globe.input.mouse;
    }
    release(h, to);
    painted || h.state().can_undo()
}

#[test]
fn a_drag_of_a_panel_across_the_globe_does_not_paint() {
    let mut h = brushing();
    let globe = h.state().desk.rects.unwrap().free.center();
    let mut sanity = brushing();
    assert!(
        paints_on_the_way(&mut sanity, globe, globe + vec2(40.0, 0.0)),
        "the brush paints"
    );
    // The tab of a docked panel.
    let layers = stack(&h, Side::Left, 0);
    let tab = layers.min + vec2(24.0, TAB_STRIP / 2.0);
    assert!(!paints_on_the_way(&mut h, tab, globe), "a docked tab");
    // The header and each edge of a floating panel.
    let rect = h.state().desk.docks.model.floats[0].rect;
    let head = pos2(rect.right() - 60.0, rect.top() + 4.0);
    assert!(
        !paints_on_the_way(&mut h, head, globe - vec2(200.0, 0.0)),
        "a float header"
    );
    let rect = h.state().desk.docks.model.floats[0].rect;
    let left = pos2(rect.left() + 1.0, rect.center().y);
    assert!(
        !paints_on_the_way(&mut h, left, left - vec2(60.0, 0.0)),
        "a float edge"
    );
    // The inner edge of a dock.
    let right = h.state().desk.rects.unwrap().right_dock.unwrap();
    let edge = right.left_center() - vec2(0.0, 150.0);
    assert!(
        !paints_on_the_way(&mut h, edge, edge - vec2(80.0, 0.0)),
        "a dock edge"
    );
}
