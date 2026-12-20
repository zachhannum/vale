//! The color picker, the hex field, and copy and paste.

use crate::*;

#[test]
fn the_hex_keypad_opens_in_place_of_the_square_and_the_strips() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    use vale_app::ui::pad::widgets::DELETE;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let card = |h: &Pad| h.state().pad.style.card.unwrap();
    let before = card(&h);
    let hex = format!("{FILL_COLOR} hex");
    let shade = format!("{FILL_COLOR} shade");
    let hue = format!("{FILL_COLOR} hue");
    let square = control(&h, &shade).unwrap();
    let strip = control(&h, &hue).unwrap();
    tap(&mut h, &hex);
    assert!(no_keyboard(&h));
    assert!(control(&h, &shade).is_none());
    assert!(control(&h, &hue).is_none());
    let place = square.union(strip);
    for key in ["1", "A", DELETE] {
        let key = control(&h, &format!("{hex} {key}")).unwrap();
        assert!(place.expand(1.0).contains_rect(key), "{key:?} in {place:?}");
    }
    assert_eq!(card(&h), before);
    check_controls(&h, "the hex keypad of a stop");

    // The first key takes the place of the whole code.
    for key in ["1", "2", "A", "B", "3", "F"] {
        tap(&mut h, &format!("{hex} {key}"));
    }
    let stop = |h: &Pad| h.state().globe.map.bands.colors()[sea];
    assert_eq!(stop(&h), [0x12, 0xab, 0x3f]);
    // A code that is too short does not change the color.
    tap(&mut h, &format!("{hex} {DELETE}"));
    assert_eq!(stop(&h), [0x12, 0xab, 0x3f]);
    tap(&mut h, &format!("{hex} 0"));
    assert_eq!(stop(&h), [0x12, 0xab, 0x30]);

    // A second tap on the field closes the keypad.
    tap(&mut h, &hex);
    assert!(control(&h, &shade).is_some());
    type_keys(&mut h, &hex, "00FF00");
    assert_eq!(stop(&h), [0, 255, 0]);
    assert!(control(&h, &shade).is_some());
    assert_eq!(card(&h), before);
}

#[test]
fn with_no_picker_open_the_keypad_of_a_field_opens_below_the_field() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    let shade = format!("{FILL_COLOR} shade");
    assert!(control(&h, &shade).is_none());

    tap(&mut h, STOP_VALUE);
    let key = control(&h, &format!("{STOP_VALUE} 7")).expect("no keypad");
    assert!(key.top() > control(&h, STOP_VALUE).unwrap().bottom());
    check_controls(&h, "the keypad of the value below its field");
    for c in ["7", "5", "0"] {
        tap(&mut h, &format!("{STOP_VALUE} {c}"));
    }
    tap(&mut h, &format!("{STOP_VALUE} Done"));
    assert_eq!(h.state().globe.map.bands.stops()[index].value, 750.0);
    assert!(control(&h, &format!("{STOP_VALUE} 7")).is_none());

    tap(&mut h, LINE);
    type_value(&mut h, LINE_WEIGHT, "2");
    assert_eq!(h.state().globe.map.bands.stops()[index].line.weight, 2.0);
    assert!(control(&h, &shade).is_none());
}

#[test]
fn a_band_color_and_the_shade_color_stay_opaque() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    assert!(control(&h, &format!("{FILL_COLOR} hue")).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} opacity")).is_none());
    // A code with an alpha does not change an opaque color.
    let hex = format!("{FILL_COLOR} hex");
    type_keys(&mut h, &hex, "00FF0080");
    assert_eq!(h.state().globe.map.bands.colors()[sea], [0, 255, 0]);

    let (h, _) = eyedropper_page();
    assert!(control(&h, "Shade color hue").is_some());
    assert!(control(&h, "Shade color opacity").is_none());
}

#[test]
fn a_long_press_on_a_field_opens_copy_and_paste_with_no_keyboard() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::raster::FILL_COLOR;
    use vale_app::ui::pad::widgets::{COPY, PASTE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let hex = format!("{FILL_COLOR} hex");
    let code = vale_app::ui::pad::widgets::hex_text(vale_app::ui::pad::widgets::opaque(
        h.state().globe.map.bands.colors()[sea],
    ));
    long_press(&mut h, &hex);
    assert!(no_keyboard(&h));
    assert!(control(&h, COPY).is_some());
    screenshot::save(&mut h, "pad-edit-menu");
    check_controls(&h, "the edit menu of a field");
    tap(&mut h, COPY);
    assert!(control(&h, COPY).is_none());
    assert_eq!(vale_app::clipboard::get(), Some(code));

    // A paste takes the place of the whole code, and the card stays open.
    vale_app::clipboard::set(&h.ctx, " #123456 ");
    long_press(&mut h, &hex);
    tap(&mut h, PASTE);
    assert!(no_keyboard(&h));
    assert_eq!(h.state().globe.map.bands.colors()[sea], [0x12, 0x34, 0x56]);
    assert!(h.state().globe.preview.selected.is_some());

    // A press outside the menu closes it.
    long_press(&mut h, &hex);
    let shade = control(&h, &format!("{FILL_COLOR} shade")).unwrap();
    touch(&mut h, egui::TouchPhase::Start, shade.center(), None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, shade.center(), None);
    h.run_steps(2);
    assert!(control(&h, COPY).is_none());
}

#[test]
fn a_paste_from_the_edit_menu_renames_a_layer() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::widgets::PASTE;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    vale_app::clipboard::set(&h.ctx, "Ridges");
    long_press(&mut h, LAYER_NAME);
    assert!(no_keyboard(&h));
    tap(&mut h, PASTE);
    assert_eq!(raster_name(&h, height), "Ridges");
}

#[test]
fn a_color_row_opens_the_picker_page_in_its_panel_and_back_keeps_the_scroll() {
    use raster::{HILLSHADE_COLOR, HILLSHADE_RELIEF};
    let (hue, shade) = ("Shade color hue", "Shade color shade");
    // A compact screen has a sheet.
    for size in [BOARDS[2], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        let row = control(&h, HILLSHADE_COLOR).unwrap();
        assert!(control(&h, hue).is_none(), "{what}");
        tap(&mut h, HILLSHADE_COLOR);
        // The page takes the place of the rows of the panel.
        assert!(control(&h, hue).is_some(), "{what}");
        assert!(control(&h, HILLSHADE_COLOR).is_none(), "{what}");
        assert!(control(&h, HILLSHADE_RELIEF).is_none(), "{what}");
        assert!(control(&h, "Back to Hillshade").is_some(), "{what}");
        check_controls(&h, &format!("{what}: the picker page"));
        let square = control(&h, shade).unwrap_or_else(|| panic!("{what}: no square"));
        finger_tap(&mut h, square.right_top() + vec2(-4.0, 4.0));
        let color = hillshade_of(&h, height).color;
        assert_ne!(color, [0, 0, 0], "{what}");

        close_picker(&mut h);
        assert!(control(&h, hue).is_none(), "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(hillshade_of(&h, height).color, color, "{what}");
        let [r, g, b] = color;
        assert_eq!(
            h.state().recent_colors.list().first(),
            Some(&[r, g, b, 255])
        );
    }
}

#[test]
fn a_color_row_opens_the_picker_beside_the_dock() {
    use raster::{HILLSHADE_COLOR, HILLSHADE_RELIEF};
    use vale_app::ui::pad::popover;
    let (hue, shade) = ("Shade color hue", "Shade color shade");
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        let dock = panel(&h, Panel::Layers).unwrap();
        let row = control(&h, HILLSHADE_COLOR).unwrap();
        let relief = control(&h, HILLSHADE_RELIEF).unwrap();
        tap(&mut h, HILLSHADE_COLOR);
        assert!(h.state().pad.color_page.open.is_some(), "{what}");
        let card = popover::rect(&h.ctx).expect("a card");
        assert!(card.right() <= dock.left(), "{what}: {card:?} {dock:?}");
        // The card is centered on the row, or as near to it as the screen
        // allows.
        let mid = (card.center().y - row.center().y).abs() < 1.0;
        let bottom = card.bottom() > size.1 - BANDS.1 - 16.0;
        assert!(mid || bottom, "{what}: {card:?} {row:?}");
        assert!(
            card.top() < row.top() && row.bottom() < card.bottom(),
            "{what}"
        );
        assert!(control(&h, hue).is_some_and(|r| card.contains_rect(r)));
        // The panel does not change, and no back button shows.
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(control(&h, HILLSHADE_RELIEF), Some(relief), "{what}");
        assert!(control(&h, "Back to Hillshade").is_none(), "{what}");
        check_controls(&h, &format!("{what}: the picker card"));

        let square = control(&h, shade).unwrap();
        finger_tap(&mut h, square.right_top() + vec2(-4.0, 4.0));
        let color = hillshade_of(&h, height).color;
        assert_ne!(color, [0, 0, 0], "{what}");
        assert!(control(&h, hue).is_some(), "{what}");

        // A tap on the canvas, outside the card and the row, closes it.
        let left = h.state().pad.rects.unwrap().column_right;
        assert!(card.left() > left + 20.0, "{what}: {card:?}");
        finger_tap(&mut h, pos2((left + card.left()) / 2.0, card.center().y));
        assert!(h.state().pad.color_page.open.is_none(), "{what}");
        assert!(control(&h, hue).is_none(), "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(hillshade_of(&h, height).color, color, "{what}");
        let [r, g, b] = color;
        let recent = h.state().recent_colors.list().first().copied();
        assert_eq!(recent, Some([r, g, b, 255]), "{what}");

        // A second tap on the row closes it too.
        tap(&mut h, HILLSHADE_COLOR);
        assert!(control(&h, hue).is_some(), "{what}");
        tap(&mut h, HILLSHADE_COLOR);
        assert!(control(&h, hue).is_none(), "{what}");
    }
}

#[test]
fn the_picker_opens_as_a_page_on_a_short_screen() {
    use raster::HILLSHADE_COLOR;
    let hue = "Shade color hue";
    // The inner screen of iPhone Duo in landscape and in portrait, and an
    // iPad mini in landscape.
    for (size, beside) in [
        (DUO_INNER[1].1, false),
        (DUO_INNER[0].1, false),
        ((1133.0, 744.0), true),
    ] {
        let what = format!("{size:?}");
        let (mut h, _) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        tap(&mut h, HILLSHADE_COLOR);
        let page = h.state().pad.color_page.open.as_ref().expect("no picker");
        assert_eq!(page.beside, beside, "{what}");
        assert!(control(&h, hue).is_some(), "{what}");
        let back = control(&h, "Back to Hillshade").is_some();
        assert_eq!(back, !beside, "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR).is_some(), beside, "{what}");
    }
}

#[test]
fn no_color_row_opens_a_picker_between_its_rows() {
    use vale_app::ui::pad::rules::{FILL_COLOR, STROKE_COLOR, STROKE_WIDTH};
    let hue = format!("{STROKE_COLOR} hue");
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_rule(&mut h, "Land", "Default");
        scroll_to_control(&mut h, STROKE_COLOR);
        let rows = [STROKE_COLOR, STROKE_WIDTH, FILL_COLOR].map(|name| control(&h, name));
        tap(&mut h, STROKE_COLOR);
        assert!(control(&h, &hue).is_some(), "{what}");
        let compact = h.state().pad.rects.unwrap().class == WidthClass::Compact;
        for (name, rect) in [STROKE_COLOR, STROKE_WIDTH, FILL_COLOR].iter().zip(rows) {
            match compact {
                // The page takes the place of all the rows of the rule.
                true => assert!(control(&h, name).is_none(), "{what}: {name}"),
                // The card beside the dock does not move a row.
                false => assert_eq!(control(&h, name), rect, "{what}: {name}"),
            }
        }
        close_picker(&mut h);
        assert!(control(&h, &hue).is_none(), "{what}");
        assert!(control(&h, STROKE_COLOR).is_some(), "{what}");
    }
    // The page of a band takes the place of all the groups of its card.
    use vale_app::ui::pad::raster::{self, BAND_NAME, LINE, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, raster::FILL_COLOR);
    assert!(control(&h, &format!("{} hue", raster::FILL_COLOR)).is_some());
    for name in [BAND_NAME, STOP_VALUE, raster::FILL_COLOR, LINE] {
        assert!(control(&h, name).is_none(), "{name}");
    }
}

#[test]
fn the_band_card_shows_the_picker_page_in_place_of_its_groups() {
    use vale_app::ui::pad::raster::{BAND_NAME, CUSTOM, FILL_COLOR, LINE, LINE_COLOR};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, LINE);
    tap(&mut h, CUSTOM);
    let card = |h: &Pad| h.state().pad.style.card.unwrap();
    let row = band_rect(&h, index).center().y;
    let groups = card(&h);
    assert!(groups.top() < row && row < groups.bottom(), "{groups:?}");
    for color in [FILL_COLOR, LINE_COLOR] {
        tap(&mut h, color);
        h.run_steps(30);
        assert!(control(&h, BAND_NAME).is_none(), "{color}");
        assert!(control(&h, &format!("{color} shade")).is_some(), "{color}");
        assert!(control(&h, "Back to Band").is_some(), "{color}");
        let page = card(&h);
        assert_ne!(page.height(), groups.height(), "{color}");
        // The card stays at the row of the band.
        assert!(page.top() < row && row < page.bottom(), "{color}: {page:?}");
        assert_eq!(page.right(), groups.right(), "{color}");
        check_controls(&h, &format!("the picker page of {color} in the band card"));
        close_picker(&mut h);
        h.run_steps(30);
        assert!(control(&h, BAND_NAME).is_some(), "{color}");
        assert!(control(&h, &format!("{color} shade")).is_none(), "{color}");
        assert_eq!(card(&h), groups, "{color}");
    }
}

#[test]
fn the_opacity_strip_sets_the_alpha_of_a_fill() {
    use vale_app::ui::pad::rules::FILL_COLOR;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let fill = |h: &Pad| rules(h, land)[0].fill().unwrap();
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, FILL_COLOR);
    tap(&mut h, FILL_COLOR);
    let before = fill(&h);
    assert_eq!(before.a, 255);
    let strip = format!("{FILL_COLOR} opacity");
    scroll_to_control(&mut h, &strip);
    let rect = control(&h, &strip).unwrap();
    // The center of the knob stays 15 points from each end of the strip.
    let quarter = rect.left() + 15.0 + (rect.width() - 30.0) / 4.0;
    finger_tap(&mut h, pos2(quarter, rect.center().y));
    let after = fill(&h);
    assert!((i32::from(after.a) - 64).abs() <= 2, "{after:?}");
    assert_eq!((after.r, after.g, after.b), (before.r, before.g, before.b));
    // The hue strip keeps the alpha.
    let hue = control(&h, &format!("{FILL_COLOR} hue")).unwrap();
    finger_tap(&mut h, pos2(hue.left() + hue.width() / 3.0, hue.center().y));
    let hued = fill(&h);
    assert_ne!((hued.r, hued.g, hued.b), (after.r, after.g, after.b));
    assert_eq!(hued.a, after.a);
    screenshot::save(&mut h, "pad-color-opacity");
}

#[test]
fn the_hex_field_of_a_color_with_alpha_takes_eight_digits() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::rules::STROKE_COLOR;
    use vale_app::ui::pad::widgets::COPY;
    use vale_style::Color;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let stroke = |h: &Pad| rules(h, land)[0].stroke().unwrap().color;
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, STROKE_COLOR);
    tap(&mut h, STROKE_COLOR);
    let hex = format!("{STROKE_COLOR} hex");
    let shown = |h: &mut Pad| {
        scroll_to_control(h, &hex);
        long_press(h, &hex);
        tap(h, COPY);
        vale_app::clipboard::get()
    };
    type_scrolled_keys(&mut h, &hex, "C0402080");
    assert_eq!(stroke(&h), Color::rgba(0xc0, 0x40, 0x20, 0x80));
    // The field shows the code with its alpha.
    assert_eq!(shown(&mut h).as_deref(), Some("C0402080"));
    // Six digits give an opaque color, and the field shows six digits.
    type_scrolled_keys(&mut h, &hex, "102030");
    assert_eq!(stroke(&h), Color::rgb(0x10, 0x20, 0x30));
    assert_eq!(shown(&mut h).as_deref(), Some("102030"));
}

#[test]
fn copy_field_and_paste_keep_chip_format() {
    use vale_app::ui::pad::chip_popover::{COPY_FIELD, CUT_FIELD};
    use vale_app::ui::pad::widgets::PASTE;
    let _clipboard = one_clipboard_test();
    let mut h = pad(BOARDS[0]);
    let text = "concat(round(pop_max, 1), ' ', name)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    tap_in_popover(&mut h, COPY_FIELD);
    assert_eq!(
        vale_app::clipboard::get().as_deref(),
        Some("round(pop_max, 1)")
    );
    // A long press in empty space at the end opens the edit menu.
    let end = stop(&lay, &[], 3) + vec2(60.0, 0.0);
    touch(&mut h, egui::TouchPhase::Start, end, None);
    h.run_steps(3);
    touch(&mut h, egui::TouchPhase::End, end, None);
    h.run_steps(3);
    tap(&mut h, PASTE);
    assert_eq!(
        label_text(&h, places),
        "concat(round(pop_max, 1), ' ', name, round(pop_max, 1))"
    );
    // Cut field takes the chip away, and the clipboard keeps its text.
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    tap(&mut h, CUT_FIELD);
    assert_eq!(
        label_text(&h, places),
        "concat(' ', name, round(pop_max, 1))"
    );
    assert_eq!(
        vale_app::clipboard::get().as_deref(),
        Some("round(pop_max, 1)")
    );
}

#[test]
fn the_font_row_asks_for_the_font_picker() {
    use vale_app::ui::pad::fonts::FONT;
    let font = |h: &Pad, id| h.state().doc.entry(id).unwrap().style.label.font.clone();
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        scroll_to_control(&mut h, FONT);
        check_controls(&h, &what);
        tap(&mut h, FONT);
        assert!(
            h.state()
                .actions
                .contains(&Action::PickFont(FontTarget::Layer(places))),
            "{what}"
        );
        assert_eq!(h.state().pad.page, None, "{what}");

        // The picker gives a family.
        let pick = |h: &mut Pad, family: &str| {
            h.state_mut()
                .run_action(Action::SetFont(FontTarget::Layer(places), family.into()));
            h.run_steps(3);
        };
        pick(&mut h, "Noto Sans");
        assert_eq!(font(&h, places), None, "{what}");
        // A family that the device does not have gives a warning.
        pick(&mut h, "Lora");
        assert_eq!(font(&h, places).as_deref(), Some("Lora"), "{what}");
        scroll_to_control(&mut h, FONT);
        let warning = "Font Lora is missing. Labels use Noto Sans.";
        assert!(h.query_by_label(warning).is_some(), "{what}");
        screenshot::save(&mut h, &format!("pad-font-row-{}", size.0));
    }
}

#[test]
fn new_collection_in_the_picker_holds_the_new_layer_in_one_undo_step() {
    use vale_app::ui::pad::collection_choice::{
        COLLECTION, NEW_COLLECTION_NAME, NEW_COLLECTION_ROW,
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("coast.geojson");
    let json = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[10,5]]}}
    ]}"#;
    std::fs::write(&file, json).unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_add_menu(&mut h);
    tap(&mut h, COLLECTION);
    tap(&mut h, NEW_COLLECTION_ROW);
    tap(&mut h, NEW_COLLECTION_NAME);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Vesperan".to_owned()));
    h.run_steps(2);
    tap(&mut h, &format!("Back to {ADD_LAYER}"));
    tap(&mut h, NEW_GEOJSON);
    assert_eq!(h.state().actions, [Action::GeoJsonDialog]);
    h.state_mut().actions.clear();
    let layers = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    assert_eq!(members_of(&h, "Vesperan"), ["coast"]);
    let vesperan = collection_id(&h, "Vesperan");
    assert_eq!(
        h.state().doc.project.globe_collections().last(),
        Some(&vesperan)
    );
    undo_step(&mut h);
    let project = &h.state().doc.project;
    assert!(project.collection(vesperan).is_none());
    assert_eq!(project.layers().len(), layers);
    redo_step(&mut h);
    assert_eq!(members_of(&h, "Vesperan"), ["coast"]);
}

#[test]
fn the_collection_row_and_its_picker_have_touch_size_controls() {
    use vale_app::ui::pad::collection_choice::COLLECTION;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        for name in ["Coast", "Travel", "Harbor of Lys"] {
            h.state_mut().add_collection(name);
        }
        open_add_menu(&mut h);
        check_controls(&h, &format!("{what} with the menu"));
        tap(&mut h, COLLECTION);
        check_controls(&h, &format!("{what} with the picker of the menu"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.bottom() <= size.1, "{what}: {menu:?}");
        screenshot::save(&mut h, &format!("pad-collection-picker-{what}"));
        h.state_mut().pad.add = false;
        h.run_steps(2);
        open_raster_form(&mut h);
        form_tap(&mut h, COLLECTION);
        assert!(h.state().raster_form.as_ref().unwrap().picking, "{what}");
        check_controls(&h, &format!("{what} with the picker of the raster form"));
    }
}

/// Pictures of the picker of the shade color of the hillshade: beside the
/// dock on an iPad, and as a page of the sheet on a phone.
#[test]
fn manual_color_picker_pictures() {
    use raster::HILLSHADE_COLOR;
    for size in [BOARDS[0], BOARDS[1], BOARDS[3]] {
        let tag = format!("{}x{}", size.0, size.1);
        let (mut h, _) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        tap(&mut h, HILLSHADE_COLOR);
        screenshot::save(&mut h, &format!("color-picker-{tag}"));
    }
}
