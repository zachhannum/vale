//! The Layers panel of the desktop layout: its buttons in the tab strip,
//! the page of a layer with its back row, and the cards of a raster style.

use eframe::egui::{self, Rect};
use egui_kittest::kittest::Queryable;
use vale_app::globe::Tool;
use vale_app::ui::desk::docks::{self, DockModel, PanelId};
use vale_app::ui::pad::collection::{COLLECTION_MENU, NEW_COLLECTION};
use vale_app::ui::pad::list::DESELECT_ALL;
use vale_app::ui::pad::manage::MANAGE_COLLECTIONS;
use vale_app::ui::pad::rock;
use vale_app::ui::pad::{
    ADD_HEIGHT, ADD_LAYER, DELETE_LAYER, DELETE_LAYERS, LAYER_NAME, LayerRef, NEW_GEOJSON,
    NEW_HEIGHTMAP, NEW_IMAGE, NEW_RASTER, Page, RENAME_LAYER,
};
use vale_app::ui::select::{FOCUS_NEW, NO_SELECTION};
use vale_app::ui::{Action, raster_form};
use vale_store::{LayerId, RasterId};

use crate::{Desk, WINDOW, desk, desk_with, painted_texts, state};

fn control(h: &Desk, name: &str) -> Option<Rect> {
    let controls = h.state().desk.panels.controls();
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

fn layer(h: &Desk, name: &str) -> LayerId {
    let layers = h.state().doc.project.layers();
    layers.iter().find(|l| l.name == name).unwrap().id
}

/// A click on the middle of `rect`.
fn click_at(h: &mut Desk, rect: Rect, modifiers: egui::Modifiers) {
    press_at(h, rect, modifiers, egui::PointerButton::Primary);
}

/// A click of `button` on the middle of `rect`.
fn press_at(h: &mut Desk, rect: Rect, modifiers: egui::Modifiers, button: egui::PointerButton) {
    let pos = rect.center();
    let events = &mut h.input_mut().events;
    events.push(egui::Event::ModifiersChanged(modifiers));
    events.push(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        events.push(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        });
    }
    h.run_steps(3);
    let none = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
    h.input_mut().events.push(none);
    h.run_steps(1);
}

/// A click on the control `name` of the panels.
fn click(h: &mut Desk, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    click_at(h, rect, egui::Modifiers::NONE);
}

/// A click on the widget with the label `name`, such as a row of a menu.
fn click_label(h: &mut Desk, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

/// A desk with the Select tool, so the Attributes panel is open.
fn select_desk() -> Desk {
    let mut st = state();
    st.globe.tool = Tool::Select;
    desk_with(st, WINDOW)
}

/// The desk with the page of the height layer open in the Layers panel.
fn height_page() -> (Desk, RasterId) {
    let mut h = select_desk();
    let height = h.state_mut().add_height();
    h.run_steps(2);
    click(&mut h, "Open Height");
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    (h, height)
}

#[test]
fn the_add_button_opens_the_menu_of_the_new_layers() {
    let mut h = desk();
    let button = control(&h, ADD_LAYER).expect("the add button");
    let left = h.state().desk.rects.unwrap().left_dock.unwrap();
    assert!(left.contains_rect(button), "{button:?} in {left:?}");
    click(&mut h, ADD_LAYER);
    assert!(h.state().pad.add);
    for name in [
        "Lines",
        "Points",
        "Polygons",
        NEW_RASTER,
        NEW_IMAGE,
        NEW_GEOJSON,
        NEW_HEIGHTMAP,
    ] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    let menu = h.state().pad.add_rect.expect("the menu");
    assert!(menu.left() >= left.right(), "beside the panel: {menu:?}");
    crate::screenshot::save(&mut h, "desk-add-menu");
    assert!(h.query_by_label(NEW_HEIGHTMAP).is_some());

    let count = h.state().doc.project.layers().len();
    click_label(&mut h, "Lines");
    assert_eq!(h.state().doc.project.layers().len(), count + 1);
    assert!(!h.state().pad.add);
}

#[test]
fn new_raster_opens_the_raster_form_as_a_sheet_of_the_window() {
    let mut h = desk();
    click(&mut h, ADD_LAYER);
    click_label(&mut h, NEW_RASTER);
    assert!(h.state().raster_form.is_some());
    assert!(painted_texts(&h).iter().any(|t| t == raster_form::TITLE));
}

#[test]
fn the_raster_form_sets_the_rock_layers_with_the_experiment_on() {
    let mut st = state();
    st.form_face_size = Some(64);
    st.settings
        .set_feature(vale_app::settings::Feature::RockLayers, true)
        .unwrap();
    let mut h = desk_with(st, WINDOW);
    click(&mut h, ADD_LAYER);
    click_label(&mut h, NEW_RASTER);
    click_label(&mut h, rock::DETAILS[3]);
    crate::screenshot::save(&mut h, "desk-rock-form");
    click_label(&mut h, raster_form::ADD);
    let raster = h.state().doc.project.rasters().last().unwrap();
    assert_eq!(raster.rock.as_ref().unwrap().cell, 1);
}

#[test]
fn the_page_of_a_height_layer_changes_the_rock_layers() {
    let (mut h, height) = height_page();
    assert!(control(&h, rock::ROCK_LAYERS).is_none());
    h.state_mut()
        .settings
        .set_feature(vale_app::settings::Feature::RockLayers, true)
        .unwrap();
    h.run_steps(2);
    crate::screenshot::save(&mut h, "desk-rock-row");
    click(&mut h, rock::ROCK_LAYERS);
    assert_eq!(h.state().pad.page, Some(Page::Rock));
    click(&mut h, rock::DETAILS[2]);
    click(&mut h, rock::APPLY);
    assert_eq!(h.state().rock_detail(height), Some(2));
    click(&mut h, rock::DETAILS[0]);
    assert!(painted_texts(&h).iter().any(|t| t == rock::REMOVES));
    crate::screenshot::save(&mut h, "desk-rock-page");
    click(&mut h, rock::APPLY);
    assert_eq!(h.state().rock_detail(height), None);
}

#[test]
fn the_raster_form_opens_on_height_and_selects_the_new_layer_for_the_brush() {
    let mut st = state();
    st.globe.tool = Tool::Polygon;
    st.form_face_size = Some(64);
    let mut h = desk_with(st, WINDOW);
    click(&mut h, ADD_LAYER);
    click_label(&mut h, NEW_RASTER);
    let form = h.state().raster_form.clone().unwrap();
    assert_eq!(form.preset, raster_form::HEIGHT);
    assert!(form.height());
    click_label(&mut h, raster_form::ADD);
    let state = h.state();
    assert!(state.raster_form.is_none());
    let id = state.doc.project.rasters().last().unwrap().id;
    assert_eq!(state.selected_layer, Some(LayerRef::Raster(id)));
    assert_eq!(state.globe.raster(), Some(id));
    assert_eq!(state.globe.tool, Tool::Brush);
    assert!(state.globe.brushing());
}

#[test]
fn the_collections_button_opens_its_popover() {
    let mut h = desk();
    click(&mut h, COLLECTION_MENU);
    assert!(h.state().pad.collections_menu);
    h.run_steps(3);
    assert!(h.state().pad.collections_menu, "the popover stays open");
    crate::screenshot::save(&mut h, "desk-collections");
    for name in [NEW_COLLECTION, MANAGE_COLLECTIONS] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
}

/// The row of the layer `name`, at the left of its arrow.
fn row(h: &Desk, name: &str) -> Rect {
    let arrow = control(h, &format!("Open {name}")).unwrap();
    Rect::from_center_size(
        egui::pos2(arrow.left() - 80.0, arrow.center().y),
        egui::vec2(20.0, 20.0),
    )
}

fn has_layer(h: &Desk, name: &str) -> bool {
    h.state()
        .doc
        .project
        .layers()
        .iter()
        .any(|l| l.name == name)
}

/// A right-click on the row of the layer `name`.
fn right_click(h: &mut Desk, name: &str) {
    let rect = row(h, name);
    press_at(
        h,
        rect,
        egui::Modifiers::NONE,
        egui::PointerButton::Secondary,
    );
}

/// A desk with the Select tool and a project file in `dir`. The file
/// holds each change, so undo brings back a deleted layer.
fn saved_desk(dir: &std::path::Path) -> Desk {
    let mut h = select_desk();
    let state = h.state_mut();
    let path = dir.join("w.gpkg");
    state.session = Some(vale_app::session::Session::open(&path, &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    h
}

/// Saves the last change, and undoes it.
fn save_and_undo(h: &mut Desk) {
    h.step();
    h.state_mut().save_tick(false, std::time::Instant::now());
    h.state_mut().undo();
    h.run_steps(2);
}

fn press_delete(h: &mut Desk) {
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
}

#[test]
fn a_right_click_on_a_layer_row_opens_its_menu_and_rename_edits_the_name() {
    let mut h = select_desk();
    let land = layer(&h, "Land");
    right_click(&mut h, "Land");
    let menu = h.state().pad.cards.menu.expect("the menu of the row");
    assert_eq!(menu.layer, land);
    assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(land)));
    for name in [RENAME_LAYER, DELETE_LAYER] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    crate::screenshot::save(&mut h, "desk-layer-menu");

    click_label(&mut h, RENAME_LAYER);
    assert!(h.state().pad.cards.menu.is_none());
    let list = &h.state().pad.cards.lists[&menu.card];
    assert_eq!(list.rename, Some((land, "Land".to_owned())));
    assert!(control(&h, LAYER_NAME).is_some(), "the name field");
}

#[test]
fn delete_layer_in_the_menu_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_desk(dir.path());
    let count = h.state().doc.project.layers().len();
    right_click(&mut h, "Land");
    click_label(&mut h, DELETE_LAYER);
    assert!(!has_layer(&h, "Land"));
    assert_eq!(h.state().doc.project.layers().len(), count - 1);
    assert!(h.state().pad.cards.menu.is_none());
    save_and_undo(&mut h);
    assert!(has_layer(&h, "Land"));
    assert_eq!(h.state().doc.project.layers().len(), count);
}

#[test]
fn a_press_outside_the_menu_of_a_row_closes_it() {
    let mut h = select_desk();
    right_click(&mut h, "Land");
    assert!(h.state().pad.cards.menu.is_some());
    let rect = row(&h, "Rivers");
    click_at(&mut h, rect, egui::Modifiers::NONE);
    assert!(h.state().pad.cards.menu.is_none());
    assert!(has_layer(&h, "Land"));
}

#[test]
fn the_delete_key_deletes_the_selected_layer_while_the_layer_list_has_the_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_desk(dir.path());
    let count = h.state().doc.project.layers().len();
    let rect = row(&h, "Land");
    click_at(&mut h, rect, egui::Modifiers::NONE);
    assert!(h.state().pad.cards.focus);
    press_delete(&mut h);
    assert!(!has_layer(&h, "Land"));
    assert_eq!(h.state().doc.project.layers().len(), count - 1);
    // The delete is one undo step.
    save_and_undo(&mut h);
    assert!(has_layer(&h, "Land"));

    // A click on the canvas takes the focus from the list.
    let rivers = layer(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    let canvas = h.state().desk.rects.unwrap().canvas;
    let corner = Rect::from_center_size(
        canvas.right_bottom() - egui::vec2(300.0, 60.0),
        egui::Vec2::splat(4.0),
    );
    click_at(&mut h, corner, egui::Modifiers::NONE);
    assert!(!h.state().pad.cards.focus);
    press_delete(&mut h);
    assert!(has_layer(&h, "Rivers"));
    assert_eq!(h.state().doc.project.layers().len(), count);
}

#[test]
fn the_delete_key_deletes_the_picked_layers() {
    let mut h = select_desk();
    for name in ["Land", "Rivers"] {
        let rect = row(&h, name);
        click_at(&mut h, rect, egui::Modifiers::COMMAND);
    }
    press_delete(&mut h);
    assert!(!has_layer(&h, "Land"));
    assert!(!has_layer(&h, "Rivers"));
}

#[test]
fn a_command_click_picks_layers_and_the_delete_button_removes_them() {
    let mut h = select_desk();
    let (land, rivers) = (layer(&h, "Land"), layer(&h, "Rivers"));
    let command = egui::Modifiers::COMMAND;
    for name in ["Land", "Rivers"] {
        // The row, at the left of its arrow.
        let arrow = control(&h, &format!("Open {name}")).unwrap();
        let row = Rect::from_center_size(
            egui::pos2(arrow.left() - 80.0, arrow.center().y),
            egui::vec2(20.0, 20.0),
        );
        click_at(&mut h, row, command);
    }
    let mut picked = h.state().pad.cards.picked();
    picked.sort();
    let mut both = vec![land, rivers];
    both.sort();
    assert_eq!(picked, both);
    click(&mut h, DELETE_LAYERS);
    let layers = h.state().doc.project.layers();
    assert!(layers.iter().all(|l| l.id != land && l.id != rivers));
}

#[test]
fn the_arrow_of_a_row_opens_the_page_of_the_layer_in_the_layers_panel() {
    let mut h = select_desk();
    let land = layer(&h, "Land");
    click(&mut h, "Open Land");
    assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(land)));
    let left = h.state().desk.rects.unwrap().left_dock.unwrap();
    let back = control(&h, "Back to Layers").expect("the back row");
    assert!(left.contains_rect(back), "{back:?}");
    let name = control(&h, LAYER_NAME).expect("the name of the layer");
    assert!(left.contains_rect(name), "{name:?}");
    assert!(name.top() > back.bottom());
    crate::screenshot::save(&mut h, "desk-layer-page");

    click(&mut h, "Back to Layers");
    assert_eq!(h.state().pad.layer, None);
    assert!(control(&h, "Open Land").is_some());
}

#[test]
fn the_right_dock_holds_the_tool_panel_over_attributes() {
    let m = DockModel::default();
    assert_eq!(m.right[0].tabs, [PanelId::Tool]);
    assert_eq!(m.right[1].tabs, [PanelId::Attributes, PanelId::Frame]);
    let h = select_desk();
    assert!(h.query_by_label("Style").is_none());
    assert!(!painted_texts(&h).iter().any(|t| t == "Style"));
}

#[test]
fn attributes_with_no_selection_shows_the_empty_state() {
    let h = select_desk();
    assert!(h.state().feature_selection.is_empty());
    assert!(painted_texts(&h).iter().any(|t| t == NO_SELECTION));
}

#[test]
fn attributes_has_focus_new() {
    let mut h = select_desk();
    let right = h.state().desk.rects.unwrap().right_dock.unwrap();
    let button = control(&h, FOCUS_NEW).expect("Focus new");
    assert!(right.contains_rect(button), "{button:?}");
    let before = h.state().tools.focus_new;
    click(&mut h, FOCUS_NEW);
    assert_eq!(h.state().tools.focus_new, !before);
}

#[test]
fn the_pages_of_the_rules_the_fields_and_the_ramps_have_their_group_buttons() {
    let mut h = select_desk();
    let land = layer(&h, "Land");
    click(&mut h, "Open Land");
    assert!(control(&h, DESELECT_ALL).is_none());
    h.state_mut().pad.rules.pick(land, &[0]);
    h.run_steps(3);
    assert!(control(&h, DESELECT_ALL).is_some(), "the rules");

    h.state_mut().pad.rules.pick(land, &[]);
    let field = vale_store::Field {
        name: "note".into(),
        kind: vale_store::FieldType::Text,
        default: vale_store::Value::Text(String::new()),
    };
    assert!(h.state_mut().doc.project.add_field(land, field));
    h.state_mut().pad.field_list.picked = vec![(land, 0)];
    h.run_steps(3);
    assert!(control(&h, DESELECT_ALL).is_some(), "the fields");

    let (mut h, _) = height_page();
    h.state_mut()
        .ramps
        .add("Sand", vec![[1, 2, 3], [4, 5, 6]])
        .unwrap();
    h.state_mut().pad.page = Some(Page::Ramps);
    h.run_steps(3);
    assert!(control(&h, DESELECT_ALL).is_none());
    h.state_mut().pad.style.ramp_list.picked = vec![0];
    h.run_steps(3);
    assert!(control(&h, DESELECT_ALL).is_some(), "the ramps");
}

#[test]
fn a_color_row_of_the_page_of_a_layer_opens_the_color_picker() {
    use vale_app::ui::pad::rules::FILL_COLOR;
    let mut h = select_desk();
    click(&mut h, "Open Land");
    h.state_mut().pad.page = Some(Page::Rule(0));
    h.run_steps(3);
    click(&mut h, FILL_COLOR);
    assert!(h.state().pad.color_page.open.is_some());
}

#[test]
fn the_rivers_page_sets_the_style_of_the_rivers() {
    use vale_app::globe::preview::RiverStyle;
    let (mut h, _) = height_page();
    h.state_mut().pad.page = Some(Page::Rivers);
    h.run_steps(3);
    click(&mut h, RiverStyle::Flow.name());
    assert_eq!(h.state().globe.preview.river_style, RiverStyle::Flow);
    click(&mut h, RiverStyle::Lines.name());
    assert_eq!(h.state().globe.preview.river_style, RiverStyle::Lines);
}

#[test]
fn the_form_shows_a_preview_of_a_heightmap_with_its_elevations() {
    use vale_app::ui::pad::height_fit::extent_text;
    let dir = tempfile::tempdir().unwrap();
    let grey = crate::images::half_red(64, 32);
    let png = crate::images::write_png(&dir.path().join("relief.png"), &grey);
    let mut h = desk();
    h.state_mut().form_face_size = Some(64);
    click(&mut h, ADD_LAYER);
    click_label(&mut h, NEW_HEIGHTMAP);
    h.state_mut().actions.clear();
    h.state_mut().run_action(Action::ImportHeightmap(png));
    h.run_steps(2);
    let text = |h: &Desk| {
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
    // An empty layer and a layer of another kind have no preview.
    click_label(&mut h, raster_form::SOURCES[0]);
    assert!(h.query_by_label(raster_form::PREVIEW).is_none());
    click_label(&mut h, raster_form::SOURCES[1]);
    assert!(h.query_by_label(raster_form::PREVIEW).is_some());
    click_label(&mut h, raster_form::PRESETS[raster_form::CUSTOM].name);
    assert!(h.query_by_label(raster_form::PREVIEW).is_none());
}

#[test]
fn the_heightmap_row_opens_the_form_and_adjust_heightmap_opens_the_fit() {
    let dir = tempfile::tempdir().unwrap();
    let grey = crate::images::solid(64, 32, [100, 100, 100]);
    let png = crate::images::write_png(&dir.path().join("relief.png"), &grey);
    let mut h = desk();
    h.state_mut().form_face_size = Some(64);
    click(&mut h, ADD_LAYER);
    click_label(&mut h, NEW_HEIGHTMAP);
    let action = h.state_mut().actions.pop();
    assert_eq!(action, Some(Action::ImportHeightmapDialog));
    h.state_mut().run_action(Action::ImportHeightmap(png));
    h.run_steps(2);
    let form = h.state().raster_form.as_ref().expect("the form");
    assert!(form.fits() && form.name == "relief");
    assert!(h.query_by_label(raster_form::ADD).is_some());
    assert!(h.query_by_label(raster_form::ADJUST).is_some());
    // An empty height layer has no fit.
    click_label(&mut h, raster_form::SOURCES[0]);
    assert!(h.query_by_label(raster_form::ADJUST).is_none());
    click_label(&mut h, raster_form::SOURCES[1]);
    assert!(h.state().actions.is_empty());
    click_label(&mut h, raster_form::ADJUST);
    let state = h.state();
    let fit = state.height_fit.as_ref().expect("the fit");
    assert!(fit.new_layer);
    let layer = state.doc.project.raster_layer(fit.raster).unwrap();
    assert_eq!(layer.name, "relief");
    assert!(state.raster_form.is_none());
}

#[test]
fn the_page_of_an_image_layer_shows_its_body_one_time() {
    let dir = tempfile::tempdir().unwrap();
    let picture = crate::images::half_red(64, 32);
    let png = crate::images::write_png(&dir.path().join("plates.png"), &picture);
    let mut h = select_desk();
    h.state_mut().run_action(Action::ImportImageLayer(png));
    h.run_steps(2);
    let image = h.state().doc.project.images()[0].id;
    h.state_mut().pad.layer = Some(LayerRef::Image(image));
    h.run_steps(3);
    let controls = h.state().desk.panels.controls();
    let names = controls.iter().filter(|c| c.name == LAYER_NAME).count();
    assert_eq!(names, 1);
}

#[test]
fn the_band_card_the_reset_card_and_the_ramp_card_open() {
    use vale_app::ui::pad::raster::RESET_STOPS;
    let (mut h, height) = height_page();
    let left = h.state().desk.rects.unwrap().left_dock.unwrap();
    h.state_mut().pad.page = Some(Page::Stops);
    h.run_steps(1);
    h.state_mut().areas.poll(true);
    h.run_steps(3);
    let band = vale_app::ui::gradient::band_row(1);
    click(&mut h, &band);
    assert!(
        h.state()
            .globe
            .preview
            .selected
            .is_some_and(|s| s.0 == height)
    );
    let card = h.state().pad.style.card.expect("the band card");
    assert!(card.left() >= left.right(), "{card:?}");
    crate::screenshot::save(&mut h, "desk-band-card");

    let bands = &mut h.state_mut().globe.map.bands;
    let value = (bands.stops()[1].value + bands.stops()[2].value) / 2.0;
    bands.add(value).unwrap();
    h.run_steps(3);
    click(&mut h, RESET_STOPS);
    assert!(h.state().pad.style.reset_card.is_some(), "the reset card");

    h.state_mut().pad.page = Some(Page::Ramps);
    h.run_steps(3);
    let ramp = h.state().ramps.list()[0].name.clone();
    click(&mut h, &ramp);
    assert!(h.state().pad.style.ramp_card.is_some(), "the ramp card");
}

#[test]
fn a_physical_keyboard_types_in_the_keypad_of_the_stop_value() {
    use vale_app::ui::pad::raster::STOP_VALUE;
    let (mut h, _) = height_page();
    h.state_mut().pad.page = Some(Page::Stops);
    h.run_steps(1);
    h.state_mut().areas.poll(true);
    h.run_steps(3);
    click(&mut h, "Stop 1");
    // The band card is outside the panels, so its controls are found by
    // their labels.
    let card = |h: &Desk, name: &str| h.query_by_label(name).map(|n| n.rect());
    let keyboard = |h: &mut Desk, text: &str, key: egui::Key| {
        h.event(egui::Event::Text(text.into()));
        h.key_press(key);
        h.run_steps(3);
    };
    let key = format!("{STOP_VALUE} 7");
    let field = card(&h, STOP_VALUE).expect("no stop value");
    click_at(&mut h, field, egui::Modifiers::NONE);
    assert!(card(&h, &key).is_some(), "no keypad");
    keyboard(&mut h, "-30001", egui::Key::Backspace);
    keyboard(&mut h, "", egui::Key::Enter);
    assert!(card(&h, &key).is_none());
    let values = |h: &Desk| -> Vec<f64> {
        let stops = h.state().globe.map.bands.stops();
        stops.iter().map(|stop| stop.value).collect()
    };
    let typed = values(&h);
    assert!(typed.contains(&-3000.0), "{typed:?}");

    click_at(&mut h, field, egui::Modifiers::NONE);
    // The field takes each key as it comes, and Escape gives back the value.
    h.event(egui::Event::Text("5".into()));
    h.run_steps(3);
    assert_ne!(values(&h), typed);
    keyboard(&mut h, "", egui::Key::Escape);
    assert!(card(&h, &key).is_none());
    assert_eq!(values(&h), typed);
}

/// Saves the pages of the Layers panel and its menus, for a person to look
/// at.
#[test]
fn manual_pictures_of_the_layers_panel() {
    let (mut h, _) = height_page();
    crate::screenshot::save(&mut h, "desk-page-height");
    click(&mut h, "Back to Layers");
    click(&mut h, "Open Land");
    crate::screenshot::save(&mut h, "desk-page-land");
    click(&mut h, "Back to Layers");
    click(&mut h, COLLECTION_MENU);
    // The row of the World collection, above "New collection…".
    let item = h
        .get_by_label(NEW_COLLECTION)
        .rect()
        .translate(egui::vec2(0.0, -34.0));
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(item.center()));
    h.run_steps(3);
    crate::screenshot::save(&mut h, "desk-collections-hover");
    let item = h.get_by_label(NEW_COLLECTION).rect();
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(item.center()));
    h.run_steps(3);
    crate::screenshot::save(&mut h, "desk-collections-hover-new");
    click(&mut h, COLLECTION_MENU);
    click(&mut h, ADD_LAYER);
    let item = h.get_by_label("Points").rect();
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(item.center()));
    h.run_steps(3);
    crate::screenshot::save(&mut h, "desk-add-hover");
}

/// True if the last frame painted the highlight of a row at `pos`.
fn lit_at(h: &Desk, pos: egui::Pos2) -> bool {
    fn visit(shape: &egui::Shape, pos: egui::Pos2, fill: egui::Color32) -> bool {
        match shape {
            egui::Shape::Rect(r) => r.fill == fill && r.rect.contains(pos),
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| visit(s, pos, fill)),
            _ => false,
        }
    }
    let fill = vale_shell::pad::theme::raise();
    (h.output().shapes.iter()).any(|c| visit(&c.shape, pos, fill))
}

#[test]
fn a_row_of_a_menu_shows_its_highlight_under_the_pointer() {
    let mut h = desk();
    click(&mut h, ADD_LAYER);
    let row = h.get_by_label("Points").rect();
    assert!(!lit_at(&h, row.center()));
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(row.center()));
    h.run_steps(3);
    assert!(lit_at(&h, row.center()), "the add menu");

    click(&mut h, ADD_LAYER);
    click(&mut h, COLLECTION_MENU);
    let row = h.get_by_label(NEW_COLLECTION).rect();
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(row.center()));
    h.run_steps(3);
    assert!(lit_at(&h, row.center()), "the collection popover");
}

#[test]
fn a_new_world_opens_the_layers_panel_with_its_empty_state() {
    let mut st = state();
    st.add_height();
    st.desk.docks.left_open = false;
    let mut h = desk_with(st, WINDOW);
    assert!(!docks::visible(h.state(), PanelId::Layers));

    h.state_mut()
        .run_action(Action::NewWorld(vale_store::World::default()));
    h.run_steps(3);
    assert!(docks::visible(h.state(), PanelId::Layers));
    assert!(control(&h, ADD_HEIGHT).is_some());
    crate::screenshot::save(&mut h, "desk-new-world");

    click(&mut h, ADD_HEIGHT);
    let form = h.state().raster_form.as_ref().expect("no raster form");
    assert!(form.height());
}

/// The desktop layout with the fit of an imported heightmap open in a new
/// height layer, after Adjust heightmap on the form.
fn fit_desk() -> (Desk, RasterId) {
    let dir = tempfile::tempdir().unwrap();
    let grey = crate::images::solid(64, 32, [100, 100, 100]);
    let png = crate::images::write_png(&dir.path().join("relief.png"), &grey);
    let mut h = desk();
    h.state_mut().form_face_size = Some(64);
    h.state_mut().drop_heightmap(png);
    h.run_steps(3);
    click_label(&mut h, raster_form::ADJUST);
    let id = h.state().height_fit.as_ref().expect("the fit").raster;
    (h, id)
}

#[test]
fn the_fit_card_shows_the_slider_and_ends_with_back_done_or_cancel() {
    use vale_app::ui::pad::height_fit::{BLACK, CANCEL, DONE, PICK, SEA, WHITE};
    let back = format!("Back to {}", raster_form::TITLE);
    let (mut h, id) = fit_desk();
    // The card is at the side of the globe, and no panel shows the fit.
    let card = h.state().pad.fit_card.expect("the card");
    assert!(!card.contains(h.state().globe.rect.center()));
    assert_eq!(h.state().pad.page, None);
    for name in [BLACK, SEA, WHITE, PICK, DONE, CANCEL, back.as_str()] {
        assert!(h.query_by_label(name).is_some(), "no {name}");
    }
    crate::screenshot::save(&mut h, "desk-fit");
    click_label(&mut h, DONE);
    assert!(h.state().height_fit.is_none());
    assert!(h.state().doc.project.raster(id).is_some());
    assert_eq!(h.state().selected_raster(), Some(id));

    // Cancel removes the layer that the import made.
    let (mut h, id) = fit_desk();
    click_label(&mut h, CANCEL);
    assert!(h.state().height_fit.is_none());
    assert!(h.state().raster_form.is_none());
    assert!(h.state().doc.project.raster(id).is_none());

    // Back gives the form again, with no layer.
    let (mut h, id) = fit_desk();
    click_label(&mut h, &back);
    assert!(h.state().height_fit.is_none());
    assert!(h.state().doc.project.raster(id).is_none());
    let form = h.state().raster_form.as_ref().expect("the form");
    assert_eq!(form.name, "relief");
}
