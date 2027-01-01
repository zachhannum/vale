//! The cells of the rail that open a card, a list, or a panel, and the
//! Toolbox panel.

use std::collections::HashSet;

use eframe::egui::{self, Key, Pos2, Rect, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use vale_app::globe::Tool;
use vale_app::globe::brush::AreaPaint;
use vale_app::globe::combine::PolygonMode;
use vale_app::globe::select::FeatureRef;
use vale_app::ui::desk::command::{Command, Item, Menu};
use vale_app::ui::desk::docks::{self, PanelId};
use vale_app::ui::desk::rail::{self, Edge, Room};
use vale_app::ui::orient::ORIENT_DOWNHILL;
use vale_app::ui::pad::flyout::Flyout;
use vale_app::ui::pad::selectable::{ACTIVE_LAYER, DESELECT_ALL, SELECT_ALL, SELECTABLE};
use vale_app::ui::pad::toolbox::{GROUPS, RUN, exists};
use vale_app::ui::pad::{
    AREA_PAINT, AREA_PAINTS, LayerRef, MEASURE, POLYGON_MODE, RESET_PINS, SNAP, SNAP_HINT,
    SNAP_HINT_DESK,
};
use vale_app::ui::{AppState, Workspace, select};
use vale_store::{Feature, Field, FieldType, Geometry, LayerId, Value};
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

/// A click with `button` at `pos`.
fn click_with(h: &mut Desk, pos: Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
}

/// A click on the cell `name` of the rail.
fn click_cell(h: &mut Desk, name: &str) {
    let at = cell(h, name).center();
    click_at(h, at);
}

fn click_at(h: &mut Desk, pos: Pos2) {
    click_with(h, pos, egui::PointerButton::Primary);
}

/// A click on the widget with the label `name`.
fn click(h: &mut Desk, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

/// A place on the canvas away from the rail, the docks, and the cards.
fn canvas(h: &Desk) -> Pos2 {
    let free = h.state().desk.rects.unwrap().free;
    free.center() + vec2(free.width() / 4.0, 0.0)
}

/// True if `card` is beside the rail, on the side of the canvas.
fn beside_rail(h: &Desk, card: Rect) -> bool {
    let s = h.state();
    let rail = s.desk.rail.rect.unwrap();
    match s.desk.rail.edge {
        Edge::Left => card.left() > rail.right(),
        Edge::Right => card.right() < rail.left(),
        Edge::Top => card.top() > rail.bottom(),
        Edge::Bottom => card.bottom() < rail.top(),
    }
}

/// A polygon layer with two squares with different names, active, and the
/// Select tool with both squares selected.
fn two_provinces() -> (Desk, LayerId) {
    let mut s = state();
    let id = s.doc.add_layer(vale_store::GeometryKind::Polygon);
    let mut refs = Vec::new();
    for (x, name) in [(10.0, "West"), (20.0, "East")] {
        let ring = vec![[x, -10.0], [x + 6.0, -10.0], [x + 6.0, 0.0], [x, 0.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        let uuid = feature.uuid();
        let project = &mut s.doc.project;
        assert!(project.add_feature(id, feature));
        project.add_field(id, Field::new("name", FieldType::Text));
        let one = HashSet::from([uuid]);
        let value = Value::Text(name.into());
        assert_eq!(project.set_attribute_of(id, &one, "name", &value), 1);
        refs.push(FeatureRef { layer: id, uuid });
    }
    s.select(Some(LayerRef::Vector(id)));
    s.globe.tool = Tool::Select;
    s.set_feature_selection(refs);
    let mut h = desk_with(s, WINDOW);
    h.run_steps(2);
    (h, id)
}

fn features(h: &Desk, id: LayerId) -> usize {
    h.state().doc.layer(id).unwrap().features.len()
}

#[test]
fn the_toolbox_command_opens_the_panel_with_each_operation() {
    let mut h = desk();
    let tools = Menu::Tools.items(Workspace::Globe);
    assert!(tools.contains(&Item::Command(Command::Toolbox)));
    assert!(!docks::visible(h.state(), PanelId::Toolbox));
    assert!(Command::Toolbox.run(h.state_mut()));
    h.run_steps(3);
    assert!(docks::visible(h.state(), PanelId::Toolbox));
    // The Toolbox is a tab beside Layers.
    let model = &h.state().desk.docks.model;
    assert_eq!(model.find(PanelId::Toolbox), model.find(PanelId::Layers));
    let names: Vec<&str> = (GROUPS.iter())
        .flat_map(|(_, ops)| ops.iter().map(|(name, _)| *name))
        .collect();
    assert_eq!(
        names,
        [
            "Polygonize",
            "Contour lines",
            ORIENT_DOWNHILL,
            "Smooth",
            "Simplify",
            "Dissolve",
            "Clip"
        ]
    );
    for name in names {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
        let tile = h.get_all_by_label(name).next().unwrap();
        assert_eq!(tile.accesskit_node().is_disabled(), !exists(name), "{name}");
    }
    crate::screenshot::save(&mut h, "desk-toolbox");
    // The Toolbox has no place in the Atlas workspace.
    h.state_mut().workspace = Workspace::Atlas;
    assert!(!Command::Toolbox.enabled(h.state()));
}

#[test]
fn orient_lines_downhill_runs_from_the_desktop_toolbox() {
    use vale_app::ui::RasterSpec;
    let mut s = state();
    let height = s.add_raster(RasterSpec::height("Height", 128)).unwrap();
    crate::common::paint_valley(s.globe.raster_map_mut(height).unwrap(), 0.0);
    let text = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0.5,-38.0],[0.5,-5.0]]}}]}"#;
    let imported = vale_import::geojson::read_str("Streams", text).unwrap();
    let streams = s.doc.add_imported(imported)[0];
    s.select(Some(LayerRef::Vector(streams)));
    let mut h = desk_with(s, WINDOW);
    Command::Toolbox.run(h.state_mut());
    h.run_steps(3);
    click(&mut h, ORIENT_DOWNHILL);
    click(&mut h, RUN);
    assert!(h.query_by_label("Reversed 1 line.").is_some());
    let line = &h.state().doc.layer(streams).unwrap().features[0].geometry;
    assert_eq!(
        *line,
        Geometry::Lines(vec![vec![[0.5, -5.0], [0.5, -38.0]]])
    );
    click(&mut h, "Back to Toolbox");
    click(&mut h, "Polygonize");
    let before = h.state().doc.project.layers().len();
    click(&mut h, RUN);
    for _ in 0..200 {
        if h.state().doc.project.layers().len() > before {
            break;
        }
        h.step();
    }
    assert!(h.state().doc.project.layers().len() > before);
}

#[test]
fn merge_opens_its_list_beside_the_rail_and_merges() {
    let (mut h, id) = two_provinces();
    click_cell(&mut h, select::MERGE);
    assert!(h.state().merging);
    let names: Vec<String> = h.state().merge_choices().into_iter().map(|c| c.1).collect();
    assert_eq!(names.len(), 2);
    let row = h.get_by_label(&names[1]).rect();
    assert!(beside_rail(&h, row), "{row:?}");
    crate::screenshot::save(&mut h, "desk-merge");
    click(&mut h, &names[1]);
    assert!(!h.state().merging);
    assert_eq!(features(&h, id), 1);
}

#[test]
fn a_click_outside_the_list_of_merge_or_esc_closes_it() {
    let (mut h, id) = two_provinces();
    click_cell(&mut h, select::MERGE);
    assert!(h.state().merging);
    let at = canvas(&h);
    click_at(&mut h, at);
    assert!(!h.state().merging);
    // The click on the canvas cleared the selection, so select again.
    let refs: Vec<FeatureRef> = (h.state().doc.layer(id).unwrap().features.iter())
        .map(|f| FeatureRef {
            layer: id,
            uuid: f.uuid(),
        })
        .collect();
    h.state_mut().set_feature_selection(refs.clone());
    h.run_steps(2);
    click_cell(&mut h, select::MERGE);
    assert!(h.state().merging);
    // A second click on the cell closes the list.
    click_cell(&mut h, select::MERGE);
    assert!(!h.state().merging);
    click_cell(&mut h, select::MERGE);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!h.state().merging);
    assert_eq!(features(&h, id), 2);
}

#[test]
fn the_selectable_cell_opens_its_list_in_the_world_select_tool() {
    let (mut h, id) = two_provinces();
    click_cell(&mut h, SELECTABLE);
    assert!(h.state().pad.selectable);
    for name in [ACTIVE_LAYER, SELECT_ALL, DESELECT_ALL] {
        let row = h.get_by_label(name).rect();
        assert!(beside_rail(&h, row), "{name}");
    }
    crate::screenshot::save(&mut h, "desk-selectable");
    click(&mut h, DESELECT_ALL);
    assert!(!h.state().selectable_checked(id));
    assert!(h.state().pad.selectable);
    click(&mut h, SELECT_ALL);
    assert!(h.state().selectable_checked(id));
    let at = canvas(&h);
    click_at(&mut h, at);
    assert!(!h.state().pad.selectable);
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    assert!(h.query_by_label(SELECTABLE).is_none());
}

#[test]
fn the_selectable_cell_opens_its_list_in_the_atlas_select_tool() {
    use vale_app::ui::atlas::{self, AtlasTool};
    let mut s = state();
    s.workspace = Workspace::Atlas;
    let frame = atlas::add_frame(&mut s).expect("a frame");
    s.atlas.tool = AtlasTool::Select;
    atlas::enter_frame(&mut s, frame);
    let mut h = desk_with(s, WINDOW);
    click_cell(&mut h, SELECTABLE);
    assert!(h.state().pad.selectable);
    let row = h.get_by_label(DESELECT_ALL).rect();
    assert!(beside_rail(&h, row));
    click(&mut h, DESELECT_ALL);
    assert!(h.state().selectable_layers().is_empty());
    click(&mut h, ACTIVE_LAYER);
    assert_eq!(h.state().selectable, select::Selectable::Active);
}

#[test]
fn the_polygon_mode_cell_opens_its_flyout_beside_the_rail_at_each_edge() {
    let mut s = state();
    let id = s.doc.add_layer(vale_store::GeometryKind::Polygon);
    s.select(Some(LayerRef::Vector(id)));
    s.globe.tool = Tool::Polygon;
    let mut h = desk_with(s, WINDOW);
    let open = |h: &Desk| h.state().pad.flyouts.open == Some(Flyout::PolygonMode);
    for edge in Edge::ALL {
        rail::set_edge(h.state_mut(), edge);
        h.run_steps(3);
        click_cell(&mut h, POLYGON_MODE);
        assert!(open(&h), "{edge:?}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        assert!(beside_rail(&h, flyout), "{edge:?} {flyout:?}");
        let add = h.get_by_label("Add").rect();
        assert!(flyout.contains_rect(add), "{edge:?}");
        let name = format!("desk-polygon-mode-{edge:?}").to_lowercase();
        crate::screenshot::save(&mut h, &name);
        click(&mut h, "Add");
        assert_eq!(h.state().globe.line.polygon_mode, PolygonMode::Add);
        assert!(!open(&h), "{edge:?}");
        h.state_mut().globe.line.polygon_mode = PolygonMode::New;
    }
    // A click outside closes the flyout.
    click_cell(&mut h, POLYGON_MODE);
    assert!(open(&h));
    let at = canvas(&h);
    click_at(&mut h, at);
    assert!(!open(&h));
}

#[test]
fn the_area_cell_opens_its_flyout_for_mountains_island_and_basin() {
    let mut s = state();
    s.add_height();
    s.globe.tool = Tool::Brush;
    let mut h = desk_with(s, WINDOW);
    let open = |h: &Desk| h.state().pad.flyouts.open == Some(Flyout::AreaPaint);
    for (mode, rows) in [
        (Mode::Mountains, 2),
        (Mode::Island, 2),
        (Mode::Tilt, 2),
        (Mode::Land, 2),
        (Mode::Basin, 3),
    ] {
        h.state_mut().globe.brush.mode = mode;
        h.state_mut().globe.brush.area_paint = AreaPaint::Add;
        h.run_steps(3);
        click_cell(&mut h, AREA_PAINT);
        assert!(open(&h), "{mode:?}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        assert!(beside_rail(&h, flyout), "{mode:?}");
        let last = AREA_PAINTS[rows - 1];
        let row = h.get_by_label(last.0).rect();
        assert!(flyout.contains_rect(row), "{mode:?}");
        click(&mut h, last.0);
        assert_eq!(h.state().globe.brush.area_paint, last.2, "{mode:?}");
        assert!(!open(&h), "{mode:?}");
    }
    h.state_mut().globe.brush.mode = Mode::Raise;
    h.run_steps(3);
    assert!(h.query_by_label(AREA_PAINT).is_none());
}

#[test]
fn the_cards_of_the_rail_stay_in_the_free_canvas_at_each_edge() {
    let mut h = desk();
    for edge in Edge::ALL {
        rail::set_edge(h.state_mut(), edge);
        h.run_steps(3);
        let room = Room::of(h.state()).unwrap();
        let view = h.state().desk.rects.unwrap().view_control;
        let card = room.card(vec2(400.0, 50.0));
        assert!(card.bottom() < view.top(), "{edge:?}");
        assert!(!card.intersects(room.rail), "{edge:?}");
        let cell = cell(&h, "Pan");
        let place = room.beside(cell, vec2(200.0, 100.0));
        assert!(room.area.contains_rect(place), "{edge:?}");
        assert!(beside_rail(&h, place), "{edge:?}");
    }
}

/// Draws a stroke through these places with the pen API, and waits for its
/// held result.
fn pen_places(h: &mut Desk, places: impl IntoIterator<Item = (f64, f64)>) {
    use vale_app::globe::math::lonlat_to_dir;
    h.state_mut().globe.pen_down();
    for (lon, lat) in places {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 0.05,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
}

#[test]
#[ignore = "gpu"]
fn a_held_stroke_has_its_card_on_the_desktop_canvas() {
    use vale_app::headless;
    use vale_app::ui::panels::{APPLY, DISCARD, FLIP_SIDE, peak_text};
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(WINDOW.0), f64::from(WINDOW.1));
    let mut h = headless::ui_harness(state(), size, 1.0, setup);
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Mountains;
    h.run_steps(4);
    pen_places(&mut h, (0..=30).map(|i| (-15.0 + f64::from(i), 0.0)));
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    let view = h.state().desk.rects.unwrap().view_control;
    let apply = h.get_by_label(APPLY).rect();
    assert!(apply.bottom() < view.top());
    assert!(h.query_by_label(DISCARD).is_some());
    assert!(h.query_by_label(FLIP_SIDE).is_none());
    let peak = peak_text(h.state().globe.held_peak_m().unwrap());
    assert!(h.query_by_label(&peak).is_some(), "{peak}");
    crate::screenshot::save(&mut h, "desk-held-mountains");
    click(&mut h, DISCARD);
    assert!(h.state().globe.holding().is_none());

    use vale_terrain::Elevation;
    h.state_mut()
        .globe
        .map
        .fill(Elevation::default().level(-4000.0));
    h.state_mut().globe.brush.mode = Mode::Trench;
    h.run_steps(4);
    pen_places(&mut h, (0..=30).map(|i| (-15.0 + f64::from(i), 10.0)));
    assert_eq!(h.state().globe.holding(), Some(Mode::Trench));
    // The Tool panel has a Flip side row too. The card is at the bottom.
    let card = |h: &Desk, name: &str| {
        (h.get_all_by_label(name).map(|n| n.rect()))
            .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let flip = card(&h, FLIP_SIDE);
    assert!(flip.bottom() < view.top() && (flip.bottom() - card(&h, APPLY).bottom()).abs() < 1.0);
    click_at(&mut h, flip.center());
    assert_eq!(h.state().globe.holding(), Some(Mode::Trench));
    let apply = card(&h, APPLY);
    click_at(&mut h, apply.center());
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// Pictures of a held tilt and of one that changes only the rock, for a
/// person to look at.
#[test]
#[ignore = "manual"]
fn manual_pictures_of_a_held_tilt() {
    use vale_app::globe::view::GlobeView;
    use vale_app::headless;
    use vale_terrain::Elevation;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(WINDOW.0), f64::from(WINDOW.1));
    let mut h = headless::ui_harness(state(), size, 1.0, setup);
    h.set_render_every_step(true);
    h.state_mut().add_height();
    let globe = &mut h.state_mut().globe;
    globe.map.fill(Elevation::default().level(150.0));
    globe.map.set_rock_detail(Some(1));
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Tilt;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 5.0;
    h.run_steps(4);
    for (height, erosion, particles, name) in [
        (150.0, 0.5, false, "desk-tilt"),
        (150.0, 0.5, true, "desk-tilt-particles"),
        (0.0, 0.0, false, "desk-tilt-rock"),
    ] {
        let brush = &mut h.state_mut().globe.brush;
        (brush.tilt_height_m, brush.tilt_erosion) = (height, erosion);
        brush.tilt_particles = particles;
        h.run_steps(4);
        pen_places(&mut h, (0..=12).map(|i| (-3.0 + 0.5 * f64::from(i), 0.0)));
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.step();
        }
        assert_eq!(h.state().globe.holding(), Some(Mode::Tilt));
        crate::screenshot::save(&mut h, name);
        h.state_mut().globe.discard_held();
        h.run_steps(4);
    }
}

/// Pictures of the area brushes with an irregular edge, for a person to look
/// at. Each picture has two strokes at one place of the globe, one above the
/// other. The seed of the world changes both edges.
#[test]
#[ignore = "manual"]
fn manual_pictures_of_irregular_areas() {
    use vale_app::globe::view::GlobeView;
    use vale_app::headless;
    use vale_terrain::Elevation;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state(), (1100.0, 900.0), 1.0, setup);
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.view = GlobeView {
        zoom: 5.0,
        ..GlobeView::centered(0.0, 0.0)
    };
    for (mode, name, ground) in [
        (Mode::Mountains, "mountains", 150.0),
        (Mode::Island, "island", -3000.0),
        (Mode::Basin, "basin", 150.0),
        (Mode::Tilt, "tilt", 150.0),
        (Mode::Compress, "compress", 2500.0),
    ] {
        let globe = &mut h.state_mut().globe;
        globe.map.fill(Elevation::default().level(ground));
        globe.brush.mode = mode;
        if mode == Mode::Compress {
            globe.brush.compress_target_m = 800.0;
        }
        for seed in 1..=3 {
            h.state_mut().doc.project.world.seed = seed;
            for irregularity in [0.0, 0.5, 1.0] {
                let brush = &mut h.state_mut().globe.brush;
                *brush.irregularity_mut().expect("an area brush") = irregularity;
                h.run_steps(4);
                for y in [2.6, -2.6] {
                    let place = |i: i32| {
                        let x = f64::from(i) * 0.25;
                        (x, y + 0.8 * (0.9 * x).sin())
                    };
                    pen_places(&mut h, (-16..=16).map(place));
                }
                for _ in 0..400 {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    h.step();
                }
                let percent = (irregularity * 100.0) as u32;
                let name = format!("area-{name}-{seed}-{percent}");
                crate::screenshot::save(&mut h, &name);
                h.state_mut().globe.discard_held();
                h.run_steps(4);
            }
        }
    }
}

#[test]
fn brush_settings_and_b_open_the_tool_panel() {
    let mut h = desk();
    h.state_mut().globe.tool = Tool::Measure;
    h.run_steps(2);
    // The Tool panel moves to a float, behind another tab.
    let model = &mut h.state_mut().desk.docks.model;
    model.drop(
        PanelId::Tool,
        vale_app::ui::desk::docking::Drop::Tabs(docks::Side::Left, 0),
    );
    h.state_mut().desk.docks.model.activate(PanelId::Layers);
    h.run_steps(2);
    assert!(!docks::visible(h.state(), PanelId::Tool));
    click_cell(&mut h, "Brush settings");
    assert!(docks::visible(h.state(), PanelId::Tool));

    // The same cell of Vertex.
    h.state_mut().desk.docks.model.activate(PanelId::Layers);
    let id = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.state_mut().globe.tool = Tool::Vertex;
    h.run_steps(3);
    assert!(!docks::visible(h.state(), PanelId::Tool));
    click_cell(&mut h, "Brush settings");
    assert!(docks::visible(h.state(), PanelId::Tool));

    // B with the brush. The right dock opens too.
    h.state_mut().desk.docks.model.activate(PanelId::Layers);
    h.state_mut().desk.docks.left_open = false;
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.key_press(Key::B);
    h.run_steps(2);
    assert!(h.state().desk.docks.left_open);
    assert!(docks::visible(h.state(), PanelId::Tool));
}

#[test]
fn the_measure_tool_of_the_atlas_shows_its_settings() {
    use vale_app::ui::atlas::AtlasTool;
    let mut s = state();
    s.workspace = Workspace::Atlas;
    s.atlas.tool = AtlasTool::Measure;
    let mut h = desk_with(s, WINDOW);
    assert!(docks::visible(h.state(), PanelId::Tool));
    assert_eq!(docks::tab_name(h.state(), PanelId::Tool), MEASURE);
    assert!(Command::BrushPanel.enabled(h.state()));
    click_cell(&mut h, "Brush settings");
    assert!(docks::visible(h.state(), PanelId::Tool));
    let texts = painted_texts(&h);
    assert!(texts.iter().any(|t| t == SNAP_HINT_DESK), "{texts:?}");
    // The other Atlas tools have no Tool panel.
    h.state_mut().atlas.tool = AtlasTool::Select;
    h.run_steps(2);
    assert!(!docks::visible(h.state(), PanelId::Tool));
    assert!(!Command::BrushPanel.enabled(h.state()));
}

#[test]
fn the_tool_panel_has_reset_pins() {
    let mut s = state();
    s.add_height();
    s.globe.tool = Tool::Brush;
    let mut h = desk_with(s, WINDOW);
    let controls = |h: &Desk, name: &str| {
        let c = h.state().desk.panels.controls();
        c.iter().find(|c| c.name == name).map(|c| c.rect)
    };
    assert!(controls(&h, RESET_PINS).is_none());
    let pin = controls(&h, "Brush hardness pin").expect("the pin of hardness");
    click_at(&mut h, pin.center());
    let reset = controls(&h, RESET_PINS).expect("Reset pins");
    // The button is in the tab strip of the Tool panel.
    assert!(reset.bottom() <= pin.top());
    click_at(&mut h, reset.center());
    assert!(controls(&h, RESET_PINS).is_none());
}

#[test]
fn the_measure_panel_shows_no_text_about_a_touch() {
    let mut s = state();
    s.globe.tool = Tool::Measure;
    let h = desk_with(s, WINDOW);
    assert!(docks::visible(h.state(), PanelId::Tool));
    let texts = painted_texts(&h);
    let mut h = h;
    crate::screenshot::save(&mut h, "desk-measure");
    assert!(!texts.iter().any(|t| t == SNAP_HINT), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Touch")), "{texts:?}");
    assert!(texts.iter().any(|t| t == SNAP_HINT_DESK), "{texts:?}");
}

#[test]
fn a_right_click_on_snap_opens_the_snap_panel() {
    let mut s = state();
    s.globe.tool = Tool::Measure;
    let mut h = desk_with(s, WINDOW);
    let on = h.state().globe.snap.on;
    assert!(!docks::visible(h.state(), PanelId::Snap));
    let at = cell(&h, SNAP).center();
    click_with(&mut h, at, egui::PointerButton::Secondary);
    assert!(docks::visible(h.state(), PanelId::Snap));
    crate::screenshot::save(&mut h, "desk-snap");
    assert_eq!(h.state().globe.snap.on, on, "a right click does not toggle");
    let model = &h.state().desk.docks.model;
    assert_eq!(model.find(PanelId::Snap), model.find(PanelId::Tool));
    // A click toggles snapping.
    click_at(&mut h, at);
    assert_eq!(h.state().globe.snap.on, !on);
    // The panel shows in the Atlas workspace too.
    h.state_mut().workspace = Workspace::Atlas;
    h.state_mut().atlas.tool = vale_app::ui::atlas::AtlasTool::Measure;
    h.run_steps(3);
    let at = cell(&h, SNAP).center();
    h.state_mut().desk.docks.model.activate(PanelId::Tool);
    h.run_steps(2);
    click_with(&mut h, at, egui::PointerButton::Secondary);
    assert!(docks::visible(h.state(), PanelId::Snap));
}

/// A renderer of a gradient: the pixel at (x, y) is (x, y, 128) for x and y
/// below 256. It answers the screenshot of the eyedropper with no GPU.
struct Gradient;

impl egui_kittest::TestRenderer for Gradient {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        delta.clear();
    }

    fn render(
        &mut self,
        ctx: &egui::Context,
        _: &egui::FullOutput,
    ) -> Result<image::RgbaImage, String> {
        let size = ctx.viewport_rect().size() * ctx.pixels_per_point();
        let pixel = |x: u32, y: u32| image::Rgba([x.min(255) as u8, y.min(255) as u8, 128, 255]);
        Ok(image::RgbaImage::from_fn(
            size.x as u32,
            size.y as u32,
            pixel,
        ))
    }
}

#[test]
fn the_eyedropper_picks_a_color_and_gives_the_pointer_back() {
    use vale_app::ui::pad::eyedropper;
    let mut h = egui_kittest::Harness::builder()
        .with_size(vec2(WINDOW.0, WINDOW.1))
        .with_pixels_per_point(1.0)
        .renderer(Gradient)
        .build_ui_state(
            |ui, state: &mut AppState| vale_app::ui::draw(ui, state),
            state(),
        );
    h.run_steps(3);
    let ctx = h.ctx.clone();
    eyedropper::start(&ctx, "Test color");
    h.run_steps(4);
    assert!(eyedropper::active(&ctx));
    let texts = painted_texts(&h);
    assert!(
        texts.iter().any(|t| t == eyedropper::DESK_HINT),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t == eyedropper::HINT), "{texts:?}");
    let title = h.state().desk.rects.unwrap().title_bar;
    let cancel = h.get_by_label(eyedropper::CANCEL).rect();
    assert!(cancel.top() > title.bottom());
    // The pixel at (x, y) of the gradient is (x, y, 128), up to 255.
    let at = egui::pos2(200.0, 230.0);
    click_at(&mut h, at);
    assert!(!eyedropper::active(&ctx));
    let want = [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    assert_eq!(eyedropper::take(&ctx, "Test color"), Some(want));
    // The pointer works again.
    click_cell(&mut h, "Pan");
    assert_eq!(h.state().globe.tool, Tool::Pan);
}

/// The filled rectangles of the last frame, with their corner radius.
fn highlights(h: &Desk) -> Vec<(Rect, f32)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(Rect, f32)>) {
        match shape {
            egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => {
                out.push((r.rect, f32::from(r.corner_radius.nw)));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

/// Checks that the row `name` is an item of a desktop menu, with a capsule
/// highlight under the pointer.
fn menu_item(h: &mut Desk, name: &str) {
    use vale_shell::pad::widgets::MENU_ITEM;
    let row = h.get_by_label(name).rect();
    assert_eq!(row.height(), MENU_ITEM, "{name}");
    h.event(egui::Event::PointerMoved(row.center()));
    h.run_steps(2);
    let found = highlights(h).into_iter().find(|(rect, _)| *rect == row);
    let (_, radius) = found.unwrap_or_else(|| panic!("no highlight at {name}"));
    assert_eq!(radius, row.height() / 2.0, "{name}");
}

#[test]
fn the_lists_of_the_rail_have_the_items_of_a_desktop_menu() {
    use vale_shell::pad::widgets::MENU_PAD;
    let (mut h, _) = two_provinces();
    click_cell(&mut h, select::MERGE);
    let names: Vec<String> = h.state().merge_choices().into_iter().map(|c| c.1).collect();
    menu_item(&mut h, &names[0]);
    crate::screenshot::save(&mut h, "desk-merge-hover");
    let at = canvas(&h);
    click_at(&mut h, at);

    let (mut h, _) = two_provinces();
    click_cell(&mut h, SELECTABLE);
    for name in [ACTIVE_LAYER, SELECT_ALL] {
        menu_item(&mut h, name);
    }
    crate::screenshot::save(&mut h, "desk-selectable-hover");

    let mut s = state();
    let id = s.doc.add_layer(vale_store::GeometryKind::Polygon);
    s.select(Some(LayerRef::Vector(id)));
    s.globe.tool = Tool::Polygon;
    let mut h = desk_with(s, WINDOW);
    click_cell(&mut h, POLYGON_MODE);
    menu_item(&mut h, "Add");
    let flyout = h.state().pad.flyouts.rect.unwrap();
    let add = h.get_by_label("Add").rect();
    assert_eq!(add.left() - flyout.left(), MENU_PAD);
    crate::screenshot::save(&mut h, "desk-polygon-mode-hover");
}

#[test]
fn the_value_and_the_name_of_a_rail_slider_have_room() {
    const STRIP_SIZE: &str = "Strip size";
    use vale_app::ui::pad::geometry::DESK_SLIDER_TEXT;
    let mut s = state();
    s.add_height();
    s.globe.tool = Tool::Brush;
    s.globe.brush.mode = Mode::Mountains;
    let mut h = desk_with(s, WINDOW);
    h.run_steps(2);
    let slider = cell(&h, STRIP_SIZE);
    assert_eq!(slider.height(), 96.0 + DESK_SLIDER_TEXT);
    crate::screenshot::save(&mut h, "desk-rail-sliders");
}

/// The places of the texts that the last frame painted.
fn text_rects(h: &Desk) -> Vec<(String, Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                out.push((t.galley.text().to_owned(), rect));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn the_value_and_the_name_of_a_pinned_slider_fit_inside_the_rail() {
    use vale_app::ui::desk::geometry::RAIL;
    let mut s = state();
    let id = s.doc.add_layer(vale_store::GeometryKind::Polygon);
    let height = s.add_height();
    let mut h = desk_with(s, WINDOW);
    let polygon = move |s: &mut AppState| {
        s.select(Some(LayerRef::Vector(id)));
        s.globe.tool = Tool::Polygon;
    };
    let mountains = move |s: &mut AppState| {
        s.select(Some(LayerRef::Raster(height)));
        s.globe.tool = Tool::Brush;
        s.globe.brush.mode = Mode::Mountains;
    };
    type Setup<'a> = &'a dyn Fn(&mut AppState);
    let cases: [(&str, Setup); 2] = [("polygon", &polygon), ("mountains", &mountains)];
    for (what, set) in cases {
        set(h.state_mut());
        for edge in [Edge::Left, Edge::Right] {
            rail::set_edge(h.state_mut(), edge);
            h.run_steps(4);
            let rail = h.state().desk.rail.rect.unwrap();
            assert_eq!(rail.width(), RAIL, "{what} {edge:?}");
            let room = rail.shrink(2.0);
            let texts: Vec<_> = text_rects(&h)
                .into_iter()
                .filter(|(_, r)| rail.intersects(*r))
                .collect();
            assert!(texts.len() >= 2, "{what} {edge:?}: {texts:?}");
            for (text, rect) in &texts {
                assert!(
                    rect.left() >= room.left() && rect.right() <= room.right(),
                    "{what} {edge:?}: {text} at {rect:?} in {room:?}"
                );
            }
            let name = format!("desk-rail-text-{what}-{edge:?}").to_lowercase();
            crate::screenshot::save(&mut h, &name);
        }
    }
    // A name that does not fit ends in "…", and the tooltip of the slider
    // has the full name.
    polygon(h.state_mut());
    rail::set_edge(h.state_mut(), Edge::Left);
    h.run_steps(4);
    let texts = painted_texts(&h);
    let cut = |t: &String| t.starts_with("Smoo") && t.ends_with('…');
    assert!(texts.iter().any(cut), "{texts:?}");
    let count = |texts: &[String]| texts.iter().filter(|t| *t == "Smoothing").count();
    let before = count(&texts);
    let slider = cell(&h, "Smoothing");
    h.event(egui::Event::PointerMoved(slider.center()));
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(count(&painted_texts(&h)), before + 1);
}
