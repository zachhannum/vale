//! The tool strip, the brush cells, and the flyouts of the modes.

use crate::*;

#[test]
fn the_brush_cells_are_on_for_a_selected_raster_layer_only() {
    let mut h = pad(BOARDS[0]);
    let cells = [SCULPT, TERRAIN, STRIP_SIZE, STRIP_STRENGTH];
    let on = |h: &Pad| cells.map(|name| control(h, name).is_some());
    assert_eq!(on(&h), [true; 4]);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(on(&h), [false; 4]);
    // The cells stay in their places, and the Move cell is the tool.
    let tools = h.state().pad.rects.unwrap().tools;
    assert!(tools.contains_rect(control(&h, "Pan").unwrap()));
    assert!(!h.state().globe.brushing());
    let height = h.state().doc.project.rasters()[0].id;
    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.run_steps(2);
    assert_eq!(on(&h), [true; 4]);
    assert!(h.state().globe.brushing());

    // A raster layer of another unit has no mode that needs heights.
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 256,
        rock_cell: None,
    };
    h.state_mut().globe.brush.mode = Mode::Carve;
    h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    assert!(!h.state().globe.is_height());
    // The Terrain cell is off, and the Sculpt cell stays on.
    assert!(control(&h, TERRAIN).is_none());
    assert!(disabled(&h, TERRAIN));
    assert!(!disabled(&h, SCULPT));
    let terrain = control(&h, SCULPT).unwrap().translate(vec2(0.0, 52.0));
    finger_tap(&mut h, terrain.center());
    assert_eq!(h.state().pad.flyouts.open, None);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    open_modes(&mut h);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Sculpt))
    );
    for (name, ..) in ModeGroup::Sculpt.modes() {
        assert!(control(&h, name).is_some(), "{name}");
    }
    tap(&mut h, "Warp");
    assert_eq!(h.state().globe.brush.mode, Mode::Warp);
}

fn select_named(h: &mut Pad, name: &str) {
    let layers = h.state().doc.project.layers();
    let layer = layers.iter().find(|l| l.name == name).unwrap();
    let layer = match layer.kind {
        LayerKind::Raster(id) => LayerRef::Raster(id),
        LayerKind::Vector(_) => LayerRef::Vector(layer.id),
        LayerKind::Image(id) => LayerRef::Image(id),
    };
    h.state_mut().select(Some(layer));
    h.run_steps(2);
}

#[test]
fn a_tap_on_an_off_brush_cell_says_to_select_a_layer_that_it_edits() {
    for size in BOARDS {
        let mut h = pad(size);
        select_named(&mut h, "Rivers");
        let tool = h.state().globe.tool;
        assert_eq!(why_off(&mut h, TERRAIN), "Select a height layer");
        assert_eq!(why_off(&mut h, SCULPT), "Select a raster layer");
        assert_eq!(h.state().globe.tool, tool, "{size:?}");
        assert_eq!(h.state().globe.brush.mode, Mode::Raise);
        assert_eq!(h.state().pad.flyouts.open, None);
    }
}

#[test]
fn a_tap_on_an_off_brush_cell_says_to_add_a_layer_that_it_edits() {
    let mut h = empty_pad(BOARDS[0]);
    assert!(h.state().doc.project.rasters().is_empty());
    assert_eq!(why_off(&mut h, SCULPT), "Add a raster layer");
    assert_eq!(why_off(&mut h, TERRAIN), "Add a height layer");
    h.state_mut().add_raster(rain()).unwrap();
    h.run_steps(2);
    assert!(control(&h, SCULPT).is_some());
    assert_eq!(why_off(&mut h, TERRAIN), "Add a height layer");
    h.state_mut().add_height();
    select_named(&mut h, "Rain");
    assert_eq!(why_off(&mut h, TERRAIN), "Select a height layer");
}

#[test]
fn a_tap_on_an_off_cell_of_a_hidden_layer_says_to_show_it() {
    let mut h = pad(BOARDS[0]);
    let id = h.state().doc.project.rasters()[0].id;
    let layer = h.state().doc.project.raster_layer(id).unwrap().id;
    h.state_mut().set_layer_visible(layer, false);
    h.run_steps(2);
    assert_eq!(why_off(&mut h, SCULPT), "Show the layer");
    assert_eq!(why_off(&mut h, TERRAIN), "Show the layer");

    select_named(&mut h, "Rivers");
    assert!(control(&h, VECTOR).is_some());
    let rivers = h
        .state()
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    h.state_mut().set_layer_visible(rivers, false);
    h.run_steps(2);
    assert_eq!(why_off(&mut h, VECTOR), "Show the layer");
}

#[test]
fn a_tap_on_an_off_vector_cell_says_to_select_or_add_a_vector_layer() {
    let mut h = pad(BOARDS[0]);
    assert_eq!(why_off(&mut h, VECTOR), "Select a vector layer");
    let vectors: Vec<_> = (h.state().doc.project.layers().iter())
        .filter(|l| matches!(l.kind, LayerKind::Vector(_)))
        .map(|l| l.id)
        .collect();
    assert!(!vectors.is_empty());
    for id in vectors {
        assert!(h.state_mut().remove_layer(id));
    }
    h.run_steps(2);
    assert_eq!(why_off(&mut h, VECTOR), "Add a vector layer");
}

#[test]
fn the_reason_of_an_off_cell_goes_after_its_time_and_at_a_tap_elsewhere() {
    let mut h = pad(BOARDS[0]);
    select_named(&mut h, "Rivers");
    let reason = why_off(&mut h, TERRAIN);
    let shows = |h: &Pad| {
        let shown = painted_texts(h).iter().any(|t| t.0 == reason);
        assert_eq!(shown, h.state().pad.flyouts.tip_rect.is_some());
        shown
    };
    let steps = (vale_app::ui::pad::flyout::WHY_TIME * 4.0) as usize + 1;
    h.run_steps(steps);
    assert!(!shows(&h));

    assert_eq!(why_off(&mut h, TERRAIN), reason);
    let elsewhere = h.state().globe.rect.center();
    finger_tap(&mut h, elsewhere);
    assert!(!shows(&h));
}

#[test]
fn the_blend_page_sets_the_blend_mode_and_is_one_undo_step() {
    use vale_store::BlendMode;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let height = h.state().doc.project.rasters()[0].id;
        let blend = |h: &Pad| h.state().doc.project.raster(height).unwrap().blend;
        assert_eq!(blend(&h), BlendMode::Normal, "{what}");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        scroll_to(&mut h, raster::BLEND);
        tap(&mut h, raster::BLEND);
        check_controls(&h, &format!("{what} with the blend page"));
        tap(&mut h, "Blend mode Multiply");
        let card = panel(&h, Panel::Layers).unwrap();
        for mode in BlendMode::ALL {
            let name = format!(
                "{} {}",
                raster::BLEND,
                vale_app::ui::elevation::blend_label(mode)
            );
            scroll_to(&mut h, &name);
            let rect = control(&h, &name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(blend(&h), BlendMode::Multiply, "{what}");
        let style = h.state().doc.project.raster_layer(height).unwrap();
        let style = vale_style::LayerStyle::from_json(style.style.as_deref().unwrap()).unwrap();
        assert_eq!(
            style.raster_symbolizer().unwrap().blend,
            BlendMode::Multiply
        );
        tap(&mut h, "Undo");
        assert_eq!(blend(&h), BlendMode::Normal, "{what}");
    }
}

#[test]
fn the_tool_strip_has_six_cells_on_each_screen() {
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let rects = h.state().pad.rects.unwrap();
        // The landscape iPhone is too short for the column, so the column
        // scrolls.
        let full = size.1 > 400.0;
        assert_eq!(rects.tool_cells, TOOLS, "{what}");
        if rects.row {
            // On a compact screen, the strip is a row inside the margins,
            // with the cells on the columns of the grid.
            let width = size.0 - safe[1] - safe[3] - 32.0;
            assert_eq!(rects.tools.width(), width, "{what}");
            let grid = rects.grid.unwrap();
            assert_eq!(grid.columns, TOOLS, "{what}");
            let sculpt = control(&h, SCULPT).unwrap();
            assert_eq!(sculpt.left(), grid.cell_left(0), "{what}");
            assert_eq!(sculpt.size(), vec2(44.0, 44.0), "{what}");
        } else if rects.rail {
            // The rail stands at the right inset, with the six tools at
            // its bottom, on the line of the bottom band.
            let inset = rects.inset;
            assert_eq!(rects.tools.right(), size.0 - safe[1] - inset, "{what}");
            assert_eq!(rects.tools.bottom(), size.1 - inset, "{what}");
            let cells = (size.1 - safe[2].max(20.0)).min(size.1 - inset - 6.0);
            assert_eq!(rects.tools_content().bottom(), cells + 6.0, "{what}");
            let top = cells - 6.0 * 44.0;
            assert_eq!(control(&h, SCULPT).unwrap().top(), top, "{what}");
        } else {
            // The tool column has the six tools at its top, and below them
            // the controls of the tool.
            let top = rects.tools.top() + 6.0;
            assert_eq!(control(&h, SCULPT).unwrap().top(), top, "{what}");
            assert!(rects.column_content > 12.0 + 6.0 * 44.0, "{what}");
            let scrolls = rects.column_content > rects.tools.height() + 0.5;
            assert_eq!(scrolls, !full, "{what}");
        }
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert!(screen.contains_rect(rects.tools), "{what}");
        // The cells that are on show in this order.
        let shows = |h: &Pad, cells: &[&str]| {
            let strip = strip(h);
            if full {
                assert_eq!(strip, cells, "{what}");
            } else {
                assert!(
                    cells.windows(strip.len()).any(|w| w == strip),
                    "{what}: {strip:?}"
                );
            }
        };
        // With a raster layer, the Vector cell is off.
        shows(&h, &[SCULPT, TERRAIN, select::TOOL, "Pan", MEASURE]);
        assert!(disabled(&h, VECTOR), "{what}");
        check_controls(&h, &what);
        check_safe(&h, size, safe, &what);
        // With a vector layer, the brush cells are off.
        let rivers = vector(&h, "Rivers");
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.run_steps(2);
        shows(&h, &[VECTOR, select::TOOL, "Pan", MEASURE]);
        assert!(disabled(&h, SCULPT) && disabled(&h, TERRAIN), "{what}");
        check_controls(&h, &format!("{what} with a line layer"));
        check_safe(&h, size, safe, &what);
        for card in cards(&h) {
            assert!(screen.contains_rect(card), "{what}: {card:?}");
        }
        scroll_strip_to(&mut h, MEASURE);
        assert!(strip(&h).contains(&MEASURE.to_string()), "{what}");
    }
}

#[test]
fn a_tap_on_the_brush_cell_chooses_the_brush_in_its_mode() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.brush.mode = Mode::Erode;
    quick_tap(&mut h, "Pan");
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(toggled(&h, TERRAIN), Some(false));
    assert_eq!(face(&h, ModeGroup::Terrain), "Erode");
    assert_eq!(face(&h, ModeGroup::Sculpt), "Raise");
    quick_tap(&mut h, TERRAIN);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Erode)
    );
    assert_eq!(s.pad.flyouts.open, None);
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    assert_eq!(toggled(&h, SCULPT), Some(false));
}

#[test]
fn each_brush_cell_remembers_the_last_mode_of_its_group() {
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, "Push");
    choose_mode(&mut h, "Erode");
    assert_eq!(face(&h, ModeGroup::Sculpt), "Push");
    assert_eq!(face(&h, ModeGroup::Terrain), "Erode");
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    assert_eq!(toggled(&h, SCULPT), Some(false));
    quick_tap(&mut h, SCULPT);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Push)
    );
    assert_eq!(s.pad.flyouts.open, None);
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert_eq!(toggled(&h, TERRAIN), Some(false));
    quick_tap(&mut h, TERRAIN);
    assert_eq!(h.state().globe.brush.mode, Mode::Erode);
    assert_eq!(face(&h, ModeGroup::Sculpt), "Push");
    // After the Move tool, each cell keeps its mode.
    quick_tap(&mut h, "Pan");
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
}

#[test]
fn each_flyout_lists_the_modes_of_its_group_and_fits_on_each_screen() {
    let duo = DUO.map(|(_, (w, h), safe)| ((w as f32, h as f32), safe));
    for (size, safe) in measure_screens().into_iter().chain(duo) {
        let mut h = safe_pad(size, safe);
        show_all_modes(&mut h);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        for group in ModeGroup::ALL {
            let what = format!("{size:?} {}", group.name());
            open_group(&mut h, group);
            let flyout = h.state().pad.flyouts.rect.unwrap();
            assert!(screen.contains_rect(flyout), "{what}: {flyout:?}");
            let cell = control(&h, group.name()).unwrap();
            let rects = h.state().pad.rects.unwrap();
            let tools = rects.tools;
            if rects.row {
                // In the row layout, the flyout is above the card of the
                // rows.
                let bar = rects.bar.unwrap();
                assert_eq!(flyout.bottom(), bar.top() - 12.0, "{what}");
                assert!(flyout.top() >= rects.column_top, "{what}");
            } else if rects.rail {
                // The flyout of a cell of the rail is at its left.
                assert_eq!(flyout.right(), tools.left() - 12.0, "{what}");
                assert!(flyout.top() <= cell.top(), "{what}");
            } else {
                assert_eq!(flyout.left(), tools.right() + 12.0, "{what}");
                assert!(flyout.top() <= cell.top(), "{what}");
            }
            for name in all_modes() {
                let mine = group.modes().iter().any(|(mode, ..)| *mode == name);
                assert!(mine || control(&h, name).is_none(), "{what}: {name}");
            }
            check_controls(&h, &what);
            check_safe(&h, size, safe, &what);
            // A flyout that is shorter than its rows scrolls to each row.
            for (name, ..) in group.modes() {
                show_section(&mut h, name);
                for _ in 0..4 {
                    if control(&h, name).is_some() {
                        break;
                    }
                    let menu = menu_of(&h);
                    let from = menu.center();
                    drag(&mut h, from, from - vec2(0.0, 0.4 * menu.height()), None);
                }
                let row = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
                let menu = menu_of(&h);
                assert!(screen.contains_rect(menu), "{what}: {menu:?}");
                // A submenu does not cover the tool strip.
                assert!(!menu.intersects(tools), "{what}: {menu:?}");
                assert!(menu.contains_rect(row), "{what}: {name}");
            }
            quick_tap(&mut h, group.name());
            assert_eq!(h.state().pad.flyouts.open, None, "{what}");
        }
    }
}

#[test]
fn a_hold_or_a_second_tap_on_the_brush_cell_opens_the_flyout() {
    let mut h = pad(BOARDS[0]);
    show_all_modes(&mut h);
    let tools = h.state().pad.rects.unwrap().tools;
    quick_tap(&mut h, "Pan");
    // A hold opens the flyout, and the end of the hold is not a tap.
    for group in ModeGroup::ALL {
        let name = group.name();
        hold_cell(&mut h, name);
        assert_eq!(
            h.state().pad.flyouts.open,
            Some(Flyout::Brush(group)),
            "{name}"
        );
        assert_eq!(h.state().globe.tool, Tool::Pan, "{name}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        let cell = control(&h, name).unwrap();
        // The list starts at the top of its cell. A list that would pass
        // the bottom of the screen moves up, and it stays beside its cell.
        assert_eq!(flyout.left(), tools.right() + 12.0);
        assert!(flyout.top() <= cell.top() && flyout.bottom() >= cell.bottom());
        if group == ModeGroup::Sculpt {
            assert_eq!(flyout.top(), cell.top());
        }
        // A list taller than the screen scrolls to its last rows.
        for (mode, ..) in group.modes() {
            show_section(&mut h, mode);
            scroll_flyout_to(&mut h, mode);
            let row = control(&h, mode).unwrap();
            assert!(menu_of(&h).contains_rect(row), "{mode}");
        }
        assert_eq!(strip(&h), [SCULPT, TERRAIN, select::TOOL, "Pan", MEASURE]);
        check_controls(&h, &format!("the flyout of {name}"));

        // A press outside closes the flyout and changes nothing.
        let outside = flyout.right_bottom().max(menu_of(&h).right_bottom()) + vec2(40.0, 40.0);
        finger_tap(&mut h, outside);
        let s = h.state();
        assert!(s.pad.flyouts.open.is_none() && s.pad.flyouts.rect.is_none());
        assert!(control(&h, "Weather").is_none());
        assert_eq!(s.globe.tool, Tool::Pan);
    }

    // The first tap chooses the brush, the second tap opens the flyout,
    // and a third tap closes it.
    quick_tap(&mut h, SCULPT);
    assert!(h.state().globe.brushing() && h.state().pad.flyouts.open.is_none());
    quick_tap(&mut h, SCULPT);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Sculpt))
    );
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().pad.flyouts.open, None);

    // A tap on the other cell chooses its mode and closes the flyout.
    quick_tap(&mut h, SCULPT);
    quick_tap(&mut h, TERRAIN);
    assert_eq!(h.state().globe.brush.mode, Mode::Mountains);
    assert_eq!(h.state().pad.flyouts.open, None);

    // A hold while the brush is the tool opens the flyout too.
    hold_cell(&mut h, TERRAIN);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Terrain))
    );
    // A tap on another control closes it.
    open_panel(&mut h, "Layers");
    assert!(h.state().pad.flyouts.open.is_none() && h.state().pad.is_open(Panel::Layers));

    // The flyout opens while the Brush panel is open.
    tap(&mut h, "Brush settings");
    open_modes(&mut h);
    assert!(h.state().pad.flyouts.rect.is_some());
    assert!(h.state().pad.is_open(Panel::Brush));
}

#[test]
fn the_terrain_flyout_opens_a_submenu_for_each_section() {
    let sections = ModeGroup::Terrain.sections();
    let modes = ModeGroup::Terrain.modes();
    // Each mode is in one section.
    let count: usize = sections.iter().map(|s| s.3.len()).sum();
    assert_eq!(count, modes.len());
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        show_all_modes(&mut h);
        let screen = h.state().pad.rects.unwrap().screen;
        choose_mode(&mut h, panels::HOTSPOT);
        // The flyout lists the sections, and no mode.
        open_modes(&mut h);
        let flyout = h.state().pad.flyouts.rect.unwrap();
        for (.., name, _, _) in sections {
            assert!(control(&h, name).is_some(), "{name}");
        }
        assert!(modes.iter().all(|(mode, ..)| control(&h, mode).is_none()));
        assert!(h.state().pad.flyouts.sub_rect.is_none());
        for (section, name, _, range) in sections {
            // A section opens its submenu beside the flyout, and it changes
            // neither the mode nor the flyout.
            quick_tap(&mut h, name);
            let s = h.state();
            assert_eq!(s.pad.flyouts.open, Some(Flyout::Brush(ModeGroup::Terrain)));
            assert_eq!(s.pad.flyouts.rect, Some(flyout), "{section}");
            assert_eq!(s.globe.brush.mode, Mode::Hotspot, "{section}");
            let sub = s.pad.flyouts.sub_rect.unwrap();
            assert!(screen.contains_rect(sub), "{section}: {sub:?}");
            assert!(sub.left() >= flyout.right(), "{section}");
            // Each row of the section fits, so the submenu does not scroll.
            for (i, (mode, ..)) in modes.iter().enumerate() {
                let row = control(&h, mode);
                assert_eq!(row.is_some(), range.contains(&i), "{section}: {mode}");
                assert!(
                    row.is_none_or(|r| sub.contains_rect(r)),
                    "{section}: {mode}"
                );
            }
            check_controls(&h, &format!("{board:?} with the {section} submenu"));
        }
        // A mode of a submenu closes the flyout and its submenu.
        tap(&mut h, "Trench");
        let s = h.state();
        assert_eq!(s.globe.brush.mode, Mode::Trench);
        assert_eq!(s.pad.flyouts.open, None);
        assert!(s.pad.flyouts.sub_rect.is_none());
        // A press outside closes both, and the flyout opens again with no
        // submenu.
        open_modes(&mut h);
        quick_tap(&mut h, "Land modes");
        let outside = screen.right_bottom() - vec2(40.0, 40.0);
        finger_tap(&mut h, outside);
        assert_eq!(h.state().pad.flyouts.open, None);
        open_modes(&mut h);
        assert!(h.state().pad.flyouts.sub_rect.is_none());
        assert!(control(&h, panels::MOUNTAINS).is_none());
    }
}

#[test]
fn a_hold_on_a_section_shows_its_name() {
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, panels::MOUNTAINS);
    open_modes(&mut h);
    let pos = control(&h, "Erosion modes").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.flyouts.tip.is_some() {
            break;
        }
    }
    let tip = h.state().pad.flyouts.tip.clone().unwrap();
    assert_eq!(tip.name, "Erosion");
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

#[test]
fn a_mode_of_the_flyout_sets_the_mode_and_the_face_of_the_cell() {
    let mut h = pad(BOARDS[0]);
    show_all_modes(&mut h);
    for group in ModeGroup::ALL {
        for &(name, icon, mode) in group.modes() {
            // A row of the flyout also chooses the brush.
            quick_tap(&mut h, "Pan");
            choose_mode(&mut h, name);
            let s = h.state();
            assert_eq!((s.globe.tool, s.globe.brush.mode), (Tool::Brush, mode));
            assert!(
                s.pad.flyouts.open.is_none() && s.pad.flyouts.rect.is_none(),
                "{name}"
            );
            let i = ModeGroup::ALL.iter().position(|g| *g == group).unwrap();
            assert_eq!(s.pad.brush_faces[i], Some((name, icon)), "{name}");
            assert_eq!(toggled(&h, group.name()), Some(true), "{name}");
        }
    }

    // The Brush panel has the angle in the Weather mode only.
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush angle value").is_none());
    choose_mode(&mut h, "Weather");
    assert_eq!(h.state().globe.brush.mode, Mode::Weather);
    assert!(h.state().pad.is_open(Panel::Brush));
    type_value(&mut h, "Brush angle", "30");
    assert!((h.state().globe.brush.talus_deg - 20.0).abs() < 1e-9);
    step(&mut h, "Brush angle", false);
    assert!((h.state().globe.brush.talus_deg - 10.0).abs() < 1e-9);
}

#[test]
fn the_vector_cell_is_off_with_no_vector_layer_and_follows_the_kind() {
    use vale_store::GeometryKind;
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    h.state_mut().select(None);
    h.run_steps(2);
    assert!(disabled(&h, VECTOR));
    assert!(control(&h, VECTOR).is_none());
    assert_eq!(h.state().pad.vector_face, None);
    for (kind, name, tool) in [
        (GeometryKind::Line, LINE, Tool::Line),
        (GeometryKind::Polygon, POLYGON, Tool::Polygon),
        (GeometryKind::Point, vale_app::ui::pad::POINT, Tool::Point),
    ] {
        let id = h.state_mut().doc.add_layer(kind);
        h.state_mut().select(Some(LayerRef::Vector(id)));
        h.run_steps(2);
        assert_eq!(control(&h, VECTOR), Some(draw), "{name}");
        assert_eq!(h.state().pad.vector_face, Some(name));
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().globe.tool, tool, "{name}");
        assert_eq!(toggled(&h, VECTOR), Some(true), "{name}");
    }
    h.state_mut().select(None);
    h.run_steps(2);
    assert!(disabled(&h, VECTOR));
}

#[test]
fn the_rows_of_a_section_card_are_at_most_4_points_narrower_than_the_panel() {
    use vale_app::ui::pad::copy_style::COPY_STYLE_FROM;
    use vale_app::ui::pad::raster::BLEND;
    use vale_shell::dock::model::{MIN_WIDTH, WIDTH};
    // The Blend mode row is on the card of the Style section, and the Copy
    // style row is on no card.
    let check = |h: &mut Pad, what: &str| {
        scroll_to(h, BLEND);
        let row = control(h, BLEND).unwrap_or_else(|| panic!("{what}: no {BLEND}"));
        scroll_to_control(h, COPY_STYLE_FROM);
        let full = control(h, COPY_STYLE_FROM).unwrap_or_else(|| panic!("{what}: no copy row"));
        let card = panel(h, Panel::Layers).unwrap();
        assert!(
            card.left() <= full.left() && full.right() <= card.right(),
            "{what}"
        );
        let narrower = full.width() - row.width();
        assert!((0.0..=4.0).contains(&narrower), "{what}: {row:?} {full:?}");
        assert!(
            row.left() >= full.left() && row.right() <= full.right(),
            "{what}"
        );
    };
    for width in [WIDTH, MIN_WIDTH] {
        let mut h = painted_pad(BOARDS[0]);
        h.state_mut().pad.docks.world.width = width;
        h.run_steps(2);
        open_height(&mut h);
        assert_eq!(panel(&h, Panel::Layers).unwrap().width(), width);
        check(&mut h, &format!("dock of {width}"));
    }
    let mut h = phone_pad();
    open_height(&mut h);
    check(&mut h, "phone");
}

#[test]
fn a_section_heading_is_in_capitals() {
    use vale_app::ui::pad::raster::EFFECTS;
    let mut h = painted_pad(BOARDS[0]);
    open_height(&mut h);
    scroll_to(&mut h, raster::SMOOTHING);
    let texts = painted_texts(&h);
    let upper = EFFECTS.to_uppercase();
    assert!(texts.iter().any(|(t, _)| *t == upper), "{texts:?}");
    assert!(!texts.iter().any(|(t, _)| t == EFFECTS), "{texts:?}");
}

#[test]
fn the_vector_cell_lists_the_tools_of_the_kind_of_the_selected_layer() {
    use vale_app::ui::pad::{POINT, SPLIT, VERTEX, vector_tools};
    let names = |kind| {
        vector_tools(kind)
            .iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(GeometryKind::Line), [LINE, VERTEX, SPLIT]);
    let brush = vale_app::ui::pad::POLYGON_BRUSH;
    assert_eq!(
        names(GeometryKind::Polygon),
        [POLYGON, brush, VERTEX, SPLIT]
    );
    assert_eq!(names(GeometryKind::Point), [POINT]);
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    for (layer, kind) in [
        (picks.line.layer, GeometryKind::Line),
        (picks.polygon.layer, GeometryKind::Polygon),
    ] {
        select_layer(&mut h, layer);
        quick_tap(&mut h, "Pan");
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, None, "{kind:?}");
        // A second tap opens the list, with a row for each tool.
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Vector));
        screenshot::save(&mut h, &format!("pad-vector-{kind:?}"));
        let list = h.state().pad.flyouts.rect.expect("a list");
        for name in names(kind) {
            let row = control(&h, name).unwrap_or_else(|| panic!("{name}"));
            assert!(list.contains(row.center()), "{kind:?}: {name}");
        }
        tap(&mut h, SPLIT);
        assert_eq!(h.state().globe.tool, Tool::Split, "{kind:?}");
        assert_eq!(h.state().pad.flyouts.open, None);
        assert_eq!(h.state().pad.vector_face, Some(SPLIT));
        assert_eq!(toggled(&h, VECTOR), Some(true));
        // A hold opens the list too, and the tool that draws is in it.
        hold_cell(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Vector));
        tap(&mut h, names(kind)[0]);
        assert_eq!(h.state().pad.vector_face, Some(names(kind)[0]));
    }
    // A point layer has one tool and no list.
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    assert_eq!(h.state().pad.flyouts.open, None);
}

#[test]
fn a_long_press_shows_the_name_of_a_tool_and_a_longer_hold_opens_its_modes() {
    use vale_app::ui::pad::flyout::HOLD_HINT;
    let mut h = pad(BOARDS[0]);
    quick_tap(&mut h, "Pan");
    let tools = h.state().pad.rects.unwrap().tools;
    // The cells show icons only.
    assert_eq!(control(&h, MEASURE).unwrap().size(), vec2(44.0, 44.0));
    assert!(h.query_by_label_contains(HOLD_HINT).is_none());

    // A hold on a tool with no modes shows its name. The end of the hold
    // does not choose the tool.
    let pos = control(&h, MEASURE).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
    assert!(steps > 1);
    assert_eq!((tip.name.as_str(), tip.modes), (MEASURE, false));
    let card = h.state().pad.flyouts.tip_rect.unwrap();
    assert!(card.left() > tools.right());
    assert_eq!(card.center().y, tip.cell.center().y);
    h.run_steps(60);
    assert!(h.state().pad.flyouts.tip.is_some());
    assert_eq!(h.state().pad.flyouts.open, None);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(h.state().pad.flyouts.tip, None);

    // A hold on a brush cell shows the mode and the hint. A longer hold
    // opens the modes and hides the tooltip.
    let pos = control(&h, TERRAIN).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
    let face = h.state().pad.brush_faces[1].unwrap().0;
    assert_eq!((tip.name.as_str(), tip.modes), (face, true));
    screenshot::save(&mut h, "pad-tooltip");
    assert_eq!(h.state().pad.flyouts.open, None);
    let mut more = 0;
    while h.state().pad.flyouts.open.is_none() && more < 120 {
        h.step();
        more += 1;
    }
    assert!(more > 1);
    let terrain = Flyout::Brush(ModeGroup::ALL[1]);
    assert_eq!(h.state().pad.flyouts.open, Some(terrain));
    assert_eq!(h.state().pad.flyouts.tip, None);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(h.state().pad.flyouts.open, Some(terrain));
}

#[test]
fn the_terrain_cell_has_the_island_mode_and_its_settings() {
    use vale_app::ui::pad::icons::Icon;
    let island = (panels::ISLAND, Icon::Island, Mode::Island);
    assert!(ModeGroup::Terrain.modes().contains(&island));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(row_of(&h, ISLAND_FIDELITY).is_none());
    choose_mode(&mut h, "Island");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Island)
    );
    assert_eq!(s.pad.brush_faces[1], Some(("Island", Icon::Island)));
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    for row in ISLAND_ROWS {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush land",
        "Brush wind",
        MOUNTAINS_PLATEAU,
        "Apply",
        "Discard",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The height goes from 200 to 6,000 m, and the height of the island
    // chain does not change.
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.island_height_m, 2500.0);
    slide_to_end(&mut h, "Brush strength", false);
    assert!((h.state().globe.brush.island_height_m - 200.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.island_height_m - 6000.0).abs() < 1e-6);
    assert_eq!(
        h.state().globe.brush.islands_height_m,
        defaults.islands_height_m
    );
    let label = vale_app::ui::pad::slider_label(Mode::Island, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The fidelity goes from 0 to 100 percent, and it starts at 40 percent.
    assert_eq!(h.state().globe.brush.island_follow, 0.4);
    slide_to_end(&mut h, ISLAND_FIDELITY, true);
    assert_eq!(h.state().globe.brush.island_follow, 1.0);
    slide_to_end(&mut h, ISLAND_FIDELITY, false);
    assert_eq!(h.state().globe.brush.island_follow, 0.0);
    // Add and Subtract are in the area cell of the tool column, not in the
    // panel.
    assert!(control(&h, vale_app::ui::pad::AREA_PAINT).is_some());
    for (name, ..) in vale_app::ui::pad::AREA_PAINTS {
        assert!(row_of(&h, name).is_none(), "{name}");
    }
    // The seed stepper sets the seed of the world.
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    // The strip has the size and the height.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip height").is_some());
    check_controls(&h, "the Island mode");
    screenshot::save(&mut h, "pad-island");
}

#[test]
fn manual_press_a_row_of_a_flyout() {
    let mut h = pad(BOARDS[0]);
    open_group(&mut h, ModeGroup::Sculpt);
    let at = control(&h, "Lower").unwrap().center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(2);
    screenshot::save(&mut h, "pad-flyout-press");
}
