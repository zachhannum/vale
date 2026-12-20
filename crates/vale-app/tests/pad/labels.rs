//! The label bar and its chips.

use crate::*;

#[test]
fn a_rename_of_the_label_field_keeps_the_labels() {
    use vale_app::pipeline::{Pipeline, Quality, fonts};
    use vale_app::ui::pad::fields::FIELD_NAME;
    let placed = |doc: &Document| {
        let mut fonts = fonts().unwrap();
        let mut pipeline = Pipeline::new();
        let composed = pipeline.compose(doc, (1280.0, 800.0), &mut fonts, Quality::Final);
        composed.unwrap().labels.placed
    };
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let before = placed(&h.state().doc);
    assert!(before > 0);
    let index = h.state().doc.layer(places).unwrap().field_index("name");
    open_panel(&mut h, "Layers");
    h.state_mut().pad.layer = Some(LayerRef::Vector(places));
    h.state_mut().pad.page = Some(Page::Field(index.unwrap()));
    h.run_steps(2);
    type_text(&mut h, FIELD_NAME, "title");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let doc = &h.state().doc;
    assert!(doc.layer(places).unwrap().field("title").is_some());
    let label = &doc.entry(places).unwrap().style.label;
    assert_eq!(label.text, "title");
    assert_eq!(placed(doc), before);
    // A rename of the priority field keeps it too.
    let doc = &mut h.state_mut().doc;
    assert!(doc.rename_field(places, "pop_max", "people"));
    let label = &doc.entry(places).unwrap().style.label;
    assert_eq!(label.priority_field.as_deref(), Some("people"));
}

#[test]
fn bar_inserts_field_chip() {
    use vale_app::ui::pad::label_text::{GROUP, LINE_BREAK, insert_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = open_label_text(&mut h);
        assert_eq!(label_text(&h, places), "name", "{what}");
        assert!(control(&h, GROUP).is_some(), "{what}");
        assert!(control(&h, LINE_BREAK).is_some(), "{what}");
        tap_bar(&mut h, &insert_name("adm0name"));
        assert_eq!(label_text(&h, places), "concat(name, adm0name)", "{what}");
        screenshot::save(&mut h, &format!("pad-label-text-bar-{}", size.0));
        tap(&mut h, "Back to Places");
        assert_eq!(h.state().pad.page, None, "{what}");
    }
}

#[test]
fn the_label_bar_inserts_length_and_its_popover_sets_the_unit() {
    use vale_app::ui::pad::chip_popover::UNIT_ROW;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, insert_name};
    // Polygon layers have no labels, so the test uses the lines of Rivers.
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, LABEL_TEXT);
    tap(&mut h, LABEL_TEXT);
    assert_eq!(h.state().pad.page, Some(Page::LabelText));
    let at = control(&h, LABEL_TEXT).unwrap().right_bottom() - vec2(16.0, 8.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    // A line layer has no Area chip.
    assert!(control(&h, &insert_name("Area")).is_none());
    tap_bar(&mut h, &insert_name("Length"));
    let text = "format_number(line_length('km'), 0)";
    assert_eq!(label_text(&h, rivers), text);
    let lay = label_layout(&h, text);
    let chip = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, chip, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, chip, None);
    h.run_steps(3);
    // The Unit row shows each unit of a length.
    for unit in ["km", "mi", "m"] {
        assert!(control(&h, unit).is_some(), "{UNIT_ROW}: {unit}");
    }
    screenshot::save(&mut h, "pad-label-text-measure");
    tap(&mut h, "mi");
    assert_eq!(
        label_text(&h, rivers),
        "format_number(line_length('mi'), 0)"
    );
}

#[test]
fn the_label_bar_inserts_a_raster_chip_and_its_popover_sets_the_stat() {
    use vale_app::ui::pad::chip_popover::STAT_ROW;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, insert_name};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, LABEL_TEXT);
    tap(&mut h, LABEL_TEXT);
    assert_eq!(h.state().pad.page, Some(Page::LabelText));
    let at = control(&h, LABEL_TEXT).unwrap().right_bottom() - vec2(16.0, 8.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    tap_bar(&mut h, &insert_name("Height"));
    let text = "format_number(raster('Height'), 0)";
    assert_eq!(label_text(&h, rivers), text);
    let lay = label_layout(&h, text);
    let chip = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, chip, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, chip, None);
    h.run_steps(3);
    // The Stat row shows each stat.
    for stat in ["Mean", "Min", "Max"] {
        assert!(control(&h, stat).is_some(), "{STAT_ROW}: {stat}");
    }
    tap(&mut h, "Max");
    assert_eq!(
        label_text(&h, rivers),
        "format_number(raster('Height', 'max'), 0)"
    );
}

#[test]
fn typed_text_stays_text() {
    let mut h = pad(BOARDS[0]);
    let places = open_label_text(&mut h);
    h.event(egui::Event::Text(" km".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(name, ' km')");
    // A word that is the name of a field stays text.
    h.event(egui::Event::Text(" name".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(name, ' km name')");
}

#[test]
fn group_writes_optional_text() {
    use vale_app::ui::pad::label_text::{GROUP, LINE_BREAK, insert_name};
    let mut h = pad(BOARDS[0]);
    let places = open_label_text(&mut h);
    tap_bar(&mut h, LINE_BREAK);
    assert_eq!(label_text(&h, places), "concat(name, '\n')");
    h.event(egui::Event::Text("Pop ".into()));
    h.run_steps(2);
    tap_bar(&mut h, &insert_name("pop_max"));
    tap_bar(&mut h, GROUP);
    assert_eq!(
        label_text(&h, places),
        "concat(name, '\n', 'Pop ' || pop_max)"
    );
    screenshot::save(&mut h, "pad-label-text-group");
}

#[test]
fn label_preview_has_no_marker() {
    fn visit(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut h = pad(BOARDS[0]);
    open_label_text(&mut h);
    let area = h.get_by_label("Vatican City").rect();
    let mut shapes = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut shapes);
    }
    let inside = |s: &egui::Shape| area.intersects(s.visual_bounding_rect());
    let circles = (shapes.iter()).filter(|s| inside(s) && matches!(s, egui::Shape::Circle(_)));
    assert_eq!(circles.count(), 0);
    // The label is a picture in the look of the labels.
    let picture = (shapes.iter()).filter(|s| inside(s)).any(|s| match s {
        egui::Shape::Mesh(m) => m.texture_id != egui::TextureId::default(),
        _ => false,
    });
    assert!(picture);
    screenshot::save(&mut h, "pad-label-preview");
}

#[test]
fn manual_label_text_boxes() {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let text = "concat(upper(name), '\n', 'Pop ' || round(pop_max / 1000, 1) || ' k', ' ', \
                'Rank ' || scalerank, ' ', max(abs(pop_min - pop_max), 2 * scalerank))";
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        let places = vector(&h, "Places");
        h.state_mut()
            .doc
            .entry_mut(places)
            .unwrap()
            .style
            .label
            .text = text.into();
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        scroll_to_control(&mut h, LABEL_TEXT);
        tap(&mut h, LABEL_TEXT);
        h.run_steps(2);
        screenshot::save(&mut h, &format!("pad-label-text-boxes-{}", size.0));
    }
}

#[test]
fn manual_value_boxes() {
    use vale_app::ui::pad::classify::EXPRESSION;
    let text = "max(abs(pop_min - pop_max), round(scalerank / 2, 1), floor(abs(pop_other))) ";
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_classify(&mut h, "Places");
        scroll_to_control(&mut h, EXPRESSION);
        type_text(&mut h, EXPRESSION, text);
        screenshot::save(&mut h, &format!("pad-value-boxes-focus-{}", size.0));
        // A tap on the title of the field takes the focus away.
        let at = control(&h, EXPRESSION).unwrap().left_top() - vec2(0.0, 24.0);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(3);
        screenshot::save(&mut h, &format!("pad-value-boxes-{}", size.0));
    }
}

#[test]
fn blocks_and_code_edit_one_text() {
    use vale_app::ui::pad::label_text::{BLOCKS, CODE, LABEL_TEXT};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    // Text in a form that Blocks would write in another way.
    let odd = "concat(name,'  x')";
    h.state_mut()
        .doc
        .entry_mut(places)
        .unwrap()
        .style
        .label
        .text = odd.into();
    open_label_text(&mut h);
    // Blocks do not write text that the user does not edit.
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(label_text(&h, places), odd);
    tap(&mut h, CODE);
    let code = format!("{LABEL_TEXT} code");
    assert!(control(&h, &code).is_some());
    type_text(&mut h, &code, "upper(name)");
    assert_eq!(label_text(&h, places), "upper(name)");
    tap(&mut h, BLOCKS);
    assert!(control(&h, &code).is_none());
    tap(&mut h, LABEL_TEXT);
    h.event(egui::Event::Text("!".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(upper(name), '!')");
}

#[test]
fn long_press_drags_chip_to_new_place() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', round(pop_max, 1))";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    long_press_drag(&mut h, pop, stop(&lay, &[], 0), Some("pad-label-text-drag"));
    assert_eq!(
        label_text(&h, places),
        "concat(round(pop_max, 1), name, ' ')"
    );
    // The long press does not open the popover, and the keyboard stays.
    assert!(control(&h, &format!("Increase {DECIMAL_PLACES}")).is_none());
    assert!(h.output().platform_output.ime.is_some());
}

#[test]
fn drag_into_group_moves_chip_inside() {
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, 'Pop ' || pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let name = lay.rect_of(&[0]).unwrap().center();
    long_press_drag(&mut h, name, stop(&lay, &[1], 0), None);
    assert_eq!(label_text(&h, places), "name || 'Pop ' || pop_max");
}

#[test]
fn tap_still_opens_popover() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    assert!(control(&h, &format!("Increase {DECIMAL_PLACES}")).is_some());
    assert_eq!(label_text(&h, places), text);
}

#[test]
fn label_field_and_popover_stay_above_bar() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, bar_top};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_chip(&mut h, "pop_max");
        let floor = bar_top(&h.ctx);
        let field = control(&h, LABEL_TEXT).unwrap();
        assert!(field.bottom() <= floor, "{what}: {field:?} {floor}");
        let plus = control(&h, &format!("Increase {DECIMAL_PLACES}"));
        assert!(plus.unwrap().bottom() <= floor, "{what}");
    }
}

#[test]
fn thousands_separator_writes_format_number() {
    use vale_app::ui::pad::chip_popover::THOUSANDS;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "pop_max");
    tap(&mut h, THOUSANDS);
    assert_eq!(label_text(&h, places), "format_number(pop_max, 0)");
}

#[test]
fn case_writes_upper() {
    use vale_app::ui::pad::chip_popover::CASES;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "concat(name, ' x')");
    tap(&mut h, CASES[1]);
    assert_eq!(label_text(&h, places), "concat(upper(name), ' x')");
}

#[test]
fn when_empty_uses_another_field() {
    use vale_app::ui::pad::chip_popover::{WHEN_EMPTY, use_field};
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "name");
    tap(&mut h, WHEN_EMPTY);
    tap_in_popover(&mut h, &use_field("adm0name"));
    assert_eq!(label_text(&h, places), "coalesce(name, adm0name)");
}

#[test]
fn remove_field_deletes_chip() {
    use vale_app::ui::pad::chip_popover::REMOVE_FIELD;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "concat(name, ' x')");
    tap_in_popover(&mut h, REMOVE_FIELD);
    assert_eq!(label_text(&h, places), "' x'");
    assert!(control(&h, REMOVE_FIELD).is_none());
}

#[test]
fn a_tap_on_the_label_of_a_slider_pins_it_to_the_strip() {
    let mut h = pad((1366.0, 1024.0));
    tap(&mut h, "Brush settings");
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    assert!(control(&h, "Strip hardness").is_none());
    let hardness = h.state().globe.brush.hardness;
    tap(&mut h, "Brush hardness pin");
    // Hardness replaces Strength, the slider that was pinned last, and the
    // tap does not change the hardness.
    assert!(control(&h, "Strip hardness").is_some());
    assert!(control(&h, STRIP_STRENGTH).is_none());
    assert_eq!(h.state().globe.brush.hardness, hardness);
    // The strip keeps the order of the panel.
    let size = control(&h, STRIP_SIZE).unwrap();
    assert!(size.top() < control(&h, "Strip hardness").unwrap().top());
    // The strip sets the hardness.
    let rect = control(&h, "Strip hardness").unwrap();
    drag(&mut h, rect.center(), rect.center_top(), None);
    assert!(h.state().globe.brush.hardness > hardness);
    // A second tap unpins it.
    tap(&mut h, "Brush hardness pin");
    assert!(control(&h, "Strip hardness").is_none());
    assert!(control(&h, STRIP_SIZE).is_some());
    // Each mode keeps its pins.
    choose_mode(&mut h, "Lower");
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    choose_mode(&mut h, "Raise");
    assert!(control(&h, STRIP_STRENGTH).is_none());
}
