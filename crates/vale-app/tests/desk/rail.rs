//! The rail, the mode list, and the view control.

use eframe::egui::{self, Modifiers, Pos2, Rect, pos2};
use egui_kittest::kittest::{NodeT, Queryable};
use vale_app::globe::{Tool, WorldView};
use vale_app::ui::Workspace;
use vale_app::ui::desk::rail::{self, Edge};
use vale_app::ui::desk::{Platform, modes, view_control};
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
fn a_mode_from_the_list_is_recorded_as_recent() {
    let mut s = state();
    s.add_height();
    let mut h = desk_with(s, WINDOW);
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

/// Clicks the off control at `rect`, and returns the texts of the frame.
fn click_off(h: &mut Desk, rect: Rect) -> Vec<String> {
    let at = rect.center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    painted_texts(h)
}

fn select_named(h: &mut Desk, name: &str) {
    let layers = h.state().doc.project.layers();
    let layer = layers.iter().find(|l| l.name == name).unwrap();
    let layer = match layer.kind {
        vale_store::LayerKind::Raster(id) => vale_app::ui::LayerRef::Raster(id),
        _ => vale_app::ui::LayerRef::Vector(layer.id),
    };
    h.state_mut().select(Some(layer));
    h.run_steps(2);
}

/// The reason that a click on the off rail cell `name` shows.
fn why_off(h: &mut Desk, name: &str) -> String {
    assert!(
        h.get_by_label(name).accesskit_node().is_disabled(),
        "{name} is on"
    );
    let tool = h.state().globe.tool;
    let texts = click_off(h, cell(h, name));
    assert_eq!(h.state().globe.tool, tool, "{name}");
    let why = h.state().blocks();
    let block = match name {
        rail::BRUSH => why.raster(),
        _ => {
            let tool = vale_app::ui::pad::VECTOR_TOOLS
                .iter()
                .find(|t| t.name == name);
            why.tool(tool.unwrap().tool)
        }
    };
    let text = block.expect("a reason").text();
    assert!(
        texts.iter().any(|t| t == text),
        "{name}: {text} in {texts:?}"
    );
    text.to_owned()
}

#[test]
fn a_click_on_an_off_rail_cell_says_which_layer_to_select_or_add() {
    let mut h = desk();
    assert_eq!(why_off(&mut h, rail::BRUSH), "Add a raster layer");
    h.state_mut().add_height();
    h.run_steps(2);
    select_named(&mut h, "Rivers");
    assert_eq!(why_off(&mut h, rail::BRUSH), "Select a raster layer");
    assert_eq!(why_off(&mut h, "Polygon"), "Select a polygon layer");
    assert_eq!(why_off(&mut h, "Point"), "Select a point layer");
    select_named(&mut h, "Land");
    assert_eq!(why_off(&mut h, "Line"), "Select a line layer");
    select_named(&mut h, "Places");
    assert_eq!(why_off(&mut h, "Vertex"), "Select a line or polygon layer");
    let rivers = h
        .state()
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    assert!(h.state_mut().remove_layer(rivers));
    h.run_steps(2);
    assert_eq!(why_off(&mut h, "Line"), "Add a line layer");
}

#[test]
fn a_click_on_an_off_mode_says_to_select_a_height_layer() {
    let mut s = state();
    s.add_height();
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 256,
        rock_cell: vale_terrain::ROCK_CELL,
    };
    s.add_raster(rain).unwrap();
    let mut h = desk_with(s, WINDOW);
    select_named(&mut h, "Rain");
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().desk.modes.open = true;
    h.run_steps(2);
    let name = vale_app::ui::panels::MOUNTAINS;
    let row = h.get_by_label(name);
    assert!(row.accesskit_node().is_disabled());
    let rect = row.rect();
    let texts = click_off(&mut h, rect);
    assert!(
        texts.iter().any(|t| t == "Select a height layer"),
        "{texts:?}"
    );
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    assert!(h.state().desk.modes.open);
    // A click on a mode that is on chooses it, and the reason goes.
    h.get_by_label("Smooth").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Smooth);
    assert!(
        !painted_texts(&h)
            .iter()
            .any(|t| t == "Select a height layer")
    );
}
