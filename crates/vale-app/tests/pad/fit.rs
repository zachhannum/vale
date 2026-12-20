//! The fit of the terrain to a line.

use crate::*;

/// The scale and the fit of the hills of the brush mode.
fn hill_scale(h: &Pad, mode: Mode) -> (f64, bool) {
    let b = h.state().globe.brush;
    match mode {
        Mode::OceanRidge => (b.ridge_scale, b.ridge_fit),
        _ => (b.abyssal_scale, b.abyssal_fit),
    }
}

#[test]
fn the_sea_modes_have_a_scale_and_a_fit_of_their_own() {
    use vale_app::ui::pad::FIT_TO_MAP;
    // The portrait iPad has the height for all the rows of the modes.
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, FIT_TO_MAP).is_none());
    for (name, mode, scale) in [
        ("Ocean ridge", Mode::OceanRidge, 3.0),
        ("Abyssal hills", Mode::AbyssalHills, 6.0),
    ] {
        choose_mode(&mut h, name);
        assert_eq!(h.state().globe.brush.mode, mode);
        assert_eq!(hill_scale(&h, mode), (1.0, true), "{name}");
        let (hills, fit) = (control(&h, "Brush hills").unwrap(), control(&h, FIT_TO_MAP));
        let row = control(&h, "Brush scale").unwrap();
        assert!(hills.top() < row.top() && row.top() < fit.unwrap().top());
        assert!(control(&h, "Strip scale").is_none());
        // A typed value past an end gives the end.
        for (text, value) in [("0", 1.0), ("9000", 10.0)] {
            type_value(&mut h, "Brush scale", text);
            assert_eq!(hill_scale(&h, mode).0, value, "{name} {text}");
        }
        type_value(&mut h, "Brush scale", &format!("{}", scale * 100.0));
        tap(&mut h, FIT_TO_MAP);
        assert_eq!(hill_scale(&h, mode), (scale, false), "{name}");
        check_controls(&h, &format!("the scale of {name}"));
    }
    // Each mode keeps its own values.
    assert_eq!(hill_scale(&h, Mode::OceanRidge), (3.0, false));
    choose_mode(&mut h, "Ocean ridge");
    tap(&mut h, FIT_TO_MAP);
    assert_eq!(hill_scale(&h, Mode::OceanRidge), (3.0, true));
    assert_eq!(hill_scale(&h, Mode::AbyssalHills), (6.0, false));
    assert_eq!(h.state().globe.brush.scale_km, 200.0);
}

#[test]
fn the_stops_page_on_the_globe_has_no_fit_to_frame_row() {
    use vale_app::ui::pad::raster::{FIT_TO_FRAME, RESET_STOPS};
    let mut h = painted_pad(BOARDS[0]);
    open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(control(&h, RESET_STOPS).is_some());
    assert!(control(&h, FIT_TO_FRAME).is_none());
}

#[test]
fn the_terrain_fit_controls_are_touch_size_in_each_layout() {
    let touch = |r: Rect| r.width() >= 44.0 && r.height() >= 44.0;
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        scroll_column_to_end(&mut h);
        // The rail has the Smoothing slider as a bare track.
        let r = h.state().pad.rects.unwrap();
        let bare_rail = r.rail && matches!(r.brush_card, BrushCard::Bare(_));
        if matches!(r.brush_card, BrushCard::Full(_)) || bare_rail {
            for name in [TERRAIN_FIT, SMOOTHING] {
                let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
                assert!(touch(rect), "{what}: {name} is {rect:?}");
            }
            assert!(!disabled(&h, TERRAIN_FIT), "{what}");
            tap(&mut h, TERRAIN_FIT);
            assert!(h.state().globe.line.fit, "{what}");
            tap(&mut h, TERRAIN_FIT);
            assert!(!h.state().globe.line.fit, "{what}");
            check_controls(&h, &what);
        } else {
            assert!(control(&h, SMOOTHING).is_none(), "{what}");
        }
        scroll_strip_to(&mut h, "Brush settings");
        tap(&mut h, "Brush settings");
        // The balance slider is disabled while the fit is off.
        assert!(disabled(&h, TERRAIN_BALANCE), "{what}");
        scroll_brush_to(&mut h, TERRAIN_FIT_SWITCH);
        tap(&mut h, TERRAIN_FIT_SWITCH);
        assert!(h.state().globe.line.fit, "{what}");
        assert!(!disabled(&h, TERRAIN_BALANCE), "{what}");
        for name in [TERRAIN_FIT_SWITCH, TERRAIN_BALANCE] {
            scroll_brush_to(&mut h, name);
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(touch(rect), "{what}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{what} with the brush panel"));
        check_safe(&h, size, safe, &what);
        screenshot::save(&mut h, &format!("pad-terrain-fit-{}", size.0));
    }
}

#[test]
fn with_no_height_layer_the_terrain_fit_is_disabled() {
    let mut h = empty_pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.fit_layer.is_none());
    // A disabled control takes no touch.
    assert!(disabled(&h, TERRAIN_FIT) && control(&h, TERRAIN_FIT).is_none());
    tap(&mut h, "Brush settings");
    for name in [TERRAIN_FIT_SWITCH, TERRAIN_BALANCE] {
        assert!(disabled(&h, name) && control(&h, name).is_none(), "{name}");
    }
    // A height layer enables the switch.
    h.state_mut().globe.set_face_size(64);
    h.state_mut().add_height();
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(!disabled(&h, TERRAIN_FIT));
}

/// Two cells of a strip are in order: in a column, or in a row.
fn in_order(a: Rect, b: Rect) -> bool {
    a.bottom() <= b.top() || a.right() <= b.left()
}

#[test]
fn the_measure_cell_and_card_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::AtlasTool;
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        let strip = h.state().pad.rects.unwrap().tools;
        let names = ["Frame tool", "Select", "Vertex", "Pan", "Move", MEASURE];
        for name in names {
            scroll_strip_to(&mut h, name);
            let cell = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(strip.contains_rect(cell), "{what}: {name}");
        }
        // On a short screen, the strip scrolls, and only some cells show.
        let cells: Vec<_> = names.iter().filter_map(|name| control(&h, name)).collect();
        assert!(cells.len() > 1, "{what}");
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        quick_tap(&mut h, MEASURE);
        assert!(h.state().measuring(), "{what}");
        assert_eq!(h.state().atlas.tool, AtlasTool::Measure, "{what}");
        assert_eq!(toggled(&h, MEASURE), Some(true), "{what}");
        for name in ["Frame tool", "Select", "Vertex", "Pan", "Move"] {
            assert_ne!(toggled(&h, name), Some(true), "{what}: {name}");
        }
        assert!(!readout_line(h.state()).starts_with("Length"), "{what}");
        // On a short screen, the card scrolls, and the Brush button is
        // below its end. The tool column scrolls to its end.
        scroll_column_to_end(&mut h);
        let card = context_card(&h);
        let rects = h.state().pad.rects.unwrap();
        let all = rects.card_cells == 3 || !rects.row;
        let names: &[&str] = if all {
            &[SNAP, "Brush settings"]
        } else {
            &[SNAP]
        };
        for name in names {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(card.contains_rect(rect), "{what}: {name}");
        }
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        check_safe(&h, size, safe, &what);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        let r = h.state().pad.rects.unwrap();
        // The tool column holds the cells of the tool. In the row layout,
        // the two rows are in one card, and the cells of a row are `PAD`
        // inside it.
        let cells = |row: Rect| row.shrink2(vec2(0.0, 4.0));
        let card = if r.row { cells(card) } else { card };
        let mut cards = vec![r.workspace, r.actions, card];
        if r.row {
            cards.push(cells(r.tools));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        for (i, a) in cards.iter().enumerate() {
            assert!(screen.contains_rect(*a), "{what}: {a:?}");
            for b in &cards[i + 1..] {
                assert!(!a.intersects(*b), "{what}: {a:?} {b:?}");
            }
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        if all {
            tap(&mut h, "Brush settings");
            assert!(h.state().pad.is_open(Panel::Brush), "{what}");
            let hint = vale_app::ui::pad::SNAP_HINT;
            assert!(h.query_by_label(hint).is_some(), "{what}");
            check_safe(&h, size, safe, &format!("{what} with the Brush panel"));
        }
        // Frame leaves the tool.
        lower_sheet(&mut h);
        scroll_strip_to(&mut h, "Frame tool");
        quick_tap(&mut h, "Frame tool");
        assert_eq!(h.state().atlas.tool, AtlasTool::Frame, "{what}");
    }
}

#[test]
fn the_vertex_cell_and_card_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::AtlasTool;
    use vale_app::ui::pad::atlas::{SNAP_TO_LAYOUT, VERTEX};
    use vale_app::ui::pad::{DELETE_VERTEX, DESELECT};
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        scroll_strip_to(&mut h, VERTEX);
        quick_tap(&mut h, VERTEX);
        assert_eq!(h.state().atlas.tool, AtlasTool::Vertex, "{what}");
        assert_eq!(toggled(&h, VERTEX), Some(true), "{what}");
        h.state_mut().atlas.vertices = vec![(0, 0)];
        h.run_steps(2);
        lower_sheet(&mut h);
        scroll_column_to_end(&mut h);
        let names = [SNAP_TO_LAYOUT, DELETE_VERTEX, DESELECT];
        let cells = names.map(|name| control(&h, name).unwrap_or_else(|| panic!("{what}: {name}")));
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        let card = cells[0].union(cells[2]);
        let r = h.state().pad.rects.unwrap();
        let mut cards = vec![r.workspace, r.actions];
        // In the row layout, the cells of the strip are `PAD` inside its
        // row.
        if r.row {
            cards.push(r.tools.shrink2(vec2(0.0, 4.0)));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        cards.extend(h.state().atlas.panel_rect);
        for other in cards {
            assert!(!card.intersects(other), "{what}: {card:?} {other:?}");
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        check_safe(&h, size, safe, &what);
        tap(&mut h, DELETE_VERTEX);
        assert!(h.state().atlas.vertices.is_empty(), "{what}");
        assert!(
            matches!(
                h.state().atlas.frame().and_then(|id| h.state().doc.project.atlas.frame(id)),
                Some(f) if f.shape.rings()[0].len() == 3
            ),
            "{what}"
        );
    }
}

#[test]
fn the_frame_strip_fits_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::{AtlasSelection, AtlasTool};
    use vale_app::ui::pad::DESELECT;
    use vale_app::ui::select::DELETE;
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        h.state_mut().atlas.tool = AtlasTool::Frame;
        h.run_steps(3);
        scroll_column_to_end(&mut h);
        let names = [DELETE, DESELECT, "Cut", "Copy"];
        let cells = names.map(|name| control(&h, name).unwrap_or_else(|| panic!("{what}: {name}")));
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        let card = cells[0].union(cells[3]);
        let r = h.state().pad.rects.unwrap();
        let mut cards = vec![r.workspace, r.actions];
        // In the row layout, the cells of the strip are `PAD` inside its
        // row.
        if r.row {
            cards.push(r.tools.shrink2(vec2(0.0, 4.0)));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        cards.extend(h.state().atlas.panel_rect);
        for other in cards {
            assert!(!card.intersects(other), "{what}: {card:?} {other:?}");
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        check_safe(&h, size, safe, &what);
        tap(&mut h, DELETE);
        assert_eq!(h.state().atlas.selection, AtlasSelection::None, "{what}");
        assert!(control(&h, DELETE).is_none(), "{what}");
        assert!(control(&h, DESELECT).is_none(), "{what}");
    }
}

#[test]
fn the_selectable_cell_and_list_fit_in_the_world_on_each_screen() {
    use vale_app::ui::pad::selectable::{
        ACTIVE_LAYER, DESELECT_ALL, SELECT_ALL, SELECTABLE, layer_row_name,
    };
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let rivers = vector(&h, "Rivers");
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.state_mut().globe.tool = Tool::Select;
        h.run_steps(2);
        scroll_strip_to(&mut h, SELECTABLE);
        assert!(control(&h, SELECTABLE).is_some(), "{what}");
        check_controls(&h, &what);
        check_safe(&h, size, safe, &what);
        tap(&mut h, SELECTABLE);
        assert!(h.state().pad.selectable, "{what}");
        let row = layer_row_name("Rivers");
        for name in [ACTIVE_LAYER, SELECT_ALL, DESELECT_ALL] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(rect.height() >= 44.0, "{what}: {name}");
        }
        check_safe(&h, size, safe, &what);
        if control(&h, &row).is_some() {
            tap(&mut h, &row);
            assert!(h.state().selectable_checked(rivers), "{what}");
            assert!(h.state().pad.selectable, "{what}");
        }
        tap(&mut h, ACTIVE_LAYER);
        assert_eq!(
            h.state().selectable,
            vale_app::ui::select::Selectable::Active,
            "{what}"
        );
    }
}

#[test]
fn a_layer_that_does_not_fit_in_the_memory_shows_a_banner_in_the_globe_workspace() {
    let mut h = pad(BOARDS[0]);
    h.run();
    assert_eq!(h.state().pad.banner, None);
    let text = "Not enough memory to paint Height".to_string();
    h.state_mut().memory_note = Some((RasterId(0), text));
    h.run();
    let banner = h.state().pad.banner.expect("a banner");
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(banner.top(), rects.column_top);
    // The Atlas workspace has no brush, so it shows no banner.
    h.state_mut().workspace = Workspace::Atlas;
    h.run();
    assert_eq!(h.state().pad.banner, None);
}

#[test]
fn the_fit_card_shows_the_slider_with_its_three_handles_beside_the_globe() {
    use vale_app::ui::pad::height_fit::{BLACK, CANCEL, DONE, PICK, SEA, WHITE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, _) = fit_pad(size);
        let card = fit_card(&h);
        let screen = h.state().pad.rects.unwrap().screen;
        if size == BOARDS[0] {
            // The card is at the side of the globe.
            assert!(!card.contains(h.state().globe.rect.center()), "{what}");
        } else {
            // On a compact screen, the card is at the bottom.
            assert!(card.bottom() <= screen.bottom() - BANDS.1, "{what}");
            assert!(card.height() <= screen.height() / 2.0 + 1.0, "{what}");
        }
        for name in [SEA, BLACK, WHITE] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            assert!(rect.height() >= 44.0, "{what}: {name} is {rect:?}");
        }
        // The handles keep their order.
        let x = |name: &str| control(&h, name).unwrap().center().x;
        assert!(x(BLACK) < x(SEA) && x(SEA) < x(WHITE), "{what}");
        assert!(h.query_by_label(vale_app::ui::raster_form::TITLE).is_none());
        if size == BOARDS[0] {
            check_controls(&h, &format!("{what} with the fit"));
        }
        screenshot::save(&mut h, &format!("pad-fit-{}", size.0));
        for name in [
            "Increase Black elevation",
            "Increase Sea level grey",
            PICK,
            "Decrease White elevation",
            "Increase Lowest layer elevation",
            "Decrease Highest layer elevation",
            DONE,
            CANCEL,
        ] {
            fit_scroll_to(&mut h, name);
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(
                fit_card(&h).contains_rect(rect),
                "{what}: {name} is {rect:?}"
            );
            assert!(rect.height() >= 44.0, "{what}: {name} is {rect:?}");
        }
    }
}

#[test]
fn a_drag_of_each_handle_changes_the_preview_before_the_release() {
    use vale_app::ui::pad::height_fit::{BLACK, SEA, WHITE};
    type Grey = fn(&vale_app::globe::level_fit::FitInput) -> u16;
    let handles: [(&str, f32, Grey); 3] = [
        (BLACK, 20.0, |i| i.black),
        (SEA, 20.0, |i| i.sea),
        (WHITE, -20.0, |i| i.white),
    ];
    for (name, dx, grey) in handles {
        let (mut h, id) = fit_pad(BOARDS[0]);
        let texels = raster_texels(&h, id);
        let (uniform, before) = (h.state().globe.fit_uniform(), grey(&fit_input(&h)));
        let from = control(&h, name).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, from, None);
        h.step();
        for i in 1..=4 {
            let at = from + vec2(dx * i as f32, 0.0);
            touch(&mut h, egui::TouchPhase::Move, at, None);
            h.step();
        }
        let after = grey(&fit_input(&h));
        assert_eq!(after > before, dx > 0.0, "{name}: {before} {after}");
        assert_ne!(after, before, "{name}");
        assert_ne!(h.state().globe.fit_uniform(), uniform, "{name}");
        touch(
            &mut h,
            egui::TouchPhase::End,
            from + vec2(4.0 * dx, 0.0),
            None,
        );
        h.run_steps(3);
        assert_eq!(raster_texels(&h, id), texels, "{name}");
        // The handle follows the finger.
        let moved = control(&h, name).unwrap().center().x - from.x;
        assert!((moved - 4.0 * dx).abs() < 4.0, "{name}: {moved}");
    }
}

#[test]
fn the_globe_turns_and_zooms_while_the_fit_is_open() {
    let (mut h, id) = fit_pad(BOARDS[0]);
    let texels = raster_texels(&h, id);
    let at = globe_spot(&h);
    assert!(!fit_card(&h).contains(at));
    let before = h.state().globe.view;
    drag(&mut h, at, at + vec2(60.0, 0.0), None);
    let turned = h.state().globe.view;
    assert_ne!(turned.rot, before.rot);
    // Two fingers that move apart zoom.
    let finger = |h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2| {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    let (a, b) = (at - vec2(40.0, 0.0), at + vec2(40.0, 0.0));
    let (a2, b2) = (a - vec2(40.0, 0.0), b + vec2(40.0, 0.0));
    finger(&mut h, 1, egui::TouchPhase::Start, a);
    finger(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::Move, a2);
    finger(&mut h, 2, egui::TouchPhase::Move, b2);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::End, a2);
    finger(&mut h, 2, egui::TouchPhase::End, b2);
    h.run_steps(3);
    assert!(
        h.state().globe.view.zoom > turned.zoom * 1.5,
        "a pinch zooms"
    );
    assert_eq!(raster_texels(&h, id), texels);
    assert!(h.state().height_fit.is_some());
}

#[test]
fn done_and_cancel_end_the_fit_of_a_layer_that_has_a_heightmap() {
    use vale_app::ui::pad::height_fit::{CANCEL, DONE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        // The fit of an existing layer has no Back button.
        let (mut h, id) = fit_pad(size);
        let back = format!("Back to {}", raster_form::TITLE);
        assert!(control(&h, &back).is_none(), "{what}");
        // Cancel puts back the heightmap from before the import.
        fit_tap(&mut h, CANCEL);
        assert!(h.state().height_fit.is_none(), "{what}");
        assert!(h.state().pad.fit_card.is_none(), "{what}");
        let map = h.state().globe.raster_map(id).unwrap();
        let level = Elevation::default().level(100.0);
        assert_eq!(map.get(0, 0, 0), level, "{what}");
        // The close button of the sheet is a cancel too.
        if size == BOARDS[3] {
            let (mut h, _) = fit_pad(size);
            tap(
                &mut h,
                &format!("Close {}", vale_app::ui::pad::height_fit::TITLE),
            );
            assert!(h.state().height_fit.is_none(), "{what}");
            assert!(!h.state().pad.dock().is_open(Panel::Fit), "{what}");
        }
        // Done writes the levels of the fit.
        let (mut h, id) = fit_pad(size);
        let texels = raster_texels(&h, id);
        h.state_mut().set_fit_black_m(-10.0);
        fit_tap(&mut h, "Increase Black elevation");
        fit_tap(&mut h, DONE);
        assert!(h.state().height_fit.is_none(), "{what}");
        assert!(h.state().doc.project.raster(id).is_some(), "{what}");
        assert_ne!(raster_texels(&h, id), texels, "{what}");
    }
}

/// The form of a new height layer with the image of the menu row
/// "Heightmap…", in a world with no raster layer.
fn heightmap_form(size: (f32, f32)) -> Pad {
    let path = heightmap_file("pad-new-height.png", 512, 256);
    let mut h = empty_pad(size);
    h.state_mut().form_face_size = Some(64);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    scroll_menu_to(&mut h, NEW_HEIGHTMAP);
    tap(&mut h, NEW_HEIGHTMAP);
    let action = h.state_mut().actions.pop();
    assert_eq!(action, Some(Action::ImportHeightmapDialog));
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.run_steps(3);
    h
}

#[test]
fn back_cancel_and_done_on_the_fit_of_a_new_layer() {
    use vale_app::ui::pad::height_fit::{CANCEL, DONE};
    let back = format!("Back to {}", raster_form::TITLE);
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = heightmap_form(size);
        form_tap(&mut h, raster_form::ADJUST);
        assert_eq!(h.state().doc.project.rasters().len(), 1, "{what}");
        assert!(h.state().raster_form.is_none(), "{what}");
        // Back gives the form again with its values, and no layer.
        tap(&mut h, &back);
        assert!(h.state().height_fit.is_none(), "{what}");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");
        let form = h.state().raster_form.clone().expect("the form");
        assert_eq!(form.name, "pad-new-height", "{what}");
        assert!(form.fits() && form.face_size == 64, "{what}");

        // Cancel closes the fit and the form, and the layer goes.
        form_tap(&mut h, raster_form::ADJUST);
        fit_tap(&mut h, CANCEL);
        assert!(h.state().height_fit.is_none(), "{what}");
        assert!(h.state().raster_form.is_none(), "{what}");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");

        // Done keeps the layer, and it is selected.
        let mut h = heightmap_form(size);
        form_tap(&mut h, raster_form::ADJUST);
        let id = h.state().height_fit.as_ref().unwrap().raster;
        fit_tap(&mut h, DONE);
        let state = h.state();
        assert!(
            state.height_fit.is_none() && state.fit_form.is_none(),
            "{what}"
        );
        assert_eq!(state.selected_raster(), Some(id), "{what}");
        assert_eq!(state.pad.layer, Some(LayerRef::Raster(id)), "{what}");
        assert_eq!(raster_name(&h, id), "pad-new-height", "{what}");
    }
}

#[test]
fn the_fit_shows_at_once_with_the_progress_of_the_read() {
    use vale_app::ui::pad::height_fit::{READING, SEA};
    let mut h = heightmap_form(BOARDS[0]);
    h.state_mut().headless = false;
    form_tap(&mut h, raster_form::ADJUST);
    // The card shows before the read ends, with the progress in the place
    // of the histogram.
    assert!(h.state().fit_pending().is_some());
    assert!(h.state().height_fit.is_none());
    assert!(h.state().pad.fit_card.is_some());
    assert!(h.query_by_label(READING).is_some());
    assert!(control(&h, SEA).is_none());
    let start = std::time::Instant::now();
    while h.state().height_fit.is_none() {
        assert!(start.elapsed().as_secs() < 30, "the read did not end");
        h.step();
    }
    h.run_steps(2);
    assert!(h.query_by_label(READING).is_none());
    assert!(control(&h, SEA).is_some());
}

#[test]
fn the_fit_is_a_panel_that_hides_and_comes_back_with_the_fit_open() {
    use vale_app::ui::pad::dock_ui::{SHOW_DOCK, move_name};
    use vale_app::ui::pad::height_fit::{SEA, TITLE};
    // On an iPad, a swipe on the header hides the dock, and the tab at the
    // edge brings it back.
    let (mut h, _) = fit_pad(BOARDS[0]);
    assert!(h.state().pad.dock().shows(Panel::Fit));
    assert!(panel(&h, Panel::Fit).is_some());
    drag_header(&mut h, &move_name(TITLE), vec2(240.0, 10.0));
    assert!(h.state().pad.docks.world.collapsed);
    assert!(h.state().height_fit.is_some() && h.state().globe.fitting().is_some());
    assert!(panel(&h, Panel::Fit).is_none());
    // The globe turns while the panel is away.
    let at = h.state().globe.rect.center();
    let before = h.state().globe.view;
    drag(&mut h, at, at + vec2(60.0, 0.0), None);
    assert_ne!(h.state().globe.view.rot, before.rot);
    tap(&mut h, SHOW_DOCK);
    assert!(panel(&h, Panel::Fit).is_some());
    assert!(control(&h, SEA).is_some());
    // On a phone, the sheet goes down and comes up again.
    let (mut h, _) = fit_pad(BOARDS[3]);
    assert_eq!(h.state().pad.sheet_panel(), Some(Panel::Fit));
    lower_sheet(&mut h);
    assert!(h.state().height_fit.is_some());
    assert!(control(&h, SEA).is_none());
    sheet_up(&mut h);
    assert_eq!(h.state().pad.sheet_panel(), Some(Panel::Fit));
    fit_scroll_to(&mut h, SEA);
    assert!(control(&h, SEA).is_some());
    // The end of the fit takes the panel out of the dock.
    h.state_mut().cancel_height_fit();
    h.run_steps(3);
    assert!(!h.state().pad.dock().is_open(Panel::Fit));
    assert!(!h.state().pad.docks.text().contains("fit"));
}

#[test]
fn the_panel_of_the_fit_hides_while_the_pick_is_armed() {
    use vale_app::ui::pad::height_fit::{PICK, PICK_CANCEL};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, id) = fit_pad(size);
        fit_tap(&mut h, PICK);
        h.run_steps(30);
        // The panel goes away, and the bar of the pick shows.
        let shown = |h: &Pad| control(h, PICK).is_some();
        assert!(!shown(&h), "{what}");
        assert!(control(&h, PICK_CANCEL).is_some(), "{what}");
        let at = globe_spot(&h);
        let dir = h.state().globe.unproject(at).unwrap();
        let grey = h.state().globe.raster_map(id).unwrap().sample(dir);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(30);
        assert_eq!(fit_input(&h).sea, grey, "{what}");
        // The panel comes back after the tap.
        assert!(control(&h, PICK_CANCEL).is_none(), "{what}");
        assert!(shown(&h), "{what}");
        // Cancel ends the pick, and the panel comes back.
        fit_tap(&mut h, PICK);
        h.run_steps(30);
        assert!(!shown(&h), "{what}");
        tap(&mut h, PICK_CANCEL);
        h.run_steps(30);
        assert!(!h.state().height_fit.as_ref().unwrap().picking, "{what}");
        assert!(shown(&h), "{what}");
    }
}

#[test]
fn the_fit_shows_the_elevations_of_the_image() {
    use vale_app::ui::pad::height_fit::{EXTENT, extent_text};
    let (mut h, _) = fit_pad(BOARDS[0]);
    let text = |h: &Pad| extent_text(&h.state().height_fit.as_ref().unwrap().fit).unwrap();
    assert!(text(&h).starts_with(EXTENT));
    assert!(h.query_by_label(&text(&h)).is_some());
    // The line follows the levels.
    let before = text(&h);
    h.state_mut().set_fit_white_m(1000.0);
    h.run_steps(2);
    assert_ne!(text(&h), before);
    assert!(h.query_by_label(&text(&h)).is_some());
}

#[test]
fn the_form_shows_a_preview_of_a_heightmap_with_its_elevations() {
    use vale_app::ui::pad::height_fit::{EXTENT, extent_text};
    let path = heightmap_file("pad-preview.png", 256, 128);
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        form_with_image(&mut h, PRESETS[raster_form::HEIGHT].name, path.clone());
        let adjust = control(&h, raster_form::ADJUST);
        assert!(adjust.is_some(), "{what}");
        let text = |h: &Pad| {
            let form = h.state().raster_form.as_ref().unwrap();
            extent_text(&form.first_fit().unwrap()).unwrap()
        };
        assert!(text(&h).starts_with(EXTENT), "{what}");
        assert!(h.query_by_label(raster_form::PREVIEW).is_some(), "{what}");
        assert!(h.query_by_label(&text(&h)).is_some(), "{what}");
        // The line follows the range.
        let before = text(&h);
        h.state_mut().raster_form.as_mut().unwrap().max = "3000".into();
        h.run_steps(2);
        assert_ne!(text(&h), before, "{what}");
        assert!(h.query_by_label(&text(&h)).is_some(), "{what}");
        // An empty layer and a layer of another kind have no preview.
        tap(&mut h, raster_form::SOURCES[0]);
        assert!(h.query_by_label(raster_form::PREVIEW).is_none(), "{what}");
        tap(&mut h, raster_form::SOURCES[1]);
        assert!(h.query_by_label(raster_form::PREVIEW).is_some(), "{what}");
        tap(&mut h, "Custom");
        assert!(h.query_by_label(raster_form::PREVIEW).is_none(), "{what}");
        // During the read of the image, the space of the preview is there
        // with no line.
        tap(&mut h, PRESETS[raster_form::HEIGHT].name);
        let form = h.state_mut().raster_form.as_mut().unwrap();
        form.set_image(path.clone());
        h.run_steps(2);
        assert!(h.query_by_label(raster_form::PREVIEW).is_some(), "{what}");
        assert!(h.query_by_label_contains(EXTENT).is_none(), "{what}");
        // The rows below the preview keep their place.
        assert_eq!(control(&h, raster_form::ADJUST), adjust, "{what}");
    }
}

#[test]
fn each_way_in_reaches_the_fit() {
    let back = format!("Back to {}", raster_form::TITLE);
    let path = heightmap_file("pad-way-in.png", 256, 128);
    // The row "Heightmap…" of the menu of the new layers.
    let mut h = heightmap_form(BOARDS[0]);
    assert!(control(&h, raster_form::DARKEST_VALUE).is_none());
    form_tap(&mut h, raster_form::ADJUST);
    assert!(h.state().height_fit.is_some() && control(&h, &back).is_some());
    // A file on the window.
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().form_face_size = Some(64);
    h.state_mut().drop_heightmap(path.clone());
    h.run_steps(2);
    assert!(h.state().raster_form.as_ref().is_some_and(|f| f.fits()));
    form_tap(&mut h, raster_form::ADJUST);
    assert!(h.state().height_fit.is_some() && control(&h, &back).is_some());
    // "Choose image…" in the form of a new raster layer with the height
    // preset.
    let mut h = empty_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    form_with_image(&mut h, PRESETS[raster_form::HEIGHT].name, path.clone());
    assert!(control(&h, raster_form::DARKEST_VALUE).is_none());
    assert!(control(&h, raster_form::ADJUST).is_some());
    // An empty height layer has no fit.
    tap(&mut h, raster_form::SOURCES[0]);
    assert!(control(&h, raster_form::ADJUST).is_none());
    tap(&mut h, raster_form::SOURCES[1]);
    assert!(h.state().actions.is_empty());
    form_scroll_to(&mut h, raster_form::ADD);
    assert!(control(&h, raster_form::ADD).is_some());
    form_tap(&mut h, raster_form::ADJUST);
    assert!(h.state().height_fit.is_some() && control(&h, &back).is_some());
    // "Import heightmap…" of a height layer opens the fit with no form.
    let (h, _) = fit_pad(BOARDS[0]);
    assert!(h.state().fit_form.is_none() && control(&h, &back).is_none());
}
