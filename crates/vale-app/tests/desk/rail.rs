//! The rail, the mode list, and the view control.

use eframe::egui::{self, Modifiers, Pos2, Rect, pos2};
use egui_kittest::kittest::{NodeT, Queryable};
use vale_app::globe::{Tool, WorldView};
use vale_app::ui::desk::rail::{self, Edge};
use vale_app::ui::desk::{Platform, modes, view_control};
use vale_app::ui::{LayerRef, Workspace};
use vale_terrain::Mode;

use crate::{Desk, WINDOW, desk, desk_with, painted_texts, state};

/// The place of the cell `name` on the rail.
fn cell(h: &Desk, name: &str) -> Rect {
    let rail = h.state().desk.rail.rect.expect("the rail drew");
    h.get_all_by_label(name)
        .map(|n| n.rect())
        .find(|r| rail.contains_rect(*r))
        .unwrap_or_else(|| panic!("no cell {name} on the rail"))
}

#[test]
fn the_rail_holds_the_tools_in_order_then_undo_and_redo() {
    let h = desk();
    let names = [
        "Pan",
        rail::BRUSH,
        "Line",
        "Polygon",
        "Polygon brush",
        "Point",
        "Select",
        "Vertex",
        "Split",
        "Measure",
        rail::UNDO,
        rail::REDO,
    ];
    let tops: Vec<f32> = names.iter().map(|n| cell(&h, n).top()).collect();
    assert!(
        tops.windows(2).all(|w| w[0] < w[1]),
        "{names:?} at {tops:?}"
    );
    let rail = h.state().desk.rail.rect.unwrap();
    assert_eq!(rail.width(), 40.0);
}

#[test]
fn a_cell_that_cannot_act_is_dim() {
    let h = desk();
    // The sample world has no edit to undo.
    assert!(!h.state().can_undo());
    assert!(h.get_by_label(rail::UNDO).accesskit_node().is_disabled());
}

#[test]
fn a_tooltip_shows_the_name_and_the_key() {
    let mut s = state();
    s.desk.platform = Platform::Linux;
    s.globe.brush.mode = Mode::Smooth;
    assert_eq!(rail::tooltip(&s, "Select"), "Select (V)");
    assert_eq!(rail::tooltip(&s, "Line"), "Line (L)");
    assert_eq!(rail::tooltip(&s, "Pan"), "Pan (H)");
    assert_eq!(rail::tooltip(&s, rail::BRUSH), "Smooth (S)");
    assert_eq!(rail::tooltip(&s, rail::UNDO), "Undo (Ctrl+Z)");
    assert_eq!(rail::tooltip(&s, "Polygon brush"), "Polygon brush");
    assert_eq!(rail::tooltip(&s, rail::REDO), "Redo (Ctrl+Shift+Z)");

    let mut h = desk_with(s, WINDOW);
    let at = cell(&h, "Select").center();
    h.event(egui::Event::PointerMoved(at));
    for _ in 0..30 {
        h.step();
    }
    assert!(painted_texts(&h).contains(&"Select (V)".to_owned()));
}

#[test]
fn the_brush_cell_opens_the_mode_list() {
    let mut s = state();
    s.add_height();
    let mut h = desk_with(s, WINDOW);
    h.get_by_label(rail::BRUSH).click();
    h.run_steps(2);
    assert!(h.state().desk.modes.open);
    let texts = painted_texts(&h);
    for group in ["Sculpt", "Land", "Sea floor"] {
        assert!(texts.contains(&group.to_owned()), "{group} in {texts:?}");
    }
}

#[test]
fn the_mode_list_disables_the_modes_that_the_range_lacks() {
    let mut s = state();
    s.add_height();
    let id = s.doc.project.rasters()[0].id;
    s.select(Some(LayerRef::Raster(id)));
    let sea = vale_terrain::Elevation::new(-6000.0, -200.0).unwrap();
    s.set_raster_range(id, sea, vale_terrain::RangeMode::Keep)
        .unwrap();
    let mut h = desk_with(s, WINDOW);
    h.get_by_label(rail::BRUSH).click();
    h.run_steps(2);
    let off = |h: &Desk, name: &str| h.get_by_label(name).accesskit_node().is_disabled();
    assert!(off(&h, "Carve"));
    assert!(off(&h, "Mountains"));
    assert!(!off(&h, "Trench"));
    assert!(!off(&h, "Raise"));

    let land = vale_terrain::Elevation::new(0.0, 3000.0).unwrap();
    let keep = vale_terrain::RangeMode::Keep;
    h.state_mut().set_raster_range(id, land, keep).unwrap();
    h.run_steps(2);
    assert!(!off(&h, "Carve"));
    assert!(off(&h, "Trench"));
    crate::screenshot::save(&mut h, "desk-mode-list-land-only");
}

#[test]
fn a_mode_from_the_list_is_recorded_as_recent() {
    let mut h = desk();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().desk.modes.open = true;
    h.run_steps(2);
    h.get_by_label("Smooth").click();
    h.run_steps(2);
    let s = h.state();
    assert_eq!(s.globe.brush.mode, Mode::Smooth);
    assert!(!s.desk.modes.open);
    assert_eq!(s.desk.modes.recent, vec![Mode::Raise]);

    let mut list = modes::ModesState::default();
    for mode in [
        Mode::Raise,
        Mode::Lower,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Lower,
    ] {
        list.record(mode);
    }
    let want = [Mode::Lower, Mode::Paint, Mode::Flatten, Mode::Smooth];
    assert_eq!(list.recent, want);
}

#[test]
fn the_search_filters_the_modes() {
    let found = modes::visible("RIDGE");
    let names: Vec<&str> = found
        .iter()
        .flat_map(|(_, m)| m.iter().map(|e| e.0))
        .collect();
    assert_eq!(names, ["Ridge", "Ocean ridge"]);
    assert_eq!(
        found.iter().map(|g| g.0).collect::<Vec<_>>(),
        ["Land", "Sea floor"]
    );

    let mut h = desk();
    h.state_mut().desk.modes.open = true;
    h.state_mut().desk.modes.query = "trench".to_owned();
    h.run_steps(2);
    let texts = painted_texts(&h);
    assert!(texts.contains(&"Trench".to_owned()));
    assert!(!texts.contains(&"Raise".to_owned()));
    assert!(!texts.contains(&"Sculpt".to_owned()));
}

/// Drags with the primary button from `from` to `to`.
fn drag(h: &mut Desk, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(
            from + (to - from) * (i as f32 / 8.0),
        ));
        h.step();
    }
    h.event(button(to, false));
    h.run_steps(3);
}

#[test]
fn a_drag_moves_the_rail_to_each_edge() {
    let mut h = desk();
    let free = h.state().desk.rects.unwrap().free;
    let c = free.center();
    let targets = [
        (Edge::Top, pos2(c.x, free.top() + 10.0)),
        (Edge::Right, pos2(free.right() - 10.0, c.y)),
        (Edge::Bottom, pos2(c.x, free.bottom() - 10.0)),
        (Edge::Left, pos2(free.left() + 10.0, c.y)),
    ];
    for (edge, to) in targets {
        let from = cell(&h, "Pan").center();
        drag(&mut h, from, to);
        let state = h.state();
        assert_eq!(state.desk.rail.edge, edge);
        let rect = state.desk.rail.rect.unwrap();
        match edge {
            Edge::Top => assert_eq!(rect.top(), free.top()),
            Edge::Bottom => assert!(rect.bottom() <= free.bottom() && rect.bottom() > c.y),
            Edge::Left => assert_eq!(rect.left(), free.left()),
            Edge::Right => assert_eq!(rect.right(), free.right()),
        }
        assert_eq!(
            edge.horizontal(),
            rect.width() > rect.height(),
            "{edge:?} {rect:?}"
        );
    }
}

#[test]
fn the_view_control_switches_the_view_and_zooms() {
    let mut h = desk();
    h.get_by_label(view_control::FLAT).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.world_view, WorldView::Flat);
    let zoom = h.state().globe.zoom();
    h.get_by_label(view_control::ZOOM_IN).click();
    h.run_steps(2);
    assert!(h.state().globe.zoom() > zoom);
    h.get_by_label(view_control::ZOOM_OUT).click();
    h.get_by_label(view_control::ZOOM_OUT).click();
    h.run_steps(2);
    assert!(h.state().globe.zoom() < zoom);
    h.get_by_label(view_control::GLOBE).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.world_view, WorldView::Globe);
}

#[test]
fn the_atlas_rail_has_fit_map_and_the_view_control_only_zooms() {
    let mut s = state();
    s.workspace = Workspace::Atlas;
    let h = desk_with(s, WINDOW);
    assert!(h.query_all_by_label(rail::FIT_MAP).next().is_some());
    assert!(h.query_by_label(view_control::FLAT).is_none());
    assert!(h.query_by_label(view_control::ZOOM_IN).is_some());
}

#[test]
fn the_recent_modes_are_saved_for_the_next_start() {
    let mut s = state();
    s.desk.modes.record(Mode::Smooth);
    s.desk.modes.record(Mode::Raise);
    let dir = tempfile::tempdir().unwrap();
    s.projects = vale_app::projects::Locations::single(dir.path());
    s.save_resume();
    let mut next = state();
    next.projects = vale_app::projects::Locations::single(dir.path());
    next.restore();
    assert_eq!(next.desk.modes.recent, [Mode::Raise, Mode::Smooth]);
}
