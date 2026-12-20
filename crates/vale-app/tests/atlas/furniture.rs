//! The items of a page: scale bars, text, and color keys.

use crate::*;

#[test]
fn a_frame_moves_and_resizes_with_a_finger_a_pen_and_a_mouse() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.snap = false;
    let ppm = h.state().atlas.place.unwrap().pts_per_mm as f32;
    for input in INPUTS {
        let before = shape_bbox(&frame(&h, 1).shape);
        let from = middle(&h, 1);
        drag(&mut h, from, from - vec2(40.0, 30.0), input);
        let after = shape_bbox(&frame(&h, 1).shape);
        let moved = (after.x0 - before.x0, after.y0 - before.y0);
        let want = (-40.0 / f64::from(ppm), -30.0 / f64::from(ppm));
        assert!((moved.0 - want.0).abs() < 0.1, "{input:?}: {moved:?}");
        assert!((moved.1 - want.1).abs() < 0.1, "{input:?}: {moved:?}");
        let (dw, dh) = (
            after.width() - before.width(),
            after.height() - before.height(),
        );
        assert!(dw.abs() < 1e-9 && dh.abs() < 1e-9, "{input:?}");

        // The bottom-right handle makes the frame smaller.
        let corner = handle(&h, Handle::Resize(4));
        drag(&mut h, corner, corner - vec2(20.0, 10.0), input);
        let resized = shape_bbox(&frame(&h, 1).shape);
        assert_eq!((resized.x0, resized.y0), (after.x0, after.y0), "{input:?}");
        let less = (
            after.width() - resized.width(),
            after.height() - resized.height(),
        );
        assert!(
            (less.0 - 20.0 / f64::from(ppm)).abs() < 0.1,
            "{input:?}: {less:?}"
        );
        assert!(
            (less.1 - 10.0 / f64::from(ppm)).abs() < 0.1,
            "{input:?}: {less:?}"
        );
    }
    // The main frame stays.
    let main = shape_bbox(&frame(&h, 0).shape);
    assert_eq!((main.x0, main.y0), (10.0, 10.0));
}

#[test]
fn the_furniture_cell_chooses_each_item_tool_from_its_list() {
    use vale_app::ui::pad::flyout::Flyout;
    for size in BOARDS {
        let mut h = pad_with(state(), size);
        let what = format!("{size:?}");
        // A hold opens the list of the kinds, and a row chooses its tool.
        for kind in ItemKind::ALL {
            hold_cell(&mut h, FURNITURE);
            let open = h.state().pad.flyouts.open;
            assert_eq!(open, Some(Flyout::Furniture), "{what}");
            for k in ItemKind::ALL {
                assert!(control(&h, k.name()).is_some(), "{what}: {k:?}");
            }
            check_controls(&h, "furniture list");
            tap(&mut h, kind.name());
            assert_eq!(h.state().atlas.tool, AtlasTool::Furniture(kind), "{what}");
            assert_eq!(h.state().pad.flyouts.open, None, "{what}");
        }
        // After another tool, a tap on the cell chooses the last kind again.
        tap(&mut h, FRAME_TOOL);
        assert_eq!(h.state().atlas.tool, AtlasTool::Frame, "{what}");
        tap(&mut h, FURNITURE);
        let last = ItemKind::ALL[ItemKind::ALL.len() - 1];
        assert_eq!(h.state().atlas.tool, AtlasTool::Furniture(last), "{what}");
        assert_eq!(h.state().pad.flyouts.open, None, "{what}");
        // A tap while the tool is on opens the list.
        tap(&mut h, FURNITURE);
        let open = h.state().pad.flyouts.open;
        assert_eq!(open, Some(Flyout::Furniture), "{what}");
    }
}

#[test]
fn the_top_row_and_the_workspace_menu_add_no_frame_and_no_item() {
    use vale_app::ui::pad::atlas::FRAME_ROW;
    use vale_app::ui::region::MAP_FROM_REGION;
    for size in BOARDS {
        let mut h = pad_with(state(), size);
        if size.0 < 600.0 {
            tap(&mut h, "Workspace");
            assert!(h.state().pad.menu_rect.is_some(), "{size:?}");
        }
        let names = ItemKind::ALL.map(|k| k.name());
        for name in names.into_iter().chain(["Add", FRAME_ROW, MAP_FROM_REGION]) {
            assert!(control(&h, name).is_none(), "{size:?}: {name}");
        }
    }
}

#[test]
fn a_tap_with_an_item_tool_puts_the_item_at_the_tap_and_its_properties_show() {
    for input in INPUTS {
        let mut h = pad();
        add_frame(&mut h);
        let main = frame(&h, 0).id;
        choose(&mut h, FURNITURE, ItemKind::Text.name());
        let at = Point::new(40.0, 150.0);
        let at = screen(&h, at);
        tap_with(&mut h, at, input);
        assert_eq!(open_page(&h).furniture.len(), 1, "{input:?}");
        let rec = item(&h, 0);
        assert_eq!(ItemKind::of(&rec.item), ItemKind::Text, "{input:?}");
        let r = rect_of(&rec);
        let (w, height) = ItemKind::Text.size();
        assert!(
            (r.x0 - 40.0).abs() < 0.5 && (r.y0 - 150.0).abs() < 0.5,
            "{r:?}"
        );
        assert!((r.width() - w).abs() < 1e-9 && (r.height() - height).abs() < 1e-9);
        // The new item is selected, the Properties panel shows it, and the
        // tool stays.
        assert_eq!(h.state().atlas.selection, AtlasSelection::Item(rec.id));
        assert!(h.state().pad.shows(Panel::Properties), "{input:?}");
        scroll_to(&mut h, ITEM_TEXT);
        assert!(control(&h, ITEM_TEXT).is_some(), "{input:?}");
        let tool = h.state().atlas.tool;
        assert_eq!(tool, AtlasTool::Furniture(ItemKind::Text), "{input:?}");
        // An item near the corner stays on the page.
        choose(&mut h, FURNITURE, "North arrow");
        let page = open_page(&h);
        let corner = Point::new(page.width_mm - 2.0, page.height_mm - 2.0);
        let corner = screen(&h, corner);
        tap_with(&mut h, corner, input);
        let rec = item(&h, 1);
        assert_eq!(ItemKind::of(&rec.item), ItemKind::NorthArrow);
        assert_eq!(rec.item.frame(), Some(main));
        let r = rect_of(&rec);
        assert!((r.x1 - page.width_mm).abs() < 1e-9, "{r:?}");
        assert!((r.y1 - page.height_mm).abs() < 1e-9, "{r:?}");
    }
}

#[test]
fn an_item_tool_has_snap_delete_and_deselect_for_a_selected_item() {
    let mut h = pad();
    choose(&mut h, FURNITURE, ItemKind::Text.name());
    assert!(control(&h, vale_app::ui::pad::atlas::SNAP_TO_LAYOUT).is_some());
    assert!(control(&h, vale_app::ui::select::DELETE).is_none());
    let at = screen(&h, Point::new(40.0, 150.0));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(open_page(&h).furniture.len(), 1);
    check_controls(&h, "an item tool with a selected item");
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(control(&h, vale_app::ui::select::DELETE).is_none());
    // A second item, which Delete takes away again.
    let at = screen(&h, Point::new(150.0, 40.0));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(open_page(&h).furniture.len(), 2);
    tap(&mut h, vale_app::ui::select::DELETE);
    assert_eq!(open_page(&h).furniture.len(), 1);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

#[test]
fn a_drag_with_an_item_tool_puts_the_item_in_the_rectangle_of_the_drag() {
    for input in INPUTS {
        let mut h = pad();
        choose(&mut h, FURNITURE, "Legend");
        // The drag goes up and to the left.
        let (from, to) = (Point::new(120.0, 100.0), Point::new(60.0, 30.0));
        let (from, to) = (screen(&h, from), screen(&h, to));
        drag(&mut h, from, to, input);
        assert_eq!(open_page(&h).furniture.len(), 1, "{input:?}");
        let rec = item(&h, 0);
        assert_eq!(ItemKind::of(&rec.item), ItemKind::Legend, "{input:?}");
        let r = rect_of(&rec);
        for (got, want) in [(r.x0, 60.0), (r.y0, 30.0), (r.x1, 120.0), (r.y1, 100.0)] {
            assert!((got - want).abs() < 1.0, "{input:?}: {r:?}");
        }
        assert_eq!(h.state().atlas.selection, AtlasSelection::Item(rec.id));
        assert!(h.state().pad.shows(Panel::Properties), "{input:?}");
        let tool = h.state().atlas.tool;
        assert_eq!(tool, AtlasTool::Furniture(ItemKind::Legend), "{input:?}");
    }
}

#[test]
fn a_new_item_of_furniture_links_to_the_main_frame_and_its_panel_opens() {
    let mut h = pad();
    add_frame(&mut h);
    let main = frame(&h, 0).id;
    for (n, kind) in ItemKind::ALL.into_iter().enumerate() {
        add_item(&mut h, kind);
        let page = open_page(&h);
        assert_eq!(page.furniture.len(), n + 1, "{kind:?}");
        let rec = item(&h, n);
        assert_eq!(ItemKind::of(&rec.item), kind);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Item(rec.id));
        // Each item is inside the margin of the page.
        let r = rect_of(&rec);
        assert!(r.x0 >= 10.0 && r.y0 >= 10.0, "{kind:?}: {r:?}");
        assert!(r.x1 <= page.width_mm - 10.0 + 1e-9, "{kind:?}: {r:?}");
        assert!(r.y1 <= page.height_mm - 10.0 + 1e-9, "{kind:?}: {r:?}");
        assert_eq!(rec.item.frame(), Some(main), "{kind:?}");
        assert!(h.state().atlas.has_item_image(rec.id), "{kind:?}");
        // The panel of the item opens.
        assert!(h.state().atlas.panel_rect.is_some(), "{kind:?}");
        assert!(control(&h, DELETE_SELECTION).is_some(), "{kind:?}");
        check_controls(&h, kind.name());
    }
    // Delete in the context strip takes the item away.
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(open_page(&h).furniture.len(), ItemKind::ALL.len() - 1);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

#[test]
fn a_tap_opens_the_panel_of_an_item_and_its_controls_work_with_a_finger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Text);
    let id = item(&h, 0).id;
    // A tap on the frame selects the frame, and a tap on the item, which
    // is over the frame, selects the item.
    let frame_id = frame(&h, 0).id;
    let at = middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(frame_id));
    let at = item_middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(id));
    check_controls(&h, "text panel");
    tap(&mut h, ALIGNMENTS[1]);
    let Furniture::Text(text) = &item(&h, 0).item else {
        panic!("not text");
    };
    assert_eq!(text.align, TextAlign::Center);
    tap(&mut h, ITEM_COLOR);
    assert!(h.state().pad.color_page.open.is_some());
    check_controls(&h, "color picker");
    close_picker(&mut h);
    tap(&mut h, ITEM_STYLE);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Face(TextPart::Text))
    );
    check_controls(&h, "style page");
    tap(&mut h, "Back to Properties");
    assert_eq!(h.state().atlas.item_page, None);
    type_text(&mut h, ITEM_TEXT, "Vesperan");
    let Furniture::Text(text) = &item(&h, 0).item else {
        panic!("not text");
    };
    // Typed text stays text.
    assert_eq!(text.template, "'Vesperan'");
    h.state_mut().save_waiting().unwrap();

    // A drag of a finger moves the item, and a drag of a handle resizes
    // it. Each drag is one undo step.
    let ppm = f64::from(h.state().atlas.place.unwrap().pts_per_mm as f32);
    let before = rect_of(&item(&h, 0));
    let from = item_middle(&h, 0);
    drag(&mut h, from, from + vec2(40.0, 30.0), Input::Finger);
    let moved = rect_of(&item(&h, 0));
    assert!((moved.x0 - before.x0 - 40.0 / ppm).abs() < 0.1, "{moved:?}");
    assert!((moved.y0 - before.y0 - 30.0 / ppm).abs() < 0.1, "{moved:?}");
    assert!((moved.width() - before.width()).abs() < 1e-9);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(id));
    h.state_mut().save_waiting().unwrap();
    check_controls(&h, "handles");
    let corner = handle(&h, Handle::Resize(4));
    drag(&mut h, corner, corner + vec2(20.0, 10.0), Input::Finger);
    let resized = rect_of(&item(&h, 0));
    assert_eq!((resized.x0, resized.y0), (moved.x0, moved.y0));
    assert!((resized.width() - moved.width() - 20.0 / ppm).abs() < 0.1);
    assert!((resized.height() - moved.height() - 10.0 / ppm).abs() < 0.1);
    h.state_mut().save_waiting().unwrap();
    // The frame stays.
    assert_eq!(shape_bbox(&frame(&h, 0).shape).x0, 10.0);

    tap(&mut h, "Undo");
    assert_eq!(rect_of(&item(&h, 0)), moved);
    tap(&mut h, "Undo");
    assert_eq!(rect_of(&item(&h, 0)), before);
}

#[test]
fn the_bar_inserts_a_scale_chip_and_its_popover_sets_a_relative_scale_in_inches() {
    use vale_app::ui::expr_help::SCALE as SCALE_VALUE;
    use vale_app::ui::pad::chip_popover::{PAGE_UNIT, PAGE_UNITS, SCALE_FORMATS};
    use vale_app::ui::pad::label_text::insert_name;
    let mut h = text_item_pad();
    // The frame row shows only while the text uses a frame value.
    type_text(&mut h, ITEM_TEXT, "Scale ");
    assert_eq!(template(&h, 0), "'Scale '");
    hide_keyboard(&mut h);
    assert!(control(&h, ITEM_TEXT).is_some());
    assert!(control(&h, ITEM_MAP_FRAME).is_none());
    tap(&mut h, ITEM_TEXT);
    tap_bar(&mut h, &insert_name(SCALE_VALUE));
    let fraction = "concat('Scale ', scale('fraction'))";
    assert_eq!(template(&h, 0), fraction);
    // The frame row is under the field, and shows when the keyboard goes.
    hide_keyboard(&mut h);
    assert!(control(&h, ITEM_MAP_FRAME).is_some());
    check_controls(&h, "text panel with a scale chip");

    // A tap on the chip opens its popover. The page unit shows only for a
    // relative scale.
    tap_item_chip(&mut h, fraction, &[6]);
    assert!(control(&h, SCALE_FORMATS[1]).is_some());
    assert!(control(&h, PAGE_UNITS[1]).is_none());
    check_controls(&h, "scale popover");
    tap(&mut h, SCALE_FORMATS[1]);
    assert_eq!(template(&h, 0), "concat('Scale ', scale('relative', 'cm'))");
    assert!(control(&h, PAGE_UNITS[1]).is_some(), "{PAGE_UNIT}");
    check_controls(&h, "relative scale popover");
    screenshot::save(&mut h, "pad-atlas-scale-popover");
    tap(&mut h, PAGE_UNITS[1]);
    assert_eq!(template(&h, 0), "concat('Scale ', scale('relative', 'in'))");
    // The text shows the scale of the frame in inches.
    let rec = item(&h, 0);
    let state = h.state_mut();
    let shown = vale_app::furniture::shown_text(&mut state.pipeline, &state.doc, &rec, 0);
    assert!(shown.text.starts_with("Scale 1 in = "), "{}", shown.text);
}

#[test]
fn a_resize_redraws_an_item_while_the_finger_is_down() {
    let mut h = pad();
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Legend);
    let id = item(&h, 0).id;
    let corner = handle(&h, Handle::Resize(4));
    drag_steps(&mut h, corner, corner + vec2(60.0, 40.0), Input::Finger, 6);
    h.run_steps(2);
    let r = rect_of(&item(&h, 0));
    let (w, hh) = h.state().atlas.item_drawn_size(id).unwrap();
    assert!((w - r.width()).abs() < 1e-9, "{w} {r:?}");
    assert!((hh - r.height()).abs() < 1e-9, "{hh} {r:?}");
    // A move keeps the texture, at the same size.
    release(&mut h, corner + vec2(60.0, 40.0), Input::Finger);
    let from = item_middle(&h, 0);
    drag_steps(&mut h, from, from + vec2(30.0, 20.0), Input::Finger, 6);
    let screen = h.state().atlas.item_rect(id).unwrap();
    let ppm = h.state().atlas.place.unwrap().pts_per_mm;
    let outer = r.inflate(
        vale_app::furniture::RENDER_MARGIN_MM,
        vale_app::furniture::RENDER_MARGIN_MM,
    );
    assert!((f64::from(screen.width()) - outer.width() * ppm).abs() < 0.5);
    assert!((f64::from(screen.height()) - outer.height() * ppm).abs() < 0.5);
    release(&mut h, from + vec2(30.0, 20.0), Input::Finger);
}

#[test]
fn a_new_item_links_to_the_largest_frame() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).id, frame(&h, 1).id);
    add_item(&mut h, ItemKind::Legend);
    assert_eq!(item(&h, 0).item.frame(), Some(main));
    // With the inset larger than the main frame, a new item links to the
    // inset.
    let s = h.state_mut();
    let f = s.doc.project.atlas.frame_mut(main).unwrap();
    f.shape = FrameShape::Rectangle([10.0, 10.0, 30.0, 30.0]);
    h.run_steps(2);
    add_item(&mut h, ItemKind::ScaleBar);
    assert_eq!(item(&h, 1).item.frame(), Some(inset));
    add_item(&mut h, ItemKind::Text);
    assert_eq!(item(&h, 2).item.frame(), Some(inset));

    // A text with no frame links to the largest frame when its template
    // starts to use a frame value.
    let text = item(&h, 2).id;
    atlas::set_item_frame(h.state_mut(), text, None);
    atlas::set_template(h.state_mut(), text, "page_number()".into());
    assert_eq!(item(&h, 2).item.frame(), None);
    atlas::set_template(
        h.state_mut(),
        text,
        "concat('Scale ', scale('fraction'))".into(),
    );
    assert_eq!(item(&h, 2).item.frame(), Some(inset));
}

#[test]
fn deleting_a_frame_relinks_its_items() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).id, frame(&h, 1).id);
    add_item(&mut h, ItemKind::Legend);
    add_item(&mut h, ItemKind::NorthArrow);
    let arrow = item(&h, 1).id;
    atlas::set_item_frame(h.state_mut(), arrow, Some(inset));
    add_item(&mut h, ItemKind::Text);
    add_item(&mut h, ItemKind::ColorKey);

    h.state_mut().atlas.selection = AtlasSelection::Frame(main);
    h.run_steps(2);
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(open_page(&h).frames.len(), 1);
    assert_eq!(item(&h, 0).item.frame(), Some(inset));
    assert_eq!(item(&h, 1).item.frame(), Some(inset));
    assert_eq!(item(&h, 2).item.frame(), Some(inset));
    assert_eq!(item(&h, 3).item.frame(), Some(inset));

    h.state_mut().atlas.selection = AtlasSelection::Frame(inset);
    h.run_steps(2);
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(item(&h, 0).item.frame(), None);
    assert_eq!(item(&h, 1).item.frame(), None);
    assert_eq!(item(&h, 2).item.frame(), None);
    assert_eq!(item(&h, 3).item.frame(), None);
    assert_eq!(open_page(&h).furniture.len(), 4);
}

#[test]
fn every_page_of_the_scale_bar_panel_works_with_a_finger() {
    use vale_store::{ScaleBarKind, ScaleFit, ScalePosition, ScaleUnit, TickFrequency};
    // A large iPad and a phone.
    for (size, prefix) in [(BOARDS[0], "pad"), ((393.0, 852.0), "phone")] {
        let what = format!("{size:?}");
        let name = |page: &str| format!("{prefix}-atlas-{page}");
        let mut h = pad_with(state(), size);
        add_frame(&mut h);
        add_item(&mut h, ItemKind::ScaleBar);
        check_page(&mut h, &what, &name("scale-bar"));
        assert!(
            h.query_by_label("Measured at the center of the frame.")
                .is_none()
        );
        let back = |h: &mut Pad| tap(h, "Back to Properties");

        // The style gallery sets the kind and goes back.
        tap_row(&mut h, BarPage::Style.name());
        assert_eq!(
            h.state().atlas.item_page,
            Some(ItemPage::Bar(BarPage::Style))
        );
        check_page(&mut h, &what, &name("bar-style"));
        assert_eq!(h.state().atlas.bar_preview_count(), ScaleBarKind::ALL.len());
        tap_row(&mut h, ScaleBarKind::DoubleAlternating.label());
        assert_eq!(bar(&h, 0).kind, ScaleBarKind::DoubleAlternating);
        assert_eq!(h.state().atlas.item_page, None);

        // The Units page: a second unit and a custom unit label.
        tap_row(&mut h, BarPage::Units.name());
        check_page(&mut h, &what, &name("bar-units"));
        tap_row(&mut h, BarPick::SecondUnit.name());
        check_page(&mut h, &what, &name("bar-pick"));
        tap_row(&mut h, ScaleUnit::Miles.label());
        assert_eq!(bar(&h, 0).second_unit, Some(ScaleUnit::Miles));
        assert_eq!(
            h.state().atlas.item_page,
            Some(ItemPage::Bar(BarPage::Units))
        );
        tap_row(&mut h, BarPick::UnitLabel.name());
        tap_row(&mut h, "Custom");
        scroll_to(&mut h, item::CUSTOM_LABEL);
        check_page(&mut h, &what, &name("bar-custom"));
        type_text(&mut h, item::CUSTOM_LABEL, "Leagues");
        assert_eq!(bar(&h, 0).unit_label, "Leagues");
        type_text(&mut h, item::SECOND_LABEL, "Versts");
        assert_eq!(bar(&h, 0).second_unit_label, "Versts");
        back(&mut h);

        // The Divisions page.
        tap_row(&mut h, BarPage::Divisions.name());
        check_page(&mut h, &what, &name("bar-divisions"));
        type_value(&mut h, item::DIVISIONS, "20");
        type_value(&mut h, item::SUBDIVISIONS, "10");
        let b = bar(&h, 0);
        assert_eq!((b.divisions, b.subdivisions), (20, 10));
        tap_row(&mut h, item::BEFORE_ZERO);
        assert!(bar(&h, 0).before_zero);
        assert!(control(&h, item::AUTO_VALUE).is_none());
        tap_row(&mut h, BarPick::Fit.name());
        tap_row(&mut h, ScaleFit::AdjustWidth.label());
        assert_eq!(bar(&h, 0).fit, ScaleFit::AdjustWidth);
        // Off, the automatic value gives the values that the bar draws.
        tap_row(&mut h, item::AUTO_VALUE);
        let b = bar(&h, 0);
        let id = item(&h, 0).id;
        let drawn = atlas::bar_rows(h.state_mut(), id);
        assert_eq!(b.division_value, Some(drawn[0].value));
        assert_eq!(b.second_division_value, Some(drawn[1].value));
        scroll_to(&mut h, item::SECOND_VALUE);
        check_page(&mut h, &what, &name("bar-values"));
        back(&mut h);

        // The Bar page: a fill color.
        tap_row(&mut h, BarPage::Bar.name());
        check_page(&mut h, &what, &name("bar-bar"));
        let before = bar(&h, 0).fill1;
        tap_row(&mut h, item::FILL_1);
        assert_eq!(h.state().atlas.item_page, Some(ItemPage::Fill(false)));
        tap_row(&mut h, item::COLOR);
        let shade = format!("{} shade", item::COLOR);
        scroll_to(&mut h, &shade);
        check_controls(&h, &format!("{what}: fill picker"));
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(bar(&h, 0).fill1.color, before.color);
        assert_eq!(bar(&h, 0).fill2, vale_store::ScaleBarItem::default().fill2);
        close_picker(&mut h);
        tap(&mut h, "Back to Bar");
        back(&mut h);

        // The Marks page.
        tap_row(&mut h, BarPage::Marks.name());
        check_page(&mut h, &what, &name("bar-marks"));
        tap_row(&mut h, BarPick::MarkFrequency.name());
        tap_row(&mut h, TickFrequency::Ends.label());
        assert_eq!(bar(&h, 0).mark_frequency, TickFrequency::Ends);
        tap(&mut h, item::POSITIONS[1]);
        assert_eq!(bar(&h, 0).mark_position, ScalePosition::Below);
        back(&mut h);

        // The Numbers page.
        tap_row(&mut h, BarPage::Numbers.name());
        check_page(&mut h, &what, &name("bar-numbers"));
        tap(&mut h, item::POSITIONS[2]);
        assert_eq!(bar(&h, 0).number_position, ScalePosition::Center);
        tap_row(&mut h, BarPick::Decimals.name());
        tap_row(&mut h, "2");
        assert_eq!(bar(&h, 0).decimals, Some(2));
        tap_row(&mut h, item::THOUSANDS);
        tap_row(&mut h, item::SHOW_ZERO);
        let b = bar(&h, 0);
        assert!(!b.thousands && !b.zero_label);
        scroll_to(&mut h, item::HALO);
        check_page(&mut h, &what, &name("bar-number-text"));
        back(&mut h);

        // A line has no fills and no bar height.
        tap_row(&mut h, BarPage::Style.name());
        tap_row(&mut h, ScaleBarKind::Line.label());
        tap_row(&mut h, BarPage::Bar.name());
        for name in [item::FILL_1, item::FILL_2, item::FILL] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert!(control(&h, &field(item::BAR_HEIGHT)).is_none(), "{what}");
        assert!(control(&h, item::LINE_COLOR).is_some());
        back(&mut h);
        tap(&mut h, DELETE_SELECTION);
        assert!(open_page(&h).furniture.is_empty());
    }
}

#[test]
fn each_change_of_a_scale_bar_is_one_undo_step() {
    use vale_store::ScaleBarKind;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_item(&mut h, ItemKind::ScaleBar);
    h.state_mut().save_waiting().unwrap();
    tap(&mut h, BarPage::Divisions.name());
    tap(&mut h, item::BEFORE_ZERO);
    tap(&mut h, "Back to Properties");
    tap(&mut h, BarPage::Style.name());
    tap(&mut h, ScaleBarKind::Hollow.label());
    tap(&mut h, BarPage::Numbers.name());
    scroll_to(&mut h, item::HALO);
    tap(&mut h, item::HALO);
    let b = bar(&h, 0);
    assert!(b.before_zero && b.number_style.halo);
    assert_eq!(b.kind, ScaleBarKind::Hollow);

    tap(&mut h, "Undo");
    assert!(!bar(&h, 0).number_style.halo);
    assert_eq!(bar(&h, 0).kind, ScaleBarKind::Hollow);
    tap(&mut h, "Undo");
    assert_eq!(bar(&h, 0).kind, ScaleBarKind::Alternating);
    assert!(bar(&h, 0).before_zero);
    tap(&mut h, "Undo");
    assert!(!bar(&h, 0).before_zero);
}

#[test]
fn the_divisions_stepper_adds_one_division_per_tap_up_to_20() {
    let mut h = pad_with(state(), BOARDS[0]);
    add_frame(&mut h);
    add_item(&mut h, ItemKind::ScaleBar);
    tap_row(&mut h, BarPage::Divisions.name());
    let n = bar(&h, 0).divisions;
    assert!(n < 20, "{n}");
    step(&mut h, item::DIVISIONS, true);
    assert_eq!(bar(&h, 0).divisions, n + 1);
    for i in n + 2..=20 {
        step(&mut h, item::DIVISIONS, true);
        assert_eq!(bar(&h, 0).divisions, i);
    }
    // At 20, the plus button is off.
    assert!(control(&h, "Increase Divisions").is_none());
}

#[test]
fn a_new_scale_bar_takes_the_units_of_the_world() {
    use vale_store::{ScaleUnit, Units};
    for (units, unit) in [
        (Units::Metric, ScaleUnit::Kilometers),
        (Units::Imperial, ScaleUnit::Miles),
    ] {
        let mut s = state();
        s.doc.project.world.units = units;
        let mut h = pad_with(s, BOARDS[0]);
        add_frame(&mut h);
        add_item(&mut h, ItemKind::ScaleBar);
        assert_eq!(bar(&h, 0).unit, unit, "{units:?}");
    }
}

/// Sets the case of the Text section on the page, with a tap on the Case
/// row and a tap on the case. The page comes back.
fn set_case(h: &mut Pad, case: vale_store::TextCase, part: TextPart) {
    let page = h.state().atlas.item_page.clone();
    tap_row(h, item::CASE);
    assert_eq!(h.state().atlas.item_page, Some(ItemPage::Case(part)));
    check_controls(h, "case page");
    tap_row(h, case.name());
    assert_eq!(h.state().atlas.item_page, page);
}

/// A family of the device that is not the default family.
fn font_family(h: &Pad) -> String {
    let families = &h.state().font_families;
    let other = families
        .iter()
        .find(|f| *f != vale_app::fonts::DEFAULT_FAMILY);
    other.cloned().unwrap_or_else(|| "Noto Serif".into())
}

/// A tap on the Font row asks for the font picker of `part`, and the picker
/// sets the family of `font_family`.
fn picks_font(h: &mut Pad, part: TextPart) {
    use vale_app::ui::FontTarget;
    h.state_mut().actions.clear();
    tap_row(h, item::FONT);
    let id = h.state().atlas.item().unwrap();
    let target = FontTarget::Item(id, part);
    assert!(
        h.state().actions.contains(&Action::PickFont(target)),
        "{part:?}"
    );
    h.state_mut().actions.clear();
    let family = font_family(h);
    h.state_mut().run_action(Action::SetFont(target, family));
    h.run_steps(2);
}

#[test]
fn each_text_part_edits_its_own_style() {
    use vale_store::{FurnitureText, TextCase};
    let mut h = pad();
    add_frame(&mut h);
    let style = |h: &Pad, index: usize, part: TextPart| -> FurnitureText {
        part.of(&item(h, index).item).unwrap().clone()
    };
    let serif = Some(font_family(&h));

    // A text item.
    add_item(&mut h, ItemKind::Text);
    check_page(&mut h, "text panel", "pad-atlas-text-item");
    set_case(&mut h, TextCase::Upper, TextPart::Text);
    tap_row(&mut h, item::HALO);
    scroll_to(&mut h, item::HALO_WIDTH);
    check_page(&mut h, "text halo", "pad-atlas-text-halo");
    picks_font(&mut h, TextPart::Text);
    let s = style(&h, 0, TextPart::Text);
    assert_eq!(
        (s.case, s.halo, s.font),
        (TextCase::Upper, true, serif.clone())
    );

    // A legend: the title and the entries.
    add_item(&mut h, ItemKind::Legend);
    check_page(&mut h, "legend panel", "pad-atlas-legend");
    tap(&mut h, item::TITLE);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Text(TextPart::Title))
    );
    check_page(&mut h, "title page", "pad-atlas-legend-title");
    type_text(&mut h, item::TITLE, "Key");
    set_case(&mut h, TextCase::Upper, TextPart::Title);
    tap_row(&mut h, item::HALO);
    picks_font(&mut h, TextPart::Title);
    tap(&mut h, "Back to Properties");
    tap(&mut h, item::ENTRIES);
    set_case(&mut h, TextCase::Lower, TextPart::Entries);
    picks_font(&mut h, TextPart::Entries);
    let Furniture::Legend(l) = item(&h, 1).item else {
        panic!("not a legend");
    };
    assert_eq!(l.title, "Key");
    assert_eq!(
        (l.title_style.case, l.title_style.halo),
        (TextCase::Upper, true)
    );
    assert_eq!(
        (l.entry_style.case, l.entry_style.halo),
        (TextCase::Lower, false)
    );
    assert_eq!(
        (l.title_style.font, l.entry_style.font),
        (serif.clone(), serif.clone())
    );

    // A scale bar: the numbers and the units.
    add_item(&mut h, ItemKind::ScaleBar);
    tap(&mut h, BarPage::Numbers.name());
    set_case(&mut h, TextCase::Upper, TextPart::Numbers);
    tap_row(&mut h, item::HALO);
    picks_font(&mut h, TextPart::Numbers);
    tap(&mut h, "Back to Properties");
    tap(&mut h, BarPage::Units.name());
    set_case(&mut h, TextCase::Title, TextPart::Units);
    let b = bar(&h, 2);
    assert_eq!(
        (b.number_style.case, b.number_style.halo),
        (TextCase::Upper, true)
    );
    assert_eq!(
        (b.unit_style.case, b.unit_style.halo),
        (TextCase::Title, false)
    );
    assert_eq!(
        (b.number_style.font, b.unit_style.font),
        (serif.clone(), None)
    );

    // A north arrow: the letter.
    add_item(&mut h, ItemKind::NorthArrow);
    check_page(&mut h, "north arrow panel", "pad-atlas-north-arrow");
    set_case(&mut h, TextCase::Lower, TextPart::Letter);
    tap_row(&mut h, item::HALO);
    picks_font(&mut h, TextPart::Letter);
    let s = style(&h, 3, TextPart::Letter);
    assert_eq!((s.case, s.halo, s.font), (TextCase::Lower, true, serif));
    // The other items keep their styles.
    assert_eq!(style(&h, 0, TextPart::Text).case, TextCase::Upper);
}

#[test]
#[ignore = "gpu"]
fn manual_the_pad_atlas_renders_furniture() {
    let _gpu = one_gpu_test();
    let prepare = |s: &mut AppState| {
        atlas::add_frame(s);
        atlas::add_frame(s);
        atlas::add_item(s, ItemKind::Text);
        atlas::add_item(s, ItemKind::ScaleBar);
        atlas::add_item(s, ItemKind::NorthArrow);
        atlas::add_item(s, ItemKind::Legend);
        Ok(())
    };
    std::fs::create_dir_all("../../target/app").unwrap();
    let (img, _) = vale_app::headless::ui_png_with(labeled_state(), (1194.0, 834.0), 1.0, prepare)
        .unwrap_or_else(|e| panic!("{e}"));
    img.save("../../target/app/pad-atlas-furniture.png")
        .unwrap();
    // The panel of a text item, and the sheet of a north arrow on a phone.
    for (kind, size, name) in [
        (ItemKind::Text, (834.0, 1194.0), "text"),
        (ItemKind::NorthArrow, (393.0, 852.0), "phone"),
    ] {
        let prepare = |s: &mut AppState| {
            atlas::add_frame(s);
            atlas::add_item(s, kind);
            Ok(())
        };
        let (img, _) = vale_app::headless::ui_png_with(labeled_state(), size, 1.0, prepare)
            .unwrap_or_else(|e| panic!("{e}"));
        img.save(format!("../../target/app/pad-atlas-{name}.png"))
            .unwrap();
    }
}

/// A page with a frame and a legend, with the legend selected.
fn item_pad() -> Pad {
    let mut h = pad();
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Legend);
    h
}

#[test]
fn an_item_of_furniture_snaps_when_it_moves() {
    let mut h = item_pad();
    for input in INPUTS {
        let (center, _, _, ppm) = page_metrics(&h);
        let before = rect_of(&item(&h, 0));
        // The left edge goes to 3 points right of the page center.
        let d = (center.x - before.x0) * ppm + 3.0;
        let from = item_middle(&h, 0);
        let to = from + vec2(d as f32, -20.0);
        drag_steps(&mut h, from, to, input, 6);
        assert!(!h.state().atlas.guides.is_empty(), "{input:?}");
        release(&mut h, to, input);
        assert!(h.state().atlas.guides.is_empty(), "{input:?}");
        let after = rect_of(&item(&h, 0));
        assert!((after.x0 - center.x).abs() < 1e-9, "{input:?}: {after:?}");
        assert!((after.width() - before.width()).abs() < 1e-9, "{input:?}");
        h.state_mut().undo();
        h.run_steps(2);
    }
}

#[test]
fn an_item_of_furniture_snaps_when_it_resizes() {
    let mut h = item_pad();
    let (center, _, _, ppm) = page_metrics(&h);
    let before = rect_of(&item(&h, 0));
    // The left edge goes to 4 points right of the page center.
    let left = handle(&h, Handle::Resize(7));
    let d = (center.x - before.x0) * ppm + 4.0;
    drag(&mut h, left, left + vec2(d as f32, 0.0), Input::Pen);
    let after = rect_of(&item(&h, 0));
    assert!((after.x0 - center.x).abs() < 1e-9, "{after:?}");
    assert_eq!(
        (after.y0, after.x1, after.y1),
        (before.y0, before.x1, before.y1)
    );
}

#[test]
fn an_item_does_not_snap_with_snapping_off() {
    let mut h = item_pad();
    h.state_mut().atlas.snap = false;
    let (center, _, _, ppm) = page_metrics(&h);
    let before = rect_of(&item(&h, 0));
    let d = (center.x - before.x0) * ppm + 3.0;
    let from = item_middle(&h, 0);
    drag(&mut h, from, from + vec2(d as f32, -20.0), Input::Finger);
    let after = rect_of(&item(&h, 0));
    assert!((after.x0 - center.x - 3.0 / ppm).abs() < 0.1, "{after:?}");
    assert!(h.state().atlas.guides.is_empty());
}

#[test]
fn a_resized_frame_snaps_the_edge_of_its_handle() {
    let mut h = inset_pad(BOARDS[0]);
    let (center, _, _, ppm) = page_metrics(&h);
    let inset = shape_bbox(&frame(&h, 1).shape);
    let left = handle(&h, Handle::Resize(7));
    let d = (center.x - inset.x0) * ppm - 4.0;
    drag(&mut h, left, left + vec2(d as f32, 0.0), Input::Pen);
    let after = shape_bbox(&frame(&h, 1).shape);
    assert!((after.x0 - center.x).abs() < 1e-9, "{after:?}");
    assert_eq!(
        (after.y0, after.x1, after.y1),
        (inset.y0, inset.x1, inset.y1)
    );
}

#[test]
fn the_grid_cell_is_in_the_context_strip_of_the_frame_item_and_vertex_tools() {
    for size in BOARDS.into_iter().chain([(393.0, 852.0)]) {
        let mut h = pad_with(state(), size);
        // The workspace menu of a phone has no grid row.
        if size.0 < 600.0 {
            tap(&mut h, "Workspace");
            assert!(h.state().pad.menu, "{size:?}");
            assert!(control(&h, "Show layout grid").is_none(), "{size:?}");
            h.state_mut().pad.menu = false;
            h.run_steps(2);
        }
        add_frame(&mut h);
        // On a compact screen, the strips show below the sheet of the frame.
        let tools = [
            AtlasTool::Frame,
            AtlasTool::Vertex,
            AtlasTool::Furniture(ItemKind::Legend),
        ];
        for tool in tools {
            h.state_mut().atlas.tool = tool;
            h.run_steps(2);
            let what = format!("{size:?}: {tool:?}");
            let grid = control(&h, GRID).unwrap_or_else(|| panic!("{what}"));
            // The cell is below the top row, next to Snap.
            assert!(grid.top() > 90.0, "{what}");
            let snap = control(&h, SNAP_TO_LAYOUT).unwrap();
            assert!(
                snap.top() == grid.top() || snap.left() == grid.left(),
                "{what}"
            );
            let on = h.state().doc.project.atlas.grid.on;
            tap(&mut h, GRID);
            assert_eq!(h.state().doc.project.atlas.grid.on, !on, "{what}");
            assert_eq!(toggled(&h, GRID), Some(!on), "{what}");
            tap(&mut h, GRID);
            assert_eq!(h.state().doc.project.atlas.grid.on, on, "{what}");
            check_controls(&h, &what);
        }
    }
}

/// The layer of a new color key on a page with one frame. `hide` hides
/// these layers in the map of the frame first.
fn new_key_layer(s: &mut AppState, hide: &[vale_store::LayerId]) -> Option<vale_store::LayerId> {
    atlas::add_frame(s);
    let page = &s.doc.project.atlas.pages[0];
    let map = page.frames[0].map;
    for layer in hide {
        assert!(s.doc.set_shown(map, *layer, false));
    }
    let id = atlas::add_item(s, ItemKind::ColorKey).unwrap();
    match &s.doc.project.atlas.furniture(id).unwrap().item {
        vale_store::Furniture::ColorKey(key) => key.layer,
        other => panic!("{other:?}"),
    }
}

/// Adds a raster layer and returns the ID of its layer.
fn add_raster_layer(s: &mut AppState, name: &str, unit: &str) -> vale_store::LayerId {
    let p = &mut s.doc.project;
    let raster = p.add_raster(name.to_string(), 64, unit.to_string(), -100.0, 100.0);
    p.raster_layer(raster).unwrap().id
}

#[test]
fn a_new_color_key_takes_the_height_layer_of_its_frame() {
    let mut s = state();
    let height = add_raster_layer(&mut s, "Height", "m");
    add_raster_layer(&mut s, "Rain", "mm");
    assert_eq!(new_key_layer(&mut s, &[]), Some(height));
}

#[test]
fn a_new_color_key_takes_the_top_raster_layer() {
    let mut s = state();
    add_raster_layer(&mut s, "Rain", "mm");
    let heat = add_raster_layer(&mut s, "Heat", "°C");
    assert_eq!(new_key_layer(&mut s, &[]), Some(heat));
    // A layer that the map hides does not count.
    let mut s = state();
    let height = add_raster_layer(&mut s, "Height", "m");
    let rain = add_raster_layer(&mut s, "Rain", "mm");
    assert_eq!(new_key_layer(&mut s, &[height]), Some(rain));
}

/// A pad with a height layer and a rain layer, a frame, and a color key.
/// Gives the IDs of the two layers.
fn key_pad(s: AppState, size: (f32, f32)) -> (Pad, LayerId, LayerId) {
    let mut s = s;
    let height = add_raster_layer(&mut s, "Height", "m");
    let rain = add_raster_layer(&mut s, "Rain", "mm");
    let mut h = pad_with(s, size);
    add_frame(&mut h);
    add_item(&mut h, ItemKind::ColorKey);
    (h, height, rain)
}

/// Types `text` on the keypad of the field `name`.
fn type_keys(h: &mut Pad, name: &str, text: &str) {
    tap_row(h, name);
    for c in text.chars() {
        tap(h, &format!("{name} {c}"));
    }
    tap(h, &format!("{name} Done"));
}

#[test]
fn the_color_key_panel_changes_frame_layer_layout_and_second_unit() {
    for size in [BOARDS[0], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let (mut h, height, rain) = key_pad(state(), size);
        assert_eq!(key(&h, 0).layer, Some(height), "{what}");
        check_page(&mut h, &what, "");

        // The layer page lists the raster layers of the frame.
        tap_row(&mut h, item::KEY_LAYER);
        assert_eq!(h.state().atlas.item_page, Some(ItemPage::KeyLayer));
        check_controls(&h, &what);
        tap(&mut h, "Rain");
        assert_eq!(h.state().atlas.item_page, None);
        assert_eq!(key(&h, 0).layer, Some(rain), "{what}");
        // A rain layer has no sea level.
        assert!(control(&h, item::SPLIT).is_none(), "{what}");

        // The layout.
        tap_row(&mut h, item::KEY_LAYOUTS[1]);
        assert_eq!(key(&h, 0).layout, vale_store::KeyLayout::List);
        assert!(control(&h, item::SECOND_UNIT).is_none(), "{what}");
        tap_row(&mut h, item::NAMES_IN_BOXES);
        assert!(key(&h, 0).names_in_boxes, "{what}");
        tap_row(&mut h, item::KEY_LAYOUTS[0]);
        assert_eq!(key(&h, 0).layout, vale_store::KeyLayout::Strip);

        // A height layer splits at sea level.
        tap_row(&mut h, item::KEY_LAYER);
        tap(&mut h, "Height");
        assert!(key(&h, 0).split_at_sea_level);
        tap_row(&mut h, item::SPLIT);
        assert!(!key(&h, 0).split_at_sea_level, "{what}");

        // The second unit: the preset, then a custom unit.
        tap_row(&mut h, item::SECOND_UNIT);
        assert_eq!(h.state().atlas.item_page, Some(ItemPage::KeyUnit));
        check_page(&mut h, &what, "");
        tap(&mut h, "Feet");
        assert_eq!(h.state().atlas.item_page, None);
        let unit = key(&h, 0).second_unit.unwrap();
        assert_eq!(unit.name, "feet");
        assert!((unit.factor - 3.28084).abs() < 1e-5, "{unit:?}");
        tap_row(&mut h, item::SECOND_UNIT);
        tap(&mut h, item::CUSTOM);
        check_page(&mut h, &what, "");
        type_text(&mut h, item::UNIT_NAME, "yards");
        type_keys(&mut h, item::FACTOR, "1.0936");
        type_keys(&mut h, item::OFFSET, "5");
        let unit = key(&h, 0).second_unit.unwrap();
        assert_eq!(unit.name, "yards", "{what}");
        assert!((unit.factor - 1.0936).abs() < 1e-9, "{unit:?}");
        assert!((unit.offset - 5.0).abs() < 1e-9, "{unit:?}");
        tap(&mut h, item::NONE);
        assert_eq!(key(&h, 0).second_unit, None);
    }

    // The frame changes from the panel, and a key that the new frame does
    // not show takes a layer that it shows.
    let mut s = state();
    let height = add_raster_layer(&mut s, "Height", "m");
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let inset = frame(&h, 1);
    assert!(h.state_mut().doc.set_shown(inset.map, height, false));
    add_item(&mut h, ItemKind::ColorKey);
    assert_eq!(key(&h, 0).layer, Some(height));
    tap(&mut h, ITEM_MAP_FRAME);
    tap(&mut h, "Map 2");
    assert_eq!(key(&h, 0).frame, Some(inset.id));
    assert_eq!(key(&h, 0).layer, None);
}

#[test]
fn the_color_key_panel_sets_the_box_size() {
    for size in [BOARDS[0], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let (mut h, _, _) = key_pad(state(), size);
        let k = key(&h, 0);
        assert_eq!((k.box_width, k.box_height), (None, None), "{what}");
        type_keys(&mut h, item::BOX_WIDTH, "6");
        type_keys(&mut h, item::BOX_HEIGHT, "6");
        let k = key(&h, 0);
        assert_eq!(
            (k.box_width, k.box_height),
            (Some(6.0), Some(6.0)),
            "{what}"
        );
        check_page(&mut h, &what, "");
        // The rows show in the list layout too.
        tap_row(&mut h, item::KEY_LAYOUTS[1]);
        assert!(control(&h, item::BOX_WIDTH).is_some(), "{what}");
        // An empty field is Auto.
        tap_row(&mut h, item::BOX_WIDTH);
        tap(&mut h, &format!("{} Delete", item::BOX_WIDTH));
        tap(&mut h, &format!("{} Done", item::BOX_WIDTH));
        let k = key(&h, 0);
        assert_eq!((k.box_width, k.box_height), (None, Some(6.0)), "{what}");
    }
}

#[test]
fn the_color_key_panel_sets_the_text_styles_and_the_border() {
    for size in [BOARDS[0], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let (mut h, _, _) = key_pad(state(), size);
        let id = item(&h, 0).id;
        // The second unit and the box names have their rows only when they
        // show.
        assert!(control(&h, item::SECOND_UNIT_VALUES).is_none(), "{what}");
        assert!(control(&h, item::BOX_NAMES).is_none(), "{what}");
        let feet = vale_store::SecondUnit {
            name: "feet".into(),
            factor: 3.28084,
            offset: 0.0,
        };
        atlas::edit_key(h.state_mut(), id, true, |k| k.second_unit = Some(feet));
        h.run_steps(2);
        check_page(&mut h, &what, "");

        // Each text part opens its own text page.
        let parts = [
            (item::VALUES, TextPart::Values),
            (item::SECOND_UNIT_VALUES, TextPart::SecondUnit),
        ];
        for (row, part) in parts {
            scroll_to(&mut h, row);
            tap_row(&mut h, row);
            assert_eq!(
                h.state().atlas.item_page,
                Some(ItemPage::Text(part)),
                "{what}"
            );
            check_controls(&h, &what);
            set_number(&mut h, item::SIZE, "12");
            tap(&mut h, &format!("Back to {PROPERTIES}"));
        }
        let k = key(&h, 0);
        assert_eq!((k.value_style.size, k.second_unit_style.size), (12.0, 12.0));
        assert_eq!(k.box_text_style.size, 8.0, "{what}");

        tap_row(&mut h, item::KEY_LAYOUTS[1]);
        assert!(control(&h, item::SECOND_UNIT_VALUES).is_none(), "{what}");
        tap_row(&mut h, item::NAMES_IN_BOXES);
        scroll_to(&mut h, item::BOX_NAMES);
        tap_row(&mut h, item::BOX_NAMES);
        set_number(&mut h, item::SIZE, "10");
        assert_eq!(key(&h, 0).box_text_style.size, 10.0, "{what}");
        tap(&mut h, &format!("Back to {PROPERTIES}"));

        // The border page sets the width, and 0 draws no lines.
        scroll_to(&mut h, item::BORDER);
        tap_row(&mut h, item::BORDER);
        assert_eq!(h.state().atlas.item_page, Some(ItemPage::KeyBorder));
        check_controls(&h, &what);
        assert!(control(&h, item::BORDER_COLOR).is_some(), "{what}");
        set_number(&mut h, item::BORDER_WIDTH, "1.5");
        assert_eq!(key(&h, 0).border_width, 1.5, "{what}");
        set_number(&mut h, item::BORDER_WIDTH, "0");
        assert_eq!(key(&h, 0).border_width, 0.0, "{what}");
    }
}

#[test]
fn the_color_key_panel_hints_when_the_frame_hides_the_layer() {
    let (mut h, height, _) = key_pad(state(), BOARDS[0]);
    assert!(h.query_by_label(item::LAYER_HIDDEN).is_none());
    let map = frame(&h, 0).map;
    assert!(h.state_mut().doc.set_shown(map, height, false));
    h.run_steps(2);
    assert!(h.query_by_label(item::LAYER_HIDDEN).is_some());
    // The Bands page says so too.
    tap_row(&mut h, item::BANDS);
    assert!(h.query_by_label(item::LAYER_HIDDEN).is_some());
}

#[test]
fn the_color_key_panel_renames_and_hides_bands() {
    let (mut h, _, _) = key_pad(state(), BOARDS[0]);
    let rows = |h: &Pad| {
        let k = key(h, 0);
        let rows = atlas::key_data(h.state(), &k).unwrap().rows;
        rows.into_iter().rev().collect::<Vec<_>>()
    };
    let list = rows(&h);
    assert!(list.len() >= 2, "{list:?}");
    let labels: Vec<String> = list.iter().map(|r| r.label.clone()).collect();
    let names = entry_names(&labels);
    let band = list[0].key.clone();

    tap_row(&mut h, item::BANDS);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Text(TextPart::Entries))
    );
    check_controls(&h, "bands page");
    tap(&mut h, &eye_name(&names[0], true));
    assert!(key(&h, 0).bands[&band].hidden);
    assert!(rows(&h)[0].hidden);
    tap(&mut h, &eye_name(&names[0], false));
    assert!(!key(&h, 0).bands.contains_key(&band));

    // A tap on the text opens its page, where a new text replaces it.
    tap(&mut h, &names[0]);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Band(band.clone()))
    );
    check_controls(&h, "band page");
    type_text(&mut h, item::KEY_BAND_NAME, "Peaks");
    assert_eq!(key(&h, 0).bands[&band].name.as_deref(), Some("Peaks"));
    assert_eq!(rows(&h)[0].label, "Peaks");
    tap(&mut h, "Back to Bands");
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Text(TextPart::Entries))
    );

    // Reset bands takes away each change.
    tap_row(&mut h, item::RESET_BANDS);
    assert!(key(&h, 0).bands.is_empty());
}

#[test]
fn each_change_of_a_color_key_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let (mut h, _, _) = key_pad(s, BOARDS[0]);
    h.state_mut().save_waiting().unwrap();
    let before = key(&h, 0);

    tap_row(&mut h, item::KEY_LAYOUTS[1]);
    assert_eq!(key(&h, 0).layout, vale_store::KeyLayout::List);
    tap(&mut h, "Undo");
    assert_eq!(key(&h, 0), before);

    tap_row(&mut h, item::SECOND_UNIT);
    tap(&mut h, "Feet");
    assert!(key(&h, 0).second_unit.is_some());
    tap(&mut h, "Undo");
    assert_eq!(key(&h, 0), before);

    tap_row(&mut h, item::BANDS);
    let k = key(&h, 0);
    let top = atlas::key_data(h.state(), &k).unwrap().rows.pop().unwrap();
    tap(&mut h, &eye_name(&top.label, true));
    assert!(key(&h, 0).bands[&top.key].hidden);
    tap(&mut h, "Undo");
    assert_eq!(key(&h, 0), before);
}

#[test]
fn manual_color_key_panel_pictures() {
    let (mut h, _, _) = key_pad(state(), BOARDS[0]);
    tap_row(&mut h, item::SECOND_UNIT);
    tap(&mut h, "Feet");
    screenshot::save(&mut h, "colorkey-pad");
    tap_row(&mut h, item::BANDS);
    screenshot::save(&mut h, "colorkey-pad-bands");
}

/// The bounding box of a frame in millimeters.
fn frame_box(h: &Pad, index: usize) -> kurbo::Rect {
    shape_bbox(&frame(h, index).shape)
}

#[test]
fn with_the_select_tool_a_tap_selects_the_top_item_or_frame_and_shows_its_handles() {
    let (mut h, _, town) = towns_pad_outside(BOARDS[0]);
    h.state_mut().set_feature_selection(vec![town]);
    add_item(&mut h, ItemKind::NorthArrow);
    let item_id = item(&h, 0).id;
    let item_m0 = item_middle(&h, 0);
    tap_with(&mut h, item_m0, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(item_id));
    assert!(!h.state().atlas.handles.is_empty());
    let inset = frame(&h, 1).id;
    let m1 = middle(&h, 1);
    tap_with(&mut h, m1, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    assert_eq!(h.state().atlas.entered, None);
    let handles = &h.state().atlas.handles;
    assert!(handles.iter().any(|(h, _)| matches!(h, Handle::Resize(_))));
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn with_the_select_tool_a_drag_moves_a_frame_and_a_handle_resizes_it() {
    for input in [Input::Pen, Input::Mouse, Input::Finger] {
        let (_dir, s) = session_state();
        let mut h = pad_with(s, BOARDS[0]);
        add_frame(&mut h);
        add_frame(&mut h);
        tap(&mut h, SELECT_TOOL);
        atlas::clear_selection(h.state_mut());
        h.run_steps(2);
        h.state_mut().save_waiting().unwrap();
        let before = frame_box(&h, 1);
        if input == Input::Finger {
            // A finger moves only the selected element.
            let offset = h.state().atlas.view.offset;
            let m1 = middle(&h, 1);
            drag(&mut h, m1, m1 + vec2(30.0, 20.0), input);
            assert_eq!(frame_box(&h, 1), before, "{input:?}");
            assert_ne!(h.state().atlas.view.offset, offset, "{input:?}");
            let m1 = middle(&h, 1);
            tap_with(&mut h, m1, input);
        }
        let inset = frame(&h, 1).id;
        let m1 = middle(&h, 1);
        drag(&mut h, m1, m1 + vec2(30.0, 20.0), input);
        assert_eq!(
            h.state().atlas.selection,
            AtlasSelection::Frame(inset),
            "{input:?}"
        );
        let moved = frame_box(&h, 1);
        assert_ne!(moved.origin(), before.origin(), "{input:?}");
        assert!((moved.width() - before.width()).abs() < 1e-6, "{input:?}");
        h.state_mut().save_waiting().unwrap();
        let corner = handle(&h, Handle::Resize(0));
        drag(&mut h, corner, corner - vec2(20.0, 20.0), input);
        let resized = frame_box(&h, 1);
        assert!(resized.width() > moved.width(), "{input:?}");
        // Each drag is one undo step.
        undo(&mut h);
        assert_eq!(frame_box(&h, 1), moved, "{input:?}");
        undo(&mut h);
        assert_eq!(frame_box(&h, 1), before, "{input:?}");
    }
}

#[test]
fn a_new_color_key_lists_the_bands_of_its_frame() {
    let (mut h, _, id) = frame_key_pad(45.0, vale_store::KeyLayout::List);
    let k = key_of(&h, id);
    assert!(!k.all_bands);
    let w = stops_window(&h);
    let rows = atlas::key_data(h.state(), &k).unwrap().rows;
    let indices: Vec<usize> = rows.iter().map(|r| r.index).collect();
    assert_eq!(indices, w.bands.clone().collect::<Vec<_>>());
    // The list has the bands of the frame from the top, and no other band.
    let labels: Vec<String> = rows.iter().rev().map(|r| r.label.clone()).collect();
    assert_eq!(key_texts(&mut h, id), labels);
}

/// The color key with the ID `id`.
fn key_of(h: &Pad, id: vale_store::FurnitureId) -> vale_store::ColorKeyItem {
    match &h.state().doc.project.atlas.furniture(id).unwrap().item {
        Furniture::ColorKey(k) => k.clone(),
        other => panic!("not a color key: {other:?}"),
    }
}

#[test]
fn all_on_the_panel_of_a_color_key_shows_every_band() {
    use vale_app::ui::pad::furniture::{KEY_BAND_CHOICES, KEY_EXTENT};
    let (mut h, layer, id) = frame_key_pad(45.0, vale_store::KeyLayout::List);
    // The choice has its own name, apart from the row of the band list.
    let texts = frame_texts(&h);
    let count = |t: &str| texts.iter().filter(|(s, _)| s == t).count();
    assert_eq!((count(KEY_EXTENT), count(item::BANDS)), (1, 1), "{texts:?}");
    let count = inset_values(&h, layer).len() - 1;
    let shown = |h: &Pad| {
        atlas::key_data(h.state(), &key_of(h, id))
            .unwrap()
            .rows
            .len()
    };
    assert!(shown(&h) < count);
    tap_row(&mut h, KEY_BAND_CHOICES[1]);
    assert!(key_of(&h, id).all_bands);
    assert_eq!(shown(&h), count);
    tap_row(&mut h, KEY_BAND_CHOICES[0]);
    assert!(!key_of(&h, id).all_bands);
    assert!(shown(&h) < count);
}

#[test]
fn the_export_of_a_color_key_shows_the_bands_of_its_frame() {
    let (mut h, layer, _) = frame_key_pad(45.0, vale_store::KeyLayout::List);
    let inset = frame(&h, 1).id;
    let w = stops_window(&h);
    let style = raster_style(&h, Some(frame(&h, 1).map), layer);
    // A page with no frame and a key of the inset frame, so that the
    // export needs no GPU.
    let s = h.state_mut();
    atlas::add_page(s);
    atlas::edit_page(s, |p| {
        p.frames.clear();
        p.furniture.clear();
        (p.width_mm, p.height_mm, p.dpi) = (120.0, 240.0, 72);
    });
    let id = atlas::add_item_in(s, ItemKind::ColorKey, [5.0, 5.0, 115.0, 235.0]).unwrap();
    atlas::edit_key(s, id, false, |k| {
        k.frame = Some(inset);
        k.layer = Some(layer);
        k.layout = vale_store::KeyLayout::List;
        (k.box_width, k.box_height) = (Some(20.0), Some(6.0));
    });
    // The export counts the levels of the frame itself.
    s.areas = Default::default();
    s.pipeline.set_frame_levels(Default::default());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.png");
    s.run_action(Action::Export(path.clone()));
    assert!(s.status.starts_with("Exported"), "{}", s.status);
    let image = image::open(&path).unwrap().to_rgb8();
    let colors: std::collections::HashSet<[u8; 3]> = image.pixels().map(|p| p.0).collect();
    let inside: Vec<[u8; 3]> = w.bands.clone().map(|i| style.colors[i]).collect();
    for c in &inside {
        assert!(colors.contains(c), "{c:?}");
    }
    let outside = (0..style.colors.len()).filter(|i| !w.bands.contains(i));
    for c in outside
        .map(|i| style.colors[i])
        .filter(|c| !inside.contains(c))
    {
        assert!(!colors.contains(&c), "{c:?}");
    }
}

#[test]
fn a_color_key_shows_the_bands_of_a_moved_frame_when_the_finger_lifts() {
    let (mut h, _, id) = frame_key_pad(45.0, vale_store::KeyLayout::List);
    let rows = |h: &Pad| {
        let rows = atlas::key_data(h.state(), &key_of(h, id)).unwrap().rows;
        rows.iter().map(|r| r.index).collect::<Vec<_>>()
    };
    let before = rows(&h);
    // A finger is down while the frame moves to the equator.
    let away = pos2(600.0, 760.0);
    touch(&mut h, 1, egui::TouchPhase::Start, away, None);
    h.run_steps(1);
    look_at(&mut h, 0.0);
    h.run_steps(3);
    assert_eq!(rows(&h), before);
    touch(&mut h, 1, egui::TouchPhase::End, away, None);
    wait_areas(&mut h);
    let after = rows(&h);
    assert_ne!(after, before);
    assert!(after[0] < before[0], "{before:?} {after:?}");
}

#[test]
fn a_pasted_item_keeps_its_frame_on_the_page_and_else_links_to_the_largest_frame() {
    let mut h = pad();
    add_frame(&mut h);
    add_frame(&mut h);
    let small = frame(&h, 1).id;
    add_item(&mut h, ItemKind::ScaleBar);
    let bar = item(&h, 0);
    let page = open_page(&h).id;
    h.state_mut()
        .doc
        .project
        .atlas
        .furniture_mut(bar.id)
        .unwrap()
        .item
        .set_frame(Some(small));
    tap(&mut h, "Copy");
    tap(&mut h, "Paste");
    let pasted = item(&h, 1);
    assert_eq!(pasted.item.frame(), Some(small));
    assert_eq!(pasted.rect[0], bar.rect[0] + 5.0);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(pasted.id));
    // On another page, the item links to the largest frame.
    atlas::add_page(h.state_mut());
    h.run_steps(2);
    tap(&mut h, "Paste");
    assert_eq!(item(&h, 0).item.frame(), None);
    assert_eq!(item(&h, 0).rect, bar.rect);
    atlas::add_page(h.state_mut());
    h.run_steps(2);
    add_frame(&mut h);
    add_frame(&mut h);
    let largest = atlas::largest_frame(&open_page(&h));
    tap(&mut h, "Paste");
    assert_eq!(item(&h, 0).item.frame(), largest);
    assert_ne!(open_page(&h).id, page);
}
