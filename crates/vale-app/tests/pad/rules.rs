//! The fields of a layer, the style rules, classify, and expressions.

use crate::*;

#[test]
fn a_text_that_is_not_a_value_of_the_field_type_does_not_go_in_the_new_point() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["name", "people"]);
    tap(&mut h, "people");
    type_in_focus(&mut h, "many");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    let attributes = &line_features(&h, id)[0].attributes;
    assert_eq!(attributes["name"], Value::Null);
    assert_eq!(attributes["people"], Value::Null);
}

/// The name and the type of each field of a layer.
fn schema(layer: &vale_store::Layer) -> Vec<(String, vale_store::FieldType)> {
    layer
        .fields
        .iter()
        .map(|f| (f.name.clone(), f.kind))
        .collect()
}

fn pad_schema(h: &Pad, id: vale_store::LayerId) -> Vec<(String, vale_store::FieldType)> {
    schema(h.state().doc.layer(id).unwrap())
}

#[test]
fn you_add_rename_and_remove_a_field_and_the_file_has_the_same_fields() {
    use vale_app::ui::pad::fields::{ADD, ADD_FIELD, DELETE_FIELD, FIELD_NAME};
    use vale_store::FieldType::{Integer, Text};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    tap(&mut h, "Points");
    let id = vector(&h, "Points 1");
    assert_eq!(pad_schema(&h, id), [("name".to_string(), Text)]);
    h.state_mut().save_waiting().unwrap();
    let saved = saves(&h);

    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    assert_eq!(h.state().pad.page, Some(Page::NewField));
    assert!(h.state().pad.is_open(Panel::Layers));
    // The name has the focus, so the on-screen keyboard types into it at
    // once.
    h.event(egui::Event::Text("population".into()));
    h.run_steps(2);
    tap(&mut h, "Whole number");
    tap(&mut h, ADD);
    assert_eq!(h.state().pad.page, None);
    let fields = [
        ("name".to_string(), Text),
        ("population".to_string(), Integer),
    ];
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "population");
    assert_eq!(h.state().pad.page, Some(Page::Field(1)));
    assert!(control(&h, "Back to Points 1").is_some());
    type_text(&mut h, FIELD_NAME, "people");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let fields = [("name".to_string(), Text), ("people".to_string(), Integer)];
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 2);
    assert!(h.state().pad.is_open(Panel::Layers));
    tap(&mut h, "Back to Points 1");

    // Return in the name adds the field.
    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    h.event(egui::Event::Text("height".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().pad.page, None);
    assert_eq!(pad_schema(&h, id).len(), 3);
    assert_eq!(saves(&h), saved + 3);
    tap(&mut h, "height");
    tap(&mut h, DELETE_FIELD);
    assert_eq!(h.state().pad.page, None);
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 4);

    h.state_mut().save_waiting().unwrap();
    let project = vale_store::ProjectFile::open(&dir.path().join("w.gpkg"))
        .unwrap()
        .1;
    assert_eq!(schema(project.layer(id).unwrap()), fields);

    tap(&mut h, "Undo");
    let names = h.state().doc.layer(id).unwrap().field_names();
    assert_eq!(names, ["name", "people", "height"]);
}

#[test]
fn the_pages_of_the_fields_have_large_controls() {
    use vale_app::ui::pad::fields::ADD_FIELD;
    for size in BOARDS {
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        tap(&mut h, "Points");
        check_controls(&h, &format!("{size:?} on the panel of a point layer"));
        // The Style section is above the fields.
        scroll_to(&mut h, ADD_FIELD);
        tap(&mut h, ADD_FIELD);
        check_controls(&h, &format!("{size:?} on the page of a new field"));
        tap(&mut h, "True or false");
        // A sheet shows the choices after a scroll.
        let sheet = h.state().pad.rects.unwrap().sheet.is_some();
        assert!(sheet || control(&h, "True").is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} with a true or false field"));
        let id = vector(&h, "Points 1");
        h.state_mut().pad.page = Some(Page::Field(0));
        h.run_steps(2);
        check_controls(&h, &format!("{size:?} on the page of a field"));
        assert_eq!(h.state().doc.layer(id).unwrap().field_names(), ["name"]);
    }
}

/// A drag along the slider `name` from near its left end to far past its
/// right end, which moves the value to the end of the range.
fn drag_right(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let slider = control(h, name).unwrap();
    let y = slider.center().y;
    let from = pos2(slider.left() + 100.0, y);
    drag(h, from, pos2(from.x + 600.0, y), None);
}

#[test]
fn selected_rules_take_one_stroke_and_keep_their_fills() {
    use vale_app::ui::pad::rules::{DELETE_RULES, EDIT_RULES, STROKE_COLOR, STROKE_WIDTH};
    use vale_app::ui::pad::selectable::{DESELECT_ALL, SELECT_ALL};
    use vale_store::GeometryKind;
    use vale_style::Color;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let land = vector(&h, "Land");
        let entry = h.state_mut().doc.entry_mut(land).unwrap();
        entry.style.add_rule(GeometryKind::Polygon);
        entry.style.add_rule(GeometryKind::Polygon);
        let wide = entry.style.style.rules[2]
            .stroke()
            .map(|s| vale_style::Stroke { width: 3.0, ..s });
        entry.style.style.rules[2].set_stroke(wide);
        h.state_mut().touch();
        save_frames(&mut h);
        let fills: Vec<_> = rules(&h, land).iter().map(|r| r.fill()).collect();
        let picked = |h: &Pad| h.state().pad.rules.picked(land);

        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Land");
        // A swipe to the right selects a rule and does not open it. A
        // second swipe deselects it.
        // The list does not move when the bar shows.
        assert!(control(&h, SELECT_ALL).is_none(), "{what}");
        scroll_to_control(&mut h, "Default");
        let below = control(&h, "Rule 1");
        swipe_right(&mut h, "Default");
        assert_eq!(picked(&h), [0], "{what}");
        assert_eq!(h.state().pad.page, None, "{what}");
        assert_eq!(control(&h, "Rule 1"), below, "{what}");
        swipe_right(&mut h, "Rule 2");
        assert_eq!(picked(&h), [0, 2], "{what}");
        screenshot::save(&mut h, &format!("pad-swipe-rules-{}", size.0));
        swipe_right(&mut h, "Default");
        assert_eq!(picked(&h), [2], "{what}");
        // A tap on a selected rule edits the selection.
        quick_tap(&mut h, "Rule 2");
        assert_eq!(h.state().pad.page, Some(Page::Rules), "{what}");
        tap(&mut h, "Back to Land");
        tap(&mut h, SELECT_ALL);
        assert_eq!(picked(&h), [0, 1, 2], "{what}");
        screenshot::save(&mut h, &format!("pad-select-rules-{}", size.0));
        tap(&mut h, EDIT_RULES);
        assert_eq!(h.state().pad.page, Some(Page::Rules), "{what}");

        scroll_to_control(&mut h, STROKE_COLOR);
        tap(&mut h, STROKE_COLOR);
        let hex = format!("{STROKE_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "C04020");
        let red = Color::rgb(0xc0, 0x40, 0x20);
        for rule in rules(&h, land) {
            assert_eq!(rule.stroke().unwrap().color, red, "{what}");
        }
        close_picker(&mut h);
        // The widths are mixed, and a step gives each rule the same width.
        scrolled_step(&mut h, STROKE_WIDTH, true);
        let widths: Vec<_> = rules(&h, land)
            .iter()
            .map(|r| r.stroke().unwrap().width)
            .collect();
        assert!(widths.iter().all(|w| *w == widths[0]), "{what}: {widths:?}");
        let after: Vec<_> = rules(&h, land).iter().map(|r| r.fill()).collect();
        assert_eq!(after, fills, "{what}");
        screenshot::save(&mut h, &format!("pad-edit-rules-{}", size.0));

        tap(&mut h, "Back to Land");
        assert_eq!(picked(&h), [0, 1, 2], "{what}");
        tap(&mut h, DESELECT_ALL);
        assert!(control(&h, DELETE_RULES).is_none(), "{what}");
        swipe_right(&mut h, "Rule 1");
        save_frames(&mut h);
        tap(&mut h, DELETE_RULES);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, land), ["Default", "Rule 2"], "{what}");
        assert!(picked(&h).is_empty(), "{what}");
        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);

        // A short swipe does not select, and a tap opens the rule.
        scroll_to_control(&mut h, "Rule 1");
        let rect = control(&h, "Rule 1").unwrap();
        let from = rect.left_center() + vec2(40.0, 0.0);
        drag(&mut h, from, from + vec2(12.0, 0.0), None);
        assert!(picked(&h).is_empty(), "{what}");
        quick_tap(&mut h, "Rule 1");
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
    }
}

#[test]
fn a_drag_on_a_rule_row_scrolls_as_a_drag_between_rows() {
    use vale_store::GeometryKind;
    // The place of the row "Rule 2" in each frame of a drag up and of the
    // frames after it, with the drag from `on_row` or from the heading.
    let drag_up = |on_row: bool| -> Vec<f32> {
        let mut h = pad(BOARDS[3]);
        let land = vector(&h, "Land");
        for _ in 0..8 {
            let entry = h.state_mut().doc.entry_mut(land).unwrap();
            entry.style.add_rule(GeometryKind::Polygon);
        }
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Land");
        scroll_to_control(&mut h, "Default");
        scroll_to_control(&mut h, "Rule 2");
        let row = control(&h, "Rule 2").unwrap();
        // The heading "Style" is above the first rule and takes no touch.
        let heading = control(&h, "Default").unwrap().center_top() - vec2(0.0, 20.0);
        let start = if on_row { row.center() } else { heading };
        let mut places = Vec::new();
        touch(&mut h, egui::TouchPhase::Start, start, None);
        h.step();
        for dy in [10.0, 40.0, 70.0, 130.0] {
            touch(&mut h, egui::TouchPhase::Move, start - vec2(0.0, dy), None);
            h.step();
            places.push(control(&h, "Rule 2").unwrap().center().y);
        }
        touch(
            &mut h,
            egui::TouchPhase::End,
            start - vec2(0.0, 130.0),
            None,
        );
        for _ in 0..4 {
            h.step();
            places.push(control(&h, "Rule 2").unwrap().center().y);
        }
        assert!(h.state().pad.rules.list.picked.is_empty());
        assert_eq!(h.state().pad.page, None);
        places
    };
    let (on_row, between) = (drag_up(true), drag_up(false));
    assert!(between[3] < between[0] - 50.0, "{between:?}");
    assert_eq!(on_row, between);
}

#[test]
fn a_drag_to_the_side_on_a_rule_row_selects_it_and_does_not_scroll() {
    let mut h = pad(BOARDS[3]);
    let land = vector(&h, "Land");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    scroll_to_control(&mut h, "Default");
    let before = control(&h, "Default").unwrap().top();
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(land), [0]);
    assert_eq!(control(&h, "Default").unwrap().top(), before);
}

/// A layout with Land open in the Layers panel, and three rules in the
/// style of Land: "Default", "Rule 1", and "Rule 2".
fn three_rules(size: (f32, f32), dir: &std::path::Path) -> (Pad, vale_store::LayerId) {
    use vale_store::GeometryKind;
    let mut h = saved_pad(size, dir);
    let land = vector(&h, "Land");
    let entry = h.state_mut().doc.entry_mut(land).unwrap();
    entry.style.add_rule(GeometryKind::Polygon);
    entry.style.add_rule(GeometryKind::Polygon);
    h.state_mut().touch();
    save_frames(&mut h);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    (h, land)
}

#[test]
fn the_eye_of_a_rule_hides_it_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[0], dir.path());
    let enabled = |h: &Pad| -> Vec<bool> {
        let entry = h.state().doc.entry(land).unwrap();
        entry.style.style.rules.iter().map(|r| r.enabled).collect()
    };
    tap(&mut h, "Hide Rule 1");
    save_frames(&mut h);
    assert_eq!(enabled(&h), [true, false, true]);
    assert!(control(&h, "Show Rule 1").is_some());
    screenshot::save(&mut h, "pad-hidden-rule");
    assert!(h.state().pad.rules.list.picked.is_empty());
    assert!(h.state().pad.page.is_none());
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(enabled(&h), [true, true, true]);

    // A new rule is shown, even after a hidden rule.
    tap(&mut h, "Hide Rule 2");
    save_frames(&mut h);
    tap(&mut h, vale_app::ui::pad::rules::ADD_RULE);
    save_frames(&mut h);
    assert_eq!(enabled(&h), [true, true, false, true]);
}

#[test]
fn selected_rules_hide_and_show_together() {
    use vale_app::ui::pad::rules::{HIDE_RULES, SHOW_RULES};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[3], dir.path());
    let enabled = |h: &Pad| -> Vec<bool> {
        let entry = h.state().doc.entry(land).unwrap();
        entry.style.style.rules.iter().map(|r| r.enabled).collect()
    };
    swipe_right(&mut h, "Rule 1");
    swipe_right(&mut h, "Default");
    tap(&mut h, HIDE_RULES);
    save_frames(&mut h);
    check_controls(&h, "hidden rules");
    screenshot::save(&mut h, "pad-hidden-rules-phone");
    assert_eq!(enabled(&h), [false, false, true]);
    assert_eq!(h.state().pad.rules.picked(land), [0, 1]);
    assert!(control(&h, HIDE_RULES).is_none());
    tap(&mut h, SHOW_RULES);
    save_frames(&mut h);
    assert_eq!(enabled(&h), [true, true, true]);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(enabled(&h), [false, false, true]);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(enabled(&h), [true, true, true]);
}

#[test]
fn a_group_delete_of_rules_is_one_undo_step() {
    use vale_app::ui::pad::rules::DELETE_RULES;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[0], dir.path());
    swipe_right(&mut h, "Rule 1");
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(land), [0, 1]);
    tap(&mut h, DELETE_RULES);
    save_frames(&mut h);
    assert_eq!(rule_names(&h, land), ["Rule 2"]);
    assert!(h.state().pad.rules.list.picked.is_empty());
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
}

#[test]
fn a_swipe_to_the_left_renames_a_rule_and_keeps_its_legend_entry() {
    use vale_app::ui::pad::rules::RULE_NAME;
    use vale_app::ui::pad::widgets::RENAME;
    use vale_store::{Furniture, LegendEntry, LegendItem};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[0], dir.path());
    let mut legend = LegendItem::default();
    let entry = LegendEntry {
        name: None,
        hidden: true,
    };
    legend
        .entries
        .insert((land, "Rule 1".into()), entry.clone());
    let atlas = &mut h.state_mut().doc.project.atlas;
    let page = atlas.pages[0].id;
    let item = atlas.add_furniture(page, [0.0, 0.0, 40.0, 40.0], Furniture::Legend(legend));
    let item = item.unwrap();
    save_frames(&mut h);
    let entries = |h: &Pad| match &h.state().doc.project.atlas.furniture(item).unwrap().item {
        Furniture::Legend(l) => l.entries.clone(),
        _ => unreachable!(),
    };
    let rename = |h: &mut Pad, row: &str, text: &str| {
        swipe_left(h, row);
        tap(h, &format!("{RENAME} {row}"));
        assert!(control(h, RULE_NAME).is_some());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.key_press(egui::Key::Backspace);
        h.run_steps(1);
        if !text.is_empty() {
            h.event(egui::Event::Text(text.to_owned()));
            h.run_steps(1);
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
    };

    scroll_to_control(&mut h, "Rule 1");
    rename(&mut h, "Rule 1", "Rivers");
    assert_eq!(rule_names(&h, land), ["Default", "Rivers", "Rule 2"]);
    assert_eq!(entries(&h).get(&(land, "Rivers".into())), Some(&entry));
    assert!(!entries(&h).contains_key(&(land, "Rule 1".into())));
    // The rule and its legend entry come back in one undo step.
    save_frames(&mut h);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    assert_eq!(entries(&h).get(&(land, "Rule 1".into())), Some(&entry));

    // An empty name and the name of another rule do not apply.
    rename(&mut h, "Rule 1", "");
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    rename(&mut h, "Rule 1", "Rule 2");
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    assert!(!h.state_mut().rename_rule(land, 1, "Default"));
    assert!(!h.state_mut().rename_rule(land, 1, " "));
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
}

#[test]
fn a_swipe_to_the_right_selects_fields_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::fields::DELETE_FIELDS;
    use vale_app::ui::pad::list::SELECT_ALL;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let places = vector(&h, "Places");
    let names = |h: &Pad| -> Vec<String> {
        let layer = h.state().doc.layer(places).unwrap();
        layer.fields.iter().map(|f| f.name.clone()).collect()
    };
    let before = names(&h);
    assert!(before.len() >= 3, "{before:?}");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    swipe_right(&mut h, &before[0]);
    swipe_right(&mut h, &before[1]);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0), (places, 1)]);
    assert!(control(&h, SELECT_ALL).is_some());
    // A second swipe deselects the field.
    swipe_right(&mut h, &before[1]);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    swipe_right(&mut h, &before[2]);
    tap(&mut h, DELETE_FIELDS);
    let left: Vec<String> = [&before[1..2], &before[3..]].concat();
    assert_eq!(names(&h), left);
    assert!(h.state().pad.field_list.picked.is_empty());
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(names(&h), before);
}

#[test]
fn a_swipe_to_the_left_renames_and_deletes_a_field() {
    use vale_app::ui::pad::fields::FIELD_NAME;
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let names = |h: &Pad| -> Vec<String> {
        let layer = h.state().doc.layer(places).unwrap();
        layer.fields.iter().map(|f| f.name.clone()).collect()
    };
    let before = names(&h);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    let first = before[0].clone();
    scroll_to_control(&mut h, &first);
    swipe_left(&mut h, &first);
    tap(&mut h, &format!("{RENAME} {first}"));
    assert!(control(&h, FIELD_NAME).is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("renamed".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h)[0], "renamed");
    // The name of another field does not apply.
    swipe_left(&mut h, "renamed");
    tap(&mut h, &format!("{RENAME} renamed"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(before[1].clone()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h)[0], "renamed");
    swipe_left(&mut h, "renamed");
    tap(&mut h, "Delete renamed");
    assert_eq!(names(&h), before[1..]);
}

#[test]
fn a_selection_of_rules_clears_the_selection_of_fields() {
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let field = h.state().doc.layer(places).unwrap().fields[0].name.clone();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    swipe_right(&mut h, &field);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(places), [0]);
    assert!(h.state().pad.field_list.picked.is_empty());
    swipe_right(&mut h, &field);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    assert!(h.state().pad.rules.list.picked.is_empty());
}

/// A swipe to the left on the row `name`, which opens it.
fn swipe_left(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.center();
    drag(h, from, from - vec2(120.0, 0.0), None);
}

#[test]
fn classify_makes_quantile_rules_in_one_undo_step() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let places = vector(&h, "Places");
    let before = rules(&h, places);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max");
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    save_frames(&mut h);
    assert_eq!(h.state().pad.page, None);
    let made = rules(&h, places);
    assert!(
        (2..=5).contains(&made.len()),
        "{:?}",
        rule_names(&h, places)
    );
    let texts: Vec<String> = made
        .iter()
        .map(|r| r.filter.source().unwrap().text().to_owned())
        .collect();
    assert!(texts[0].starts_with("pop_max < "), "{texts:?}");
    assert!(
        texts.last().unwrap().starts_with("pop_max >= "),
        "{texts:?}"
    );
    for r in &made {
        assert!(r.filter.error().is_none(), "{}", r.name);
    }
    let colors: Vec<_> = made.iter().map(|r| r.fill().unwrap()).collect();
    assert_ne!(colors[0], colors[colors.len() - 1]);

    // The rule page of a middle class shows its two conditions.
    let middle = made[1].name.clone();
    assert_eq!(
        vale_style::expr::editor::Conditions::from_text(&texts[1])
            .items
            .len(),
        2,
        "{texts:?}"
    );
    scroll_to_control(&mut h, &middle);
    quick_tap(&mut h, &middle);
    assert_eq!(h.state().pad.page, Some(Page::Rule(1)));
    for n in 1..=2 {
        let row = format!("Condition {n}");
        assert!(control(&h, &row).is_some(), "{row}");
    }

    tap(&mut h, "Undo");
    assert_eq!(rules(&h, places), before);
}

#[test]
fn classify_colors_neighbors_differently_in_one_undo_step() {
    use vale_app::ui::pad::classify::{NEIGHBORS_DIFFER, REPLACE_RULES};
    use vale_store::{Feature, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());

    // A grid of 3 by 3 squares of 10 degrees.
    let state = h.state_mut();
    let id = state.doc.add_layer(GeometryKind::Polygon);
    for i in 0..9 {
        let (x, y) = ((i % 3) as f64 * 10.0, (i / 3) as f64 * 10.0);
        let ring = vec![[x, y], [x + 10.0, y], [x + 10.0, y + 10.0], [x, y + 10.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        assert!(state.doc.project.add_feature(id, feature));
    }
    state.touch();
    save_frames(&mut h);
    let name = h.state().doc.layer(id).unwrap().name.clone();
    let before = rules(&h, id);

    open_classify(&mut h, &name);
    tap(&mut h, NEIGHBORS_DIFFER);
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    save_frames(&mut h);
    assert_eq!(h.state().pad.page, None);

    let layer = h.state().doc.layer(id).unwrap();
    let field = layer.fields.iter().find(|f| f.name == "color_group");
    assert_eq!(field.map(|f| f.kind), Some(FieldType::Integer));
    let colors: Vec<f64> = layer
        .features
        .iter()
        .map(|f| match f.attributes["color_group"] {
            Value::Number(n) => n,
            ref v => panic!("{v:?}"),
        })
        .collect();
    // Squares that share an edge differ. The grid needs 2 colors at least.
    for i in 0..9 {
        if i % 3 < 2 {
            assert_ne!(colors[i], colors[i + 1], "{colors:?}");
        }
        if i < 6 {
            assert_ne!(colors[i], colors[i + 3], "{colors:?}");
        }
    }
    let count = colors.iter().fold(0.0_f64, |a, b| a.max(*b)) as usize;
    let mut expected: Vec<String> = (1..=count).map(|i| format!("Color {i}")).collect();
    expected.push(vale_app::classify::OTHER_VALUES.to_owned());
    assert_eq!(rule_names(&h, id), expected);
    for r in rules(&h, id) {
        assert!(r.filter.error().is_none(), "{}", r.name);
    }

    tap(&mut h, "Undo");
    assert_eq!(rules(&h, id), before);
    let layer = h.state().doc.layer(id).unwrap();
    assert!(layer.fields.iter().all(|f| f.name != "color_group"));

    // A point layer has no such switch.
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    assert!(control(&h, NEIGHBORS_DIFFER).is_none());
}

#[test]
fn classify_value_editor_wraps_the_value_from_the_tray() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, SEARCH, insert_name};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max ");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    scroll_to_control(&mut h, FUNCTIONS_TAB);
    tap(&mut h, FUNCTIONS_TAB);
    type_text(&mut h, SEARCH[1], "round");
    let round = insert_name("round");
    scroll_to_control(&mut h, &round);
    tap(&mut h, &round);
    screenshot::save(&mut h, "pad-value-tray");
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let first = rules(&h, places)[0]
        .filter
        .source()
        .unwrap()
        .text()
        .to_owned();
    assert!(first.starts_with("round(pop_max) < "), "{first}");
}

#[test]
fn the_value_bar_inserts_area_and_classify_uses_the_areas() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, bar_name, insert_name};
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    open_classify(&mut h, "Land");
    scroll_to_control(&mut h, EXPRESSION);
    // The typed word filters the functions, and the pick takes its place.
    type_text(&mut h, EXPRESSION, "are");
    tap_bar(&mut h, &bar_name(FUNCTIONS_TAB));
    tap_bar(&mut h, &bar_name(&insert_name("area")));
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let first = rules(&h, land)[0]
        .filter
        .source()
        .unwrap()
        .text()
        .to_owned();
    assert!(first.starts_with("area() < "), "{first}");
}

#[test]
fn add_case_writes_nested_if() {
    use vale_app::ui::pad::cases::ADD_CASE;
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "if(scalerank < 3, 18, 10)");
    // The nested ifs show as a Cases block.
    scroll_to_control(&mut h, ADD_CASE);
    assert!(control(&h, "Case 1 Field 1").is_some());
    assert!(control(&h, "Otherwise result").is_some());
    tap(&mut h, ADD_CASE);
    screenshot::save(&mut h, "pad-value-cases");
    assert!(control(&h, "Case 2 Field 1").is_some());
    let first = classify_first_filter(&mut h);
    assert!(first.contains("if(scalerank < 3, 18, if("), "{first}");
    assert!(first.contains(", 10, 10))"), "{first}");
}

#[test]
fn a_missing_condition_shows_its_message() {
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    let text = "if(, 12, 10)";
    type_text(&mut h, EXPRESSION, text);
    // Blocks name the part in words.
    let message = "The first case needs a condition.";
    scroll_to(&mut h, message);
    assert!(h.query_by_label(message).is_some(), "{message}");
    assert!(control(&h, "Case 1 condition 1").is_some());
    screenshot::save(&mut h, "pad-value-cases-error");
    // Code keeps the text of the parser.
    let [_, code] = vale_app::ui::pad::value::view_names(EXPRESSION);
    scroll_to_control(&mut h, &code);
    tap(&mut h, &code);
    let short = vale_style::expr::Expr::parse(text).unwrap_err().short();
    assert!(h.query_by_label(&short).is_some(), "{short}");
}

/// The width of the Layers panel.
fn layers_width(h: &Pad) -> f32 {
    panel(h, Panel::Layers).unwrap().width()
}

#[test]
fn expression_page_widens_panel() {
    use vale_app::ui::pad::expression::PANEL_WIDTH;
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        let normal = layers_width(&h);
        assert!(normal < PANEL_WIDTH, "{what}");
        open_classify_page(&mut h);
        assert_eq!(layers_width(&h), PANEL_WIDTH, "{what}");
        check_controls(&h, &what);
        tap(&mut h, "Back to Places");
        assert_eq!(layers_width(&h), normal, "{what}");
    }
    // A sheet keeps its width.
    let mut h = pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    let normal = layers_width(&h);
    open_classify_page(&mut h);
    assert_eq!(layers_width(&h), normal);
}

/// Opens the Classify page from the open panel of a layer.
fn open_classify_page(h: &mut Pad) {
    use vale_app::ui::pad::classify::CLASSIFY;
    scroll_to_control(h, CLASSIFY);
    tap(h, CLASSIFY);
    assert_eq!(h.state().pad.page, Some(Page::Classify));
}

#[test]
fn value_bar_inserts_field() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, OPERATORS_TAB, bar_name, insert_name};
    use vale_app::ui::token_field::formula::op_label;
    use vale_style::expr::editor::Op;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_classify(&mut h, "Places");
        scroll_to_control(&mut h, EXPRESSION);
        type_text(&mut h, EXPRESSION, "pop_max ");
        tap_bar(&mut h, &bar_name(OPERATORS_TAB));
        tap_bar(&mut h, &bar_name(&insert_name(op_label(Op::Div))));
        tap_bar(&mut h, &bar_name(FUNCTIONS_TAB));
        // The typed word filters the functions.
        h.event(egui::Event::Text(" ab".into()));
        h.run_steps(2);
        assert!(
            control(&h, &bar_name(&insert_name("round"))).is_none(),
            "{what}"
        );
        tap_bar(&mut h, &bar_name(&insert_name("abs")));
        tap_bar(&mut h, &bar_name("Fields"));
        h.event(egui::Event::Text("scale".into()));
        h.run_steps(2);
        tap_bar(&mut h, &bar_name(&insert_name("scalerank")));
        screenshot::save(&mut h, &format!("pad-value-bar-{}", size.0));
        let first = classify_first_filter(&mut h);
        assert!(
            first.starts_with("(pop_max / abs(scalerank)) < "),
            "{what}: {first}"
        );
    }
}

#[test]
fn a_code_chip_opens_code() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{CODE_CHIP, view_names};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    let [blocks, code] = view_names(EXPRESSION);
    let text_field = format!("{EXPRESSION} text");
    scroll_to_control(&mut h, &code);
    tap(&mut h, &code);
    type_text(&mut h, &text_field, "round(pop_max) + )");
    tap(&mut h, &blocks);
    let chip = format!("{CODE_CHIP} 1");
    scroll_to_control(&mut h, &chip);
    tap(&mut h, &chip);
    assert!(control(&h, &text_field).is_some());
}

#[test]
fn classify_by_text_gives_a_rule_for_each_value_and_other_values() {
    use vale_app::classify::{MAX_CATEGORIES, OTHER_VALUES};
    use vale_app::ui::pad::classify::REPLACE_RULES;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let mut kinds: Vec<String> = layer
        .features
        .iter()
        .filter_map(|f| f.attributes.get("featurecla")?.label())
        .collect();
    kinds.sort();
    kinds.dedup();
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, "featurecla");
    tap(&mut h, "featurecla");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let names = rule_names(&h, rivers);
    assert_eq!(
        names.len(),
        kinds.len().min(MAX_CATEGORIES) + 1,
        "{names:?}"
    );
    assert_eq!(names.last().unwrap(), OTHER_VALUES);
    for kind in kinds.iter().take(MAX_CATEGORIES) {
        assert!(names.contains(kind), "{kind}");
    }
    let made = rules(&h, rivers);
    let first = made[0].filter.source().unwrap().text().to_owned();
    assert_eq!(first, format!("featurecla = '{}'", made[0].name));
}

#[test]
fn classify_gives_a_value_the_color_of_its_label() {
    use vale_app::ui::pad::classify::{REPLACE_RULES, summary};
    use vale_app::ui::pad::raster::{IMPORT_RAMP, USE_RAMP};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let ramps = &mut h.state_mut().ramps;
    ramps.add("Water", vec![[10, 10, 10], [200, 0, 0]]).unwrap();
    let at = ramps.list().len() - 1;
    ramps.set_label(at, 1, "River").unwrap();
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, "featurecla");
    tap(&mut h, "featurecla");
    // The row of the ramp opens the page of the ramps, and "Use" picks one.
    scroll_to_control(&mut h, "Bold");
    tap(&mut h, "Bold");
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    tap(&mut h, IMPORT_RAMP);
    assert!(h.state().actions.contains(&Action::ImportRampDialog(None)));
    h.state_mut().actions.clear();
    scroll_to_control(&mut h, "Water");
    tap(&mut h, "Water");
    tap(&mut h, USE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Classify));
    scroll_to_control(&mut h, "Water");
    tap(&mut h, "Water");
    tap(&mut h, "Back to Classify");
    assert_eq!(h.state().pad.page, Some(Page::Classify));
    scroll_to_control(&mut h, REPLACE_RULES);
    assert!(h.query_by_label(&summary(2, 1)).is_some());
    tap(&mut h, REPLACE_RULES);
    let made = rules(&h, rivers);
    let river = made.iter().find(|r| r.name == "River").unwrap();
    assert_eq!(
        river.stroke().unwrap().color,
        vale_style::Color::rgb(200, 0, 0)
    );
}

#[test]
fn classify_reads_an_expression() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "scalerank * 2");
    scroll_to_control(&mut h, "Natural breaks");
    tap(&mut h, "Natural breaks");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let made = rules(&h, rivers);
    assert!(made.len() >= 2);
    let first = made[0].filter.source().unwrap().text().to_owned();
    assert!(first.starts_with("(scalerank * 2) < "), "{first}");
}

#[test]
fn the_classify_form_fits_a_finger() {
    use vale_app::ui::pad::classify::{REPLACE_RULES, VARY_WIDTH};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_classify(&mut h, "Rivers");
        check_controls(&h, &what);
        scroll_to_control(&mut h, "scalerank");
        tap(&mut h, "scalerank");
        screenshot::save(&mut h, &format!("pad-classify-top-{}", size.0));
        scroll_to_control(&mut h, VARY_WIDTH);
        tap(&mut h, VARY_WIDTH);
        check_controls(&h, &what);
        screenshot::save(&mut h, &format!("pad-classify-{}", size.0));
        scroll_to_control(&mut h, REPLACE_RULES);
        check_controls(&h, &what);
    }
}

#[test]
fn a_rule_page_sets_the_filter_and_the_scale_range() {
    use vale_app::ui::pad::filter::{NO_CONDITION, REMOVE_CONDITION, VIEWS};
    use vale_app::ui::pad::rules::{BAD_RANGE, EXPRESSION, MAX_SCALE, MIN_SCALE};
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let rule = |h: &Pad| rules(h, rivers)[0].clone();
        let filter = |h: &Pad| {
            let r = rule(h);
            r.filter.source().map(|s| s.text().to_owned())
        };
        open_rule(&mut h, "Rivers", "Default");

        assert!(h.query_by_label(NO_CONDITION).is_some(), "{what}");
        // A condition on a number: the field menu, the comparison menu, and
        // the keypad.
        add_condition(&mut h, 1, "scalerank");
        pick(&mut h, "Comparison 1", "is less than");
        check_controls(&h, &format!("{what} with a condition"));
        type_scrolled_keys(&mut h, "Value 1", "5");
        assert_eq!(filter(&h).as_deref(), Some("scalerank < 5"), "{what}");

        // A condition on a text: a value of the layer from the menu.
        add_condition(&mut h, 2, "featurecla");
        pick(&mut h, "Value 2", "River");
        let text = "scalerank < 5 and featurecla = 'River'";
        assert_eq!(filter(&h).as_deref(), Some(text), "{what}");
        assert!(rule(&h).filter.error().is_none(), "{what}");

        // A swipe to the left on a condition shows its Delete button, in
        // place of a remove button.
        assert!(
            control(&h, &format!("{REMOVE_CONDITION} 1")).is_none(),
            "{what}"
        );
        swipe_left_from_top(&mut h, "Condition 1");
        tap(&mut h, "Delete condition 1");
        let text = "featurecla = 'River'";
        assert_eq!(filter(&h).as_deref(), Some(text), "{what}");

        // Code takes any filter, and warns about a wrong one.
        scroll_to_control(&mut h, VIEWS[1]);
        tap(&mut h, VIEWS[1]);
        type_text(&mut h, EXPRESSION, "scalerank < 5 and");
        let message = rule(&h).filter.error().unwrap().short();
        assert!(h.query_by_label(&message).is_some(), "{what}");
        type_text(&mut h, EXPRESSION, "scalerank < 5");
        assert!(h.query_by_label(&message).is_none(), "{what}");

        scroll_to_control(&mut h, MIN_SCALE);
        type_scrolled_keys(&mut h, MIN_SCALE, "50000");
        assert_eq!(rule(&h).min_scale, Some(50_000.0), "{what}");
        scroll_to_control(&mut h, MAX_SCALE);
        type_scrolled_keys(&mut h, MAX_SCALE, "1000");
        assert_eq!(rule(&h).max_scale, Some(1000.0), "{what}");
        assert!(h.query_by_label(BAD_RANGE).is_some(), "{what}");
        scroll_to_control(&mut h, MAX_SCALE);
        type_scrolled_keys(&mut h, MAX_SCALE, "1000000");
        assert_eq!(rule(&h).max_scale, Some(1_000_000.0), "{what}");
        assert!(h.query_by_label(BAD_RANGE).is_none(), "{what}");
        assert!(rule(&h).in_scale(100_000.0), "{what}");
        assert!(!rule(&h).in_scale(10_000.0), "{what}");
    }
}

/// Adds condition `n` of a filter, on field `field`.
fn add_condition(h: &mut Pad, n: usize, field: &str) {
    use vale_app::ui::pad::filter::ADD_CONDITION;
    scroll_to_control(h, ADD_CONDITION);
    tap(h, ADD_CONDITION);
    pick(h, &format!("Field {n}"), field);
}

/// Sets the filter of the first rule of layer `id`.
fn set_filter(h: &mut Pad, id: vale_store::LayerId, text: &str) {
    let entry = h.state_mut().doc.entry_mut(id).unwrap();
    entry.style.style.rules[0].filter = vale_style::expr::Filter::new(text);
    h.run_steps(2);
}

#[test]
fn match_any_writes_or() {
    use vale_app::ui::pad::filter::{ANY, MATCH};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "scalerank");
    add_condition(&mut h, 2, "featurecla");
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.contains(" and "), "{text}");
    pick(&mut h, MATCH, ANY);
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.starts_with("scalerank = 0 or featurecla = "), "{text}");
    screenshot::save(&mut h, "pad-filter-conditions");
}

#[test]
fn comparison_menu_follows_field_type() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_rule(&mut h, "Rivers", "Default");
        add_condition(&mut h, 1, "scalerank");
        scroll_to_control(&mut h, "Comparison 1");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "is greater than").is_some(), "{what}");
        assert!(control(&h, "is between").is_some(), "{what}");
        assert!(control(&h, "contains").is_none(), "{what}");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "is greater than").is_none(), "{what}");

        pick(&mut h, "Field 1", "featurecla");
        scroll_to_control(&mut h, "Comparison 1");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "contains").is_some(), "{what}");
        assert!(control(&h, "starts with").is_some(), "{what}");
        assert!(control(&h, "is greater than").is_none(), "{what}");
    }
}

#[test]
fn text_value_menu_lists_layer_values() {
    use vale_app::ui::pad::filter::{SEARCH_VALUES, use_value};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "featurecla");
    scroll_to_control(&mut h, "Value 1");
    tap(&mut h, "Value 1");
    assert!(control(&h, "River").is_some());
    assert!(control(&h, SEARCH_VALUES).is_some());
    // The search keeps the values that hold the text, and offers the text.
    type_text(&mut h, SEARCH_VALUES, "lake c");
    assert!(control(&h, "River").is_none());
    let typed = use_value("lake c");
    assert!(control(&h, &typed).is_some());
    tap(&mut h, &typed);
    let text = filter_text(&h, rivers);
    assert_eq!(text.as_deref(), Some("featurecla = 'lake c'"));
}

#[test]
fn add_group_nests_conditions() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, ADD_GROUP, ANY_OF, REMOVE_GROUP};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "scalerank");
    scroll_to_control(&mut h, ADD_GROUP);
    tap(&mut h, ADD_GROUP);
    assert!(h.query_by_label(ANY_OF).is_some() || control(&h, "Match 2").is_some());
    let in_group = format!("{ADD_CONDITION} 2");
    scroll_to_control(&mut h, &in_group);
    tap(&mut h, &in_group);
    pick(&mut h, "Field 2.2", "featurecla");
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.starts_with("scalerank = 0 and ("), "{text}");
    assert!(text.contains(" or featurecla = "), "{text}");
    screenshot::save(&mut h, "pad-filter-group");
    // A swipe to the left deletes a condition in a group, and a swipe on
    // the group deletes the group.
    assert!(control(&h, &format!("{REMOVE_GROUP} 2")).is_none());
    swipe_left_from_top(&mut h, "Condition 2.1");
    tap(&mut h, "Delete condition 2.1");
    let text = filter_text(&h, rivers).unwrap();
    assert!(
        text.starts_with("scalerank = 0 and featurecla = "),
        "{text}"
    );
    swipe_left_from_top(&mut h, "Group 2");
    tap(&mut h, "Delete group 2");
    assert_eq!(filter_text(&h, rivers).as_deref(), Some("scalerank = 0"));
}

#[test]
fn filter_shows_match_count() {
    use vale_app::ui::expr_help::count_matches;
    use vale_app::ui::pad::filter::matches_text;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let first = layer.features[0].attributes["scalerank"].label().unwrap();
    let text = format!("scalerank = {first}");
    let n = count_matches(layer, h.state().doc.project.world.radius_km, None, &text).unwrap();
    let m = layer.features.len();
    assert!(n > 0 && n <= m);
    set_filter(&mut h, rivers, &text);
    open_rule(&mut h, "Rivers", "Default");
    scroll_to(&mut h, &matches_text(n, m));
    assert!(h.query_by_label(&matches_text(n, m)).is_some());
}

#[test]
fn code_only_filter_opens_in_code() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, CODE_ROW, VIEWS};
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    set_filter(&mut h, rivers, "upper(name) = 'X'");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, EXPRESSION);
    assert!(control(&h, EXPRESSION).is_some());
    assert!(control(&h, ADD_CONDITION).is_none());
    // In Blocks, the text that is not a condition is a row that opens Code.
    tap(&mut h, VIEWS[0]);
    set_filter(&mut h, rivers, "scalerank < 5 and upper(name) = 'X'");
    let row = format!("{CODE_ROW} 2");
    scroll_to_control(&mut h, &row);
    tap(&mut h, &row);
    assert!(control(&h, EXPRESSION).is_some());
}

#[test]
fn a_filter_rule_on_area_takes_a_unit() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let land = vector(&h, "Land");
        open_rule(&mut h, "Land", "Default");
        add_condition(&mut h, 1, "Area");
        assert!(control(&h, "Unit 1").is_some(), "{what}");
        check_controls(&h, &format!("{what} with a measure"));
        pick(&mut h, "Comparison 1", "is greater than");
        pick(&mut h, "Unit 1", "mi²");
        type_scrolled_keys(&mut h, "Value 1", "10000");
        let text = filter_text(&h, land);
        assert_eq!(text.as_deref(), Some("area('mi2') > 10000"), "{what}");
        screenshot::save(&mut h, &format!("pad-filter-measure-{}", size.0));
    }
}

#[test]
fn a_measure_filter_opens_in_blocks() {
    use vale_app::ui::pad::filter::CODE_ROW;
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    set_filter(&mut h, land, "area('mi2') > 10000 and @vertices >= 5");
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, "Unit 1");
    assert!(control(&h, "Unit 1").is_some());
    assert!(control(&h, "Field 2").is_some());
    assert!(control(&h, "Unit 2").is_none());
    assert!(control(&h, &format!("{CODE_ROW} 1")).is_none());
    assert!(control(&h, &format!("{CODE_ROW} 2")).is_none());
    // The unit menu changes only the unit.
    pick(&mut h, "Unit 1", "ha");
    let text = filter_text(&h, land);
    assert_eq!(
        text.as_deref(),
        Some("area('ha') > 10000 and @vertices >= 5")
    );
}

#[test]
fn a_filter_rule_on_a_raster_layer_takes_a_stat_on_a_polygon_layer() {
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    open_rule(&mut h, "Land", "Default");
    add_condition(&mut h, 1, "Height");
    assert!(control(&h, "Stat 1").is_some());
    check_controls(&h, "with a raster value");
    pick(&mut h, "Stat 1", "Max");
    let text = filter_text(&h, land);
    assert_eq!(text.as_deref(), Some("raster('Height', 'max') = 0"));
    screenshot::save(&mut h, "pad-filter-raster");
}

#[test]
fn the_pad_expression_field_warns_of_an_unknown_raster_layer() {
    use vale_app::ui::expr_help::no_raster;
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "raster('Heat') > 3000");
    let warning = no_raster("Heat");
    assert_eq!(warning, "No raster layer is named 'Heat'.");
    assert!(h.query_by_label(&warning).is_some());
    type_text(&mut h, EXPRESSION, "raster('Height') > 3000");
    assert!(h.query_by_label(&warning).is_none());
}

#[test]
fn the_pad_expression_field_shows_the_raster_value_of_a_feature() {
    use vale_app::ui::expr_help::{MATCHES, NO_MATCH};
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "raster('Height') > -1000000");
    h.run_steps(4);
    assert!(h.query_by_label(MATCHES).is_some());
    type_text(&mut h, EXPRESSION, "raster('Height') < -1000000");
    h.run_steps(4);
    assert!(h.query_by_label(NO_MATCH).is_some());
}

#[test]
fn the_line_of_an_expression_field_shows_the_result_or_the_error() {
    use vale_app::ui::expr_help::{MATCHES, NO_MATCH};
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let rank = |i: usize| layer.features[i].attributes["scalerank"].clone();
    let first = rank(0);
    let other = (1..layer.features.len())
        .find(|&i| rank(i) != first)
        .unwrap();
    let other = FeatureRef {
        layer: rivers,
        uuid: layer.features[other].uuid(),
    };
    let first = first.label().unwrap();
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);

    // With no selection, the line shows the result for the first feature.
    type_text(&mut h, EXPRESSION, &format!("scalerank = {first}"));
    assert!(h.query_by_label(MATCHES).is_some());
    // The selected feature of the layer comes first.
    h.state_mut().feature_selection = vec![other];
    h.run_steps(2);
    assert!(h.query_by_label(NO_MATCH).is_some());
    assert!(h.query_by_label(MATCHES).is_none());

    type_text(&mut h, EXPRESSION, "shout(name)");
    assert!(h.query_by_label("Unknown function 'shout'.").is_some());
    assert!(h.query_by_label(NO_MATCH).is_none());
}

#[test]
fn a_rule_page_sets_the_stroke_and_the_fill() {
    use vale_app::ui::pad::rules::{FILL, FILL_COLOR, STROKE_COLOR, STROKE_WIDTH};
    use vale_style::Color;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let land = vector(&h, "Land");
        let rule = |h: &Pad| rules(h, land)[0].clone();
        open_rule(&mut h, "Land", "Default");

        scroll_to_control(&mut h, STROKE_COLOR);
        tap(&mut h, STROKE_COLOR);
        let hex = format!("{STROKE_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "C04020");
        let stroke = rule(&h).stroke().unwrap();
        assert_eq!(stroke.color, Color::rgb(0xc0, 0x40, 0x20), "{what}");
        close_picker(&mut h);

        // The width is in twentieths of a point.
        scrolled_step(&mut h, STROKE_WIDTH, true);
        let width = rule(&h).stroke().unwrap().width;
        assert!(width > stroke.width, "{what}: {width}");
        assert!(
            (width * 20.0 - (width * 20.0).round()).abs() < 1e-9,
            "{what}: {width}"
        );

        scroll_to_control(&mut h, FILL_COLOR);
        tap(&mut h, FILL_COLOR);
        assert!(control(&h, &hex).is_none(), "{what}");
        let hex = format!("{FILL_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "E0F0A0");
        assert_eq!(
            rule(&h).fill(),
            Some(Color::rgb(0xe0, 0xf0, 0xa0)),
            "{what}"
        );
        close_picker(&mut h);

        scroll_to_control(&mut h, FILL);
        tap(&mut h, FILL);
        assert_eq!(rule(&h).fill(), None, "{what}");
        assert!(control(&h, FILL_COLOR).is_none(), "{what}");
        tap(&mut h, FILL);
        assert!(rule(&h).fill().is_some(), "{what}");
    }
}

#[test]
fn the_width_stepper_of_a_rule_goes_through_the_series_and_takes_a_typed_width() {
    use vale_app::ui::pad::rules::STROKE_WIDTH;
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let width = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().width;
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    open_rule(&mut h, "Rivers", "Default");
    set_number(&mut h, STROKE_WIDTH, "1.5");
    assert!(near(width(&h), 1.5), "{}", width(&h));
    // The buttons go through 1, 2, 5, 10, and so on.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert!(near(width(&h), 2.0), "{}", width(&h));
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert!(near(width(&h), 5.0), "{}", width(&h));
    scrolled_step(&mut h, STROKE_WIDTH, false);
    assert!(near(width(&h), 2.0), "{}", width(&h));
    // A typed width takes the nearest twentieth of a point inside the range.
    set_number(&mut h, STROKE_WIDTH, "3.33");
    assert!(near(width(&h), 3.35), "{}", width(&h));
    set_number(&mut h, STROKE_WIDTH, "50");
    assert!(near(width(&h), 20.0), "{}", width(&h));
}

#[test]
fn a_rule_page_sets_the_line_type_the_dashes_and_the_taper() {
    use vale_app::ui::pad::rules::{
        BRUSH, DASH_DOT, DASHED, FLAT, LENGTHS, LINE, PATTERN, SOLID, STROKE_WIDTH, TAPER,
        TAPER_START,
    };
    use vale_style::{DashPattern, StrokeKind};
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
        open_rule(&mut h, "Rivers", "Default");
        assert_eq!(kind(&h), StrokeKind::Solid, "{what}");
        assert!(control(&h, LENGTHS).is_none(), "{what}");

        scroll_to_control(&mut h, DASHED);
        tap(&mut h, DASHED);
        assert_eq!(kind(&h), StrokeKind::dashed(), "{what}");
        // The field takes a sequence of lengths.
        scroll_to_control(&mut h, LENGTHS);
        type_text(&mut h, LENGTHS, "5, 1 0 1");
        let StrokeKind::Dashed(p) = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert_eq!(p.lengths(), &[5.0, 1.0, 0.0, 1.0], "{what}");
        assert_eq!(p.preset(), None, "{what}");
        // A text that is not a pattern changes nothing.
        type_text(&mut h, LENGTHS, "5 0");
        assert_eq!(kind(&h), StrokeKind::Dashed(p), "{what}");

        // The Pattern page picks a preset.
        scroll_to_control(&mut h, PATTERN);
        tap(&mut h, PATTERN);
        assert_eq!(
            h.state().pad.page,
            Some(Page::DashPattern(Some(0))),
            "{what}"
        );
        screenshot::save(&mut h, &format!("pad-dash-pattern-{}", size.0));
        tap(&mut h, DASH_DOT);
        assert_eq!(
            kind(&h),
            StrokeKind::Dashed(DashPattern::DASH_DOT),
            "{what}"
        );
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        scroll_to_control(&mut h, LENGTHS);
        screenshot::save(&mut h, &format!("pad-dash-dot-{}", size.0));
        scroll_to_control(&mut h, FLAT);
        tap(&mut h, FLAT);
        let StrokeKind::Dashed(p) = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(!p.round, "{what}");

        scroll_to_control(&mut h, TAPER);
        tap(&mut h, TAPER);
        assert_eq!(kind(&h), StrokeKind::taper(), "{what}");
        assert!(control(&h, LENGTHS).is_none(), "{what}");
        drag_right(&mut h, TAPER_START);
        let StrokeKind::Taper { start } = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(
            start > StrokeKind::TAPER_START && start <= 1.0,
            "{what}: {start}"
        );
        check_controls(&h, &format!("{what} with a taper"));
        screenshot::save(&mut h, &format!("pad-line-{}", size.0));

        scroll_to_control(&mut h, BRUSH);
        tap(&mut h, BRUSH);
        assert_eq!(kind(&h), StrokeKind::Brush, "{what}");
        assert!(control(&h, TAPER_START).is_none(), "{what}");
        tap(&mut h, SOLID);
        assert_eq!(kind(&h), StrokeKind::Solid, "{what}");
    }

    // A polygon outline has no taper.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, DASHED);
    assert!(control(&h, DASHED).is_some());
    assert!(control(&h, TAPER).is_none());

    // A marker has no line type.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Places", "Default");
    let width = format!("{STROKE_WIDTH} value");
    scroll_to_control(&mut h, &width);
    assert!(control(&h, &width).is_some());
    assert!(control(&h, LINE).is_none());
}

/// Makes sure that each tile of a symbol and the "Add symbol…" button are at
/// least the touch size.
fn check_tiles(h: &Pad, what: &str) {
    use vale_app::ui::pad::geometry::TOUCH;
    use vale_app::ui::pad::rules::ADD_SYMBOL;
    for name in TEST_SYMBOLS.iter().chain([&ADD_SYMBOL]) {
        if let Some(tile) = control(h, name) {
            assert!(
                tile.width() >= TOUCH && tile.height() >= TOUCH,
                "{what}: {name} {tile:?}"
            );
        }
    }
}

#[test]
fn a_finger_sets_the_shape_and_the_hatch_of_a_marker() {
    use vale_app::ui::pad::furniture::LINE_COLOR;
    use vale_app::ui::pad::rules::{COLOR, FILL, MARKER_SHAPE, SPACING};
    use vale_style::MarkerShape;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        let rule = |h: &Pad| rules(h, places)[0].clone();
        open_rule(&mut h, "Places", "Default");
        sheet_up(&mut h);
        assert_eq!(rule(&h).marker_shape(), Some(MarkerShape::Circle), "{what}");

        scroll_to_control(&mut h, MARKER_SHAPE);
        tap(&mut h, MARKER_SHAPE);
        assert_eq!(h.state().pad.page, Some(Page::MarkerShape(0)), "{what}");
        check_controls(&h, &format!("{what} on the shape page"));
        tap(&mut h, "Diamond");
        assert_eq!(
            rule(&h).marker_shape(),
            Some(MarkerShape::Diamond),
            "{what}"
        );
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");

        scroll_to_control(&mut h, FILL);
        tap(&mut h, FILL);
        assert_eq!(h.state().pad.page, Some(Page::MarkerFill(0)), "{what}");
        assert!(control(&h, COLOR).is_some(), "{what}");
        assert!(control(&h, SPACING).is_none(), "{what}");
        tap(&mut h, "Cross-hatch");
        let hatch = rule(&h)
            .marker_hatch()
            .unwrap_or_else(|| panic!("{what}: no hatch"));
        assert!(hatch.cross, "{what}");
        assert!(rule(&h).fill().is_some(), "{what}");
        assert!(control(&h, COLOR).is_none(), "{what}");
        assert!(control(&h, LINE_COLOR).is_some(), "{what}");
        check_controls(&h, &format!("{what} on the fill page"));
        let before = hatch.spacing;
        scrolled_step(&mut h, SPACING, true);
        let after = rule(&h).marker_hatch().unwrap().spacing;
        assert!(after > before, "{what}: {before} {after}");

        tap(&mut h, "None");
        assert!(rule(&h).fill().is_none() && rule(&h).marker_hatch().is_none());
        assert!(control(&h, LINE_COLOR).is_none(), "{what}");
        tap(&mut h, "Solid");
        assert!(rule(&h).fill().is_some() && rule(&h).marker_hatch().is_none());
    }
}

#[test]
fn a_rule_page_sets_a_point_symbol() {
    use vale_app::ui::pad::rules::{
        FILL, NO_FIELD, ROTATION, SHAPE, SIZE, SIZE_FIELD, STROKE, SVG_SYMBOL, SYMBOL, TINT,
        TINT_COLOR,
    };
    use vale_style::Symbolizer;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        add_test_symbols(&mut h);
        let places = vector(&h, "Places");
        let symbol = |h: &Pad| rules(h, places)[0].symbol().cloned();
        open_rule(&mut h, "Places", "Default");
        assert!(symbol(&h).is_none(), "{what}");
        assert!(control(&h, SYMBOL).is_none(), "{what}");

        // "SVG symbol" opens the symbol page, and the rule changes after a pick.
        scroll_to_control(&mut h, SVG_SYMBOL);
        tap(&mut h, SVG_SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(symbol(&h).is_none(), "{what}");
        check_tiles(&h, &what);
        check_controls(&h, &format!("{what} with the symbols"));
        tap(&mut h, "pine");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        let s = symbol(&h).unwrap_or_else(|| panic!("{what}: no symbol"));
        assert_eq!(s.symbol, "pine", "{what}");
        assert_eq!(s.size.fallback, 12.0, "{what}");
        assert!(s.tint.is_none(), "{what}");
        // The symbol takes the place of the circle, with its stroke and its fill.
        let r = &rules(&h, places)[0];
        assert!(
            !r.symbolizers
                .iter()
                .any(|s| matches!(s, Symbolizer::Marker { .. })),
            "{what}"
        );
        assert!(control(&h, STROKE).is_none() && control(&h, FILL).is_none());

        // The Symbol row opens the page again, and a tile picks another symbol.
        scroll_to_control(&mut h, SYMBOL);
        tap(&mut h, SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        screenshot::save(&mut h, &format!("pad-symbols-{}", size.0));
        tap(&mut h, "castle");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert_eq!(symbol(&h).unwrap().symbol, "castle", "{what}");

        set_number(&mut h, SIZE, "40.4");
        let s = symbol(&h).unwrap();
        let points = s.size.fallback;
        assert!((points - 40.4).abs() < 1e-9, "{what}: {points}");

        // A tap at the right of the dial turns the symbol to the east.
        scroll_to_control(&mut h, ROTATION);
        // The dial is round, so the whole dial shows when it is as high as
        // it is wide.
        for _ in 0..4 {
            let dial = control(&h, ROTATION).unwrap();
            let hidden = dial.width() - dial.height();
            if hidden < 1.0 {
                break;
            }
            let card = panel(&h, Panel::Layers).unwrap();
            let from = pos2(card.left() + 6.0, card.top() + 112.0);
            drag(&mut h, from, from + vec2(0.0, hidden + 20.0), None);
        }
        let dial = control(&h, ROTATION).unwrap();
        assert_eq!(dial.width(), dial.height(), "{what}");
        let at = pos2(dial.right() - 12.0, dial.center().y);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(3);
        assert_eq!(symbol(&h).unwrap().rotation.fallback, 90.0, "{what}");

        scroll_to_control(&mut h, SIZE_FIELD);
        tap(&mut h, SIZE_FIELD);
        scroll_to_control(&mut h, "pop_max");
        check_controls(&h, &format!("{what} with the fields"));
        tap(&mut h, "pop_max");
        let s = symbol(&h).unwrap();
        assert_eq!(s.size.source().map(|s| s.text()), Some("pop_max"), "{what}");
        assert_eq!(s.size.fallback, points, "{what}");
        assert!(s.rotation.is_constant(), "{what}");
        assert!(control(&h, "pop_max").is_none(), "{what}");
        scroll_to_control(&mut h, SIZE_FIELD);
        tap(&mut h, SIZE_FIELD);
        scroll_to_control(&mut h, NO_FIELD);
        tap(&mut h, NO_FIELD);
        assert!(symbol(&h).unwrap().size.is_constant(), "{what}");

        // The tint switch turns the tint on and off.
        scroll_to_control(&mut h, TINT);
        assert!(control(&h, TINT_COLOR).is_none(), "{what}");
        tap(&mut h, TINT);
        assert!(symbol(&h).unwrap().tint.is_some(), "{what}");
        assert!(control(&h, TINT_COLOR).is_some(), "{what}");
        tap(&mut h, TINT);
        assert!(symbol(&h).unwrap().tint.is_none(), "{what}");
        check_controls(&h, &what);
        scroll_to_control(&mut h, SYMBOL);
        screenshot::save(&mut h, &format!("pad-symbol-{}", size.0));

        scroll_to_control(&mut h, SHAPE);
        tap(&mut h, SHAPE);
        assert!(symbol(&h).is_none(), "{what}");
        assert!(rules(&h, places)[0].fill().is_some(), "{what}");
    }
}

#[test]
fn a_rule_page_adds_a_scatter() {
    use vale_app::ui::pad::rules::{
        ROTATION_VARIATION, SCATTER, SIZE, SIZE_VARIATION, SPACING, SYMBOL, TINT,
    };
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        add_test_symbols(&mut h);
        let land = vector(&h, "Land");
        let scatter = |h: &Pad| rules(h, land)[0].scatter().cloned();
        open_rule(&mut h, "Land", "Default");
        scroll_to_control(&mut h, SCATTER);
        assert!(control(&h, SPACING).is_none(), "{what}");

        // The switch opens the symbol page, and the back button adds no scatter.
        tap(&mut h, SCATTER);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(scatter(&h).is_none(), "{what}");
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert!(scatter(&h).is_none(), "{what}");
        scroll_to_control(&mut h, SCATTER);
        assert!(control(&h, SPACING).is_none(), "{what}");

        // A pick adds the scatter.
        tap(&mut h, SCATTER);
        check_tiles(&h, &what);
        tap(&mut h, "tree");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        let s = scatter(&h).unwrap_or_else(|| panic!("{what}: no scatter"));
        assert_eq!(s.symbol, "tree", "{what}");
        assert_eq!((s.size.fallback, s.spacing.fallback), (8.0, 10.0), "{what}");
        assert!(s.tint.is_none(), "{what}");

        scroll_to_control(&mut h, SYMBOL);
        tap(&mut h, SYMBOL);
        tap(&mut h, "pine");
        assert_eq!(scatter(&h).unwrap().symbol, "pine", "{what}");

        set_number(&mut h, SPACING, "50");
        let s = scatter(&h).unwrap();
        let spacing = s.spacing.fallback;
        assert!(spacing > 10.0 && spacing <= 100.0, "{what}: {spacing}");
        assert!(spacing >= s.size.fallback, "{what}");

        // A larger size pushes the spacing up with it.
        set_number(&mut h, SIZE, "30");
        let s = scatter(&h).unwrap();
        assert!(s.size.fallback > 8.0 && s.size.fallback <= 48.0, "{what}");
        assert!(s.spacing.fallback >= s.size.fallback, "{what}");

        drag_right(&mut h, SIZE_VARIATION);
        drag_right(&mut h, ROTATION_VARIATION);
        let s = scatter(&h).unwrap();
        assert!(s.size_jitter > 0.2 && s.size_jitter <= 0.5, "{what}");
        assert!(
            s.rotation_jitter > 0.0 && s.rotation_jitter <= 180.0,
            "{what}"
        );
        scroll_to_control(&mut h, TINT);
        check_controls(&h, &what);
        screenshot::save(&mut h, &format!("pad-scatter-{}", size.0));

        scroll_to_control(&mut h, SCATTER);
        tap(&mut h, SCATTER);
        assert!(scatter(&h).is_none(), "{what}");
        assert!(rules(&h, land)[0].fill().is_some(), "{what}");
    }
}

#[test]
fn drag_moves_a_group_by_its_frame() {
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, 'Pop ' || pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let frame = lay.rect_of(&[1]).unwrap();
    let edge = pos2(frame.right() - 2.0, frame.center().y);
    long_press_drag(&mut h, edge, stop(&lay, &[], 0), None);
    assert_eq!(label_text(&h, places), "concat('Pop ' || pop_max, name)");
}

#[test]
fn drag_cancels_outside_field() {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    let below = control(&h, LABEL_TEXT).unwrap().center_bottom() + vec2(0.0, 80.0);
    long_press_drag(&mut h, pop, below, None);
    assert_eq!(label_text(&h, places), text);
}

#[test]
fn tap_on_expression_chip_opens_edit_menu() {
    use vale_app::ui::pad::widgets::CUT;
    let _clipboard = one_clipboard_test();
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, pop_max * 2, pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let brk = lay.rect_of(&[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, brk, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, brk, None);
    h.run_steps(3);
    tap(&mut h, CUT);
    assert_eq!(label_text(&h, places), "concat(name, pop_max)");
}

#[test]
fn decimal_places_write_round() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "pop_max");
    let plus = format!("Increase {DECIMAL_PLACES}");
    tap(&mut h, &plus);
    assert_eq!(label_text(&h, places), "round(pop_max)");
    tap(&mut h, &plus);
    assert_eq!(label_text(&h, places), "round(pop_max, 1)");
    screenshot::save(&mut h, "pad-label-text-popover");
    tap(&mut h, &format!("Decrease {DECIMAL_PLACES}"));
    tap(&mut h, &format!("Decrease {DECIMAL_PLACES}"));
    assert_eq!(label_text(&h, places), "pop_max");
}

#[test]
fn with_many_features_an_edit_of_a_field_sets_it_in_each_feature_in_one_undo_step() {
    use vale_store::{Field, FieldType, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    let project = &mut h.state_mut().doc.project;
    assert!(project.add_field(id, Field::new("size", FieldType::Text)));
    for (f, name) in [(picks.point, "Avalon"), (picks.second, "Brook")] {
        let values = [
            ("name".to_owned(), Value::Text(name.into())),
            ("size".to_owned(), Value::Text("small".into())),
        ];
        assert!(project.set_attributes(id, f.uuid, values));
    }
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    // A field with different values is empty and shows "Mixed".
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.features.len(), 2);
    assert_eq!(
        (form.fields[0].text.as_str(), form.fields[0].mixed),
        ("", true)
    );
    assert_eq!(
        (form.fields[1].text.as_str(), form.fields[1].mixed),
        ("small", false)
    );
    let mixed = painted_shapes(&h).iter().any(|shape| match shape {
        egui::Shape::Text(text) => text.galley.text() == select::MIXED,
        _ => false,
    });
    assert!(mixed);
    screenshot::save(&mut h, "pad-mixed-field");
    let values = |h: &Pad, name: &str| -> Vec<Value> {
        let features = line_features(h, id);
        [picks.point, picks.second]
            .iter()
            .map(|f| features.iter().find(|x| x.uuid() == f.uuid).unwrap())
            .map(|x| x.attributes[name].clone())
            .collect()
    };
    // A mixed field that loses the focus with no edit changes nothing.
    let saved = saves(&h);
    tap(&mut h, "name");
    tap(&mut h, "size");
    assert_eq!(saves(&h), saved);
    let names = [Value::Text("Avalon".into()), Value::Text("Brook".into())];
    assert_eq!(values(&h, "name"), names);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Camelot".into()));
    h.run_steps(2);
    tap(&mut h, "size");
    assert_eq!(saves(&h), saved + 1);
    assert_eq!(values(&h, "name"), vec![Value::Text("Camelot".into()); 2]);
    assert_eq!(values(&h, "size"), vec![Value::Text("small".into()); 2]);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(values(&h, "name"), names);
}

#[test]
fn after_an_edit_a_tap_on_another_feature_puts_the_focus_in_the_same_field() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    pen_tap_at(&mut h, at);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Avalon".into()));
    h.run_steps(2);
    let name = |h: &Pad, f: FeatureRef| {
        let features = line_features(h, id);
        let feature = features.iter().find(|x| x.uuid() == f.uuid).unwrap();
        feature.attributes["name"].clone()
    };
    for (f, text) in [(picks.second, "Lyonesse"), (picks.point, "Ys")] {
        let [lon, lat] = if f == picks.point {
            [0.0, 0.0]
        } else {
            [-2.0, 2.0]
        };
        let at = screen_at(&h, lon, lat);
        pen_tap_at(&mut h, at);
        assert_eq!(selection(&h), [f]);
        assert!(h.ctx.memory(|m| m.focused()).is_some(), "{text}");
        h.event(egui::Event::Text(text.into()));
        h.run_steps(2);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(name(&h, picks.second), Value::Text("Lyonesse".into()));
    assert_eq!(name(&h, picks.point), Value::Text("AvalonYs".into()));
    // An empty selection ends the run of edits.
    tap(&mut h, DESELECT);
    let at = screen_at(&h, -2.0, 2.0);
    pen_tap_at(&mut h, at);
    assert!(no_keyboard(&h));
}

#[test]
fn the_apply_mask_switches_of_a_rule_show_only_with_a_mask_and_undo() {
    use vale_app::ui::pad::rules::{FILL_MASK, STROKE_COLOR, STROKE_MASK};
    use vale_style::Mask;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let land = vector(&h, "Land");
        let height = vector(&h, "Height");
        let rule = |h: &Pad| rules(h, land)[0].clone();
        open_rule(&mut h, "Land", "Default");
        // With no mask, the rule has no switch.
        scroll_to_control(&mut h, STROKE_COLOR);
        assert!(control(&h, STROKE_MASK).is_none(), "{what}");
        assert!(control(&h, FILL_MASK).is_none(), "{what}");

        let entry = h.state_mut().doc.entry_mut(land).unwrap();
        entry.style.style.mask = Some(Mask::land(height));
        h.state_mut().touch();
        save_frames(&mut h);
        assert_eq!(rule(&h).stroke_applies_mask(), Some(true), "{what}");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");

        scroll_to_control(&mut h, STROKE_MASK);
        let row = control(&h, STROKE_MASK).unwrap();
        assert!(row.height() >= 44.0, "{what}: {row:?}");
        screenshot::save(&mut h, &format!("pad-apply-mask-{}", size.0));
        finger_tap(&mut h, row.center());
        save_frames(&mut h);
        assert_eq!(rule(&h).stroke_applies_mask(), Some(false), "{what}");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");

        scroll_to_control(&mut h, FILL_MASK);
        tap(&mut h, FILL_MASK);
        save_frames(&mut h);
        assert_eq!(rule(&h).fill_applies_mask(), Some(false), "{what}");

        tap(&mut h, "Undo");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");
        assert_eq!(rule(&h).stroke_applies_mask(), Some(false), "{what}");
        tap(&mut h, "Undo");
        assert_eq!(rule(&h).stroke_applies_mask(), Some(true), "{what}");
    }
}

#[test]
fn the_apply_mask_switch_of_selected_rules_sets_each_rule() {
    use vale_app::ui::pad::rules::{EDIT_RULES, STROKE_MASK};
    use vale_style::Mask;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let height = vector(&h, "Height");
    let entry = h.state_mut().doc.entry_mut(land).unwrap();
    let kind = vale_store::GeometryKind::Polygon;
    entry.style.add_rule(kind);
    entry.style.style.rules[1].set_stroke_applies_mask(false);
    entry.style.style.mask = Some(Mask::land(height));
    h.state_mut().touch();
    h.run_steps(2);
    let values = |h: &Pad| {
        let r = rules(h, land);
        r.iter()
            .map(|r| r.stroke_applies_mask())
            .collect::<Vec<_>>()
    };
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    h.state_mut().pad.rules.pick(land, &[0, 1]);
    h.run_steps(2);
    tap(&mut h, EDIT_RULES);
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    // A mixed value shows off, and a tap turns each stroke on.
    scroll_to_control(&mut h, STROKE_MASK);
    tap(&mut h, STROKE_MASK);
    assert_eq!(values(&h), vec![Some(true), Some(true)]);
    tap(&mut h, STROKE_MASK);
    assert_eq!(values(&h), vec![Some(false), Some(false)]);
}

#[test]
fn the_search_of_the_toolbox_filters_the_tiles() {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    use vale_app::ui::pad::toolbox::{NO_MATCH, SEARCH};
    let mut h = empty_pad(BOARDS[1]);
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    assert!(control(&h, SEARCH).is_some());
    assert!(h.query_by_label("Polygonize").is_some());
    h.state_mut().pad.toolbox.search = "orient".into();
    h.run_steps(2);
    assert!(control(&h, ORIENT_DOWNHILL).is_some());
    assert!(h.query_by_label("Polygonize").is_none());
    assert!(h.query_by_label("Clip").is_none());
    h.state_mut().pad.toolbox.search = "xyz".into();
    h.run_steps(2);
    assert!(h.query_by_label(NO_MATCH).is_some());
}

#[test]
fn a_line_rule_takes_its_width_from_an_expression() {
    use vale_app::ui::pad::rules::{STROKE_WIDTH, WIDTH_EXPRESSION, WIDTH_FROM_EXPRESSION};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let text = |h: &Pad| {
        rules(h, rivers)[0]
            .stroke_width_expression()
            .map(str::to_owned)
    };
    open_rule(&mut h, "Rivers", "Default");
    assert!(control(&h, WIDTH_EXPRESSION).is_none());
    scroll_to_control(&mut h, WIDTH_FROM_EXPRESSION);
    tap(&mut h, WIDTH_FROM_EXPRESSION);
    // The switch starts with the width of the stepper.
    let width = rules(&h, rivers)[0].stroke().unwrap().width;
    assert_eq!(text(&h), Some(width.to_string()));
    scroll_to_control(&mut h, WIDTH_EXPRESSION);
    check_controls(&h, "the rule page with a width expression");
    screenshot::save(&mut h, "pad-width-expression");
    type_text(&mut h, WIDTH_EXPRESSION, "sqrt(flow('Height')) / 50");
    assert_eq!(text(&h).as_deref(), Some("sqrt(flow('Height')) / 50"));
    // The stepper sets the width where the expression gives no value.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert_eq!(text(&h).as_deref(), Some("sqrt(flow('Height')) / 50"));
    scroll_to_control(&mut h, WIDTH_FROM_EXPRESSION);
    tap(&mut h, WIDTH_FROM_EXPRESSION);
    assert_eq!(text(&h), None);
    assert!(control(&h, WIDTH_EXPRESSION).is_none());
}

#[test]
fn a_rule_page_sets_the_flow_line_type_and_its_smallest_width() {
    use vale_app::ui::pad::rules::{FLOW, FLOW_MIN, FLOW_NEEDS_HEIGHT, TAPER};
    use vale_style::StrokeKind;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
        open_rule(&mut h, "Rivers", "Default");
        assert!(control(&h, FLOW_MIN).is_none(), "{what}");
        scroll_to_control(&mut h, FLOW);
        tap(&mut h, FLOW);
        assert_eq!(kind(&h), StrokeKind::flow(), "{what}");
        drag_right(&mut h, FLOW_MIN);
        let StrokeKind::Flow { min } = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(min > StrokeKind::FLOW_MIN && min <= 1.0, "{what}: {min}");
        // The world has a height layer, so no hint shows.
        assert!(h.query_by_label(FLOW_NEEDS_HEIGHT).is_none(), "{what}");
        check_controls(&h, &format!("{what} with a flow"));
        screenshot::save(&mut h, &format!("pad-flow-{}", size.0));
        // Another line type takes the slider away.
        scroll_to_control(&mut h, TAPER);
        tap(&mut h, TAPER);
        assert!(control(&h, FLOW_MIN).is_none(), "{what}");
    }
    // A polygon layer has no Flow.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Land", "Default");
    assert!(control(&h, FLOW).is_none());
    // With no height layer, a hint shows.
    let mut h = empty_pad(BOARDS[1]);
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    assert!(h.query_by_label(FLOW_NEEDS_HEIGHT).is_some());
}

#[test]
fn selected_rules_take_one_dash_pattern() {
    use vale_app::ui::pad::rules::{DASHED, DOTTED, LENGTHS, PATTERN, ROUND};
    use vale_store::GeometryKind;
    use vale_style::{DashPattern, StrokeKind};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let entry = h.state_mut().doc.entry_mut(rivers).unwrap();
    entry.style.add_rule(GeometryKind::Line);
    h.state_mut().touch();
    let kinds = |h: &Pad| -> Vec<StrokeKind> {
        rules(h, rivers)
            .iter()
            .map(|r| r.stroke().unwrap().kind)
            .collect()
    };
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, "Default");
    swipe_right(&mut h, "Default");
    swipe_right(&mut h, "Rule 1");
    quick_tap(&mut h, "Rule 1");
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    scroll_to_control(&mut h, DASHED);
    tap(&mut h, DASHED);
    assert_eq!(kinds(&h), [StrokeKind::dashed(); 2]);
    scroll_to_control(&mut h, PATTERN);
    tap(&mut h, PATTERN);
    assert_eq!(h.state().pad.page, Some(Page::DashPattern(None)));
    tap(&mut h, DOTTED);
    assert_eq!(kinds(&h), [StrokeKind::Dashed(DashPattern::DOTTED); 2]);
    tap(&mut h, "Back to 2 rules");
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    // The lengths and the ends of the shared pattern show.
    scroll_to_control(&mut h, ROUND);
    // The field sets the lengths of both patterns.
    type_text(&mut h, LENGTHS, "3 1");
    let lengths = DashPattern::parse("3 1", true).unwrap();
    assert_eq!(kinds(&h), [StrokeKind::Dashed(lengths); 2]);
    check_controls(&h, "selected dash patterns");
}
