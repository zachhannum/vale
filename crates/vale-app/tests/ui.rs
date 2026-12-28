mod screenshot;

use std::collections::BTreeSet;
use std::path::Path;

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vale_app::document::Document;
use vale_app::globe::StackItem;
use vale_app::globe::math::lonlat_to_dir;
use vale_app::globe::snap::TargetSet;
use vale_app::headless;
use vale_app::projects::Locations;
use vale_app::session::Session;
use vale_app::ui::atlas::{AtlasSelection, AtlasTool, FrameTab};
use vale_app::ui::export_form::{self, ExportForm, PagesMode, page_name};
use vale_app::ui::pad::atlas::{
    ADD_PAGE, CENTER_ON_FRAME, FRAME_TABS, MAP_NAME, NEXT_PAGE, PAGE_NAME, PREVIOUS_PAGE, SCALE,
};
use vale_app::ui::pad::{DELETE_VERTEX, DESELECT};
use vale_app::ui::pad::{SCULPT, TERRAIN};
use vale_app::ui::panels::{ADD_MAP_FRAME, ADD_MENU, VERTEX_TOOL};
use vale_app::ui::panels::{DELETE_LAYER, LAYER_NAME, LAYERS_MENU, OPACITY, WORLD_BUTTON};
use vale_app::ui::world_form::{CREATE, FormMode, NEW_WORLD, WorldForm};
use vale_app::ui::{
    Action, AppState, LayerRef, Layout, RasterSpec, Workspace, draw, is_heightmap_path,
};
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{
    Feature, Geometry, GeometryKind, LayerId, Project, ProjectFile, RasterId, SnapTypes, Units,
    World,
};
use vale_terrain::{FACES, Heightmap, TexelRect};

const SIZE: (f64, f64) = (1280.0, 800.0);

/// The Atlas workspace with one frame on the page.
fn state_with(doc: Document) -> AppState {
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).unwrap();
    state.atlas.selection = AtlasSelection::None;
    state
}

fn harness_with(doc: Document) -> Harness<'static, AppState> {
    Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state_with(doc))
}

fn harness() -> Harness<'static, AppState> {
    harness_with(Document::sample())
}

fn land_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/natural-earth/110m/ne_110m_land.geojson")
}

#[test]
fn first_frames_compose_the_map() {
    let mut h = harness();
    h.run_steps(3);
    let s = h.state();
    assert!(s.composed.is_some());
    assert_eq!(s.atlas.image_count(), 1);
    // With no selection, the canvas has the room of the right dock.
    assert!(
        s.canvas_size.0 > 1000.0 && s.canvas_size.0 < 1200.0,
        "{:?}",
        s.canvas_size
    );
    let composes = s.atlas.composes;
    h.run_steps(2);
    assert_eq!(h.state().atlas.composes, composes);
}

#[test]
fn graticule_checkbox_recomposes() {
    let mut h = harness();
    h.run_steps(3);
    let before = h.state().composed.as_ref().unwrap().list.items.len();
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .frame(frame)
            .unwrap()
            .graticule
            .on
    );
    h.get_by_label("Graticule").click();
    h.run_steps(3);
    let s = h.state();
    assert!(!s.doc.project.atlas.frame(frame).unwrap().graticule.on);
    assert_ne!(s.composed.as_ref().unwrap().list.items.len(), before);
}

#[test]
fn the_desktop_edge_label_controls_edit_one_set() {
    let mut h = harness();
    h.run_steps(3);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    h.get_by_label("Edge labels").click();
    h.run_steps(2);
    h.get_by_label("Parallels segment").click();
    h.run_steps(2);
    h.get_by_label("Outside").click();
    h.run_steps(2);
    h.get_by_label("Top edge").click();
    h.run_steps(2);
    let g = &h.state().doc.project.atlas.frame(frame).unwrap().graticule;
    assert!(g.parallels.outside && !g.meridians.outside);
    assert!(!g.parallels.edges.top && g.meridians.edges.top);
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/app");
        std::fs::create_dir_all(dir).unwrap();
        h.render()
            .unwrap()
            .save(format!("{dir}/test-desktop-edge-labels.png"))
            .unwrap();
    }
}

#[test]
fn the_desktop_frame_break_button_chooses_the_features_on_the_globe() {
    use vale_app::globe::Tool;
    use vale_app::ui::atlas::{set_frame_break, set_frame_break_area, set_frame_break_features};
    use vale_app::ui::frame_break_pick::{CANCEL, DONE};
    use vale_app::ui::pad::frame_break::{FRAME_BREAK, SELECT_FEATURES};
    let mut h = harness();
    h.run_steps(3);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    let s = h.state_mut();
    let land = (s.doc.project.layers().iter())
        .find(|l| l.name == "Land")
        .unwrap()
        .id;
    let first = s.doc.project.layer(land).unwrap().features[0].uuid();
    set_frame_break(s, frame, true);
    set_frame_break_area(s, frame, vale_store::FrameBreakArea::Features);
    set_frame_break_features(s, frame, [first].into());
    s.globe.tool = Tool::Pan;
    s.atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    h.get_by_label(FRAME_BREAK).click();
    h.run_steps(2);
    h.get_by_label(SELECT_FEATURES).scroll_to_me();
    h.run();
    h.get_by_label(SELECT_FEATURES).click();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(s.workspace, Workspace::Globe);
    assert_eq!(s.globe.tool, Tool::Select);
    assert_eq!(s.selectable_layers(), vec![land]);
    assert_eq!(s.feature_selection.len(), 1);
    h.get_by_label("Land: 1 feature");
    assert!(h.query_by_label(CANCEL).is_some() && h.query_by_label(DONE).is_some());
    // Escape is Cancel.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    let s = h.state();
    assert!(s.frame_break_pick.is_none());
    assert_eq!(s.workspace, Workspace::Atlas);
    assert_eq!(s.globe.tool, Tool::Pan);
    assert_eq!(s.atlas.open_frame_break().map(|(f, _)| f), Some(frame));

    // Return is Done.
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    vale_app::ui::frame_break_pick::start(h.state_mut(), frame);
    h.run_steps(2);
    h.state_mut().feature_selection.clear();
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().workspace, Workspace::Atlas);
    let f = h.state().doc.project.atlas.frame(frame).unwrap();
    assert!(f.frame_break.features.is_empty());
}

#[test]
fn the_desktop_frame_panel_sets_the_neatline_the_border_and_the_grid() {
    let mut h = harness();
    h.run_steps(3);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    assert!(h.get_all_by_label("Neatline color").next().is_some());
    assert!(h.get_all_by_label("Neatline width").next().is_some());
    h.get_by_label("Border").click();
    h.run_steps(2);
    h.get_by_label("Graduated").click();
    h.run_steps(2);
    assert!(h.get_all_by_label("Second color").next().is_some());
    assert!(h.get_all_by_label("Border distance").next().is_some());
    h.get_by_label("Border stroke").click();
    h.run_steps(2);
    assert!(h.get_all_by_label("Stroke width").next().is_some());
    h.get_by_label("Reference grid").scroll_to_me();
    h.run();
    h.get_by_label("Reference grid").click();
    h.run_steps(2);
    assert!(h.get_all_by_label("Grid labels").next().is_some());
    assert!(h.get_all_by_label("Border gap").next().is_some());
    h.get_by_label("Numbers").scroll_to_me();
    h.run();
    h.get_by_label("Numbers").click();
    h.run_steps(2);
    let f = h.state().doc.project.atlas.frame(frame).unwrap();
    assert!(f.border.on && f.border.stroke && f.border.grid);
    assert_eq!(f.border.grid_columns, vale_store::GridColumns::Numbers);
    assert_eq!(f.border.style, vale_store::BorderStyle::Graduated);
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/app");
        std::fs::create_dir_all(dir).unwrap();
        h.render()
            .unwrap()
            .save(format!("{dir}/test-desktop-frame-border.png"))
            .unwrap();
    }
}

#[test]
fn the_desktop_page_panel_has_the_paper_color() {
    let mut h = harness();
    h.run_steps(3);
    h.state_mut().atlas.selection = AtlasSelection::Page;
    h.run_steps(3);
    assert!(h.get_all_by_label("Paper color").next().is_some());
    assert!(h.get_all_by_label("Resolution").next().is_some());
    h.get_by_label("Pixel preview").click();
    h.run_steps(3);
    assert!(h.state().atlas.pixel_preview);
}

#[test]
fn the_desktop_insert_menu_adds_page_values_to_a_text_item() {
    use vale_app::ui::atlas::{ItemKind, add_item};
    use vale_app::ui::expr_help::{FIELDS, INSERT, PAGE_NUMBER, RELATIVE_SCALE};
    use vale_app::ui::pad::furniture::MAP_FRAME;
    use vale_store::Furniture;
    let mut h = harness();
    h.run_steps(3);
    let id = add_item(h.state_mut(), ItemKind::Text).unwrap();
    h.run_steps(3);
    let template = |h: &Harness<'static, AppState>| match &h
        .state()
        .doc
        .project
        .atlas
        .furniture(id)
        .unwrap()
        .item
    {
        Furniture::Text(t) => t.template.clone(),
        _ => panic!("not text"),
    };
    let before = template(&h);
    assert!(h.query_by_label(MAP_FRAME).is_none());
    h.get_by_label(INSERT).click();
    h.run_steps(2);
    // The menu lists the page values, and no fields.
    assert!(h.query_by_label_contains(FIELDS).is_none());
    h.get_by_label(PAGE_NUMBER).click();
    h.run_steps(3);
    let text = template(&h);
    assert!(text.contains("page_number()") && text != before, "{text}");
    assert!(h.query_by_label(MAP_FRAME).is_none());
    // A frame value shows the frame row.
    h.get_by_label(INSERT).click();
    h.run_steps(2);
    h.get_by_label(RELATIVE_SCALE).click();
    h.run_steps(3);
    let text = template(&h);
    assert!(text.contains("scale('relative', 'cm')"), "{text}");
    assert!(h.query_by_label(MAP_FRAME).is_some());
}

#[test]
fn the_desktop_scale_bar_controls_edit_the_bar_and_its_numbers() {
    use vale_app::ui::atlas::{ItemKind, add_item};
    use vale_store::Furniture;
    let mut h = harness();
    h.run_steps(3);
    let id = add_item(h.state_mut(), ItemKind::ScaleBar).unwrap();
    h.run_steps(3);
    h.get_by_label("Numbers").click();
    h.run_steps(2);
    h.get_by_label("Show zero").click();
    h.run_steps(2);
    h.get_by_label("Halo").click();
    h.run_steps(2);
    let bar = |h: &Harness<'static, AppState>| match &h
        .state()
        .doc
        .project
        .atlas
        .furniture(id)
        .unwrap()
        .item
    {
        Furniture::ScaleBar(b) => b.clone(),
        _ => panic!("not a scale bar"),
    };
    let b = bar(&h);
    assert!(!b.zero_label);
    assert!(b.number_style.halo && !b.unit_style.halo);
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/app");
        std::fs::create_dir_all(dir).unwrap();
        h.render()
            .unwrap()
            .save(format!("{dir}/test-desktop-scale-bar.png"))
            .unwrap();
    }
}

#[test]
fn the_desktop_color_key_controls_edit_the_key() {
    use vale_app::ui::atlas::{ItemKind, add_item, key_data};
    use vale_store::{Furniture, KeyLayout};
    let mut h = harness();
    h.run_steps(3);
    let p = &mut h.state_mut().doc.project;
    let raster = p.add_raster("Height".to_string(), 64, "m".to_string(), -100.0, 100.0);
    let layer = p.raster_layer(raster).unwrap().id;
    let id = add_item(h.state_mut(), ItemKind::ColorKey).unwrap();
    h.run_steps(3);
    let key = |h: &Harness<'static, AppState>| match &h
        .state()
        .doc
        .project
        .atlas
        .furniture(id)
        .unwrap()
        .item
    {
        Furniture::ColorKey(k) => k.clone(),
        _ => panic!("not a color key"),
    };
    assert_eq!(key(&h).layer, Some(layer));
    h.get_by_label("Split at sea level").click();
    h.run_steps(2);
    assert!(!key(&h).split_at_sea_level);
    // The label and the combo box have the name. The combo box is last.
    h.get_all_by_label("Second unit").last().unwrap().click();
    h.run_steps(2);
    h.get_by_label("Feet").click();
    h.run_steps(2);
    assert_eq!(key(&h).second_unit.unwrap().name, "feet");
    let k = key(&h);
    let top = key_data(h.state(), &k).unwrap().rows.pop().unwrap();
    h.get_by_label(&format!("Show {}", top.key)).click();
    h.run_steps(2);
    assert!(key(&h).bands[&top.key].hidden);
    h.get_by_label("List").click();
    h.run_steps(2);
    assert_eq!(key(&h).layout, KeyLayout::List);
    h.get_by_label("Names in boxes").click();
    h.run_steps(2);
    assert!(key(&h).names_in_boxes);
    type_in(&mut h, "Box width", "6");
    type_in(&mut h, "Box height", "6");
    assert_eq!(
        (key(&h).box_width, key(&h).box_height),
        (Some(6.0), Some(6.0))
    );
    type_in(&mut h, "Box width", "Auto");
    assert_eq!(key(&h).box_width, None);
    // The border width steps, and the text of the box names has its own
    // section.
    h.get_by_label("Increase Border width").click();
    h.run_steps(2);
    assert!((key(&h).border_width - 0.35).abs() < 1e-9);
    assert!(h.get_all_by_label("Border color").count() > 1);
    h.get_by_label("Box names").click();
    h.run_steps(2);
    assert!(h.query_by_label("Values").is_some());
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/app");
        std::fs::create_dir_all(dir).unwrap();
        h.render()
            .unwrap()
            .save(format!("{dir}/test-desktop-color-key.png"))
            .unwrap();
    }
}

#[test]
fn land_checkbox_hides_layer() {
    let mut h = harness();
    h.run_steps(3);
    h.get_by_label("Land").click();
    h.run_steps(2);
    let doc = &h.state().doc;
    let land = doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Land")
        .unwrap()
        .id;
    assert!(!doc.shown(doc.first_map(), land));
}

#[test]
fn the_layer_list_adds_a_layer() {
    let mut h = harness();
    h.run_steps(3);
    h.get_by_label("Add layer").click();
    h.run_steps(2);
    h.get_by_label("Points").click();
    h.run_steps(2);
    let state = h.state();
    let top = state.doc.project.layers().last().unwrap();
    assert_eq!(
        (top.name.as_str(), top.geometry()),
        ("Points 1", Some(vale_store::GeometryKind::Point))
    );
    assert_eq!(state.selected_layer, Some(LayerRef::Vector(top.id)));
}

/// The names of the layers of the project, from the bottom of the drawing.
fn layer_names(state: &AppState) -> Vec<&str> {
    let layers = state.doc.project.layers();
    layers.iter().map(|l| l.name.as_str()).collect()
}

#[test]
fn the_map_workspace_does_not_list_a_raster_layer() {
    let mut h = harness();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    let layer = h.state().doc.project.raster_layer(rain).unwrap().id;
    // The raster layer is between two vector layers in the draw order.
    assert!(h.state_mut().move_layer(layer, 1));
    h.state_mut().select(None);
    h.run_steps(3);
    let state = h.state();
    assert_eq!(layer_names(state), ["Land", "Rain", "Rivers", "Places"]);

    // The map frame has an entry for each vector layer only.
    let ids = |names: [&str; 3]| {
        let layers = state.doc.project.layers();
        names.map(|name| layers.iter().find(|l| l.name == name).unwrap().id)
    };
    let [land, rivers, places] = ids(["Land", "Rivers", "Places"]);
    let entries: Vec<_> = state.doc.frame.entries.iter().map(|e| e.layer).collect();
    assert_eq!(entries, [land, rivers, places]);
    assert!(state.doc.entry(layer).is_none());
    // The list, the map, and the labels have the vector layers.
    assert!(h.query_by_label("Select Rain").is_none());
    assert!(h.query_by_label("Rain").is_none());
    for name in ["Select Land", "Select Rivers", "Select Places"] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    let composed = state.composed.as_ref().expect("a composed map");
    assert!(composed.labels.placed > 0);

    // A raster layer has no inspector.
    h.state_mut().selected_layer = Some(LayerRef::Vector(layer));
    h.run_steps(2);
    assert!(h.query_by_label("Move up").is_none());

    // A vector layer moves past the next vector layer of the map.
    h.state_mut().select(Some(LayerRef::Vector(land)));
    h.run_steps(2);
    h.get_by_label("Move up").click();
    h.run_steps(2);
    let state = h.state();
    assert_eq!(layer_names(state), ["Rain", "Rivers", "Land", "Places"]);
    let entries: Vec<_> = state.doc.frame.entries.iter().map(|e| e.layer).collect();
    assert_eq!(entries, [rivers, land, places]);
}

/// The desktop layout of the globe workspace of the sample world.
fn globe_harness() -> Harness<'static, AppState> {
    let mut state = state_with(Document::sample());
    state.workspace = Workspace::Globe;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h
}

#[test]
fn the_toolbar_toggles_the_graticule() {
    let mut h = globe_harness();
    h.state_mut()
        .add_raster(RasterSpec::height("Height", 64))
        .unwrap();
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    // The panel of the height layer has the rivers, and the graticule is
    // in the tool bar only.
    assert!(h.query_by_label("Rivers").is_some());
    assert_eq!(h.query_all_by_label("Graticule").count(), 1);
    let before = h.state().globe.preview.graticule;
    h.get_by_label("Graticule").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.graticule, !before);
    h.get_by_label("Graticule").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.graticule, before);
}

#[test]
fn the_desktop_panel_of_a_height_layer_changes_its_range() {
    use vale_app::ui::pad::height_range::{APPLY, HIGHEST_FIELD, LOWEST_FIELD, MODES, RANGE};
    let mut h = globe_harness();
    let id = h
        .state_mut()
        .add_raster(RasterSpec::height("Height", 64))
        .unwrap();
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    h.get_by_label(RANGE).click();
    h.run_steps(2);
    assert!(h.query_by_label(MODES[0]).is_some());
    h.get_by_label(MODES[1]).click();
    h.run_steps(2);
    type_in(&mut h, LOWEST_FIELD, "-11000");
    type_in(&mut h, HIGHEST_FIELD, "9000");
    h.get_by_label(APPLY).click();
    h.run_steps(3);
    let raster = h.state().doc.project.raster(id).unwrap();
    assert_eq!((raster.value_min, raster.value_max), (-11000.0, 9000.0));
    let range = h.state().globe.raster_map(id).unwrap().elevation();
    assert_eq!((range.min, range.max), (-11000.0, 9000.0));
}

#[test]
fn the_desktop_panel_of_a_height_layer_changes_the_rock_layers() {
    use vale_app::settings::Feature;
    use vale_app::ui::pad::rock::{APPLY, DETAILS, REMOVES, ROCK_LAYERS};
    let mut h = globe_harness();
    let spec = RasterSpec::height("Height", 64);
    let id = h.state_mut().add_raster(spec).unwrap();
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    assert!(h.query_by_label(ROCK_LAYERS).is_none());
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockLayers, true).unwrap();
    h.run_steps(3);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(3);
    };
    click(&mut h, ROCK_LAYERS);
    click(&mut h, DETAILS[2]);
    click(&mut h, APPLY);
    assert_eq!(h.state().rock_detail(id), Some(2));
    click(&mut h, DETAILS[0]);
    assert!(h.query_by_label(REMOVES).is_some());
    screenshot::save(&mut h, "plain-rock");
    click(&mut h, APPLY);
    assert_eq!(h.state().rock_detail(id), None);
}

#[test]
fn the_side_list_shows_a_raster_layer_per_map() {
    let mut h = harness();
    let height = RasterSpec::height("Height", 64);
    let height = h.state_mut().add_raster(height).unwrap();
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    h.run_steps(2);
    let map = vale_app::ui::atlas::selected_map(h.state());
    assert!(h.state().doc.shown(map, layer));
    h.get_by_label("Show Height in map").click();
    h.run_steps(2);
    assert!(!h.state().doc.shown(map, layer));
    h.get_by_label("Show Height in map").click();
    h.run_steps(2);
    assert!(h.state().doc.shown(map, layer));
}

#[test]
fn the_desktop_list_has_a_group_for_each_checked_collection() {
    use vale_app::ui::pad::collection::{
        COLLECTION_MENU, NEW_COLLECTION, chevron_name, collection_row, dim_row,
    };
    let mut h = globe_harness();
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(2);
    };
    let world = h.state().doc.project.world_collection();
    let stack = |h: &Harness<'static, AppState>| h.state().doc.project.globe_collections().to_vec();

    // "New collection…" adds a collection and checks it on top.
    click(&mut h, COLLECTION_MENU);
    click(&mut h, NEW_COLLECTION);
    let project = &h.state().doc.project;
    let added = project.collections()[1].id;
    assert_eq!(project.collection(added).unwrap().name, "Collection 1");
    assert_eq!(stack(&h), [world, added]);

    // A layer that the higher group draws has a gray row in World.
    let rivers = (h.state().doc.project.layers().iter())
        .find(|l| l.name == "Rivers")
        .unwrap()
        .id;
    h.state_mut().set_in_collection(added, rivers, true);
    h.run_steps(2);
    assert!(h.query_by_label(&dim_row("Rivers", "World")).is_some());

    // The arrows restack the groups.
    click(&mut h, "Move Collection 1 down");
    assert_eq!(stack(&h), [added, world]);
    assert!(
        h.query_by_label(&dim_row("Rivers", "Collection 1"))
            .is_some()
    );

    // The button collapses a group.
    click(&mut h, &chevron_name("World", false));
    assert!(h.state().doc.project.is_collapsed(world));
    assert!(h.query_by_label("Select Land").is_none());
    click(&mut h, &chevron_name("World", true));
    assert!(h.query_by_label("Select Land").is_some());

    // A check box of the menu clears a check.
    click(&mut h, COLLECTION_MENU);
    click(&mut h, &collection_row("World"));
    assert_eq!(stack(&h), [added]);
}

#[test]
fn the_desktop_window_manages_the_collections() {
    use vale_app::ui::pad::collection::{COLLECTION_MENU, NEW_COLLECTION};
    use vale_app::ui::pad::manage::{
        ADD_LAYERS, MANAGE_COLLECTIONS, ManagePage, add_row, collection_entry,
    };
    use vale_app::ui::panels::DELETE_COLLECTION;
    let mut h = globe_harness();
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(2);
    };
    let names = |h: &Harness<'static, AppState>, layer: &str| -> Vec<String> {
        let project = &h.state().doc.project;
        let id = project
            .layers()
            .iter()
            .find(|l| l.name == layer)
            .unwrap()
            .id;
        let of = project.collections_of(id);
        of.iter().map(|c| c.name.clone()).collect()
    };
    click(&mut h, COLLECTION_MENU);
    click(&mut h, MANAGE_COLLECTIONS);
    assert_eq!(h.state().pad.manage.page, Some(ManagePage::Manage));
    h.run_steps(3);

    // "New collection…" opens the page of the new collection.
    click(&mut h, NEW_COLLECTION);
    let added = h.state().doc.project.collections()[1].id;
    assert_eq!(
        h.state().pad.manage.page,
        Some(ManagePage::Collection(added))
    );

    // "Add layers…" puts a layer in the collection and keeps World.
    click(&mut h, ADD_LAYERS);
    click(&mut h, &add_row("Rivers"));
    assert_eq!(names(&h, "Rivers"), ["World", "Collection 1"]);
    click(&mut h, "Back to Collection 1");

    // A layer that is only in World has no Remove in World.
    click(&mut h, "Back to Collections");
    click(&mut h, &collection_entry("World"));
    assert!(h.get_by_label("Remove Land").accesskit_node().is_disabled());
    assert!(h.query_by_label(DELETE_COLLECTION).is_none());
    click(&mut h, "Remove Rivers");
    assert_eq!(names(&h, "Rivers"), ["Collection 1"]);
    click(&mut h, "Back to Collections");

    // World has no Delete, and Delete puts the layers back in World.
    assert!(h.query_by_label("Delete World").is_none());
    click(&mut h, "Delete Collection 1");
    assert_eq!(names(&h, "Rivers"), ["World"]);
}

#[test]
fn the_desktop_list_moves_hides_renames_and_deletes_a_raster_layer() {
    let mut h = globe_harness();
    let height = RasterSpec::height("Height", 64);
    let height = h.state_mut().add_raster(height).unwrap();
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(
        layer_names(h.state()),
        ["Height", "Land", "Rivers", "Places"]
    );
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(2);
    };

    // The list has each layer of each kind, and the arrows move a raster
    // layer past a vector layer.
    for name in ["Select Height", "Select Land", "Select Places"] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    click(&mut h, "Move Height up");
    click(&mut h, "Move Height up");
    assert_eq!(
        layer_names(h.state()),
        ["Land", "Rivers", "Height", "Places"]
    );
    click(&mut h, "Move Places down");
    assert_eq!(
        layer_names(h.state()),
        ["Land", "Rivers", "Places", "Height"]
    );
    click(&mut h, "Move Height down");

    // The name selects the layer, and the checkbox hides it.
    click(&mut h, "Select Height");
    assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(height)));
    assert_eq!(h.state().globe.raster(), Some(height));
    click(&mut h, "Show Height");
    let layer = h.state().doc.project.raster_layer(height).unwrap();
    assert!(!layer.visible);
    let stack = h.state().globe.stack().unwrap();
    let raster = |item: &StackItem| matches!(item, StackItem::Raster { .. });
    assert!(!stack.iter().any(raster));
    assert!(h.state().shown_raster().is_none() && !h.state().globe.paintable);
    click(&mut h, "Show Height");
    assert_eq!(h.state().shown_raster().map(|r| r.id), Some(height));
    assert!(h.state().globe.paintable);

    // The selected layer has a name field, an opacity, and a delete button.
    assert!(h.query_by_label(LAYER_NAME).is_some());
    assert!(h.query_all_by_label(OPACITY).next().is_some());
    assert!(h.state_mut().rename_raster(height, "Ground"));
    assert!(h.state_mut().set_raster_opacity(height, 0.4));
    h.run_steps(2);
    assert!(h.query_by_label("Select Ground").is_some());
    assert_eq!(h.state().doc.project.raster(height).unwrap().opacity, 0.4);
    click(&mut h, DELETE_LAYER);
    let state = h.state();
    assert_eq!(layer_names(state), ["Land", "Rivers", "Places"]);
    assert!(state.doc.project.rasters().is_empty());
    assert!(state.globe.raster_map(height).is_none());
    assert_eq!(state.selected_layer, None);
}

#[test]
fn the_desktop_layers_menu_asks_for_a_geojson_file() {
    let mut h = globe_harness();
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    h.get_by_label(vale_app::ui::panels::ADD_GEOJSON).click();
    h.run_steps(1);
    assert!(h.state().actions.contains(&Action::GeoJsonDialog));
}

#[test]
fn the_desktop_list_shows_the_panel_of_an_image_layer() {
    use vale_store::BlendMode;
    let mut h = globe_harness();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plates.png");
    image::RgbaImage::from_pixel(64, 32, image::Rgba([255, 0, 0, 128]))
        .save(&file)
        .unwrap();
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    h.get_by_label(vale_app::ui::panels::ADD_IMAGE).click();
    h.run_steps(1);
    assert!(h.state().actions.contains(&Action::ImageLayerDialog));
    h.state_mut().actions.clear();
    h.state_mut().run_action(Action::ImportImageLayer(file));
    let id = h.state().doc.project.images()[0].id;
    // An image layer gets no entry of a vector layer in the map frame.
    let layer = h.state().doc.project.image_layer(id).unwrap().id;
    assert!(h.state().doc.entry(layer).is_none());
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    assert_eq!(h.state().selected_layer, Some(LayerRef::Image(id)));
    for name in [
        "Select plates",
        LAYER_NAME,
        OPACITY,
        "Blend mode",
        DELETE_LAYER,
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    assert!(h.query_by_label("64 × 32 px").is_some());
    assert!(h.state_mut().set_image_blend(id, BlendMode::Screen));
    assert!(h.state_mut().set_image_opacity(id, 0.25));
    h.run_steps(2);
    let stack = h.state().globe.stack().unwrap();
    let item = StackItem::Image {
        id,
        opacity: 0.25,
        blend: BlendMode::Screen,
    };
    assert!(stack.contains(&item));
    h.get_by_label(DELETE_LAYER).click();
    h.run_steps(2);
    assert!(h.state().doc.project.images().is_empty());
}

#[test]
fn toolbar_buttons_push_actions() {
    let mut h = harness();
    h.run_steps(2);
    h.get_by_label("Open GeoJSON…").click();
    h.run_steps(1);
    assert!(h.state().actions.contains(&Action::OpenDialog));
    // The label of the button has the shortcut.
    h.get_by_label_contains(export_form::EXPORT).click();
    h.run_steps(2);
    assert!(h.state().export_form.is_some());
    // The form starts the export of each page.
    h.get_by_label(export_form::EXPORT).click();
    h.run_steps(1);
    let atlas = Action::export_atlas(h.state());
    assert!(h.state().actions.contains(&atlas));
}

#[test]
fn command_e_opens_the_export_form_in_both_workspaces() {
    for workspace in [Workspace::Globe, Workspace::Atlas] {
        let mut state = state_with(Document::sample());
        state.workspace = workspace;
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
            .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::E);
        h.run_steps(2);
        assert!(h.state().export_form.is_some(), "{workspace:?}");
    }
}

#[test]
fn shift_click_on_the_desktop_strip_selects_a_run() {
    let mut state = state_with(Document::sample());
    while state.doc.project.atlas.pages.len() < 5 {
        vale_app::ui::atlas::add_page(&mut state);
    }
    state.atlas.page = state.doc.project.atlas.pages[0].id;
    state.export_form = Some(ExportForm::new(&state));
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h.get_by_label(export_form::PAGE_CHOICES[1]).click();
    h.run_steps(2);
    let ticks = |h: &Harness<'static, AppState>| -> Vec<bool> {
        h.state().export_form.as_ref().unwrap().selected.clone()
    };
    assert_eq!(ticks(&h), [true, false, false, false, false]);
    // A click ticks one page.
    h.get_by_label(&page_name(1)).click();
    h.run_steps(2);
    assert_eq!(ticks(&h), [true, true, false, false, false]);
    // A Shift+click ticks each page from the page of the last click.
    h.get_by_label(&page_name(3))
        .click_modifiers(egui::Modifiers::SHIFT);
    h.run_steps(2);
    assert_eq!(ticks(&h), [true, true, true, true, false]);
    let form = h.state().export_form.as_ref().unwrap();
    assert_eq!(form.pages, PagesMode::Range);
    assert_eq!(form.range, "1–4");
}

#[test]
fn file_buttons_can_be_hidden() {
    let mut state = state_with(Document::sample());
    state.file_buttons = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    assert!(h.query_by_label("Open GeoJSON…").is_none());
    assert!(h.query_by_label_contains(export_form::EXPORT).is_none());
}

#[test]
fn the_import_button_shows_with_and_without_the_file_buttons() {
    for file_buttons in [true, false] {
        let mut state = state_with(Document::sample());
        state.workspace = Workspace::Globe;
        state.file_buttons = file_buttons;
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
            .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
        h.run_steps(2);
        h.get_by_label("Import heightmap…").click();
        h.run_steps(1);
        let actions = &h.state().actions;
        assert_eq!(actions, &[Action::ImportHeightmapDialog], "{file_buttons}");
    }
}

#[test]
fn a_heightmap_file_has_the_extension_of_a_png_or_tiff_image() {
    for name in ["a.png", "b.TIF", "dir/c.Tiff", "d.tar.png"] {
        assert!(is_heightmap_path(Path::new(name)), "{name}");
    }
    for name in ["a.geojson", "png", "b.png.json", "c.jpg", ""] {
        assert!(!is_heightmap_path(Path::new(name)), "{name}");
    }
}

#[test]
fn open_files_action() {
    let mut state = state_with(Document::empty());
    state.run_action(Action::OpenFiles(vec![land_path()]));
    assert_eq!(state.doc.frame.entries.len(), 1);
    assert!(state.status.starts_with("Opened"), "{}", state.status);

    let mut state = state_with(Document::empty());
    state.run_action(Action::OpenFiles(vec!["/no/such/file.geojson".into()]));
    assert!(state.doc.frame.entries.is_empty());
    assert!(!state.status.is_empty());
}

#[test]
fn the_export_writes_a_png_and_a_pdf_of_the_open_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state_with(Document::sample());
    vale_app::ui::atlas::add_page(&mut state);
    vale_app::ui::atlas::edit_page(&mut state, |p| {
        p.width_mm = 100.0;
        p.height_mm = 50.0;
    });
    vale_app::ui::atlas::add_frame(&mut state).unwrap();

    let png = dir.path().join("page.png");
    state.run_action(Action::Export(png.clone()));
    assert!(state.status.starts_with("Exported"), "{}", state.status);
    let img = image::open(&png).unwrap();
    let px = |mm: f64| (mm * 72.0 / 25.4 * headless::PAGE_PIXEL_RATIO).ceil() as u32;
    let (w, h) = (img.width(), img.height());
    assert!(
        w.abs_diff(px(100.0)) <= 1 && h.abs_diff(px(50.0)) <= 1,
        "{w} × {h}"
    );

    let pdf = dir.path().join("page.pdf");
    state.run_action(Action::Export(pdf.clone()));
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    // The media box is the page in points.
    let text = String::from_utf8_lossy(&bytes);
    let points = |mm: f64| format!("{}", (mm * 72.0 / 25.4 * 1000.0).round() / 1000.0);
    let pt = |mm: f64| points(mm).split('.').next().unwrap().to_owned();
    let mediabox = text
        .split("/MediaBox")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_default()
        .to_owned();
    assert!(
        mediabox.contains(&pt(100.0)) && mediabox.contains(&pt(50.0)),
        "{mediabox}"
    );
}

#[test]
fn the_atlas_export_writes_each_page_and_can_be_canceled() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("atlas.pdf");
    let mut state = state_with(Document::sample());
    state.headless = false;
    for i in 1..20 {
        vale_app::ui::atlas::add_page(&mut state);
        vale_app::ui::atlas::edit_page(&mut state, |page| {
            page.width_mm = 100.0 + f64::from(i);
            page.height_mm = 50.0;
        });
    }

    state.run_action(Action::ExportAtlas(out.clone()));
    assert_eq!(
        state.atlas_export_progress().as_deref(),
        Some("Exporting page 1 of 20")
    );
    state.poll_atlas_export(None);
    assert_eq!(
        state.atlas_export_progress().as_deref(),
        Some("Exporting page 2 of 20")
    );
    state.run_action(Action::CancelExport);
    assert!(state.atlas_export.is_none() && !out.exists());
    assert_eq!(state.status, "Canceled export of atlas.pdf");

    state.headless = true;
    state.run_action(Action::ExportAtlas(out.clone()));
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Count 20"), "{text}");
}

#[test]
fn projection_change_recomposes() {
    let mut h = harness();
    h.run_steps(3);
    let before = h.state().atlas.composes;
    let s = h.state_mut();
    s.doc.set_projection(
        s.doc.first_map(),
        ProjectionSpec::new(ProjectionKind::Mercator, 0.0, 0.0),
    );
    s.touch();
    h.run_steps(2);
    assert_eq!(h.state().atlas.composes, before + 1);
}

#[test]
#[ignore = "gpu"]
fn full_ui_renders_offscreen() {
    let _gpu = one_gpu_test();
    let state = state_with(Document::sample());
    let (img, state) = match headless::ui_png(state, SIZE, 1.0) {
        Ok(v) => v,
        Err(e) => panic!("{e}"),
    };
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/test-ui.png").unwrap();
    assert_eq!((img.width(), img.height()), (1280, 800));
    assert!(state.composed.is_some());
    let panel = *img.get_pixel(20, 300);
    let mid = *img.get_pixel(640, 400);
    assert_ne!(panel, mid);
    let colors: std::collections::HashSet<_> = img.pixels().map(|p| p.0).collect();
    assert!(colors.len() > 50, "{}", colors.len());
}

#[test]
fn a_new_world_starts_from_a_name_a_radius_and_units() {
    let mut state = state_with(Document::sample());
    state.add_height();
    state.globe.map.set(0, 0, 0, 40000);
    assert!(state.has_raster());
    let world = World {
        name: "Aerth".to_string(),
        radius_km: 1737.4,
        units: Units::Imperial,
        ..World::default()
    };
    state.run_action(Action::NewWorld(world.clone()));
    assert_eq!(state.doc.project.world, world);
    assert!(state.doc.project.layers().is_empty());
    assert!(state.doc.frame.entries.is_empty());
    assert!(state.doc.project.rasters().is_empty());
    assert!(state.globe.map.allocated().next().is_none());
    assert_eq!((state.globe.raster(), state.selected_layer), (None, None));
    assert!(!state.has_raster() && !state.globe.can_undo());
    assert!(state.session.is_none());
}

#[test]
fn a_new_world_is_a_new_file_and_the_old_file_stays() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("Earth.gpkg");
    let mut state = state_with(Document::sample());
    state.session = Some(Session::open(&old, &mut state.doc).unwrap());
    state.projects = Locations::single(dir.path());
    // The height layer of the file has its own face size.
    state.globe.set_face_size(512);
    let height = RasterSpec::height("Height", 1024);
    state.add_raster(height).unwrap();
    state.globe.map.set(0, 0, 0, 40000);
    let layers = state.doc.project.layers().to_vec();

    let world = World {
        name: "Pebble".to_string(),
        radius_km: 200.0,
        units: Units::Metric,
        ..World::default()
    };
    state.run_action(Action::NewWorld(world.clone()));
    assert!(state.session.is_some() && !state.can_undo());
    assert_eq!(state.globe.map.face_size(), 512);
    let new = dir.path().join("Pebble.gpkg");
    let (_, project) = ProjectFile::open(&new).unwrap();
    assert_eq!(project, Project::new(world.clone()));

    // The old file has the old world, with the stroke that waited.
    let (_, project) = ProjectFile::open(&old).unwrap();
    assert_eq!(project.world.name, "Earth (sample)");
    assert_eq!(project.layers(), layers);
    assert_eq!(project.rasters().len(), 1);
    assert_eq!(project.rasters()[0].face_size, 1024);

    // A stroke on the new world goes to the new file only.
    state.add_height();
    state.globe.map.set(1, 0, 0, 40000);
    state.run_action(Action::NewWorld(world));
    assert!(dir.path().join("Pebble 2.gpkg").exists());
    let (_, project) = ProjectFile::open(&new).unwrap();
    assert_eq!(project.rasters()[0].face_size, 512);
    let (_, project) = ProjectFile::open(&old).unwrap();
    assert_eq!(project.rasters().len(), 1);
}

#[test]
fn the_new_world_form_makes_a_world_from_a_preset() {
    let mut h = harness();
    h.state_mut().workspace = Workspace::Globe;
    h.run_steps(2);
    h.get_by_label(NEW_WORLD).click();
    h.run_steps(2);
    let form = h.state().world_form.clone().unwrap();
    assert_eq!(form.mode, FormMode::New);
    assert_eq!(
        (form.name.as_str(), form.radius.as_str()),
        ("New world", "6371")
    );
    assert_eq!(form.preset(), Some(0));

    // The presets are marks on the slider of the radius.
    h.state_mut()
        .world_form
        .as_mut()
        .unwrap()
        .set_radius_km(3389.5);
    h.run_steps(2);
    h.get_by_label("Miles").click();
    h.run_steps(2);
    let form = h.state().world_form.as_ref().unwrap();
    assert_eq!(
        (form.radius.as_str(), form.radius_km()),
        ("2106.1", Some(3389.5))
    );
    // The world of the project stays until the form makes the new one.
    assert_eq!(h.state().doc.project.world.radius_km, 6371.0);

    h.get_by_label(CREATE).click();
    h.run_steps(2);
    assert!(h.state().world_form.is_none());
    let world = World {
        name: "New world".to_string(),
        radius_km: 3389.5,
        units: Units::Imperial,
        ..World::default()
    };
    assert_eq!(h.state().actions, [Action::NewWorld(world)]);
}

#[test]
fn the_form_does_not_make_a_world_from_a_wrong_radius_or_an_empty_name() {
    let mut form = WorldForm::new_world();
    assert!(form.world().is_some());
    for (text, km) in [
        ("99", None),
        ("100", Some(100.0)),
        ("abc", None),
        ("100001", None),
    ] {
        form.radius = text.to_string();
        form.radius_changed();
        assert_eq!(form.radius_km(), km, "{text}");
        assert_eq!(form.world().map(|w| w.radius_km), km, "{text}");
    }
    form.set_radius_km(200.0);
    form.name = "  ".to_string();
    assert_eq!(form.world(), None);

    let mut h = harness();
    form.name = "Aerth".to_string();
    form.radius = "x".to_string();
    form.radius_changed();
    h.state_mut().world_form = Some(form);
    h.run_steps(2);
    assert!(h.query_by_label_contains("From 100 to 100000 km").is_some());
    h.get_by_label(CREATE).click();
    h.run_steps(2);
    assert!(h.state().actions.is_empty() && h.state().world_form.is_some());
    h.get_by_label("Close New world").click();
    h.run_steps(2);
    assert!(h.state().world_form.is_none());
}

#[test]
fn the_properties_form_changes_the_radius_and_keeps_each_feature() {
    let mut h = harness();
    h.run_steps(3);
    let layers = h.state().doc.project.layers().to_vec();
    let scale = h.state().composed.as_ref().unwrap().km_per_point;
    h.get_by_label(WORLD_BUTTON).click();
    h.run_steps(2);
    assert_eq!(
        h.state().world_form.as_ref().unwrap().mode,
        FormMode::Properties
    );

    h.state_mut()
        .world_form
        .as_mut()
        .unwrap()
        .set_radius_km(1737.4);
    h.run_steps(2);
    h.get_by_label("Miles").click();
    h.run_steps(3);
    let state = h.state();
    let world = &state.doc.project.world;
    assert_eq!((world.radius_km, world.units), (1737.4, Units::Imperial));
    assert_eq!(world.name, "Earth (sample)");
    // Each feature keeps its longitude and its latitude. The scale of the
    // frame is a ratio, so a point is the same distance on each world.
    assert_eq!(state.doc.project.layers(), layers);
    let small = state.composed.as_ref().unwrap().km_per_point;
    assert!((small / scale - 1.0).abs() < 1e-6, "{small} {scale}");
    assert!(h.query_by_label_contains("Radius 1079.6 mi").is_some());

    let form = h.state_mut().world_form.as_mut().unwrap();
    form.name = "Luna".to_string();
    h.run_steps(2);
    assert_eq!(h.state().doc.project.world.name, "Luna");
    h.get_by_label("Close World").click();
    h.run_steps(2);
    assert!(h.state().world_form.is_none());
    assert_eq!(h.state().doc.project.world.radius_km, 1737.4);
}

/// One test at a time makes a wgpu device. Software adapters fail when two
/// threads make devices at the same time.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The face size of the raster layers of the brush tests.
const BRUSH_FACE_SIZE: usize = 256;

/// The iPad layout of the globe workspace on the wgpu renderer, for a world
/// with no layer. Each step renders, so each step runs the GPU work of the
/// globe.
fn gpu_globe() -> Harness<'static, AppState> {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.set_layout(Layout::Pad);
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

/// One event of a pen. The first touch is also the pointer.
fn pen(h: &mut Harness<'static, AppState>, phase: egui::TouchPhase, pos: egui::Pos2) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(1),
        phase,
        pos,
        force: Some(0.5),
    });
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

/// A pen stroke across the middle of the canvas. The call returns after the
/// texels of the stroke are in the CPU heightmap.
fn pen_stroke(h: &mut Harness<'static, AppState>) {
    let c = h.state().globe.rect.center();
    let (from, to) = (c - egui::vec2(40.0, 0.0), c + egui::vec2(40.0, 0.0));
    pen(h, egui::TouchPhase::Start, from);
    h.step();
    for i in 1..=6 {
        pen(h, egui::TouchPhase::Move, from.lerp(to, i as f32 / 6.0));
        h.step();
    }
    pen(h, egui::TouchPhase::End, to);
    h.run_steps(3);
    for _ in 0..400 {
        if !h.state().globe.busy() {
            return;
        }
        h.step();
    }
    panic!("the stroke did not end");
}

/// Each texel of a heightmap, face by face.
fn texels(map: &Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    };
    let mut out = Vec::new();
    (0..FACES).for_each(|face| map.read_rect(face, all, &mut out));
    out
}

/// Each texel of a raster layer of the app.
fn layer_texels(h: &Harness<'static, AppState>, id: RasterId) -> Vec<u16> {
    texels(h.state().globe.raster_map(id).unwrap())
}

/// The level of the heightmap on the globe at the middle of the canvas.
fn middle_level(h: &Harness<'static, AppState>) -> u16 {
    let globe = &h.state().globe;
    let middle = globe.unproject(globe.rect.center()).unwrap();
    globe.map.sample(middle)
}

#[test]
#[ignore = "gpu"]
fn a_stroke_on_the_second_raster_layer_leaves_the_first() {
    let _gpu = one_gpu_test();
    let mut h = gpu_globe();
    let height = h.state_mut().add_height();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: BRUSH_FACE_SIZE,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    let empty = [layer_texels(&h, height), layer_texels(&h, rain)];
    assert!(empty[0] != empty[1]);

    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.run_steps(2);
    pen_stroke(&mut h);
    let first = layer_texels(&h, height);
    let first_middle = middle_level(&h);
    assert!(first != empty[0]);
    assert!(layer_texels(&h, rain) == empty[1]);

    // The stroke on the second layer goes over the same place. The rivers
    // of the first layer do not show on the second layer.
    assert!(h.state().globe.channels().is_some());
    h.state_mut().select(Some(LayerRef::Raster(rain)));
    assert!(h.state().globe.channels().is_none());
    h.run_steps(2);
    assert!(h.state().globe.channels().is_none());
    assert_eq!(h.state().globe.raster(), Some(rain));
    pen_stroke(&mut h);
    let second = layer_texels(&h, rain);
    assert!(second != empty[1]);
    assert!(
        layer_texels(&h, height) == first,
        "the stroke on the second layer changed the first"
    );
    // The stroke started from the ground of the second layer.
    let base = h.state().globe.map.base();
    assert_eq!(base, 0);
    assert!(middle_level(&h) > base && middle_level(&h) < first_middle);

    // The GPU has the first layer again, and a stroke goes on from its
    // ground.
    h.state_mut().select(Some(LayerRef::Raster(height)));
    assert!(h.state().globe.channels().is_none());
    h.run_steps(2);
    assert!(h.state().globe.channels().is_some());
    pen_stroke(&mut h);
    assert!(middle_level(&h) > first_middle);
    assert!(layer_texels(&h, rain) == second);
    let project = &h.state().doc.project;
    let units: Vec<&str> = project.rasters().iter().map(|r| r.unit.as_str()).collect();
    assert_eq!(units, ["m", "mm"]);
}

#[test]
#[ignore = "gpu"]
fn a_new_world_has_no_raster_layer() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = gpu_globe();
    h.state_mut().projects = Locations::single(dir.path());
    let world = World {
        name: "Pebble".to_string(),
        ..World::default()
    };
    h.state_mut().run_action(Action::NewWorld(world));
    h.run_steps(3);
    let state = h.state();
    assert!(state.session.is_some() && !state.has_raster());
    assert!(state.doc.project.rasters().is_empty());
    assert_eq!((state.globe.raster(), state.selected_layer), (None, None));

    // With no raster layer, the brush cells are off, and the pen moves the
    // globe.
    let cell = |h: &Harness<'static, AppState>, name: &str| {
        let controls = &h.state().pad.controls;
        controls.iter().any(|control| control.name == name)
    };
    assert!(!cell(&h, SCULPT) && !cell(&h, TERRAIN) && !cell(&h, "Strip size"));
    assert!(cell(&h, "Pan"));
    let view = h.state().globe.view;
    let before = texels(&h.state().globe.map);
    pen_stroke(&mut h);
    let state = h.state();
    assert_ne!(state.globe.view, view);
    assert!(texels(&state.globe.map) == before);
    assert!(state.globe.map.allocated().next().is_none());
    assert!(state.doc.project.rasters().is_empty());
    assert!(!state.can_undo());

    // The file has no raster layer after a save.
    assert!(h.state_mut().save_now());
    let (file, project) = ProjectFile::open(&dir.path().join("Pebble.gpkg")).unwrap();
    assert!(project.rasters().is_empty());
    assert_eq!(project.world.name, "Pebble");
    drop(file);

    // A vector layer is not a layer that the brush paints.
    let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.run_steps(2);
    pen_stroke(&mut h);
    assert!(h.state().doc.project.rasters().is_empty());
    assert!(h.state().globe.map.allocated().next().is_none());

    // The brush paints a raster layer that is selected and visible.
    let height = h.state_mut().add_height();
    h.run_steps(2);
    assert!(cell(&h, SCULPT) && cell(&h, TERRAIN) && cell(&h, "Strip size"));
    h.state_mut().set_raster_visible(height, false);
    h.run_steps(2);
    assert!(!cell(&h, SCULPT) && !cell(&h, TERRAIN));
    pen_stroke(&mut h);
    assert!(
        h.state()
            .globe
            .raster_map(height)
            .unwrap()
            .allocated()
            .next()
            .is_none()
    );
    h.state_mut().set_raster_visible(height, true);
    h.run_steps(2);
    pen_stroke(&mut h);
    assert!(
        h.state()
            .globe
            .raster_map(height)
            .unwrap()
            .allocated()
            .next()
            .is_some()
    );
}

/// The screen position of a point of the open page, in millimeters.
fn page_pos(h: &Harness<'static, AppState>, x: f64, y: f64) -> egui::Pos2 {
    let place = h.state().atlas.place.unwrap();
    place.to_screen(kurbo::Point::new(x, y))
}

/// The screen position of the middle of the first frame of the open page.
fn frame_middle(h: &Harness<'static, AppState>) -> egui::Pos2 {
    let page = vale_app::ui::atlas::open_page(h.state());
    let b = vale_app::atlas::shape_bbox(&page.frames[0].shape);
    page_pos(h, b.center().x, b.center().y)
}

/// A primary click at a screen position, in three steps.
fn click_at(h: &mut Harness<'static, AppState>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.step();
    h.drag_at(pos);
    h.step();
    h.drop_at(pos);
    h.run_steps(3);
}

#[test]
fn the_dock_shows_only_with_a_selection() {
    let mut h = harness();
    h.run_steps(3);
    assert_eq!(h.state().selected_layer, None);
    assert!(h.query_by_label("Unplaced labels").is_none());
    assert!(h.query_by_label(FRAME_TABS[0]).is_none());
    assert!(h.query_by_label(ADD_PAGE).is_none());
}

#[test]
fn a_click_on_a_frame_shows_the_frame_and_projection_tabs() {
    let mut h = harness();
    h.state_mut().atlas.tool = AtlasTool::Frame;
    h.run_steps(3);
    let pos = frame_middle(&h);
    click_at(&mut h, pos);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame));
    assert!(h.query_by_label(FRAME_TABS[0]).is_some());
    h.get_by_label(FRAME_TABS[1]).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tab, FrameTab::Projection);
    assert!(h.query_by_label(CENTER_ON_FRAME).is_some());
}

#[test]
fn the_desktop_select_tool_deletes_a_frame_and_a_double_click_enters_one() {
    use vale_app::ui::pad::atlas::EXIT_FRAME;
    use vale_app::ui::pad::selectable::SELECTABLE;
    // Short steps, so that two clicks are quick.
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .with_step_dt(0.01)
        .build_ui_state(
            |ui, state: &mut AppState| draw(ui, state),
            state_with(Document::sample()),
        );
    h.run_steps(3);
    h.key_press(egui::Key::V);
    h.run_steps(2);
    let pos = frame_middle(&h);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    // A double click enters the frame, and the tool bar has Selectable and
    // "Exit frame".
    click_at(&mut h, pos);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame));
    assert_eq!(h.state().atlas.entered, None);
    click_at(&mut h, pos);
    assert_eq!(h.state().atlas.entered, Some(frame));
    assert!(h.query_by_label(SELECTABLE).is_some());
    h.get_by_label(EXIT_FRAME).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.entered, None);
    assert!(h.query_by_label(SELECTABLE).is_none());
    // Outside an entered frame, Delete deletes the selected frame.
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert!(vale_app::ui::atlas::open_page(h.state()).frames.is_empty());
}

#[test]
fn a_click_on_the_paper_shows_the_page_panel() {
    let mut h = harness();
    h.state_mut().atlas.tool = AtlasTool::Frame;
    h.run_steps(3);
    let pos = page_pos(&h, 2.0, 2.0);
    click_at(&mut h, pos);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert!(h.query_by_label(ADD_PAGE).is_some());
    assert!(h.query_by_label(PAGE_NAME).is_some());
    h.get_by_label(ADD_PAGE).click();
    h.run_steps(2);
    assert_eq!(h.state().doc.project.atlas.pages.len(), 2);
}

/// Types this text in place of the text of the field `name`, and ends the
/// edit with Enter.
fn type_in(h: &mut Harness<'static, AppState>, name: &str, text: &str) {
    let role = egui::accesskit::Role::TextInput;
    h.get_by_role_and_label(role, name).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(role, name).type_text(text);
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

#[test]
fn a_typed_scale_sets_the_scale_of_the_frame() {
    let mut h = harness();
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    type_in(&mut h, SCALE, "1:5000000");
    let scale = h.state().doc.project.atlas.frame(frame).unwrap().scale;
    assert!((scale - 5e6).abs() < 1.0, "{scale}");
}

#[test]
fn the_frame_tab_centers_and_fits_the_map_and_the_frame() {
    let mut h = harness();
    let id = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(id);
    let frame = |h: &Harness<'_, AppState>| h.state().doc.project.atlas.frame(id).unwrap().clone();
    let scale = frame(&h).scale * 2.0;
    vale_app::ui::atlas::set_scale(h.state_mut(), id, scale);
    vale_app::ui::atlas::set_longitude(h.state_mut(), id, 40.0);
    h.run_steps(3);
    let start = frame(&h);
    h.get_by_label(vale_app::ui::pad::atlas::CENTER_MAP).click();
    h.run_steps(2);
    assert_ne!(frame(&h).center, start.center);
    assert_eq!(frame(&h).scale, start.scale);
    h.get_by_label(vale_app::ui::pad::atlas::FIT_MAP_TO_FRAME)
        .click();
    h.run_steps(2);
    assert_ne!(frame(&h).scale, start.scale);
    let fitted = frame(&h);
    h.get_by_label(vale_app::ui::pad::atlas::FIT_FRAME_TO_MAP)
        .click();
    h.run_steps(2);
    assert_ne!(frame(&h).shape, fitted.shape);
    assert_eq!(frame(&h).scale, fitted.scale);
}

#[test]
fn a_projection_preset_changes_the_projection() {
    let mut h = harness();
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.state_mut().atlas.tab = FrameTab::Projection;
    h.run_steps(3);
    let kind = ProjectionKind::ALL
        .into_iter()
        .find(|k| *k != h.state().doc.projection(h.state().doc.first_map()).kind)
        .unwrap();
    h.get_by_label(kind.name()).click();
    h.run_steps(2);
    assert_eq!(
        h.state().doc.projection(h.state().doc.first_map()).kind,
        kind
    );
}

#[test]
fn add_map_frame_adds_a_frame_to_the_open_page() {
    let mut h = harness();
    h.run_steps(3);
    h.get_by_label(ADD_MENU).click();
    h.run_steps(2);
    h.get_by_label(ADD_MAP_FRAME).click();
    h.run_steps(3);
    let s = h.state();
    let page = &s.doc.project.atlas.pages[0];
    assert_eq!(page.frames.len(), 2);
    assert_eq!(s.atlas.selection, AtlasSelection::Frame(page.frames[1].id));
}

#[test]
fn the_page_buttons_open_the_page_before_and_after() {
    let mut h = harness();
    vale_app::ui::atlas::add_page(h.state_mut());
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    let pages: Vec<_> = h
        .state()
        .doc
        .project
        .atlas
        .pages
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(h.state().atlas.page, pages[1]);
    assert!(h.get_by_label(NEXT_PAGE).accesskit_node().is_disabled());
    h.get_by_label(PREVIOUS_PAGE).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.page, pages[0]);
    assert!(h.get_by_label(PREVIOUS_PAGE).accesskit_node().is_disabled());
    h.get_by_label(NEXT_PAGE).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.page, pages[1]);
}

#[test]
fn the_wheel_zooms_the_page_and_with_the_move_tool_the_map_of_the_selected_frame() {
    let mut h = harness();
    h.run_steps(3);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].clone();
    let wheel = |h: &mut Harness<'static, AppState>, pos: egui::Pos2| {
        h.hover_at(pos);
        h.step();
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 200.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(10);
    };
    // On a frame that is not selected, the wheel zooms the page about the
    // pointer, and the map stays the same.
    let before = h.state().atlas.place.unwrap();
    let pos = frame_middle(&h);
    let mm = before.to_mm(pos);
    wheel(&mut h, pos);
    let after = h.state().atlas.place.unwrap();
    assert!(after.pts_per_mm > before.pts_per_mm * 1.05);
    assert!(after.to_mm(pos).distance(mm) < 0.5);
    let page = vale_app::ui::atlas::open_page(h.state());
    assert_eq!(page.frames[0], frame);
    // With the Frame tool, the wheel in the selected frame zooms the page.
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame.id);
    h.run_steps(3);
    let before = h.state().atlas.place.unwrap();
    let pos = frame_middle(&h);
    wheel(&mut h, pos);
    assert!(h.state().atlas.place.unwrap().pts_per_mm > before.pts_per_mm * 1.05);
    let page = vale_app::ui::atlas::open_page(h.state());
    assert_eq!(page.frames[0], frame);
    // With the Move tool, the wheel in the selected frame zooms the map.
    h.state_mut().atlas.tool = AtlasTool::Move;
    h.run_steps(3);
    let before = h.state().atlas.place.unwrap();
    let pos = frame_middle(&h);
    wheel(&mut h, pos);
    assert_eq!(h.state().atlas.place.unwrap(), before);
    let page = vale_app::ui::atlas::open_page(h.state());
    assert!(page.frames[0].scale < frame.scale / 1.05);
}

#[test]
fn the_tool_bar_deletes_and_deselects_the_selection() {
    use vale_app::ui::select::DELETE;
    let mut h = harness();
    h.state_mut().atlas.tool = AtlasTool::Frame;
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    assert!(h.query_by_label(DELETE).is_none());
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    h.get_by_label(DESELECT).click();
    h.run_steps(3);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(h.query_by_label(DESELECT).is_none());
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    h.get_by_label(DELETE).click();
    h.run_steps(3);
    assert!(h.state().doc.project.atlas.frame(frame).is_none());
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(!h.state().atlas.has_image(frame));
    assert!(h.query_by_label(DELETE).is_none());
    assert!(h.query_by_label("Delete frame").is_none());
}

#[test]
fn the_delete_key_removes_the_selected_vertices_in_the_vertex_tool() {
    let mut h = harness();
    let frame = h.state().doc.project.atlas.pages[0].frames[0].id;
    vale_app::ui::atlas::set_polygon(h.state_mut(), frame, true);
    // A fifth vertex, so that two deletes keep 3 vertices.
    let f = h.state_mut().doc.project.atlas.frame_mut(frame).unwrap();
    if let vale_store::FrameShape::Polygon(rings) = &mut f.shape {
        let ([ax, ay], [bx, by]) = (rings[0][0], rings[0][1]);
        rings[0].insert(1, [(ax + bx) / 2.0, (ay + by) / 2.0]);
    }
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame);
    h.state_mut().atlas.tool = AtlasTool::Vertex;
    h.state_mut().atlas.vertices = vec![(0, 0)];
    h.run_steps(3);
    let ring = |h: &Harness<'static, AppState>| match &h.state().doc.project.atlas.frame(frame) {
        Some(f) => match &f.shape {
            vale_store::FrameShape::Polygon(rings) => rings[0].len(),
            _ => 0,
        },
        None => 0,
    };
    let before = ring(&h);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(ring(&h), before - 1);
    assert!(h.state().atlas.vertices.is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame));

    // With no selected vertex, Backspace does not delete the frame.
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert_eq!(ring(&h), before - 1);

    // The tool bar deletes the selected vertices and deselects.
    h.state_mut().atlas.vertices = vec![(0, 1)];
    h.run_steps(2);
    h.get_by_label(DELETE_VERTEX).click();
    h.run_steps(2);
    assert_eq!(ring(&h), before - 2);
    h.state_mut().atlas.vertices = vec![(0, 1)];
    h.run_steps(2);
    h.get_by_label(DESELECT).click();
    h.run_steps(2);
    assert!(h.state().atlas.vertices.is_empty());
    h.get_by_label(DESELECT).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

#[test]
fn the_a_key_chooses_the_vertex_tool() {
    let mut h = harness();
    h.run_steps(3);
    h.key_press(egui::Key::A);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Vertex);
    h.key_press(egui::Key::F);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    h.get_by_label(VERTEX_TOOL).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Vertex);
}

#[test]
fn the_keys_f_and_h_and_the_move_button_choose_the_tools() {
    let mut h = harness();
    h.run_steps(3);
    assert_eq!(h.state().atlas.tool, AtlasTool::Pan);
    h.key_press(egui::Key::F);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    h.key_press(egui::Key::H);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Pan);
    h.get_by_label("Move").click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Move);
    h.get_by_label("Pan").click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Pan);
}

#[test]
fn the_v_key_and_the_select_button_choose_the_select_tool() {
    let mut h = harness();
    h.run_steps(3);
    h.key_press(egui::Key::V);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Select);
    h.key_press(egui::Key::F);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    h.get_by_label("Select").click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Select);
}

#[test]
fn with_the_select_tool_esc_exits_the_frame_then_clears_the_frame_and_then_the_features() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::LayerRef;
    let mut h = harness();
    h.run_steps(3);
    let s = h.state_mut();
    let layer = (s.doc.project.layers().iter())
        .find(|l| l.geometry().is_some() && !l.features.is_empty())
        .unwrap();
    let found = FeatureRef {
        layer: layer.id,
        uuid: layer.features[0].uuid(),
    };
    s.select(Some(LayerRef::Vector(found.layer)));
    s.atlas.tool = AtlasTool::Select;
    let frame = vale_app::ui::atlas::open_page(s).frames[0].id;
    vale_app::ui::atlas::enter_frame(s, frame);
    s.set_feature_selection(vec![found]);
    h.run_steps(2);
    // In an entered frame, Delete does nothing.
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, vec![found]);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().feature_selection, vec![found]);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert_eq!(h.state().feature_selection, vec![found]);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().feature_selection.is_empty());
    assert_eq!(vale_app::ui::atlas::open_page(h.state()).frames.len(), 1);
}

#[test]
#[ignore = "gpu"]
fn the_desktop_atlas_renders_offscreen() {
    let _gpu = one_gpu_test();
    let mut state = state_with(Document::sample());
    let frame = state.doc.project.atlas.pages[0].frames[0].id;
    state.atlas.selection = AtlasSelection::Frame(frame);
    let (img, _) = match headless::ui_png(state, (1440.0, 900.0), 1.0) {
        Ok(v) => v,
        Err(e) => panic!("{e}"),
    };
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/atlas.png").unwrap();
    assert_eq!((img.width(), img.height()), (1440, 900));
}

#[test]
fn the_desktop_frame_tab_renames_the_map_of_the_frame() {
    let mut h = harness();
    let s = h.state_mut();
    let frame = s.doc.project.atlas.pages[0].frames[0].id;
    s.atlas.selection = AtlasSelection::Frame(frame);
    h.run_steps(3);
    type_in(&mut h, MAP_NAME, "Dravenhold");
    let atlas = &h.state().doc.project.atlas;
    let map = atlas.pages[0].frames[0].map;
    assert_eq!(atlas.map(map).unwrap().name, "Dravenhold");
}

/// Clicks the filter of the selected rule, which opens or closes its
/// popover.
fn click_filter(h: &mut Harness<'static, AppState>) {
    use vale_app::ui::pad::rules::FILTER;
    h.get_by_role_and_label(egui::accesskit::Role::Button, FILTER)
        .click();
    h.run_steps(3);
}

/// Opens the style editor of Rivers in the desktop layout.
fn open_rivers(h: &mut Harness<'static, AppState>) -> vale_store::LayerId {
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    h.get_by_label("Open Rivers").click();
    h.run_steps(2);
    h.state().selected_vector().unwrap()
}

#[test]
fn the_style_editor_opens_from_layers_on_the_globe_and_the_flat_view() {
    use vale_app::globe::WorldView;
    use vale_app::ui::pad::filter::{ADD_CONDITION, REMOVE_CONDITION, VIEWS};
    use vale_app::ui::pad::rules::{ADD_RULE, EXPRESSION, MIN_SCALE};
    for view in [WorldView::Globe, WorldView::Flat] {
        let mut h = globe_harness();
        h.state_mut().globe.world_view = view;
        h.run_steps(2);
        let rivers = open_rivers(&mut h);
        assert!(h.state().globe.preview.panel, "{view:?}");
        h.get_by_label(ADD_RULE).click();
        h.run_steps(2);
        let rules = &h.state().doc.entry(rivers).unwrap().style.style.rules;
        assert_eq!(rules.len(), 2, "{view:?}");
        // The new rule is the selected rule. Its filter opens in a popover.
        let filter = |h: &Harness<'static, AppState>| {
            let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[1];
            rule.filter.source().map(|s| s.text().to_owned())
        };
        click_filter(&mut h);
        h.get_by_label(ADD_CONDITION).click();
        h.run_steps(2);
        let text = filter(&h).unwrap_or_default();
        assert!(text.starts_with("featurecla = '"), "{view:?}: {text}");
        h.get_by_label(&format!("{REMOVE_CONDITION} 1")).click();
        h.run_steps(2);
        assert_eq!(filter(&h), None, "{view:?}");
        h.get_by_label(VIEWS[1]).click();
        h.run_steps(2);
        type_in(&mut h, EXPRESSION, "scalerank < 3");
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        type_in(&mut h, MIN_SCALE, "25000");
        assert_eq!(filter(&h).as_deref(), Some("scalerank < 3"), "{view:?}");
        let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[1];
        assert_eq!(rule.min_scale, Some(25_000.0), "{view:?}");
    }
}

#[test]
fn the_desktop_style_editor_gives_a_line_its_width_from_an_expression() {
    use vale_app::ui::pad::rules::{WIDTH_EXPRESSION, WIDTH_FROM_EXPRESSION};
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    let text = |h: &Harness<'static, AppState>| {
        let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[0];
        rule.stroke_width_expression().map(str::to_owned)
    };
    h.get_by_label(WIDTH_FROM_EXPRESSION).click();
    h.run_steps(2);
    let width = h.state().doc.entry(rivers).unwrap().style.style.rules[0]
        .stroke()
        .unwrap()
        .width;
    assert_eq!(text(&h), Some(width.to_string()));
    type_in(&mut h, WIDTH_EXPRESSION, "sqrt(flow('Height')) / 50");
    assert_eq!(text(&h).as_deref(), Some("sqrt(flow('Height')) / 50"));
    h.get_by_label(WIDTH_FROM_EXPRESSION).click();
    h.run_steps(2);
    assert_eq!(text(&h), None);
}

#[test]
fn short_filter_shows_inline() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, matches_text};
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .style
        .rules[0]
        .filter = vale_style::expr::Filter::new("scalerank < 3");
    h.run_steps(3);
    let layer = h.state().doc.layer(rivers).unwrap();
    let all = layer.features.len();
    let n = vale_app::ui::expr_help::count_matches(
        layer,
        h.state().doc.project.world.radius_km,
        None,
        "scalerank < 3",
    )
    .unwrap();
    assert!(h.query_by_label(&matches_text(n, all)).is_some());
    assert!(h.query_by_label(ADD_CONDITION).is_none());
    screenshot::save(&mut h, "desktop-filter-inline");
    click_filter(&mut h);
    assert!(h.query_by_label(ADD_CONDITION).is_some());
    h.run_steps(1);
    screenshot::save(&mut h, "desktop-filter-popover");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.query_by_label(ADD_CONDITION).is_none());
}

#[test]
fn a_desktop_expression_field_shows_the_result_and_inserts_from_its_menu() {
    use vale_app::ui::expr_field::completion_name;
    use vale_app::ui::expr_help::{FUNCTIONS_MENU, INSERT, MATCHES};
    use vale_app::ui::pad::classify::{CLASSIFY, EXPRESSION, REPLACE_RULES};
    use vale_app::ui::pad::filter::VIEWS;
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    let filter = |h: &Harness<'static, AppState>| {
        let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[0];
        rule.filter.source().map(|s| s.text().to_owned())
    };
    let layer = h.state().doc.layer(rivers).unwrap();
    let first = layer.features[0].attributes["scalerank"].label().unwrap();

    // The code of a filter shows the result and the message of the parser.
    click_filter(&mut h);
    h.get_by_label(VIEWS[1]).click();
    h.run_steps(2);
    type_in(&mut h, EXPRESSION, &format!("scalerank = {first}"));
    assert!(h.query_all_by_label(MATCHES).next().is_some());
    type_in(&mut h, EXPRESSION, "shout(name)");
    let unknown = "Unknown function 'shout'.";
    assert!(h.query_all_by_label(unknown).next().is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(filter(&h).as_deref(), Some("shout(name)"));

    // A typed word in a value opens the completion, and Return inserts.
    h.get_by_label_contains(CLASSIFY).click();
    h.run_steps(2);
    let input = egui::accesskit::Role::TextInput;
    h.get_by_role_and_label(input, EXPRESSION).click();
    h.run_steps(2);
    h.event(egui::Event::Text("scal".into()));
    h.run_steps(2);
    assert!(h.query_by_label(&completion_name("scalerank")).is_some());
    h.run_steps(1);
    screenshot::save(&mut h, "desktop-value-completion");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.query_by_label(&completion_name("scalerank")).is_none());
    // The Insert menu puts the selection in the first slot of a function.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_label(INSERT).click();
    h.run_steps(2);
    // The button of a submenu has an arrow after its name.
    h.get_by_label_contains(FUNCTIONS_MENU).click();
    h.run_steps(2);
    h.get_by_label("abs(x)").click();
    h.run_steps(3);
    h.get_by_label(REPLACE_RULES).click();
    h.run_steps(3);
    let text = filter(&h).unwrap();
    assert!(text.starts_with("abs(scalerank) < "), "{text}");
}

#[test]
fn a_desktop_label_text_inserts_a_measure_from_its_menu() {
    use vale_app::ui::expr_help::{GEOMETRY_MENU, INSERT};
    let mut h = harness();
    h.run_steps(2);
    let layers = h.state().doc.project.layers();
    let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    // The label text has the last Insert menu of the inspector.
    h.query_all_by_label(INSERT).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label_contains(GEOMETRY_MENU).click();
    h.run_steps(2);
    // A line layer has Length and no Area.
    assert!(h.query_by_label("Area").is_none());
    h.get_by_label("Length").click();
    h.run_steps(3);
    let text = &h.state().doc.entry(rivers).unwrap().style.label.text;
    assert_eq!(text, "format_number(line_length('km'), 0)");
}

#[test]
fn a_desktop_label_text_inserts_a_raster_value_from_its_menu() {
    use vale_app::ui::expr_help::{INSERT, RASTER_MENU};
    let mut h = harness();
    h.state_mut()
        .add_raster(RasterSpec::height("Height", 64))
        .unwrap();
    h.run_steps(2);
    let layers = h.state().doc.project.layers();
    let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    h.query_all_by_label(INSERT).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label_contains(RASTER_MENU).click();
    h.run_steps(2);
    // A line layer has a submenu of the stats for each raster layer.
    let height = h.query_all_by_label_contains("Height").last().unwrap();
    assert_eq!(height.accesskit_node().label().as_deref(), Some("Height ⏵"));
    height.click();
    h.run_steps(2);
    h.get_by_label("Max").click();
    h.run_steps(3);
    let text = &h.state().doc.entry(rivers).unwrap().style.label.text;
    assert_eq!(text, "format_number(raster('Height', 'max'), 0)");
}

#[test]
fn a_desktop_filter_warns_of_an_unknown_raster_layer() {
    use vale_app::ui::expr_help::no_raster;
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = globe_harness();
    h.state_mut()
        .add_raster(RasterSpec::height("Height", 64))
        .unwrap();
    h.run_steps(2);
    open_rivers(&mut h);
    click_filter(&mut h);
    h.get_by_label(VIEWS[1]).click();
    h.run_steps(2);
    type_in(&mut h, EXPRESSION, "raster('Heat') > 3000");
    let warning = no_raster("Heat");
    assert_eq!(warning, "No raster layer is named 'Heat'.");
    assert!(h.query_all_by_label(&warning).next().is_some());
    type_in(&mut h, EXPRESSION, "raster('Height') > 3000");
    assert!(h.query_all_by_label(&warning).next().is_none());
}

#[test]
fn the_desktop_form_shows_a_preview_of_a_heightmap_with_its_elevations() {
    use vale_app::ui::pad::height_fit::extent_text;
    use vale_app::ui::raster_form::{self, RasterForm};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/app/test-raster-file");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("desktop-preview.png");
    let pixels: Vec<u16> = (0..64 * 32).map(|i| (i % 64) as u16 * 1000).collect();
    let image = image::ImageBuffer::<image::Luma<u16>, _>::from_raw(64, 32, pixels).unwrap();
    image.save(&path).unwrap();

    let mut h = globe_harness();
    let state = h.state_mut();
    state.form_face_size = Some(64);
    state.raster_form = Some(RasterForm::open(state));
    h.run_steps(10);
    // An empty height layer has no preview.
    assert!(h.query_by_label(raster_form::PREVIEW).is_none());
    h.get_by_label(raster_form::SOURCES[1]).click();
    h.run_steps(2);
    h.state_mut().actions.clear();
    h.state_mut().run_action(Action::RasterImage(path));
    h.run_steps(2);
    let text = |h: &Harness<'_, AppState>| {
        let form = h.state().raster_form.as_ref().unwrap();
        extent_text(&form.first_fit().unwrap()).unwrap()
    };
    assert!(h.query_by_label(raster_form::PREVIEW).is_some());
    assert!(h.query_by_label(&text(&h)).is_some());
    // The line follows the range.
    let before = text(&h);
    h.state_mut().raster_form.as_mut().unwrap().max = "3000".into();
    h.run_steps(2);
    assert_ne!(text(&h), before);
    assert!(h.query_by_label(&text(&h)).is_some());
    // A layer of another kind has no preview.
    h.get_by_label(raster_form::PRESETS[raster_form::CUSTOM].name)
        .click();
    h.run_steps(2);
    assert!(h.query_by_label(raster_form::PREVIEW).is_none());
}

#[test]
fn the_desktop_form_makes_a_raster_layer_from_an_image_file() {
    use vale_app::ui::raster_form::{self, RasterForm};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/app/test-raster-file");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("desktop.png");
    let pixels: Vec<u16> = (0..64 * 32)
        .map(|i| if i % 64 < 32 { 2000 } else { 50000 })
        .collect();
    let image = image::ImageBuffer::<image::Luma<u16>, _>::from_raw(64, 32, pixels).unwrap();
    image.save(&path).unwrap();
    let notes = dir.join("desktop-notes.png");
    std::fs::write(&notes, "these bytes are not an image").unwrap();

    let mut h = globe_harness();
    let rasters = h.state().doc.project.rasters().len();
    let state = h.state_mut();
    state.form_face_size = Some(64);
    state.raster_form = Some(RasterForm::open(state));
    // The modal takes clicks after it fades in.
    h.run_steps(10);
    // The image of a height layer goes through the fit.
    h.get_by_label(raster_form::PRESETS[raster_form::CUSTOM].name)
        .click();
    h.run_steps(2);
    h.get_by_label(raster_form::SOURCES[1]).click();
    h.run_steps(2);
    // A form with no image opens the file picker at once.
    assert_eq!(h.state().actions, [Action::RasterImageDialog]);
    h.state_mut().actions.clear();
    h.get_by_label(raster_form::CHOOSE_IMAGE).click();
    h.run_steps(2);
    assert_eq!(h.state().actions, [Action::RasterImageDialog]);
    h.state_mut().actions.clear();

    // A file that is not an image shows a note, and the add button is off.
    h.state_mut().run_action(Action::RasterImage(notes));
    h.run_steps(2);
    assert!(
        h.query_by_label("desktop-notes is not a PNG or TIFF image")
            .is_some()
    );
    assert!(
        h.get_by_label(raster_form::ADD)
            .accesskit_node()
            .is_disabled()
    );

    h.state_mut().run_action(Action::RasterImage(path));
    h.run_steps(2);
    assert!(h.query_by_label("2,000 of 65,535").is_some());
    assert!(h.query_by_label("50,000 of 65,535").is_some());
    for label in [raster_form::DARKEST_VALUE, raster_form::BRIGHTEST_VALUE] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    h.get_by_label(raster_form::ADD).click();
    h.run_steps(2);
    let state = h.state();
    assert!(state.raster_form.is_none());
    let raster = state.doc.project.rasters().last().unwrap();
    assert_eq!(state.doc.project.rasters().len(), rasters + 1);
    // An imported heightmap shows its full detail.
    assert!(!raster.smoothing.on);
    let map = state.globe.raster_map(raster.id).unwrap();
    let mut texels = Vec::new();
    for face in 0..FACES {
        let full = TexelRect {
            x0: 0,
            y0: 0,
            x1: 64,
            y1: 64,
        };
        map.read_rect(face, full, &mut texels);
    }
    assert_eq!(texels.iter().min(), Some(&0));
    assert_eq!(texels.iter().max(), Some(&65535));
}

/// Command+Z, or Shift+Command+Z with `shift`.
fn command_z(h: &mut Harness<'static, AppState>, shift: bool) {
    let shift = if shift {
        egui::Modifiers::SHIFT
    } else {
        egui::Modifiers::NONE
    };
    h.event(egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND | shift,
    });
    h.run_steps(2);
}

#[test]
fn the_toolbar_has_the_terrain_fit_of_the_line_tool() {
    use vale_app::ui::panels::{BALANCE, LINE_TOOL, TERRAIN_FIT};
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.globe.set_face_size(64);
    state.add_height();
    let layers = state.doc.project.layers();
    let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
    state.select(Some(LayerRef::Vector(rivers)));
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    assert!(h.query_by_label(TERRAIN_FIT).is_none());
    h.get_by_label(LINE_TOOL).click();
    h.run_steps(3);
    assert!(h.state().globe.lining());
    // The slider and its text are two nodes with the label.
    let disabled = |h: &Harness<'_, AppState>, name: &str| {
        let mut nodes = h.query_all_by_label(name).peekable();
        assert!(nodes.peek().is_some(), "no {name}");
        nodes.all(|node| node.accesskit_node().is_disabled())
    };
    assert!(!disabled(&h, TERRAIN_FIT));
    assert!(disabled(&h, BALANCE));
    h.get_by_label(TERRAIN_FIT).click();
    h.run_steps(3);
    assert!(h.state().globe.line.fit);
    assert!(!disabled(&h, BALANCE));
}

#[test]
fn the_toolbar_has_the_shared_borders_of_the_polygon_tool() {
    use vale_app::ui::panels::{POLYGON_TOOL, RESHAPE, SHARED_BORDERS};
    use vale_store::GeometryKind;
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.globe.set_face_size(64);
    let layers = state.doc.project.layers();
    let polygons = layers
        .iter()
        .find(|l| l.geometry() == Some(GeometryKind::Polygon))
        .unwrap()
        .id;
    state.select(Some(LayerRef::Vector(polygons)));
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    assert!(h.query_by_label(SHARED_BORDERS).is_none());
    h.get_by_label(POLYGON_TOOL).click();
    h.run_steps(3);
    let disabled = |h: &Harness<'_, AppState>| {
        h.get_by_label(SHARED_BORDERS)
            .accesskit_node()
            .is_disabled()
    };
    // The check box works while Reshape is on.
    assert!(disabled(&h));
    h.get_by_label(RESHAPE).click();
    h.run_steps(3);
    assert!(!disabled(&h));
    assert!(h.state().globe.line.reshape_shared);
    h.get_by_label(SHARED_BORDERS).click();
    h.run_steps(3);
    assert!(!h.state().globe.line.reshape_shared);
}

#[test]
fn the_toolbar_and_the_keys_work_the_measure_tool() {
    use vale_app::ui::pad::CLEAR_PATH;
    use vale_app::ui::panels::{MEASURE_TOOL, SNAP, SNAP_OPTIONS};
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.select(None);
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    assert_eq!(h.state().workspace, Workspace::Globe);
    assert!(h.query_by_label(CLEAR_PATH).is_none());
    h.get_by_label(MEASURE_TOOL).click();
    h.run_steps(3);
    assert!(h.state().globe.measuring());
    for name in [SNAP, SNAP_OPTIONS, CLEAR_PATH] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    for name in ["Close path", "Remove point"] {
        assert!(h.query_by_label(name).is_none(), "{name}");
    }
    // With no points, the status bar shows the place under the cursor.
    assert!(h.query_by_label("lon –, lat –").is_some());

    let center = h.state().globe.rect.center();
    for offset in [(-50.0, -40.0), (50.0, -40.0), (0.0, 50.0)] {
        click_at(&mut h, center + egui::vec2(offset.0, offset.1));
    }
    assert_eq!(h.state().measure.points.len(), 3);
    let text = h.state().measure_readout().unwrap();
    assert!(text.starts_with("Length "), "{text}");
    assert!(h.query_by_label(&text).is_some(), "{text}");

    // Return closes the path, Command+Z reopens it and removes a point,
    // Shift+Command+Z puts back the point, and Escape clears the path.
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.state().measure.closed);
    command_z(&mut h, false);
    assert!(!h.state().measure.closed);
    command_z(&mut h, false);
    assert_eq!(h.state().measure.points.len(), 2);
    command_z(&mut h, true);
    assert_eq!(h.state().measure.points.len(), 3);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert_eq!(h.state().measure.points.len(), 3);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().measure.is_empty());
    command_z(&mut h, false);
    assert_eq!(h.state().measure.points.len(), 3);

    // The button of the tool bar.
    h.get_by_label(CLEAR_PATH).click();
    h.run_steps(3);
    assert!(h.state().measure.is_empty());
    assert!(h.get_by_label(CLEAR_PATH).accesskit_node().is_disabled());

    // Pan leaves the tool, and M chooses it.
    h.get_by_label("Pan").click();
    h.run_steps(3);
    assert!(!h.state().globe.measuring());
    h.key_press(egui::Key::M);
    h.run_steps(2);
    assert!(h.state().globe.measuring());
}

#[test]
fn the_snap_options_menu_lists_the_active_layer_first_and_a_check_box_changes_a_target() {
    use vale_app::ui::pad::{SNAP_EDGES, SNAP_VERTICES};
    use vale_app::ui::panels::{MEASURE_TOOL, SNAP_OPTIONS};
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let lines = state.doc.add_layer(GeometryKind::Line);
    let layers = state.doc.project.layers();
    let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
    let ids: Vec<LayerId> = layers.iter().map(|l| l.id).collect();
    for id in ids {
        state
            .doc
            .project
            .set_layer_visible(id, id == lines || id == rivers);
    }
    state.select(Some(LayerRef::Vector(lines)));
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h.get_by_label(MEASURE_TOOL).click();
    h.run_steps(3);
    h.get_by_label(SNAP_OPTIONS).click();
    h.run_steps(3);
    screenshot::save(&mut h, "desktop-snap-options");
    // The active layer is first, then the other visible layers, each with
    // its check boxes.
    let names = |id| h.state().doc.project.layer(id).unwrap().name.clone();
    let tops: Vec<f32> = ([lines, rivers].into_iter())
        .map(|id| h.get_by_label(&names(id)).rect().top())
        .collect();
    assert!(tops[0] < tops[1], "{tops:?}");
    let checked = |h: &Harness<'_, AppState>, label: &str, i: usize| {
        let node = h.get_all_by_label(label).nth(i).unwrap();
        node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    let (own, other) = (0, 1);
    assert_eq!(h.get_all_by_label(SNAP_VERTICES).count(), 2);
    assert!(checked(&h, SNAP_VERTICES, own));
    assert!(checked(&h, SNAP_EDGES, own));
    assert!(!checked(&h, SNAP_VERTICES, other));
    // A check box changes the target of the active layer.
    h.get_all_by_label(SNAP_VERTICES)
        .nth(other)
        .unwrap()
        .click();
    h.run_steps(3);
    let targets = h.state().doc.project.snap_targets(lines);
    let types = targets
        .iter()
        .find(|(id, _)| *id == rivers)
        .map(|(_, t)| *t);
    let want = SnapTypes {
        vertices: true,
        edges: false,
        stops: false,
    };
    assert_eq!(types, Some(want));
    assert!(h.state().globe.snap.targets.vertices.contains(&rivers));
    assert!(h.state().doc.project.snap_targets(rivers).len() == 1);
}

#[test]
fn the_toolbar_and_the_keys_work_the_measure_tool_in_the_atlas() {
    use vale_app::ui::atlas::AtlasTool;
    use vale_app::ui::pad::CLEAR_PATH;
    use vale_app::ui::panels::{MEASURE_TOOL, SNAP, SNAP_OPTIONS};
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state);
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h.get_by_label(MEASURE_TOOL).click();
    h.run_steps(3);
    assert_eq!(h.state().atlas.tool, AtlasTool::Measure);
    for name in [SNAP, SNAP_OPTIONS, CLEAR_PATH] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    assert!(h.query_by_label("lon –, lat –").is_some());
    let page = vale_app::ui::atlas::open_page(h.state()).clone();
    let anchor = vale_app::atlas::anchor(&page.frames[0].shape);
    let center = h.state().atlas.place.unwrap().to_screen(anchor);
    let taps = |h: &mut Harness<'static, AppState>| {
        for offset in [(-50.0, -40.0), (50.0, -40.0), (0.0, 50.0)] {
            click_at(h, center + egui::vec2(offset.0, offset.1));
        }
    };
    taps(&mut h);
    assert_eq!(h.state().measure.points.len(), 3);
    let text = h.state().measure_readout().unwrap();
    assert!(text.starts_with("Length "), "{text}");
    assert!(h.query_by_label(&text).is_some(), "{text}");

    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.state().measure.closed);
    command_z(&mut h, false);
    command_z(&mut h, false);
    assert_eq!(h.state().measure.points.len(), 2);
    command_z(&mut h, true);
    command_z(&mut h, true);
    assert!(h.state().measure.closed);
    assert_eq!(open_page_frames(&h), page.frames);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().measure.is_empty());

    taps(&mut h);
    h.get_by_label(CLEAR_PATH).click();
    h.run_steps(3);
    assert!(h.state().measure.is_empty());
    assert_eq!(open_page_frames(&h), page.frames);

    // F leaves the tool, and M chooses it.
    h.key_press(egui::Key::F);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    h.key_press(egui::Key::M);
    h.run_steps(2);
    assert_eq!(h.state().atlas.tool, AtlasTool::Measure);
}

fn open_page_frames(h: &Harness<'_, AppState>) -> Vec<vale_store::FrameRecord> {
    vale_app::ui::atlas::open_page(h.state()).frames.clone()
}

#[test]
fn the_desktop_select_tool_deletes_the_selection_with_the_delete_key() {
    use vale_app::globe::select::FeatureRef;
    let mut h = globe_harness();
    h.key_press(egui::Key::V);
    h.run_steps(2);
    assert_eq!(h.state().globe.tool, vale_app::globe::Tool::Select);
    let layers = h.state().doc.project.layers();
    let places = layers.iter().find(|l| l.name == "Places").unwrap();
    let (id, count) = (places.id, places.features.len());
    let uuid = places.features[0].uuid();
    h.state_mut()
        .select(Some(vale_app::ui::pad::LayerRef::Vector(id)));
    h.state_mut().feature_selection = vec![FeatureRef { layer: id, uuid }];
    h.run_steps(2);
    // The selection opens no window.
    assert!(h.state().selection_form.is_none());
    assert!(h.query_by_label(vale_app::ui::select::DELETE).is_none());
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    let places = h.state().doc.project.layer(id).unwrap();
    assert_eq!(places.features.len(), count - 1);
    assert!(places.features.iter().all(|f| f.uuid() != uuid));
    assert!(h.state().feature_selection.is_empty());
    // Backspace deletes, and Escape clears the selection.
    let uuids: Vec<_> = places.features.iter().map(|f| f.uuid()).take(2).collect();
    h.state_mut().feature_selection = vec![FeatureRef {
        layer: id,
        uuid: uuids[0],
    }];
    h.run_steps(2);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert_eq!(
        h.state().doc.project.layer(id).unwrap().features.len(),
        count - 2
    );
    h.state_mut().feature_selection = vec![FeatureRef {
        layer: id,
        uuid: uuids[1],
    }];
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().feature_selection.is_empty());
    assert_eq!(
        h.state().doc.project.layer(id).unwrap().features.len(),
        count - 2
    );
}

#[test]
fn on_the_desktop_command_i_shows_and_hides_the_inspector() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::select::{ATTRIBUTES, NO_SELECTION, SHOW_ATTRIBUTES};
    let mut h = globe_harness();
    assert!(h.query_by_label(NO_SELECTION).is_none());
    h.get_by_label("View").click();
    h.run_steps(2);
    // The label of the command also holds its shortcut.
    h.get_by_label_contains(SHOW_ATTRIBUTES).click();
    h.run_steps(2);
    assert!(h.state().show_attributes);
    assert!(h.query_by_label(ATTRIBUTES).is_some());
    assert!(h.query_by_label(NO_SELECTION).is_some());
    let layers = h.state().doc.project.layers();
    let places = layers.iter().find(|l| l.name == "Places").unwrap();
    let (id, uuid) = (places.id, places.features[0].uuid());
    let fields = places.fields.len();
    h.state_mut()
        .select(Some(vale_app::ui::pad::LayerRef::Vector(id)));
    h.state_mut().feature_selection = vec![FeatureRef { layer: id, uuid }];
    h.run_steps(2);
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.fields.len(), fields);
    assert!(h.query_by_label(NO_SELECTION).is_none());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run_steps(2);
    assert!(!h.state().show_attributes);
    assert!(h.state().selection_form.is_none());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run_steps(2);
    assert!(h.state().show_attributes);
}

#[test]
fn on_the_desktop_a_field_lists_the_values_of_the_layer() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::pad::widgets::choices_name;
    use vale_store::{Field, FieldType, Value};
    let mut h = globe_harness();
    h.state_mut().show_attributes = true;
    let layers = h.state().doc.project.layers();
    let places = layers.iter().find(|l| l.name == "Places").unwrap();
    let id = places.id;
    let uuids: Vec<_> = places.features.iter().take(3).map(|f| f.uuid()).collect();
    let project = &mut h.state_mut().doc.project;
    assert!(project.add_field(id, Field::new("size", FieldType::Text)));
    for (uuid, size) in uuids[1..].iter().zip(["small", "large"]) {
        let value = Value::Text(size.into());
        assert!(project.set_attributes(id, *uuid, [("size".to_owned(), value)]));
    }
    let uuid = uuids[0];
    h.state_mut()
        .select(Some(vale_app::ui::pad::LayerRef::Vector(id)));
    h.state_mut().feature_selection = vec![FeatureRef { layer: id, uuid }];
    h.run_steps(2);
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.choices.last().unwrap(), &["large", "small"]);
    h.get_by_label(&choices_name("size")).click();
    h.run_steps(2);
    h.get_by_label("small").click();
    h.run_steps(2);
    let size = |h: &Harness<'static, AppState>| {
        let layer = h.state().doc.project.layer(id).unwrap();
        let feature = layer.features.iter().find(|f| f.uuid() == uuid).unwrap();
        feature.attributes["size"].clone()
    };
    assert_eq!(size(&h), Value::Text("small".into()));
}

#[test]
fn on_the_desktop_an_edit_of_a_field_sets_it_in_each_selected_feature() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::select::title;
    use vale_store::Value;
    let mut h = globe_harness();
    h.state_mut().show_attributes = true;
    let layers = h.state().doc.project.layers();
    let places = layers.iter().find(|l| l.name == "Places").unwrap();
    let id = places.id;
    let uuids: Vec<_> = places.features.iter().take(3).map(|f| f.uuid()).collect();
    h.state_mut()
        .select(Some(vale_app::ui::pad::LayerRef::Vector(id)));
    h.state_mut().feature_selection = (uuids.iter())
        .map(|&uuid| FeatureRef { layer: id, uuid })
        .collect();
    h.run_steps(2);
    assert!(h.query_by_label(&title(3)).is_some());
    let form = h.state().selection_form.as_ref().expect("no form");
    let i = form.fields.iter().position(|f| f.name == "name").unwrap();
    assert!(form.fields[i].mixed);
    let form = h.state_mut().selection_form.as_mut().unwrap();
    form.fields[i].text = "Camelot".into();
    form.fields[i].mixed = false;
    h.state_mut().commit_selection_form();
    h.run_steps(2);
    let layer = h.state().doc.project.layer(id).unwrap();
    let named = (layer.features.iter())
        .filter(|f| uuids.contains(&f.uuid()))
        .filter(|f| f.attributes["name"] == Value::Text("Camelot".into()))
        .count();
    assert_eq!(named, 3);
}

/// A mouse stroke through places, with keys held during the stroke.
fn mouse_way(h: &mut Harness<'static, AppState>, way: &[[f64; 2]], keys: egui::Modifiers) {
    use vale_app::globe::math::lonlat_to_dir;
    let at = |h: &Harness<'static, AppState>, p: [f64; 2]| {
        h.state().globe.project(lonlat_to_dir(p[0], p[1])).unwrap()
    };
    let mut path = Vec::new();
    for w in way.windows(2) {
        let (a, b) = (at(h, w[0]), at(h, w[1]));
        for i in 0..8 {
            path.push(a.lerp(b, i as f32 / 8.0));
        }
    }
    path.push(at(h, way[way.len() - 1]));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(path[0]));
    h.event(button(path[0], true));
    h.step();
    h.event(egui::Event::ModifiersChanged(keys));
    for &pos in &path[1..] {
        h.event(egui::Event::PointerMoved(pos));
        h.step();
    }
    h.event(button(path[path.len() - 1], false));
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(3);
}

#[test]
fn the_toolbar_and_the_keys_choose_the_mode_of_the_polygon_tool() {
    use vale_app::globe::combine::PolygonMode;
    use vale_app::globe::math::lonlat_to_dir;
    use vale_app::globe::vector;
    use vale_app::globe::view::GlobeView;
    use vale_app::ui::panels::POLYGON_TOOL;
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-10.0, -10.0],
        [10.0, -10.0],
        [10.0, 10.0],
        [-10.0, 10.0],
        [-10.0, -10.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    let uuid = feature.uuid();
    assert!(doc.project.add_feature(id, feature));
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(id)));
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.snap.on = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h.get_by_label(POLYGON_TOOL).click();
    h.run_steps(3);
    assert!(h.state().globe.filling());
    let mode = |h: &Harness<'static, AppState>| h.state().globe.line.polygon_mode;
    for (label, want) in [
        ("Subtract", PolygonMode::Subtract),
        ("Add", PolygonMode::Add),
        ("New", PolygonMode::New),
    ] {
        h.get_by_label(label).click();
        h.run_steps(2);
        assert_eq!(mode(&h), want);
    }
    let inside = |h: &Harness<'static, AppState>, lon: f64, lat: f64| {
        let layer = h.state().doc.project.layer(id).unwrap();
        let f = layer.features.iter().find(|f| f.uuid() == uuid).unwrap();
        let Geometry::Polygons(polygons) = &f.geometry else {
            panic!("not a polygon");
        };
        polygons.iter().any(|p| {
            let rings: Vec<_> = (p.iter().enumerate())
                .map(|(i, r)| vector::ring(r, i > 0))
                .collect();
            vector::contains(&rings, lonlat_to_dir(lon, lat))
        })
    };
    let count =
        |h: &Harness<'static, AppState>| h.state().doc.project.layer(id).unwrap().features.len();

    // Shift during a stroke from the polygon joins the stroke to it.
    let way = [[5.0, -5.0], [16.0, -5.0], [16.0, 5.0], [5.0, 5.0]];
    mouse_way(&mut h, &way, egui::Modifiers::SHIFT);
    assert!(inside(&h, 13.0, 0.0));
    assert_eq!(count(&h), 1);
    // Option cuts the stroke out of it.
    let way = [[-3.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-3.0, 3.0]];
    mouse_way(&mut h, &way, egui::Modifiers::ALT);
    assert!(!inside(&h, 0.0, 0.0));
    assert!(inside(&h, 7.0, 0.0));
    assert_eq!(count(&h), 1);
    assert_eq!(mode(&h), PolygonMode::New);
    // With no key, the stroke draws a new polygon.
    let way = [[-30.0, -3.0], [-24.0, -3.0], [-24.0, 3.0], [-30.0, 3.0]];
    mouse_way(&mut h, &way, egui::Modifiers::NONE);
    assert_eq!(count(&h), 2);

    // The new polygon is the selection, and the tool bar has Deselect
    // while features are selected.
    assert_eq!(h.state().feature_selection.len(), 1);
    h.get_by_label(vale_app::ui::pad::DESELECT).click();
    h.run_steps(2);
    assert!(h.state().feature_selection.is_empty());
}

#[test]
fn the_tool_bar_has_split_for_line_and_polygon_layers() {
    use vale_app::globe::Tool;
    use vale_app::globe::view::GlobeView;
    use vale_app::ui::pad::SPLIT;
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-10.0, -10.0],
        [10.0, -10.0],
        [10.0, 10.0],
        [-10.0, 10.0],
        [-10.0, -10.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    assert!(doc.project.add_feature(id, feature));
    let points = doc.add_layer(GeometryKind::Point);
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(points)));
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.snap.on = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    // A point layer has no Split.
    assert!(h.query_by_label(SPLIT).is_none());
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.run_steps(3);
    h.get_by_label(SPLIT).click();
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Split);
    assert!(h.state().globe.splitting());
    mouse_way(&mut h, &[[2.0, -15.0], [2.0, 15.0]], egui::Modifiers::NONE);
    let layer = h.state().doc.project.layer(id).unwrap();
    assert_eq!(layer.features.len(), 2);
}

/// A click with Shift at a screen position.
fn shift_click_at(h: &mut Harness<'static, AppState>, pos: egui::Pos2) {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    click_at(h, pos);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(1);
}

#[test]
fn shift_adds_a_click_on_a_selected_feature_makes_the_key_and_subtract_uses_it() {
    use vale_app::globe::Tool;
    use vale_app::globe::math::lonlat_to_dir;
    use vale_app::globe::select::FeatureRef;
    use vale_app::globe::view::GlobeView;
    use vale_app::ui::select::{SUBTRACT, Selectable};
    use vale_store::{Feature, Geometry, GeometryKind, LonLat};
    let square = |x0: f64, y0: f64, x1: f64, y1: f64| {
        Geometry::Polygons(vec![vec![vec![
            [x0, y0],
            [x1, y0],
            [x1, y1],
            [x0, y1],
            [x0, y0],
        ]]])
    };
    let inside = |g: &Geometry, p: LonLat| {
        let Geometry::Polygons(polys) = g else {
            return false;
        };
        let dir = lonlat_to_dir(p[0], p[1]);
        polys.iter().any(|poly| {
            let rings: Vec<Vec<_>> = (poly.iter().enumerate())
                .map(|(i, r)| vale_app::globe::vector::ring(r, i > 0))
                .collect();
            vale_app::globe::vector::contains(&rings, dir)
        })
    };
    let mut doc = Document::sample();
    let land = doc.add_layer(GeometryKind::Polygon);
    let add = |doc: &mut Document, layer, g: Geometry| {
        let f = Feature::new(g, Default::default());
        let r = FeatureRef {
            layer,
            uuid: f.uuid(),
        };
        assert!(doc.project.add_feature(layer, f));
        r
    };
    let country = add(&mut doc, land, square(-10.0, -10.0, 10.0, 10.0));
    let bay = add(&mut doc, land, square(8.0, -2.0, 14.0, 2.0));
    let islet = add(&mut doc, land, square(1.0, 1.0, 2.0, 2.0));
    // A marsh under the lake that is not selected.
    let marsh = add(&mut doc, land, square(-4.0, -1.0, -2.0, 1.0));
    let water = doc.add_layer(GeometryKind::Polygon);
    let lake = add(&mut doc, water, square(-3.0, -3.0, 3.0, 3.0));
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(land)));
    state.selectable = Selectable::Layers([land, water].into());
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.tool = Tool::Select;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    let at = |h: &Harness<'static, AppState>, p: LonLat| {
        h.state().globe.project(lonlat_to_dir(p[0], p[1])).unwrap()
    };
    let geometry = |h: &Harness<'static, AppState>, f: FeatureRef| {
        let layer = h.state().doc.project.layer(f.layer).unwrap();
        let x = layer.features.iter().find(|x| x.uuid() == f.uuid);
        x.map(|x| x.geometry.clone())
    };
    let pos = at(&h, [-6.0, 6.0]);
    click_at(&mut h, pos);
    assert_eq!(h.state().feature_selection, [country]);
    // Shift adds and takes out, and Shift on empty ground does nothing.
    let pos = at(&h, [0.0, -2.0]);
    shift_click_at(&mut h, pos);
    let pos = at(&h, [12.0, 0.0]);
    shift_click_at(&mut h, pos);
    assert_eq!(h.state().feature_selection, [country, lake, bay]);
    shift_click_at(&mut h, pos);
    let pos = at(&h, [40.0, 40.0]);
    shift_click_at(&mut h, pos);
    assert_eq!(h.state().feature_selection, [country, lake]);
    assert_eq!(h.state().key_feature(), None);
    assert!(!h.state().can_subtract());
    // A click on a selected feature makes it the key, and the selection
    // stays.
    let pos = at(&h, [0.0, -2.0]);
    click_at(&mut h, pos);
    assert_eq!(h.state().feature_selection, [country, lake]);
    assert_eq!(h.state().key_feature(), Some(lake));
    // The islet under the lake is selected too, and the marsh is not.
    h.state_mut()
        .set_feature_selection(vec![country, lake, islet]);
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label(SUBTRACT).click();
    h.run_steps(3);
    let cut = geometry(&h, country).unwrap();
    assert!(!inside(&cut, [0.0, 0.0]));
    assert!(inside(&cut, [-6.0, 0.0]));
    assert!(geometry(&h, islet).is_none());
    assert_eq!(geometry(&h, lake), Some(square(-3.0, -3.0, 3.0, 3.0)));
    assert_eq!(geometry(&h, marsh), Some(square(-4.0, -1.0, -2.0, 1.0)));
    assert_eq!(h.state().feature_selection, [country, lake]);
    // The bay of the same layer cuts the country. A click on empty ground
    // clears the selection first.
    let pos = at(&h, [40.0, 40.0]);
    click_at(&mut h, pos);
    assert!(h.state().feature_selection.is_empty());
    let pos = at(&h, [-6.0, 6.0]);
    click_at(&mut h, pos);
    let pos = at(&h, [12.0, 0.0]);
    shift_click_at(&mut h, pos);
    click_at(&mut h, pos);
    assert_eq!(h.state().key_feature(), Some(bay));
    h.state_mut().subtract_selection();
    let cut = geometry(&h, country).unwrap();
    assert!(!inside(&cut, [9.0, 0.0]));
    assert!(inside(&cut, [9.0, 5.0]));
    assert_eq!(geometry(&h, bay), Some(square(8.0, -2.0, 14.0, 2.0)));
    // A click on a feature that is not selected replaces the selection.
    let pos = at(&h, [0.0, -2.0]);
    click_at(&mut h, pos);
    assert_eq!(h.state().feature_selection, [lake]);
    assert_eq!(h.state().key_feature(), None);
}

#[test]
fn the_tool_bar_has_vertex_and_the_keys_edit_vertices() {
    use vale_app::globe::Tool;
    use vale_app::globe::select::FeatureRef;
    use vale_app::globe::view::GlobeView;
    use vale_app::ui::pad::{DELETE_VERTEX, MOVE_SHARED, SMOOTH_VERTICES, VERTEX};
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-10.0, -10.0],
        [10.0, -10.0],
        [10.0, 10.0],
        [-10.0, 10.0],
        [-10.0, -10.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    let uuid = feature.uuid();
    assert!(doc.project.add_feature(id, feature));
    let points = doc.add_layer(GeometryKind::Point);
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(points)));
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.snap.on = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    // A point layer has no Vertex, and A does not choose it.
    assert!(h.query_by_label(VERTEX).is_none());
    h.key_press(egui::Key::A);
    h.run_steps(2);
    assert_ne!(h.state().globe.tool, Tool::Vertex);
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.run_steps(3);
    assert!(h.query_by_label(VERTEX).is_some());
    h.key_press(egui::Key::A);
    h.run_steps(2);
    assert_eq!(h.state().globe.tool, Tool::Vertex);
    assert!(h.query_by_label(MOVE_SHARED).is_some());
    assert!(h.query_by_label(DELETE_VERTEX).is_some());
    assert!(h.query_by_label(SMOOTH_VERTICES).is_some());
    h.state_mut().feature_selection = vec![FeatureRef { layer: id, uuid }];
    h.run_steps(2);
    // A mouse drag moves a corner.
    mouse_way(&mut h, &[[10.0, 10.0], [13.0, 12.0]], egui::Modifiers::NONE);
    let ring = |h: &Harness<'static, AppState>| {
        let layer = h.state().doc.project.layer(id).unwrap();
        let Geometry::Polygons(p) = &layer.features[0].geometry else {
            panic!("not a polygon");
        };
        let mut ring = p[0][0].clone();
        ring.pop();
        ring
    };
    assert!(!ring(&h).contains(&[10.0, 10.0]));
    assert_eq!(ring(&h).len(), 4);
    assert_eq!(h.state().vertex_selection.len(), 1);
    // Delete deletes the selected vertex, and Backspace does too.
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(ring(&h).len(), 3);
    h.state_mut().vertex_selection = vec![[10.0, -10.0]];
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    // A ring keeps three vertices.
    assert_eq!(ring(&h).len(), 3);
}

#[test]
fn the_edit_menu_merges_the_selected_features_into_the_feature_that_you_choose() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::select::MERGE;
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Point);
    let mut picks = Vec::new();
    for p in [[1.0, 2.0], [3.0, 4.0]] {
        let feature = Feature::new(Geometry::Points(vec![p]), Default::default());
        picks.push(FeatureRef {
            layer: id,
            uuid: feature.uuid(),
        });
        assert!(doc.project.add_feature(id, feature));
    }
    // Two values of a field, so Merge asks which feature keeps its values.
    let field = vale_store::Field::new("rank", vale_store::FieldType::Real);
    assert!(doc.project.add_field(id, field));
    for (f, rank) in picks.iter().zip([1.0, 2.0]) {
        let one = std::collections::HashSet::from([f.uuid]);
        let value = vale_store::Value::Number(rank);
        assert_eq!(doc.project.set_attribute_of(id, &one, "rank", &value), 1);
    }
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(id)));
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    let merge_off = |h: &mut Harness<'static, AppState>| {
        h.get_by_label("Edit").click();
        h.run_steps(2);
        let off = h.get_by_label(MERGE).accesskit_node().is_disabled();
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        off
    };
    h.state_mut().set_feature_selection(vec![picks[0]]);
    assert!(merge_off(&mut h));
    h.state_mut().set_feature_selection(picks.clone());
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label(MERGE).click();
    h.run_steps(3);
    assert!(h.state().merging);
    h.get_by_label("Feature 2").click();
    h.run_steps(3);
    assert!(!h.state().merging);
    let layer = h.state().doc.project.layer(id).unwrap();
    assert_eq!(layer.features.len(), 1);
    assert_eq!(layer.features[0].uuid(), picks[1].uuid);
    let want = Geometry::Points(vec![[1.0, 2.0], [3.0, 4.0]]);
    assert_eq!(layer.features[0].geometry, want);
}

#[test]
fn command_i_shows_the_inspector_in_the_atlas_and_the_dock_opens_the_table() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::LayerRef;
    use vale_app::ui::select::ATTRIBUTES;
    use vale_app::ui::table::OPEN_TABLE;
    let mut h = harness();
    h.run_steps(3);
    let s = h.state_mut();
    let layer = (s.doc.project.layers().iter())
        .find(|l| l.geometry().is_some() && !l.features.is_empty() && !l.fields.is_empty())
        .unwrap();
    let found = FeatureRef {
        layer: layer.id,
        uuid: layer.features[0].uuid(),
    };
    let field = layer.fields[0].name.clone();
    s.select(Some(LayerRef::Vector(found.layer)));
    s.atlas.tool = AtlasTool::Select;
    let frame = vale_app::ui::atlas::open_page(s).frames[0].id;
    s.atlas.selection = AtlasSelection::Frame(frame);
    s.set_feature_selection(vec![found]);
    h.run_steps(3);
    // A selection does not show the inspector.
    assert!(h.query_by_label(ATTRIBUTES).is_none());
    assert!(!h.state().show_attributes);
    // ⌘I shows the inspector of the World workspace, and hides it again.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run_steps(3);
    assert!(h.state().show_attributes);
    assert!(h.query_by_label(ATTRIBUTES).is_some());
    assert_eq!(h.state().selection_form.as_ref().unwrap().features, [found]);
    assert!(h.query_all_by_label(&field).count() >= 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run_steps(3);
    assert!(h.query_by_label(ATTRIBUTES).is_none());
    // The Layers tab of the frame opens the table of the layer.
    h.state_mut().atlas.tab = vale_app::ui::atlas::FrameTab::Layers;
    h.state_mut().atlas.layer = Some((frame, found.layer));
    h.run_steps(2);
    h.get_by_label(OPEN_TABLE).click();
    h.run_steps(3);
    let table = h.state().table.as_ref().unwrap();
    assert_eq!(table.layer, found.layer);
    assert!(h.state().table_selection().contains(&found.uuid));
}

#[test]
fn the_desktop_tool_bars_have_the_selectable_menu_with_the_select_tool() {
    use vale_app::ui::pad::selectable::{
        ACTIVE_LAYER, DESELECT_ALL, SELECT_ALL, SELECTABLE, layer_row_name,
    };
    use vale_app::ui::select::Selectable;
    let mut atlas = harness();
    atlas.run_steps(3);
    let mut globe = globe_harness();
    for (what, h) in [("atlas", &mut atlas), ("globe", &mut globe)] {
        assert!(h.query_by_label(SELECTABLE).is_none(), "{what}");
        h.key_press(egui::Key::V);
        h.run_steps(2);
        // The Select tool of the Atlas has Selectable in an entered frame.
        if what == "atlas" {
            assert!(h.query_by_label(SELECTABLE).is_none(), "{what}");
            let frame = vale_app::ui::atlas::open_page(h.state()).frames[0].id;
            vale_app::ui::atlas::enter_frame(h.state_mut(), frame);
            h.run_steps(2);
        }
        h.get_by_label(SELECTABLE).click();
        h.run_steps(2);
        for name in [ACTIVE_LAYER, SELECT_ALL, DESELECT_ALL] {
            assert!(h.query_by_label(name).is_some(), "{what}: {name}");
        }
        h.get_by_label(DESELECT_ALL).click();
        h.run_steps(2);
        assert!(h.state().selectable_layers().is_empty(), "{what}");
        let places = (h.state().doc.project.layers().iter())
            .find(|l| l.name == "Places")
            .map(|l| l.id)
            .unwrap();
        h.get_by_label(&layer_row_name("Places")).click();
        h.run_steps(2);
        assert!(h.state().selectable_checked(places), "{what}");
        h.get_by_label(ACTIVE_LAYER).click();
        h.run_steps(2);
        assert_eq!(h.state().selectable, Selectable::Active, "{what}");
    }
}

#[test]
fn the_maps_button_of_the_desktop_shows_the_panel_of_a_frame() {
    use vale_app::ui::atlas::{self, AtlasSelection, FrameTab};
    use vale_app::ui::pad::atlas::{MAPS, NO_FRAMES};
    let mut h = harness();
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    // With no frame on the page, the menu says how to add one.
    if atlas::frame_names(h.state()).is_empty() {
        h.get_by_label(MAPS).click();
        h.run_steps(2);
        assert!(h.query_by_label(NO_FRAMES).is_some());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
    atlas::add_frame(h.state_mut());
    atlas::add_frame(h.state_mut());
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    // With no frame selected, the menu lists the frames, and the panel
    // opens on the tab that it had.
    h.state_mut().atlas.tab = FrameTab::Labels;
    h.get_by_label(MAPS).click();
    h.run_steps(2);
    let names = atlas::frame_names(h.state());
    h.get_by_label(&names[1].1).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(names[1].0));
    assert_eq!(h.state().atlas.tab, FrameTab::Labels);
    // With a frame selected, a click closes the panel.
    h.get_by_label(MAPS).click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

/// The globe with the Measure tool and two point layers: `a` with a point at
/// 30 degrees east, and `b` with a point at 0 degrees. `a` is the active
/// layer.
fn snap_harness() -> (Harness<'static, AppState>, LayerId, LayerId) {
    let mut doc = Document::empty();
    let a = doc.add_layer(GeometryKind::Point);
    let b = doc.add_layer(GeometryKind::Point);
    for (id, at) in [(a, [30.0, 0.0]), (b, [0.0, 0.0])] {
        let feature = Feature::new(Geometry::Points(vec![at]), Default::default());
        assert!(doc.project.add_feature(id, feature));
    }
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(a)));
    state.globe.tool = vale_app::globe::Tool::Measure;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    (h, a, b)
}

/// The vertex that the Measure tool snaps to near a position.
fn measure_vertex(h: &Harness<'static, AppState>, lon: f64, lat: f64) -> Option<[f64; 2]> {
    let point = h.state().globe.measure_point(lonlat_to_dir(lon, lat));
    point.exact.then_some(point.pos)
}

const VERTICES: SnapTypes = SnapTypes {
    vertices: true,
    edges: false,
    stops: false,
};

#[test]
fn the_targets_of_the_active_layer_decide_the_snap() {
    let (mut h, a, b) = snap_harness();
    let set = |ids: &[LayerId]| ids.iter().copied().collect::<BTreeSet<_>>();
    let targets = h.state().globe.snap.targets.clone();
    assert_eq!((targets.vertices, targets.edges), (set(&[a]), set(&[a])));
    // `a` does not snap to `b` until `b` is a target of `a`.
    h.state_mut().set_snap_target(a, b, VERTICES);
    h.run_steps(2);
    let targets = h.state().globe.snap.targets.clone();
    assert_eq!((targets.vertices, targets.edges), (set(&[a, b]), set(&[a])));
    // The targets of `b` stay its own.
    h.state_mut().select(Some(LayerRef::Vector(b)));
    h.run_steps(2);
    let targets = h.state().globe.snap.targets.clone();
    assert_eq!((targets.vertices, targets.edges), (set(&[b]), set(&[b])));
    // With no active layer, nothing is a target.
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(h.state().globe.snap.targets, TargetSet::default());
}

#[test]
fn a_hidden_layer_is_never_a_snap_target() {
    let (mut h, a, b) = snap_harness();
    h.state_mut().set_snap_target(a, b, VERTICES);
    h.run_steps(2);
    assert_eq!(measure_vertex(&h, 0.01, 0.0), Some([0.0, 0.0]));
    h.state_mut().set_layer_visible(b, false);
    h.run_steps(2);
    assert_eq!(measure_vertex(&h, 0.01, 0.0), None);
    assert!(!h.state().globe.snap.targets.vertices.contains(&b));
    // The active layer is not its own target while it is hidden.
    assert_eq!(measure_vertex(&h, 30.01, 0.0), Some([30.0, 0.0]));
    h.state_mut().set_layer_visible(a, false);
    h.run_steps(2);
    assert_eq!(measure_vertex(&h, 30.01, 0.0), None);
}

#[test]
fn measure_on_the_globe_snaps_to_the_targets_of_the_active_layer() {
    let (mut h, a, b) = snap_harness();
    assert_eq!(measure_vertex(&h, 30.01, 0.0), Some([30.0, 0.0]));
    assert_eq!(measure_vertex(&h, 0.01, 0.0), None);
    h.state_mut().set_snap_target(a, b, VERTICES);
    h.run_steps(2);
    assert_eq!(measure_vertex(&h, 0.01, 0.0), Some([0.0, 0.0]));
    // With the vertices of `a` off, `a` is no target.
    let off = SnapTypes {
        vertices: false,
        ..VERTICES
    };
    h.state_mut().set_snap_target(a, a, off);
    h.run_steps(2);
    assert_eq!(measure_vertex(&h, 30.01, 0.0), None);
}

#[test]
fn a_new_layer_snaps_only_to_itself() {
    let (mut h, a, _) = snap_harness();
    let lines = h.state_mut().doc.add_layer(GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.run_steps(2);
    let only = BTreeSet::from([lines]);
    let targets = h.state().globe.snap.targets.clone();
    assert_eq!((targets.vertices, targets.edges), (only.clone(), only));
    assert!(targets.stops.is_empty());
    assert_eq!(measure_vertex(&h, 30.01, 0.0), None);
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    h.state_mut().select(Some(LayerRef::Raster(rain)));
    h.run_steps(2);
    let targets = h.state().globe.snap.targets.clone();
    assert!(targets.vertices.is_empty() && targets.edges.is_empty());
    assert_eq!(targets.stops, BTreeSet::from([rain]));
    // The first layer keeps its own targets.
    assert_eq!(h.state().doc.project.snap_targets(a).len(), 1);
}

#[test]
fn the_tool_bar_has_the_polygon_brush_and_the_keys_choose_its_mode() {
    use vale_app::globe::Tool;
    use vale_app::globe::math::lonlat_to_dir;
    use vale_app::globe::vector;
    use vale_app::globe::view::GlobeView;
    use vale_app::ui::panels::{BRUSH_SIZE, POLYGON_BRUSH_TOOL};
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-10.0, -10.0],
        [10.0, -10.0],
        [10.0, 10.0],
        [-10.0, 10.0],
        [-10.0, -10.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    let uuid = feature.uuid();
    assert!(doc.project.add_feature(id, feature));
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.select(Some(LayerRef::Vector(id)));
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, SIZE.1 as f32))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h.get_by_label(POLYGON_BRUSH_TOOL).click();
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::PolygonBrush);
    assert!(h.state().globe.sweeping());
    assert!(h.query_all_by_label(BRUSH_SIZE).next().is_some());
    h.get_by_label("Subtract");
    // The brush does not snap.
    assert!(h.query_by_label(vale_app::ui::panels::SNAP).is_none());
    let inside = |h: &Harness<'static, AppState>, lon: f64, lat: f64| {
        let layer = h.state().doc.project.layer(id).unwrap();
        let f = layer.features.iter().find(|f| f.uuid() == uuid).unwrap();
        let Geometry::Polygons(polygons) = &f.geometry else {
            panic!("not a polygon");
        };
        polygons.iter().any(|p| {
            let rings: Vec<_> = (p.iter().enumerate())
                .map(|(i, r)| vector::ring(r, i > 0))
                .collect();
            vector::contains(&rings, lonlat_to_dir(lon, lat))
        })
    };
    let count =
        |h: &Harness<'static, AppState>| h.state().doc.project.layer(id).unwrap().features.len();

    // Shift during a stroke from the polygon joins the band to it.
    mouse_way(&mut h, &[[5.0, 0.0], [16.0, 0.0]], egui::Modifiers::SHIFT);
    assert!(inside(&h, 14.0, 0.0));
    assert_eq!(count(&h), 1);
    // Option cuts the band out of it.
    mouse_way(&mut h, &[[0.0, -14.0], [0.0, 14.0]], egui::Modifiers::ALT);
    assert!(!inside(&h, 0.0, 0.0));
    assert!(inside(&h, -6.0, 0.0));
    assert_eq!(count(&h), 1);
    // With no key, the band is a new polygon.
    mouse_way(&mut h, &[[-30.0, 0.0], [-24.0, 0.0]], egui::Modifiers::NONE);
    assert_eq!(count(&h), 2);
}

#[test]
fn a_subtract_stroke_of_the_polygon_brush_erases_the_polygons_while_the_pen_is_down() {
    use vale_app::globe::Tool;
    use vale_app::globe::combine::PolygonMode;
    use vale_app::globe::math::lonlat_to_dir;
    use vale_app::globe::view::GlobeView;
    let mut doc = Document::sample();
    let id = doc.add_layer(GeometryKind::Polygon);
    let square = |lon: f64| {
        let ring = vec![
            [lon - 10.0, -10.0],
            [lon + 10.0, -10.0],
            [lon + 10.0, 10.0],
            [lon - 10.0, 10.0],
            [lon - 10.0, -10.0],
        ];
        Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default())
    };
    let (cut, far) = (square(0.0), square(60.0));
    let uuid = cut.uuid();
    assert!(doc.project.add_feature(id, cut));
    assert!(doc.project.add_feature(id, far));
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.eraser.sync = true;
    state.select(Some(LayerRef::Vector(id)));
    let globe = &mut state.globe;
    globe.rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(600.0));
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::PolygonBrush;
    globe.draw_layer = Some(id);
    globe.fillable = true;
    globe.line.polygon_mode = PolygonMode::Subtract;
    let before = state.doc.project.layer(id).unwrap().features.clone();
    globe.line_down();
    for i in 0..=280 {
        let lat = -14.0 + 0.1 * f64::from(i);
        let pos = egui::pos2(300.0, 300.0 - lat as f32);
        state
            .globe
            .line_sample(pos, Some(lonlat_to_dir(0.0, lat)), 1.0);
        if i % 70 == 0 {
            state.poll_erase();
        }
    }
    state.poll_erase();
    assert!(state.globe.sweep_preview().is_none());
    // The document does not change while the pen is down.
    assert_eq!(state.doc.project.layer(id).unwrap().features, before);
    let erase = state
        .pipeline
        .masked(&state.doc, id, None)
        .expect("an erase");
    assert!(erase.erase);
    assert!(erase.features[1].is_none());
    let part = erase.features[0].clone().expect("a cut");
    assert_eq!(part.polygons.len(), 2);
    assert!(!part.lines.is_empty());
    state.globe.line_up();
    state.poll_line();
    state.poll_erase();
    assert!(state.pipeline.erase().is_none());
    let layer = state.doc.project.layer(id).unwrap();
    let feature = layer.features.iter().find(|f| f.uuid() == uuid).unwrap();
    assert_eq!(feature.geometry, Geometry::Polygons(part.polygons));
}

#[test]
fn the_desktop_style_editor_sets_the_flow_line_type() {
    use vale_app::ui::pad::rules::{FLOW, FLOW_MIN, LINE};
    use vale_style::StrokeKind;
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    let kind = |h: &Harness<'static, AppState>| {
        let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[0];
        rule.stroke().unwrap().kind
    };
    assert_eq!(kind(&h), StrokeKind::Solid);
    assert!(h.query_by_label(FLOW_MIN).is_none());
    h.get_all_by_label(LINE).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(FLOW).click();
    h.run_steps(2);
    assert_eq!(kind(&h), StrokeKind::flow());
    assert!(h.query_all_by_label(FLOW_MIN).next().is_some());
}

#[test]
fn the_desktop_style_editor_sets_the_dash_pattern() {
    use vale_app::ui::pad::rules::{DASH_DOT, DASHED, ENDS, FLAT, LENGTHS, LINE, PATTERN};
    use vale_style::{DashPattern, StrokeKind};
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    let kind = |h: &Harness<'static, AppState>| {
        let rule = &h.state().doc.entry(rivers).unwrap().style.style.rules[0];
        rule.stroke().unwrap().kind
    };
    h.get_all_by_label(LINE).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(DASHED).click();
    h.run_steps(2);
    assert_eq!(kind(&h), StrokeKind::dashed());
    h.get_all_by_label(PATTERN).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(DASH_DOT).click();
    h.run_steps(2);
    assert_eq!(kind(&h), StrokeKind::Dashed(DashPattern::DASH_DOT));
    type_in(&mut h, LENGTHS, "6 2.5 0 2.5 0 2.5");
    h.run_steps(2);
    let lengths = |h: &Harness<'static, AppState>| match kind(h) {
        StrokeKind::Dashed(p) => p.lengths().len(),
        _ => 0,
    };
    assert_eq!(lengths(&h), 6);
    h.get_all_by_label(ENDS).last().unwrap().click();
    h.run_steps(2);
    // The open menu is the last node with the name.
    h.get_all_by_label(FLAT).last().unwrap().click();
    h.run_steps(2);
    let StrokeKind::Dashed(p) = kind(&h) else {
        panic!("{:?}", kind(&h));
    };
    assert_eq!(p.lengths().len(), 6);
    assert!(!p.round);
}

#[test]
fn the_desktop_style_editor_picks_the_height_layer_of_flow() {
    use vale_app::ui::pad::rules::{FLOW, HEIGHT_LAYER, LINE, height_layers};
    let mut h = globe_harness();
    h.state_mut().add_height();
    h.state_mut().add_height();
    h.run_steps(2);
    let rivers = open_rivers(&mut h);
    h.get_all_by_label(LINE).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(FLOW).click();
    h.run_steps(2);
    let heights = height_layers(&h.state().doc);
    assert!(heights.len() >= 2, "{heights:?}");
    h.get_all_by_label(HEIGHT_LAYER).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(&heights[1]).click();
    h.run_steps(2);
    let entry = h.state().doc.entry(rivers).unwrap();
    assert_eq!(entry.style.flow_height.as_ref(), Some(&heights[1]));
}

#[test]
fn the_desktop_style_section_has_the_land_and_the_sea_floor_sizes() {
    use vale_app::ui::pad::raster::{BLEND_DEPTH, FEATURE_SIZE, LAND_SIZE, SEA_SIZE};
    let mut state = state_with(Document::sample());
    state.workspace = Workspace::Globe;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, 1600.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    let height = h.state_mut().add_raster(RasterSpec::height("Height", 64));
    let height = height.unwrap();
    h.state_mut().select(Some(LayerRef::Raster(height)));
    assert!(h.state_mut().set_raster_smoothing(height, true));
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    use egui::accesskit::Role;
    let control = |h: &Harness<'static, AppState>, name: &str| {
        let slider = h.query_by_role_and_label(Role::Slider, name).is_some();
        slider || h.query_by_role_and_label(Role::SpinButton, name).is_some()
    };
    for name in [LAND_SIZE, SEA_SIZE, BLEND_DEPTH] {
        assert!(control(&h, name), "no {name}");
    }
    assert!(!control(&h, FEATURE_SIZE));
    h.get_by_label(&format!("Increase {BLEND_DEPTH}")).click();
    h.run_steps(2);
    let smoothing = h.state().doc.project.raster(height).unwrap().smoothing;
    assert_eq!(smoothing.blend_depth, 210.0);

    // Another raster layer has one feature size.
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
        rock_cell: None,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    h.state_mut().select(Some(LayerRef::Raster(rain)));
    assert!(h.state_mut().set_raster_smoothing(rain, true));
    h.run_steps(3);
    assert!(control(&h, FEATURE_SIZE));
    for name in [LAND_SIZE, SEA_SIZE, BLEND_DEPTH] {
        assert!(!control(&h, name), "{name}");
    }
}

#[test]
fn the_desktop_ramp_menus_open_the_editor_window() {
    use vale_app::ui::RampSource;
    use vale_app::ui::pad::classify::CLASSIFY;
    use vale_app::ui::pad::ramp_editor::{ADD_COLOR, NEW_RAMP_TITLE, RAMP_NAME, SAVE_RAMP};
    use vale_app::ui::pad::raster::{COLOR_RAMPS, DUPLICATE_RAMP, NEW_RAMP, SAVE_AS_RAMP};
    use vale_app::ui::region::CANCEL;

    // The window is tall enough for the color ramps of the panel.
    let mut state = state_with(Document::sample());
    state.workspace = Workspace::Globe;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, 1600.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    let height = h.state_mut().add_raster(RasterSpec::height("Height", 64));
    let height = height.unwrap();
    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(4);
    };
    // The host runs the actions that the menus push.
    let run_actions = |h: &mut Harness<'static, AppState>| {
        for action in std::mem::take(&mut h.state_mut().actions) {
            h.state_mut().run_action(action);
        }
        h.run_steps(2);
    };

    // "New ramp…" opens the window with white and black.
    click(&mut h, COLOR_RAMPS);
    click(&mut h, NEW_RAMP);
    let blank = Action::NewRamp(Some(height), RampSource::Blank);
    assert_eq!(h.state().actions, [blank]);
    run_actions(&mut h);
    assert!(h.query_by_label(NEW_RAMP_TITLE).is_some());
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().colors.len(), 2);
    click(&mut h, ADD_COLOR);
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().colors.len(), 3);
    assert!(h.query_by_label(SAVE_RAMP).is_some());
    // "Cancel" closes the window with no new ramp.
    let count = h.state().ramps.list().len();
    click(&mut h, CANCEL);
    assert!(h.state().ramp_draft.is_none());
    assert!(h.query_by_label(SAVE_RAMP).is_none());
    assert_eq!(h.state().ramps.list().len(), count);

    // "Save as ramp…" takes the band colors of the layer.
    click(&mut h, COLOR_RAMPS);
    click(&mut h, SAVE_AS_RAMP);
    run_actions(&mut h);
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.colors, h.state().globe.map.bands.colors());
    click(&mut h, CANCEL);

    // "Duplicate…" in the menu of a ramp copies the ramp.
    let ramp = h.state().ramps.list()[0].clone();
    click(&mut h, COLOR_RAMPS);
    let menu = format!("{} ({}) ⏵", ramp.name, ramp.colors.len());
    click(&mut h, &menu);
    click(&mut h, DUPLICATE_RAMP);
    let copy = Action::NewRamp(Some(height), RampSource::Copy(0));
    assert_eq!(h.state().actions, [copy]);
    run_actions(&mut h);
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.name, format!("{} copy", ramp.name));
    assert_eq!(draft.colors, ramp.colors);
    click(&mut h, CANCEL);

    // The name field of the menu of a custom ramp renames the ramp. The
    // name of another ramp changes nothing.
    h.state_mut()
        .ramps
        .add("Sand", vec![[1; 3], [2; 3]])
        .unwrap();
    for (from, to, after) in [("Sand", "Viridis", "Sand"), ("Sand", "Dunes", "Dunes")] {
        click(&mut h, COLOR_RAMPS);
        click(&mut h, &format!("{from} (2) ⏵"));
        type_in(&mut h, RAMP_NAME, to);
        let custom = h.state().ramps.custom();
        assert_eq!(custom.last().unwrap().name, after, "{to}");
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }

    // The Classify section of a vector layer has "New ramp…" and
    // "Duplicate…" for its ramp.
    let layers = h.state().doc.project.layers();
    let land = layers.iter().find(|l| l.name == "Land").unwrap().id;
    h.state_mut().select(Some(LayerRef::Vector(land)));
    h.run_steps(2);
    click(&mut h, CLASSIFY);
    click(&mut h, NEW_RAMP);
    click(&mut h, DUPLICATE_RAMP);
    let actions = [
        Action::NewRamp(None, RampSource::Blank),
        Action::NewRamp(None, RampSource::Copy(0)),
    ];
    assert_eq!(h.state().actions, actions);
    run_actions(&mut h);
    assert!(h.query_by_label(SAVE_RAMP).is_some());
}

#[test]
fn the_desktop_ramp_menu_has_the_spacing_controls() {
    use vale_app::ui::pad::raster::{BALANCE, COLOR_RAMPS, INTERVAL, ROUND_TO, SPACING};
    let mut state = state_with(Document::sample());
    state.workspace = Workspace::Globe;
    let mut h = Harness::builder()
        .with_size(egui::vec2(SIZE.0 as f32, 1600.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    let height = h.state_mut().add_raster(RasterSpec::height("Height", 64));
    h.state_mut()
        .select(Some(LayerRef::Raster(height.unwrap())));
    h.state_mut().globe.preview.panel = true;
    h.run_steps(3);
    let click = |h: &mut Harness<'static, AppState>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(4);
    };
    let ramp = h.state().ramps.list()[0].clone();
    let menu = format!("{} ({}) ⏵", ramp.name, ramp.colors.len());
    // A click in a menu closes it, and the menu keeps the choice.
    let open = |h: &mut Harness<'static, AppState>| {
        if h.query_by_label(&menu).is_none() {
            click(h, COLOR_RAMPS);
        }
        click(h, &menu);
    };
    open(&mut h);
    assert!(h.query_by_label(SPACING).is_none());
    click(&mut h, "New");
    open(&mut h);
    assert!(h.query_by_label(SPACING).is_some());
    assert!(h.query_by_label("Even").is_some());
    assert!(h.query_by_label(ROUND_TO).is_none());
    click(&mut h, "Area");
    open(&mut h);
    assert!(h.query_by_label(ROUND_TO).is_some());
    assert!(h.query_by_label("Series").is_some());
    // The choice "Interval" and the label of the field.
    assert_eq!(h.query_all_by_label(INTERVAL).count(), 2);
    assert!(h.query_by_label(BALANCE).is_some());
}

#[test]
fn the_desktop_style_editor_shows_the_height_layer_of_flow_with_one_height_layer() {
    use vale_app::ui::pad::rules::{FLOW, HEIGHT_LAYER, LINE, height_layers};
    let mut h = globe_harness();
    h.state_mut().add_height();
    h.run_steps(2);
    open_rivers(&mut h);
    h.get_all_by_label(LINE).last().unwrap().click();
    h.run_steps(2);
    h.get_by_label(FLOW).click();
    h.run_steps(2);
    let heights = height_layers(&h.state().doc);
    assert_eq!(heights.len(), 1, "{heights:?}");
    h.get_all_by_label(HEIGHT_LAYER).last().unwrap().click();
    h.run_steps(2);
    assert!(h.query_all_by_label(&heights[0]).next().is_some());
}

#[test]
fn the_desktop_forms_have_a_collection_combo_box() {
    use egui::accesskit::Role;
    use vale_app::ui::pad::collection_choice::{NEW_COLLECTION_NAME, NEW_COLLECTION_ROW};
    use vale_app::ui::raster_form::{self, RasterForm};
    let mut h = globe_harness();
    let state = h.state_mut();
    state.add_collection("Coast");
    state.form_face_size = Some(64);
    state.raster_form = Some(RasterForm::open(state));
    // The modal takes clicks after it fades in.
    h.run_steps(10);
    let combo = |h: &Harness<'static, AppState>| {
        let combos = h.query_all(egui_kittest::kittest::by().role(Role::ComboBox));
        let combos: Vec<_> = combos.collect();
        assert_eq!(combos.len(), 1);
        combos[0]
            .accesskit_node()
            .value()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(combo(&h), "Coast");
    h.query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .next()
        .unwrap()
        .click();
    h.run_steps(2);
    h.get_by_label(NEW_COLLECTION_ROW).click();
    h.run_steps(2);
    let field = h.query_all_by_label(NEW_COLLECTION_NAME);
    let field = field
        .into_iter()
        .find(|n| n.accesskit_node().role() == Role::TextInput);
    field.unwrap().click();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Vesperan".to_owned()));
    h.run_steps(2);
    h.get_by_label(raster_form::ADD).click();
    h.run_steps(2);
    let project = &h.state().doc.project;
    let vesperan = project.collections().iter().find(|c| c.name == "Vesperan");
    assert_eq!(vesperan.unwrap().layers.len(), 1);
}

#[test]
fn the_desktop_layers_tab_adds_restacks_and_removes_the_collections_of_a_map() {
    use vale_app::ui::pad::collection::{COLLECTION_MENU, collection_row};
    let mut h = harness();
    h.run_steps(3);
    let s = h.state_mut();
    let land = s
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Land")
        .unwrap()
        .id;
    let coast = s.add_collection_with("Coast", land).unwrap();
    let world = s.doc.project.world_collection();
    let frame = vale_app::ui::atlas::open_page(s).frames[0].clone();
    s.atlas.selection = AtlasSelection::Frame(frame.id);
    s.atlas.tab = vale_app::ui::atlas::FrameTab::Layers;
    h.run_steps(3);
    let stack = |h: &Harness<'static, AppState>| h.state().doc.project.map_stack(frame.map);
    h.get_by_label(COLLECTION_MENU).click();
    h.run_steps(2);
    h.get_by_label(&collection_row("Coast")).click();
    h.run_steps(3);
    assert_eq!(stack(&h), [world, coast]);
    // The groups are from the top, so the first arrow down is of Coast.
    h.get_all_by_label("▼").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(stack(&h), [coast, world]);
    h.get_by_label(COLLECTION_MENU).click();
    h.run_steps(2);
    h.get_by_label(&collection_row("World")).click();
    h.run_steps(3);
    assert_eq!(stack(&h), [coast]);
}

#[test]
fn the_desktop_collection_menu_shows_a_map_on_the_globe() {
    use vale_app::ui::pad::collection::{COLLECTION_MENU, map_row};
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    let mut h = globe_harness();
    h.get_by_label(LAYERS_MENU).click();
    h.run_steps(2);
    let state = h.state_mut();
    let project = &mut state.doc.project;
    let travel = project.add_collection("Travel").unwrap();
    let isles = project.atlas.add_map();
    project.atlas.map_mut(isles).unwrap().name = "Isles".to_owned();
    assert!(project.set_map_stack(isles, vec![travel]));
    h.run_steps(2);
    let before = h.state().doc.project.globe_collections().to_vec();
    h.get_by_label(COLLECTION_MENU).click();
    h.run_steps(2);
    h.get_by_label(&map_row("Isles")).click();
    h.run_steps(2);
    assert_eq!(h.state().globe_map, Some(isles));
    let stack = h.state().doc.project.globe_collections().to_vec();
    assert_eq!(stack.last(), Some(&travel));
    // The card has the name of the map, and its button puts back the checks.
    assert!(h.query_by_label("Isles").is_some());
    h.get_by_label(CLOSE_MAP).click();
    h.run_steps(2);
    assert_eq!(h.state().globe_map, None);
    assert_eq!(h.state().doc.project.globe_collections(), before);
    assert!(h.query_by_label(CLOSE_MAP).is_none());
    // A click on the row of the map on the globe also closes it.
    let click_map = |h: &mut Harness<'static, AppState>| {
        for menu in [LAYERS_MENU, COLLECTION_MENU] {
            if h.query_by_label(menu).is_some() && h.query_by_label(&map_row("Isles")).is_none() {
                h.get_by_label(menu).click();
                h.run_steps(2);
            }
        }
        h.get_by_label(&map_row("Isles")).click();
        h.run_steps(2);
    };
    click_map(&mut h);
    assert_eq!(h.state().globe_map, Some(isles));
    click_map(&mut h);
    assert_eq!(h.state().globe_map, None);
    assert_eq!(h.state().doc.project.globe_collections(), before);
}

#[test]
fn edit_on_globe_in_the_desktop_frame_tab_shows_the_map() {
    use vale_app::ui::pad::atlas::EDIT_ON_GLOBE;
    let mut h = harness();
    let state = h.state_mut();
    vale_app::ui::atlas::add_frame(state);
    let frame = state.doc.project.atlas.pages[0].frames[0].clone();
    state.workspace = vale_app::ui::Workspace::Atlas;
    state.atlas.selection = vale_app::ui::atlas::AtlasSelection::Frame(frame.id);
    h.run_steps(3);
    h.get_by_label(EDIT_ON_GLOBE).click();
    h.run_steps(2);
    assert_eq!(h.state().workspace, vale_app::ui::Workspace::Globe);
    assert_eq!(h.state().globe_map, Some(frame.map));
}

#[test]
fn the_desktop_label_class_masks_layers() {
    use vale_app::ui::pad::labels::{MASK_LAYERS, MASK_WIDTH, NO_MASKED_LAYERS};
    let mut h = harness();
    h.run_steps(3);
    let frame = h.state().doc.project.atlas.pages[0].frames[0].clone();
    let layer = |h: &Harness<AppState>, name: &str| {
        (h.state().doc.project.layers().iter())
            .find(|l| l.name == name)
            .unwrap()
            .id
    };
    let (places, rivers) = (layer(&h, "Places"), layer(&h, "Rivers"));
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame.id);
    h.state_mut().atlas.tab = FrameTab::Labels;
    h.state_mut().atlas.label = Some((frame.id, places, 0));
    h.run_steps(3);
    let class =
        |h: &Harness<AppState>| h.state().doc.label_classes_in(frame.map, places)[0].clone();
    assert!(h.query_all_by_label(MASK_WIDTH).next().is_none());
    h.get_by_label(MASK_LAYERS).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(MASK_LAYERS).click();
    h.run_steps(2);
    assert!(class(&h).mask);
    assert!(h.query_all_by_label(MASK_WIDTH).next().is_some());
    h.get_by_label(NO_MASKED_LAYERS).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(NO_MASKED_LAYERS).click();
    h.run_steps(2);
    // The menu is the last layer, after the checkbox of the layer list.
    (h.query_all_by_role_and_label(egui::accesskit::Role::CheckBox, "Rivers"))
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    assert_eq!(class(&h).masked_layers, vec![rivers]);
}

#[test]
fn the_desktop_style_editor_sets_the_reference_scale() {
    use vale_app::ui::pad::rules::{REFERENCE_SCALE, USE_CURRENT_SCALE};
    let mut h = globe_harness();
    let rivers = open_rivers(&mut h);
    let reference =
        |h: &Harness<'static, AppState>| h.state().doc.entry(rivers).unwrap().style.reference_scale;
    type_in(&mut h, REFERENCE_SCALE, "250000");
    assert_eq!(reference(&h), Some(250_000.0));
    h.get_by_label(USE_CURRENT_SCALE).click();
    h.run_steps(2);
    let state = h.state();
    let current = vale_style::scale_denominator(
        state.doc.project.world.radius_km * 1000.0 / state.globe.radius(),
    );
    assert_eq!(reference(&h), Some(current.round()));
}

#[test]
fn the_edit_menu_of_the_atlas_copies_and_pastes_a_frame_on_another_page() {
    let mut h = harness();
    h.run_steps(3);
    let first = vale_app::ui::atlas::open_page(h.state()).frames[0].clone();
    h.state_mut().atlas.selection = AtlasSelection::Frame(first.id);
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label_contains("Copy").click();
    h.run_steps(2);
    vale_app::ui::atlas::add_page(h.state_mut());
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(2);
    h.get_by_label_contains("Paste").click();
    h.run_steps(2);
    let page = vale_app::ui::atlas::open_page(h.state()).clone();
    assert_eq!(page.frames.len(), 1);
    assert_eq!(page.frames[0].shape, first.shape);
    assert_ne!(page.frames[0].map, first.map);
}
