//! The select tool, the select card, and the inspector.

use crate::*;

#[test]
fn the_selectable_list_ignores_swipes_and_holds_and_a_tap_checks_a_layer() {
    use vale_app::ui::pad::selectable::{SELECTABLE, layer_row_name};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.state_mut().globe.tool = Tool::Select;
    h.run_steps(2);
    scroll_strip_to(&mut h, SELECTABLE);
    tap(&mut h, SELECTABLE);
    let row = layer_row_name("Rivers");
    let rect = control(&h, &row).unwrap();
    let checked = h.state().selectable_checked(rivers);
    for dx in [-120.0, 120.0] {
        drag(&mut h, rect.center(), rect.center() + vec2(dx, 0.0), None);
        assert_eq!(control(&h, &row), Some(rect), "{dx}");
        assert!(control(&h, "Delete Rivers").is_none(), "{dx}");
        assert_eq!(h.state().selectable_checked(rivers), checked, "{dx}");
    }
    // A hold does not lift the row.
    touch(&mut h, egui::TouchPhase::Start, rect.center(), None);
    h.run_steps(60);
    touch(&mut h, egui::TouchPhase::End, rect.center(), None);
    h.run_steps(3);
    assert_eq!(control(&h, &row), Some(rect));
    assert!(h.state().pad.selectable);
    let checked = h.state().selectable_checked(rivers);
    tap(&mut h, &row);
    assert_ne!(h.state().selectable_checked(rivers), checked);
}

#[test]
fn with_the_inspector_open_a_new_point_is_the_selection_with_no_keyboard() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(vale_app::ui::pad::POINT));
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    open_panel(&mut h, select::ATTRIBUTES);
    let before = line_features(&h, places);
    let center = h.state().globe.rect.center();
    // A finger turns the globe and places no point.
    drag(&mut h, center, center + vec2(60.0, 0.0), None);
    assert_eq!(line_features(&h, places), before);
    assert!(h.state().new_feature.is_none());

    pen_tap_at(&mut h, center);
    let after = line_features(&h, places);
    assert_eq!(after.len(), before.len() + 1);
    let new = after.last().unwrap().uuid();
    assert_eq!(
        selection(&h),
        [FeatureRef {
            layer: places,
            uuid: new
        }]
    );
    let fields = h.state().doc.project.layer(places).unwrap().field_names();
    assert!(!fields.is_empty());
    assert_eq!(form_fields(&h), fields);
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features[0].uuid,
        new
    );
    // No card opens over the canvas. The inspector is the only panel.
    let panels: Vec<Panel> = h.state().pad.panels.iter().map(|(p, _)| *p).collect();
    assert_eq!(panels, [Panel::Attributes]);
    // The inspector does not ask for a value.
    assert!(no_keyboard(&h));
    tap(&mut h, &fields[0]);
    type_in_focus(&mut h, "Avalon");
    let form = h.state().selection_form.as_ref().unwrap();
    assert!(form.fields[0].text.ends_with("Avalon"));
    // Another tool ends the edit.
    quick_tap(&mut h, "Pan");
    assert!(h.state().new_feature.is_none());
    let feature = line_features(&h, places).pop().unwrap();
    let value = feature.attributes[&fields[0]].label().unwrap_or_default();
    assert!(value.ends_with("Avalon"));
}

#[test]
fn with_the_inspector_closed_a_new_feature_gets_the_defaults_and_nothing_opens() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    let town = Value::Text("Town".into());
    assert!(
        h.state_mut()
            .doc
            .project
            .set_field_default(id, "name", town.clone())
    );
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert!(h.state().new_feature.is_none());
    assert!(h.state().pad.panels.is_empty());
    assert!(no_keyboard(&h));
    assert_eq!(line_features(&h, id)[0].attributes["name"], town);
    assert_eq!(saves(&h), saved + 1);

    // A new line also gets the default values.
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    let field = vale_store::Field {
        name: "kind".into(),
        kind: vale_store::FieldType::Text,
        default: Value::Text("River".into()),
    };
    assert!(h.state_mut().doc.project.add_field(rivers, field));
    let before = line_features(&h, rivers).len();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let lines = line_features(&h, rivers);
    assert_eq!(lines.len(), before + 1);
    let kind = &lines.last().unwrap().attributes["kind"];
    assert_eq!(*kind, Value::Text("River".into()));
    assert!(h.state().new_feature.is_none());
    assert!(h.state().pad.panels.is_empty());
    assert!(no_keyboard(&h));
}

#[test]
fn the_inspector_shows_each_field_of_a_new_point_with_its_default() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let fields = [
        ("town", FieldType::Text, Value::Text("Hamlet".into())),
        ("people", FieldType::Integer, Value::Number(7.0)),
        ("height", FieldType::Real, Value::Number(2.5)),
        ("port", FieldType::Bool, Value::Bool(false)),
    ];
    let project = &mut h.state_mut().doc.project;
    project.remove_field(id, "name");
    for (name, kind, default) in fields.clone() {
        let field = Field {
            name: name.into(),
            kind,
            default,
        };
        assert!(project.add_field(id, field));
    }
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["town", "people", "height", "port"]);
    let form = h.state().selection_form.as_ref().unwrap();
    let texts: Vec<&str> = form.fields.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(texts, ["Hamlet", "7", "2.5", "false"]);
    tap(&mut h, "town");
    // Return goes from field to field. The whole number and the true or
    // false field get new values.
    let typed = [None, Some((1, "12")), None, Some((5, "true"))];
    for edit in typed {
        assert!(h.state().new_feature.is_some());
        if let Some((old, new)) = edit {
            for _ in 0..old {
                h.key_press(egui::Key::Backspace);
            }
            type_in_focus(&mut h, new);
        }
        press_return(&mut h);
    }
    assert!(h.state().new_feature.is_none());
    let attributes = &line_features(&h, id)[0].attributes;
    assert_eq!(attributes["town"], Value::Text("Hamlet".into()));
    assert_eq!(attributes["people"], Value::Number(12.0));
    assert_eq!(attributes["height"], Value::Number(2.5));
    assert_eq!(attributes["port"], Value::Bool(true));
}

#[test]
fn a_new_line_takes_its_name_in_the_inspector_in_one_undo_step() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    let field = vale_store::Field::new("given", vale_store::FieldType::Text);
    assert!(h.state_mut().doc.project.add_field(rivers, field));
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let saved = saves(&h);
    let before = line_features(&h, rivers);
    let center = h.state().globe.rect.center();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let lines = line_features(&h, rivers);
    assert_eq!(lines.len(), before.len() + 1);
    let new = FeatureRef {
        layer: rivers,
        uuid: lines.last().unwrap().uuid(),
    };
    assert_eq!(selection(&h), [new]);
    assert_eq!(h.state().selection_form.as_ref().unwrap().features, [new]);
    assert!(h.state().new_feature.is_some());
    assert_eq!(saves(&h), saved);
    assert!(no_keyboard(&h));
    // Return goes from the first field to the last field.
    let names = form_fields(&h);
    tap(&mut h, &names[0]);
    for _ in 1..names.len() {
        press_return(&mut h);
    }
    type_in_focus(&mut h, "Avon");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    let line = line_features(&h, rivers).pop().unwrap();
    assert_eq!(line.attributes["given"], Value::Text("Avon".into()));
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
}

#[test]
fn a_stroke_that_extends_a_line_does_not_change_the_selection_or_the_inspector() {
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    let end = center + vec2(150.0, -40.0);
    line_stroke(&mut h, center + vec2(-150.0, 40.0), end);
    let first = line_features(&h, rivers).pop().unwrap().uuid();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 120.0),
        center + vec2(100.0, 140.0),
    );
    let lines = line_features(&h, rivers);
    let second = FeatureRef {
        layer: rivers,
        uuid: lines.last().unwrap().uuid(),
    };
    assert_ne!(second.uuid, first);
    assert_eq!(selection(&h), [second]);
    line_stroke(&mut h, end + vec2(4.0, 3.0), end + vec2(60.0, 80.0));
    let extended = line_features(&h, rivers);
    assert_eq!(extended.len(), lines.len());
    let line = |features: &[vale_store::Feature]| {
        let feature = features.iter().find(|f| f.uuid() == first).unwrap();
        feature.geometry.clone()
    };
    assert_ne!(line(&extended), line(&lines));
    assert_eq!(selection(&h), [second]);
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features,
        [second]
    );
    assert!(h.state().new_feature.is_none());
}

#[test]
fn a_new_point_is_not_under_the_inspector_or_the_keyboard() {
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let id = new_point_layer(&mut h);
        open_panel(&mut h, select::ATTRIBUTES);
        let inspector = panel(&h, Panel::Attributes).expect("no panel");
        let rect = h.state().globe.rect;
        let keyboard = vale_app::ui::new_feature::keyboard_top(rect);
        // With "Focus new features", each new point has the keyboard.
        tap(&mut h, select::FOCUS_NEW);
        // A point low on the screen is under the keyboard. A point next to
        // the panel is too near it.
        let near = pos2(inspector.left() - 6.0, rect.center().y);
        let low = pos2(rect.center().x, keyboard + 20.0);
        for at in [low, near] {
            pen_tap_at(&mut h, at);
            h.run_steps(2);
            let pos = last_point(&h, id);
            assert!(!inspector.expand(20.0).contains(pos), "{what}: {pos:?}");
            assert!(pos.y < keyboard, "{what}: {pos:?}");
        }
    }
}

#[test]
fn the_selection_shows_in_each_tool() {
    use vale_app::ui::pad::MEASURE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    h.state_mut().feature_selection = vec![picks.polygon];
    h.run_steps(2);
    // The wide gray line on the outline.
    let highlight = |h: &Pad| {
        painted_shapes(h).iter().any(|s| {
            matches!(s, egui::Shape::Path(p)
                if p.stroke.width == 3.0
                    && p.stroke.color == egui::epaint::ColorMode::Solid(theme::OUTLINE))
        })
    };
    assert!(highlight(&h), "the Select tool");
    for name in [VECTOR, "Pan", MEASURE] {
        quick_tap(&mut h, name);
        assert_eq!(h.state().feature_selection, vec![picks.polygon], "{name}");
        assert!(highlight(&h), "{name}");
    }
}

#[test]
fn the_context_strip_has_deselect_in_each_tool_while_features_are_selected() {
    use vale_app::ui::pad::{DESELECT, MEASURE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        select_layer(&mut h, picks.polygon.layer);
        // With no selection, there is no Deselect, and Move has no context
        // strip.
        assert!(control(&h, DESELECT).is_none(), "{what}");
        quick_tap(&mut h, "Pan");
        let r = h.state().pad.rects.unwrap();
        let tools_only = 12.0 + TOOLS as f32 * 44.0 + 0.5;
        assert!(
            r.brush.is_none() && (r.row || r.column_content <= tools_only),
            "{what}"
        );
        for name in [select::TOOL, "Pan", VECTOR, MEASURE] {
            quick_tap(&mut h, name);
            h.state_mut().feature_selection = vec![picks.polygon];
            h.run_steps(2);
            assert!(control(&h, DESELECT).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: Deselect in {name}"));
        }
        quick_tap(&mut h, VECTOR);
        tap(&mut h, DESELECT);
        assert!(h.state().feature_selection.is_empty(), "{what}");
        assert!(control(&h, DESELECT).is_none(), "{what}");
        assert_eq!(h.state().globe.tool, Tool::Polygon, "{what}");
    }
}

#[test]
fn a_finger_tap_selects_a_small_point_a_line_and_a_polygon_in_each_view() {
    for view in WORLD_VIEWS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(view, dir.path());
        let point = screen_at(&h, 0.0, 0.0);
        // A finger reaches farther than a pen.
        let off = point + vec2(18.0, 0.0);
        pen_tap_at(&mut h, off);
        assert_eq!(selection(&h), [], "{view:?}");
        finger_tap_at(&mut h, off);
        assert_eq!(selection(&h), [picks.point], "{view:?}");
        // A tap selects in the selected layer only.
        let line = screen_at(&h, 2.0, 10.0) - vec2(0.0, 10.0);
        finger_tap_at(&mut h, line);
        assert_eq!(selection(&h), [], "{view:?}");
        select_layer(&mut h, picks.line.layer);
        finger_tap_at(&mut h, line);
        assert_eq!(selection(&h), [picks.line], "{view:?}");
        // Another layer clears the selection.
        select_layer(&mut h, picks.polygon.layer);
        assert_eq!(selection(&h), [], "{view:?}");
        let inside = screen_at(&h, -2.0, -18.0);
        finger_tap_at(&mut h, inside);
        assert_eq!(selection(&h), [picks.polygon], "{view:?}");
        // A tap on empty ground clears the selection.
        let empty = screen_at(&h, 30.0, 0.0);
        finger_tap_at(&mut h, empty);
        assert_eq!(selection(&h), [], "{view:?}");
    }
}

#[test]
fn a_selection_opens_no_card_over_the_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    assert_eq!(selection(&h), [picks.point]);
    assert!(h.state().pad.panels.is_empty());
    assert!(h.state().selection_form.is_none());
    assert!(control(&h, "name").is_none());
    assert!(control(&h, SHOW_IN_TABLE).is_none());
    // The one control of the selection is in the card below the strip.
    let card = context_card(&h);
    assert!(card.contains_rect(control(&h, select::DELETE).unwrap()));
}

#[test]
fn the_select_card_has_delete_selection_and_it_is_off_with_no_selection() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    assert!(disabled(&h, select::DELETE));
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(!disabled(&h, select::DELETE));
    check_controls(&h, "the card of the Select tool");
    let saved = saves(&h);
    tap(&mut h, select::DELETE);
    assert_eq!(saves(&h), saved + 1);
    assert!(line_features(&h, picks.point.layer).is_empty());
    assert_eq!(line_features(&h, picks.line.layer).len(), 1);
    assert_eq!(selection(&h), []);
    assert!(disabled(&h, select::DELETE));
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
    // The other tools have no Delete selection.
    quick_tap(&mut h, "Pan");
    assert!(h.query_by_label(select::DELETE).is_none());
}

#[test]
fn merge_does_not_ask_when_the_features_have_the_same_attributes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    set_ranks(&mut h, &picks, [3.0, 3.0]);
    h.state_mut()
        .set_feature_selection(vec![picks.second, picks.point]);
    h.run_steps(2);
    let saved = saves(&h);
    tap(&mut h, select::MERGE);
    assert!(!h.state().merging);
    assert!(control(&h, select::MERGE_TITLE).is_none());
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features.len(), 1);
    // The two points are of one size, so the first in the draw order stays.
    assert_eq!(features[0].uuid(), picks.point.uuid);
    assert_eq!(
        features[0].attributes.get("rank"),
        Some(&vale_store::Value::Number(3.0))
    );
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
}

#[test]
fn the_attributes_button_opens_and_closes_the_inspector_and_it_stays_open_in_each_tool() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let open = |h: &Pad| panel(h, Panel::Attributes).is_some();
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(open(&h));
    assert!(h.state().pad.is_open(Panel::Attributes));
    check_controls(&h, "the Attributes panel");
    // Select.
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    assert!(open(&h));
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features,
        [picks.point]
    );
    // Draw: the line tool draws a line.
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
    let lines = line_features(&h, picks.line.layer).len();
    let (from, to) = (screen_at(&h, -6.0, -4.0), screen_at(&h, 6.0, -4.0));
    drag(&mut h, from, to, Some(0.5));
    h.run_steps(4);
    assert_eq!(line_features(&h, picks.line.layer).len(), lines + 1);
    assert!(open(&h));
    // Paint: the brush paints the height layer.
    let raster = h.state().doc.project.rasters()[0].id;
    let layers = h.state().doc.project.layers();
    let height = layers.iter().find(|l| l.kind == LayerKind::Raster(raster));
    let height = height.unwrap().id;
    h.state_mut().doc.project.set_layer_visible(height, true);
    h.state_mut().select(Some(LayerRef::Raster(raster)));
    h.run_steps(2);
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    drag(&mut h, from, to, Some(0.5));
    assert!(open(&h));
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(!open(&h));
}

#[test]
fn with_one_feature_the_inspector_edits_each_attribute_in_one_undo_step() {
    use vale_store::{Field, FieldType, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    // A new point layer has a name field.
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.features, [picks.point]);
    let names: Vec<_> = form.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["name", "people"]);
    let saved = saves(&h);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Avalon".into()));
    h.run_steps(2);
    // The change is one undo step when the field loses the focus.
    assert_eq!(saves(&h), saved);
    tap(&mut h, "people");
    assert_eq!(saves(&h), saved + 1);
    let attributes = |h: &Pad| line_features(h, id)[0].attributes.clone();
    assert_eq!(attributes(&h)["name"], Value::Text("Avalon".into()));
    // A value that is not of the field type has the warning color, and it
    // does not go in the feature.
    h.event(egui::Event::Text("many".into()));
    h.run_steps(2);
    let warned = painted_shapes(&h).iter().any(|shape| match shape {
        egui::Shape::Text(text) => {
            text.galley.text() == "many"
                && text
                    .galley
                    .job
                    .sections
                    .iter()
                    .all(|s| s.format.color == theme::WARN)
        }
        _ => false,
    });
    assert!(warned);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(saves(&h), saved + 1);
    assert_eq!(attributes(&h)["people"], Value::Null);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(attributes(&h)["name"], Value::Null);
    let form = h.state().selection_form.as_ref().unwrap();
    assert_eq!(form.fields[0].text, "");
}

#[test]
fn the_inspector_shows_the_count_of_a_selection_and_an_empty_state() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = select_pad(WorldView::Globe, dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(h.query_by_label(select::NO_SELECTION).is_some());
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(h.query_by_label(&select::title(2)).is_some());
    assert!(h.query_by_label(select::NO_SELECTION).is_none());
    assert!(control(&h, "name").is_some());
    tap(&mut h, DESELECT);
    assert!(h.query_by_label(select::NO_SELECTION).is_some());
}

#[test]
fn below_600_points_the_inspector_is_a_sheet() {
    for size in BOARDS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, _) = select_pad(WorldView::Globe, dir.path());
        h.set_size(vec2(size.0, size.1));
        h.run_steps(3);
        open_panel(&mut h, select::ATTRIBUTES);
        let rects = h.state().pad.rects.unwrap();
        let rect = panel(&h, Panel::Attributes).expect("no panel");
        if size.0 < 600.0 {
            assert_eq!(rect, sheet_panel(&rects), "{size:?}");
        } else {
            assert!(rects.sheet.is_none(), "{size:?}");
            assert_eq!(rect.right(), rects.dock.right(), "{size:?}");
        }
        check_controls(&h, &format!("{size:?}: Attributes"));
    }
}

#[test]
fn on_the_outer_screen_of_iphone_duo_the_inspector_fits_with_the_keyboard_up() {
    for (pose, size, safe, camera) in DUO_OUTER {
        let mut h = duo_outer(size, safe, camera, false);
        h.state_mut().pad.close(Panel::Layers);
        h.run_steps(2);
        let places = vector(&h, "Places");
        h.state_mut().select(Some(LayerRef::Vector(places)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        h.state_mut().globe.snap.on = false;
        open_panel(&mut h, select::ATTRIBUTES);
        // The point goes above the sheet of the inspector.
        let center = h.state().globe.rect.center();
        let rects = h.state().pad.rects.unwrap();
        let at = (rects.sheet).map_or(center, |s| {
            pos2(center.x, (rects.column_top + s.top()) / 2.0)
        });
        pen_tap_at(&mut h, at);
        // On a compact screen, the point has a card. Add makes the point
        // the selection of the inspector.
        if control(&h, vale_app::ui::pad::point_card::ADD).is_some() {
            tap(&mut h, vale_app::ui::pad::point_card::ADD);
            h.run_steps(2);
            // The sheet of the inspector opens at half the height.
            h.state_mut().pad.sheet.offset = 0.0;
            h.run_steps(2);
        }
        let screen = h.state().pad.rects.unwrap().screen;
        let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
        assert!(
            panel(&h, Panel::Attributes).is_some(),
            "{pose}: no inspector"
        );
        // The lowest field that shows is under the keyboard.
        let fields = h.state().doc.project.layer(places).unwrap().field_names();
        let last = (fields.iter())
            .filter_map(|f| Some((f.clone(), control(&h, f)?)))
            .max_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom()))
            .map(|(f, _)| f)
            .unwrap_or_else(|| {
                let names: Vec<_> = h
                    .state()
                    .pad
                    .controls
                    .iter()
                    .map(|c| c.name.clone())
                    .collect();
                panic!(
                    "{pose}: no field in {names:?}, selection {:?}",
                    h.state().feature_selection.len()
                )
            });
        let field = control(&h, &last).unwrap();
        assert!(
            field.bottom() > keyboard,
            "{pose}: {field:?} above {keyboard}"
        );
        tap(&mut h, &last);
        // The sheet rises to its full height, and then the panel scrolls.
        h.run_steps(3);
        assert!(!no_keyboard(&h), "{pose}");
        let field = control(&h, &last).expect("no field");
        assert!(
            field.bottom() <= keyboard,
            "{pose}: {field:?} below {keyboard}"
        );
        check_duo_controls(&h, safe, Some(camera), pose);
    }
}
