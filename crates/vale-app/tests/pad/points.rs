//! The point layers and the point form.

use crate::*;

#[test]
fn a_new_point_layer_has_a_name_field_and_return_ends_the_edit() {
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let layer = h.state().doc.project.layer(id).unwrap();
    assert_eq!(layer.field_names(), ["name"]);
    assert_eq!(layer.fields[0].kind, vale_store::FieldType::Text);
    // The layer labels its points with the name.
    let entry = h.state().doc.frame.entries.iter().find(|e| e.layer == id);
    let label = &entry.unwrap().style.label;
    assert_eq!(label.text, "name");
    assert!(label.enabled);
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["name"]);
    tap(&mut h, "name");
    type_in_focus(&mut h, "Avalon");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    assert!(no_keyboard(&h));
    let layer = h.state().doc.project.layer(id).unwrap();
    let name = &layer.features[0].attributes["name"];
    assert_eq!(*name, vale_store::Value::Text("Avalon".into()));
    assert_eq!(selection(&h).len(), 1);
}

#[test]
fn a_point_layer_with_no_fields_places_a_point_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    h.state_mut().doc.project.remove_field(id, "name");
    open_panel(&mut h, select::ATTRIBUTES);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert!(h.state().new_feature.is_none());
    assert!(h.query_by_label(select::NO_FIELDS).is_some());
    assert_eq!(line_features(&h, id).len(), 1);
    assert!(line_features(&h, id)[0].attributes.is_empty());
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert!(line_features(&h, id).is_empty());
}

#[test]
fn a_name_does_not_give_the_focus_to_the_next_new_point() {
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(!h.state().tools.focus_new);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    tap(&mut h, "name");
    type_in_focus(&mut h, "Avalon");
    pen_tap_at(&mut h, center + vec2(40.0, 0.0));
    assert_eq!(line_features(&h, id).len(), 2);
    assert!(no_keyboard(&h));
    press_return(&mut h);
    let name = &line_features(&h, id)[0].attributes["name"];
    assert_eq!(*name, vale_store::Value::Text("Avalon".into()));
}

#[test]
fn with_focus_new_features_ten_points_take_ten_taps_and_ten_names_in_ten_undo_steps() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    open_panel(&mut h, select::ATTRIBUTES);
    // The toggle is in the title row of the inspector.
    let toggle = control(&h, select::FOCUS_NEW).expect("no toggle");
    let inspector = panel(&h, Panel::Attributes).unwrap();
    assert!(inspector.contains_rect(toggle));
    tap(&mut h, select::FOCUS_NEW);
    assert!(h.state().tools.focus_new);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    for i in 0..10 {
        // The pen tap is the only touch: the name field has the focus.
        pen_tap_at(&mut h, center + vec2(30.0 * i as f32 - 135.0, 0.0));
        assert!(!no_keyboard(&h), "{i}");
        type_in_focus(&mut h, &format!("City {i}"));
        // Return ends the edit, and so does the tap of the next point.
        if i % 2 == 0 || i == 9 {
            press_return(&mut h);
        }
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
    }
    assert!(h.state().new_feature.is_none());
    let names: Vec<_> = line_features(&h, id)
        .iter()
        .map(|f| f.attributes["name"].clone())
        .collect();
    let want: Vec<_> = (0..10)
        .map(|i| vale_store::Value::Text(format!("City {i}")))
        .collect();
    assert_eq!(names, want);
    assert_eq!(saves(&h), saved + 10);
    // The point and its name are one undo step.
    tap(&mut h, "Undo");
    let features = line_features(&h, id);
    assert_eq!(features.len(), 9);
    let last = &features[8].attributes["name"];
    assert_eq!(*last, vale_store::Value::Text("City 8".into()));
    // A second tap turns the toggle off.
    tap(&mut h, select::FOCUS_NEW);
    assert!(!h.state().tools.focus_new);
    pen_tap_at(&mut h, center + vec2(0.0, 60.0));
    assert!(no_keyboard(&h));
}

#[test]
fn with_focus_new_features_a_new_point_takes_the_focus_in_the_field_edited_last() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    open_panel(&mut h, select::ATTRIBUTES);
    tap(&mut h, select::FOCUS_NEW);
    let center = h.state().globe.rect.center();
    // The first new point takes the focus in the first field.
    pen_tap_at(&mut h, center);
    type_in_focus(&mut h, "Avalon");
    press_return(&mut h);
    type_in_focus(&mut h, "12");
    press_return(&mut h);
    // The next takes it in the field that was edited last.
    pen_tap_at(&mut h, center + vec2(40.0, 0.0));
    type_in_focus(&mut h, "30");
    press_return(&mut h);
    let features = line_features(&h, id);
    assert_eq!(features[0].attributes["name"], Value::Text("Avalon".into()));
    assert_eq!(features[0].attributes["people"], Value::Number(12.0));
    assert_eq!(features[1].attributes["name"], Value::Null);
    assert_eq!(features[1].attributes["people"], Value::Number(30.0));
}

#[test]
fn on_an_iphone_a_new_point_has_a_card_below_the_top_row_and_stays_above_the_keyboard() {
    use vale_app::ui::pad::geometry::{GAP, MARGIN};
    use vale_app::ui::pad::point_card::{ADD, CANCEL};
    let mut h = phone_pad();
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    h.state_mut().globe.snap.on = false;
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(h.state().pad.rects.unwrap().sheet.is_some());
    let fields = h.state().doc.project.layer(places).unwrap().field_names();
    let screen = h.state().pad.rects.unwrap().screen;
    let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
    assert_eq!(keyboard, 852.0 - vale_app::ui::new_feature::PHONE_KEYBOARD);

    // The sheet at its title row leaves the globe free.
    h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
    h.run_steps(2);

    // A point low on the screen, where the keyboard comes up. The card of
    // the point is directly below the top row, at the full width inside the
    // margins, and the sheet closes.
    let before = line_features(&h, places).len();
    let low = pos2(screen.center().x, keyboard + 60.0);
    pen_tap_at(&mut h, low);
    assert_eq!(line_features(&h, places).len(), before + 1);
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(rects.sheet, None);
    let card = panel(&h, Panel::Attributes).expect("no card");
    assert_eq!(card.top(), rects.workspace.bottom() + GAP);
    assert_eq!(card.left(), screen.left() + MARGIN);
    assert_eq!(card.right(), screen.right() - MARGIN);
    assert!(card.bottom() < keyboard - 48.0, "{card:?}");
    for name in [ADD, CANCEL, fields[0].as_str()] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("no control `{name}`"));
        assert!(card.contains_rect(rect), "{name}");
    }
    assert!(control(&h, vale_app::ui::table::SHOW_IN_TABLE).is_none());
    check_controls(&h, "point card");
    // With no keyboard, the point keeps its place.
    assert!(no_keyboard(&h));
    assert!((last_point(&h, places) - low).length() < 2.0);
    // A field takes the keyboard, and the point moves between the card and
    // the keyboard.
    tap(&mut h, &fields[0]);
    assert!(!no_keyboard(&h));
    let pos = last_point(&h, places);
    assert!(pos.y > card.bottom() && pos.y < keyboard, "{pos:?}");
    screenshot::save(&mut h, "phone-point-card");
    // Cancel removes the point.
    tap(&mut h, CANCEL);
    assert_eq!(line_features(&h, places).len(), before);
    assert!(h.state().new_feature.is_none());
    assert!(no_keyboard(&h));

    // With "Focus new features", the keyboard comes up with the card. A
    // point under the place of the card moves below the card.
    h.state_mut().tools.focus_new = true;
    let high = pos2(screen.center().x, card.center().y);
    pen_tap_at(&mut h, high);
    h.run_steps(2);
    assert!(!no_keyboard(&h));
    let card = panel(&h, Panel::Attributes).expect("no card");
    let pos = last_point(&h, places);
    assert!(
        pos.y > card.bottom() && pos.y < keyboard,
        "{pos:?} {card:?}"
    );
    type_in_focus(&mut h, "Ferrow");
    tap(&mut h, ADD);
    assert!(h.state().new_feature.is_none());
    let feature = line_features(&h, places).pop().unwrap();
    assert_eq!(line_features(&h, places).len(), before + 1);
    let name = feature.attributes[&fields[0]].label().unwrap_or_default();
    assert!(name.ends_with("Ferrow"), "{name}");
    // The sheet of the inspector shows its title row only.
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(h.state().pad.sheet.offset, rects.sheet_travel);
}

#[test]
fn a_name_that_is_not_free_turns_add_off() {
    use vale_app::ui::pad::fields::{ADD, ADD_FIELD, FIELD_NAME};
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    tap(&mut h, "Points");
    let id = vector(&h, "Points 1");
    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    // A blank name is not free.
    assert!(control(&h, ADD).is_none());
    for name in ["Name", "fid", "GEOM", " "] {
        type_text(&mut h, FIELD_NAME, name);
        assert!(control(&h, ADD).is_none(), "{name}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(h.state().pad.page, Some(Page::NewField), "{name}");
    }
    type_text(&mut h, FIELD_NAME, "names");
    assert!(control(&h, ADD).is_some());
    // A default that is not a whole number turns Add off.
    tap(&mut h, "Whole number");
    type_text(&mut h, vale_app::ui::pad::fields::DEFAULT_VALUE, "many");
    assert!(control(&h, ADD).is_none());
    type_text(&mut h, vale_app::ui::pad::fields::DEFAULT_VALUE, "12");
    tap(&mut h, ADD);
    let layer = h.state().doc.layer(id).unwrap();
    assert_eq!(layer.field_names(), ["name", "names"]);
    assert_eq!(layer.fields[1].default, vale_store::Value::Number(12.0));
}

#[test]
fn a_change_between_point_layers_keeps_the_gap() {
    use vale_app::ui::pad::rules::MASK_GAP;
    use vale_style::Mask;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    let places = vector(&h, "Places");
    let towns = h.state_mut().doc.add_layer(vale_store::GeometryKind::Point);
    let name = h.state().doc.layer(towns).unwrap().name.clone();
    h.run_steps(2);
    open_mask_page(&mut h, "Rivers");
    scroll_to_control(&mut h, "Places");
    tap(&mut h, "Places");
    save_frames(&mut h);
    set_number(&mut h, MASK_GAP, "3");
    save_frames(&mut h);
    let gap = 3.0;
    assert_eq!(
        mask_of(&h, rivers),
        Some(Mask::Markers { layer: places, gap })
    );

    scroll_to_control(&mut h, &name);
    tap(&mut h, &name);
    save_frames(&mut h);
    assert_eq!(
        mask_of(&h, rivers),
        Some(Mask::Markers { layer: towns, gap })
    );

    // A change to another kind and back gives the default gap.
    scroll_to_control(&mut h, "Land");
    tap(&mut h, "Land");
    save_frames(&mut h);
    scroll_to_control(&mut h, "Places");
    tap(&mut h, "Places");
    save_frames(&mut h);
    assert_eq!(mask_of(&h, rivers), Some(Mask::markers(places)));
}
