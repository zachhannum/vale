//! The editors that the rows of the Frame panel open in the Atlas
//! workspace of the desktop layout.

use egui_kittest::kittest::Queryable;
use vale_app::ui::atlas::{self, FrameTab};
use vale_app::ui::pad::atlas::{
    BORDER_COLOR, DELETE_MAP_STYLES, EDIT_ON_GLOBE, GRATICULE_COLOR, MAP_STYLE, NEATLINE_COLOR,
    PROPERTIES, SAVE_AS_MAP_STYLE, WORLD_OUTLINE_COLOR,
};
use vale_app::ui::{AppState, Workspace};
use vale_store::{FrameId, LayerId};

use crate::{Desk, desk_with, state};

/// A window tall enough for each row of the Frame tab.
const TALL: (f32, f32) = (1440.0, 1600.0);

/// The desktop layout of the Atlas workspace with a new frame selected,
/// after `change` changes the state.
fn frame_desk(change: impl FnOnce(&mut AppState, FrameId)) -> Desk {
    let mut state = state();
    state.workspace = Workspace::Atlas;
    let id = atlas::add_frame(&mut state).expect("a frame");
    change(&mut state, id);
    desk_with(state, TALL)
}

fn frame_id(h: &Desk) -> FrameId {
    h.state().atlas.frame().expect("a selected frame")
}

fn layer_id(h: &Desk, name: &str) -> LayerId {
    let layers = h.state().doc.project.layers();
    layers.iter().find(|l| l.name == name).unwrap().id
}

/// True if the panels or a card over the canvas have a control `name`.
fn has(h: &Desk, name: &str) -> bool {
    let panels = h.state().desk.panels.controls();
    h.query_by_label(name).is_some() || panels.iter().any(|c| c.name == name)
}

/// Clicks the first control named `name`.
fn click(h: &mut Desk, name: &str) {
    let node = h.query_all_by_label(name).next();
    node.unwrap_or_else(|| panic!("no control `{name}`"))
        .click();
    h.run_steps(3);
}

fn back(h: &mut Desk, to: &str) {
    click(h, &format!("Back to {to}"));
}

fn show_tab(h: &mut Desk, tab: FrameTab) {
    h.state_mut().atlas.tab = tab;
    h.run_steps(3);
}

#[test]
fn the_map_style_row_opens_the_map_style_editor() {
    let mut h = frame_desk(|state, id| {
        let map = state.doc.project.atlas.frame(id).unwrap().map;
        state.save_as_map_style(map).expect("a map style");
    });
    let id = frame_id(&h);
    click(&mut h, MAP_STYLE);
    assert_eq!(h.state().atlas.open_map_styles(), Some(id));
    let styles = h.state().doc.project.atlas.map_styles.clone();
    assert_eq!(styles.len(), 1);
    let row = vale_app::ui::pad::atlas::map_style_row(&styles[0].name);
    assert!(has(&h, &row), "no row of the map style");
    assert!(has(&h, SAVE_AS_MAP_STYLE));

    click(&mut h, SAVE_AS_MAP_STYLE);
    assert_eq!(h.state().doc.project.atlas.map_styles.len(), 2);

    // The group buttons of the selected map styles delete them.
    let picked: Vec<_> = (h.state().doc.project.atlas.map_styles.iter())
        .map(|s| s.id)
        .collect();
    h.state_mut().atlas.map_style_list = Default::default();
    h.state_mut().atlas.map_style_list.picked = picked;
    h.run_steps(3);
    click(&mut h, DELETE_MAP_STYLES);
    assert!(h.state().doc.project.atlas.map_styles.is_empty());

    back(&mut h, PROPERTIES);
    assert_eq!(h.state().atlas.open_map_styles(), None);
    assert!(has(&h, MAP_STYLE));
}

#[test]
fn the_label_rows_and_the_frame_break_row_open_their_editors() {
    use vale_app::ui::pad::GRATICULE;
    use vale_app::ui::pad::atlas::REFERENCE_GRID;
    use vale_app::ui::pad::edge_labels::{EDGE_LABELS, SETS};
    use vale_app::ui::pad::frame_break::{FRAME_BREAK, GAP};
    use vale_app::ui::pad::grid_labels::GRID_LABELS;
    let mut h = frame_desk(|state, id| {
        atlas::set_graticule(state, id, true);
        atlas::set_border(state, id, true);
        atlas::set_border_grid(state, id, true);
        state.desk.atlas.border = true;
    });
    let id = frame_id(&h);

    click(&mut h, EDGE_LABELS);
    assert_eq!(h.state().atlas.open_edge(), Some(id));
    assert!(has(&h, SETS[0].0));
    back(&mut h, GRATICULE);
    assert_eq!(h.state().atlas.open_edge(), None);

    click(&mut h, GRID_LABELS);
    assert_eq!(h.state().atlas.open_grid(), Some(id));
    back(&mut h, REFERENCE_GRID);
    assert_eq!(h.state().atlas.open_grid(), None);

    click(&mut h, FRAME_BREAK);
    let gap = format!("{GAP} value");
    assert!(h.state().atlas.open_frame_break().is_some());
    assert!(!has(&h, &gap));
    click(&mut h, FRAME_BREAK);
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .frame(id)
            .unwrap()
            .frame_break
            .on
    );
    assert!(has(&h, &gap));
    back(&mut h, PROPERTIES);
    assert!(h.state().atlas.open_frame_break().is_none());
}

#[test]
fn the_frame_break_has_done_and_cancel_for_the_pick_on_the_globe() {
    use vale_app::ui::frame_break_pick::{CANCEL, DONE};
    use vale_app::ui::pad::frame_break::{FRAME_BREAK, SELECT_FEATURES};
    let mut h = frame_desk(|state, id| {
        let layer = (state.doc.project.layers().iter())
            .find(|l| l.name == "Places")
            .map(|l| l.id);
        atlas::edit_frame_break(state, id, |b| {
            b.on = true;
            b.area = vale_store::FrameBreakArea::Features;
            b.layer = layer;
        });
    });
    let places = layer_id(&h, "Places");
    let id = frame_id(&h);
    click(&mut h, FRAME_BREAK);
    click(&mut h, SELECT_FEATURES);
    let pick = h.state().frame_break_pick.clone().expect("a pick");
    assert_eq!((pick.frame, pick.layer), (id, places));
    assert_eq!(h.state().workspace, Workspace::Globe);
    assert!(has(&h, DONE) && has(&h, CANCEL));

    click(&mut h, CANCEL);
    assert!(h.state().frame_break_pick.is_none());
    assert_eq!(h.state().workspace, Workspace::Atlas);
    assert!(h.state().atlas.open_frame_break().is_some());
    assert!(has(&h, SELECT_FEATURES));

    click(&mut h, SELECT_FEATURES);
    click(&mut h, DONE);
    assert!(h.state().frame_break_pick.is_none());
    assert_eq!(h.state().workspace, Workspace::Atlas);
}

#[test]
fn the_arrow_of_a_layer_opens_its_style_in_the_map_with_the_raster_cards() {
    use vale_app::ui::gradient::band_row;
    use vale_app::ui::pad::atlas::COPY_GLOBE_STYLE;
    use vale_app::ui::pad::raster::{BAND_NAME, COLOR_STOPS};
    let mut height = None;
    let mut h = frame_desk(|state, _| height = Some(state.add_height()));
    show_tab(&mut h, FrameTab::Layers);

    click(&mut h, "Open Rivers");
    assert_eq!(h.state().atlas.open_layer(), Some(layer_id(&h, "Rivers")));
    assert!(has(&h, COPY_GLOBE_STYLE));
    back(&mut h, "Layers");
    assert_eq!(h.state().atlas.open_layer(), None);

    let layer = h.state().doc.project.raster_layer(height.unwrap()).unwrap();
    let (layer, name) = (layer.id, layer.name.clone());
    click(&mut h, &format!("Open {name}"));
    assert_eq!(h.state().atlas.open_layer(), Some(layer));
    click(&mut h, COLOR_STOPS);
    click(&mut h, vale_app::ui::pad::stops::ALL_BANDS);
    click(&mut h, &band_row(1));
    assert!(has(&h, BAND_NAME), "no band card");
}

#[test]
fn the_collections_popover_of_the_map_opens() {
    use vale_app::ui::pad::collection::COLLECTION_MENU;
    let mut h = frame_desk(|_, _| {});
    show_tab(&mut h, FrameTab::Layers);
    click(&mut h, COLLECTION_MENU);
    assert!(h.state().pad.collections_menu);
    assert!(h.state().pad.collections_rect.is_some(), "no popover");
}

#[test]
fn a_label_class_opens_its_editor_and_the_classes_have_their_pages_and_buttons() {
    use vale_app::ui::pad::labels::{CLASS_NAME, DELETE_CLASSES, WEIGHTS};
    let mut h = frame_desk(|state, _| state.doc.frame.labels = true);
    let id = frame_id(&h);
    let map = h.state().doc.project.atlas.frame(id).unwrap().map;
    let places = layer_id(&h, "Places");
    show_tab(&mut h, FrameTab::Labels);

    click(&mut h, "Places");
    assert_eq!(h.state().atlas.open_class(), Some((places, 0)));
    assert!(has(&h, CLASS_NAME));
    back(&mut h, "Labels");
    assert_eq!(h.state().atlas.open_class(), None);

    click(&mut h, WEIGHTS);
    assert_eq!(h.state().atlas.open_weights(), Some(id));
    back(&mut h, "Labels");
    assert_eq!(h.state().atlas.open_weights(), None);

    h.state_mut().atlas.label_list.picked = vec![(map, places, 0)];
    h.run_steps(3);
    click(&mut h, DELETE_CLASSES);
    assert!(h.state().doc.label_classes(Some(map), places).is_empty());
}

#[test]
fn the_color_rows_open_the_color_picker() {
    let mut h = frame_desk(|state, id| {
        atlas::set_graticule(state, id, true);
        atlas::set_neatline(state, id, true);
        atlas::set_world_outline(state, id, true);
        atlas::set_border(state, id, true);
        state.desk.atlas.border = true;
    });
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .frame(frame_id(&h))
            .unwrap()
            .world_outline
            .on
    );
    for name in [
        GRATICULE_COLOR,
        NEATLINE_COLOR,
        WORLD_OUTLINE_COLOR,
        BORDER_COLOR,
    ] {
        click(&mut h, name);
        let page = h.state().pad.color_page.open.as_ref();
        let page = page.unwrap_or_else(|| panic!("{name}: no picker"));
        assert_eq!(page.name, name);
        // The picker stays open, with a back row to the Frame tab.
        h.run_steps(3);
        assert!(h.state().pad.color_page.open.is_some(), "{name}");
        back(&mut h, PROPERTIES);
        assert!(h.state().pad.color_page.open.is_none(), "{name}");
    }
}

#[test]
fn edit_on_globe_shows_the_map_card_with_its_close_button() {
    use vale_app::ui::desk::atlas::POSITION;
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    let mut h = frame_desk(|_, _| {});
    let map = (h.state().doc.project.atlas.frame(frame_id(&h)))
        .unwrap()
        .map;
    click(&mut h, POSITION);
    click(&mut h, EDIT_ON_GLOBE);
    assert_eq!(h.state().workspace, Workspace::Globe);
    assert_eq!(h.state_mut().map_on_globe(), Some(map));
    assert!(h.state().pad.map_card.is_some());
    click(&mut h, CLOSE_MAP);
    assert_eq!(h.state_mut().map_on_globe(), None);
    assert!(h.state().pad.map_card.is_none());
}

/// Saves pictures of the editors of the Frame panel.
#[test]
#[ignore = "gpu"]
fn manual_frame_editor_screens() {
    use crate::screenshot;
    let mut state = state();
    state.workspace = Workspace::Atlas;
    let id = atlas::add_frame(&mut state).expect("a frame");
    let map = state.doc.project.atlas.frame(id).unwrap().map;
    state.save_as_map_style(map);
    state.doc.frame.labels = true;
    let mut h = desk_with(state, crate::WINDOW);
    screenshot::save(&mut h, "desk-frame-tab");
    click(&mut h, MAP_STYLE);
    screenshot::save(&mut h, "desk-frame-map-style");
    back(&mut h, PROPERTIES);
    click(&mut h, NEATLINE_COLOR);
    screenshot::save(&mut h, "desk-frame-color");
    back(&mut h, PROPERTIES);
    show_tab(&mut h, FrameTab::Layers);
    screenshot::save(&mut h, "desk-frame-layers");
    click(&mut h, "Open Rivers");
    screenshot::save(&mut h, "desk-frame-layer-style");
    show_tab(&mut h, FrameTab::Labels);
    screenshot::save(&mut h, "desk-frame-labels");
    click(&mut h, "Places");
    screenshot::save(&mut h, "desk-frame-class");
    show_tab(&mut h, FrameTab::Frame);
    let map = h.state().doc.project.atlas.frame(id).unwrap().map;
    h.state_mut().show_map_on_globe(map);
    h.run_steps(5);
    screenshot::save(&mut h, "desk-map-card");
}
