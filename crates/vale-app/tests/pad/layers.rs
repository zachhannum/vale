//! The layers panel and the rows of its list.

use crate::*;

/// The raster layers that the globe draws, from the bottom.
fn drawn(h: &Pad) -> Vec<vale_store::RasterId> {
    let stack = h.state().globe.stack().unwrap_or_default();
    let ids = stack.iter().filter_map(|item| match item {
        StackItem::Raster { id, .. } => Some(*id),
        StackItem::Vector(_) | StackItem::Image { .. } => None,
    });
    ids.collect()
}

#[test]
fn the_layers_panel_adds_selects_and_hides_raster_layers() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        h.state_mut().form_face_size = Some(64);
        // With no raster layer, the brush cells are off and the tool is Move.
        for name in [SCULPT, TERRAIN, VECTOR] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert!(control(&h, "Pan").is_some(), "{what}");
        open_panel(&mut h, "Layers");
        assert!(control(&h, "Layer Height").is_none(), "{what}");
        assert!(control(&h, IMPORT_HEIGHTMAP).is_none(), "{what}");

        // The last row of the section "New" opens the form of a raster
        // layer. The form adds a layer, selects it, and opens its panel.
        tap(&mut h, ADD_LAYER);
        let (raster, polygons) = (control(&h, NEW_RASTER), control(&h, "Polygons"));
        assert!(polygons.unwrap().bottom() <= raster.unwrap().top() + 0.5);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        tap(&mut h, NEW_RASTER);
        assert!(!h.state().pad.add && h.state().raster_form.is_some());
        tap(&mut h, "Height");
        form_tap(&mut h, raster_form::ADD);
        let rasters = h.state().doc.project.rasters();
        assert_eq!(rasters.len(), 1, "{what}");
        let first = rasters[0].id;
        let record = &rasters[0];
        assert_eq!(record.unit, "m");
        assert_eq!((record.value_min, record.value_max), (-6000.0, 6000.0));
        assert_eq!((record.face_size, record.opacity), (64, 1.0));
        assert_eq!(raster_name(&h, first), "Height");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        check_controls(&h, &format!("{what} with the panel of a raster layer"));
        tap(&mut h, "Back to Layers");
        tap(&mut h, ADD_LAYER);
        tap(&mut h, NEW_RASTER);
        tap(&mut h, "Custom");
        form_tap(&mut h, raster_form::ADD);
        tap(&mut h, "Back to Layers");
        let second = h.state().doc.project.rasters()[1].id;
        assert_eq!(raster_name(&h, second), "Raster");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(second)));

        // The list has one row for each layer of each kind, in the draw
        // order. A new raster layer is above the top raster layer.
        assert_eq!(
            layer_names(&h),
            ["Height", "Raster", "Land", "Rivers", "Places"],
            "{what}"
        );
        // A sheet at its full height shows each row.
        sheet_up(&mut h);
        check_controls(&h, &format!("{what} with two raster layers"));
        let top = |name: &str| control(&h, name).unwrap().top();
        let names = layer_names(&h);
        let rows: Vec<f32> = names.iter().map(|n| top(&format!("Layer {n}"))).collect();
        // The top layer is in the first row.
        assert!(rows.is_sorted_by(|a, b| a > b), "{what}: {rows:?}");
        for name in &names {
            for control_name in [format!("Hide {name}"), format!("Open {name}")] {
                assert!(
                    control(&h, &control_name).is_some(),
                    "{what}: {control_name}"
                );
            }
        }

        // A tap selects a layer, and the globe shows it.
        tap(&mut h, "Layer Height");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        assert!(h.state().globe.paintable, "{what}");

        // The globe draws the two raster layers in the draw order, and the
        // selection does not change that.
        assert_eq!(drawn(&h), [first, second], "{what}");

        // The eye hides the layer. The brush does not paint a hidden layer,
        // and the globe draws the other layer. The readout has the top
        // visible raster layer.
        tap(&mut h, "Hide Height");
        let layer = h.state().doc.project.raster_layer(first).unwrap();
        assert!(!layer.visible, "{what}");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        assert_eq!((drawn(&h), shown(&h)), (vec![second], Some(second)));
        assert!(!h.state().globe.paintable, "{what}");
        tap(&mut h, "Hide Raster");
        assert_eq!((drawn(&h), shown(&h)), (vec![], None), "{what}");
        tap(&mut h, "Show Height");
        tap(&mut h, "Show Raster");
        assert_eq!(h.state().globe.raster(), Some(first));
        assert_eq!((drawn(&h), shown(&h)), (vec![first, second], Some(first)));
        assert!(h.state().globe.paintable, "{what}");

        // The brush does not paint a vector layer. The readout then has the
        // top raster layer of the draw order.
        tap(&mut h, "Layer Rivers");
        assert_eq!(shown(&h), Some(second));
        assert!(!h.state().globe.paintable, "{what}");
        let height = h.state().doc.project.raster_layer(first).unwrap().id;
        let world = h.state().doc.project.world_collection();
        assert!(h.state_mut().move_in_collection(world, height, 4));
        h.run_steps(2);
        assert_eq!((drawn(&h), shown(&h)), (vec![second, first], Some(first)));

        // The app takes a raster layer away, with its row.
        assert!(h.state_mut().remove_raster(second));
        h.run_steps(2);
        assert!(control(&h, "Layer Raster").is_none(), "{what}");
        assert_eq!(layer_names(&h), ["Land", "Rivers", "Places", "Height"]);
        assert_eq!(h.state().globe.raster(), Some(first));
    }
}

#[test]
fn the_panel_of_a_raster_layer_renames_the_layer_and_a_swipe_deletes_it() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = pad(size);
        let state = h.state_mut();
        state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
        let height = state.doc.project.rasters()[0].id;
        let level = Elevation::default().level(100.0);
        state.globe.map.set(0, 0, 0, level);
        state.save_waiting().unwrap();
        h.run_steps(2);

        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        check_controls(&h, &format!("{what} with the panel of a raster layer"));
        type_text(&mut h, LAYER_NAME, "Ground");
        assert_eq!(raster_name(&h, height), "Ground");
        assert!(h.state().pad.is_open(Panel::Layers), "{what}");
        // A blank name changes nothing.
        type_text(&mut h, LAYER_NAME, "  ");
        assert_eq!(raster_name(&h, height), "Ground");

        tap(&mut h, "Back to Layers");
        swipe_and_delete(&mut h, "Ground");
        let state = h.state();
        assert!(state.doc.project.rasters().is_empty(), "{what}");
        assert!(state.globe.raster_map(height).is_none());
        assert_eq!((state.pad.layer, state.selected_layer), (None, None));
        assert!(control(&h, "Layer Ground").is_none(), "{what}");

        // One undo puts back the layer and its tiles.
        h.state_mut().undo();
        h.run_steps(2);
        let state = h.state();
        assert_eq!(state.globe.raster_map(height).unwrap().get(0, 0, 0), level);
        assert_eq!(raster_name(&h, height), "Ground");
        assert!(control(&h, "Layer Ground").is_some(), "{what}");
    }
}

#[test]
fn you_make_rename_hide_and_delete_a_layer() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_layers(&mut h);
        tap(&mut h, ADD_LAYER);
        assert!(h.state().pad.add);
        let (menu, layers) = (
            h.state().pad.add_rect.unwrap(),
            panel(&h, Panel::Layers).unwrap(),
        );
        if size == BOARDS[0] {
            // The menu is at the left of the panel, with its top at the top
            // of the panel.
            assert_eq!(menu.right_top(), layers.left_top() - vec2(8.0, 0.0));
        } else {
            // On a compact screen, the menu is a popover of its button,
            // below the top row and inside the margins.
            let rects = h.state().pad.rects.unwrap();
            assert!(menu.top() >= rects.column_top - 4.0, "{menu:?}");
            assert!(menu.right() <= size.0 - 8.0, "{menu:?}");
        }
        assert_eq!(menu.width(), 220.0);

        // A new layer goes on top, and its panel opens.
        tap(&mut h, "Polygons");
        assert!(!h.state().pad.add && h.state().pad.add_rect.is_none());
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places", "Polygons 1"],
            "{size:?}"
        );
        let id = vector(&h, "Polygons 1");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(id)));
        assert_eq!(
            h.state().doc.layer(id).unwrap().geometry(),
            Some(vale_store::GeometryKind::Polygon)
        );
        assert!(h.state().pad.is_open(Panel::Layers));

        type_text(&mut h, LAYER_NAME, "Coast");
        assert_eq!(h.state().doc.layer(id).unwrap().name, "Coast");
        assert!(h.state().pad.is_open(Panel::Layers));

        tap(&mut h, "Back to Layers");
        assert_eq!(h.state().pad.layer, None);
        tap(&mut h, "Hide Coast");
        assert!(!h.state().doc.visible(id));
        assert!(control(&h, "Hide Coast").is_none());
        tap(&mut h, "Show Coast");
        assert!(h.state().doc.visible(id));

        swipe(&mut h, "Coast", -120.0);
        tap(&mut h, "Delete Coast");
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places"],
            "{size:?}"
        );
        assert_eq!(h.state().pad.layer, None);
        assert!(control(&h, ADD_LAYER).is_some());
        assert!(control(&h, "Open Coast").is_none());
    }
}

#[test]
fn a_press_outside_closes_the_menu_of_the_new_layers() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    assert!(h.state().pad.add);
    tap(&mut h, ADD_LAYER);
    assert!(!h.state().pad.add);
    tap(&mut h, ADD_LAYER);
    let pos = pos2(400.0, 500.0);
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(2);
    assert!(!h.state().pad.add);
    assert_eq!(layer_names(&h).len(), 4);
}

#[test]
fn the_arrow_of_a_row_opens_the_panel_of_the_layer() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_layers(&mut h);
        let list = panel(&h, Panel::Layers).unwrap();
        let rivers = vector(&h, "Rivers");
        tap(&mut h, "Open Rivers");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(rivers)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(rivers)));
        // The rows of the tools of the layer change the room of a sheet,
        // and a user pulls it up again.
        sheet_up(&mut h);
        let open = panel(&h, Panel::Layers).unwrap();
        assert_eq!(open.left_top(), list.left_top(), "{size:?}");
        assert_eq!(open.width(), list.width(), "{size:?}");
        for name in ["Back to Layers", LAYER_NAME] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        assert!(control(&h, ADD_LAYER).is_none());
        tap(&mut h, "Back to Layers");
        tap(&mut h, "Open Height");
        let height = h.state().doc.project.rasters()[0].id;
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(height)));
        assert!(h.state().pad.is_open(Panel::Layers));

        // The panel of a layer closes when an undo takes the layer away.
        h.state_mut().pad.layer = Some(LayerRef::Vector(rivers));
        h.state_mut().doc.remove_layer(rivers);
        h.run_steps(2);
        assert_eq!(h.state().pad.layer, None);
    }
}

#[test]
fn a_hold_and_a_drag_change_the_order() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_layers(&mut h);
        let land = vector(&h, "Land");
        let places = control(&h, "Layer Places").unwrap().center();
        let from = hold(&mut h, "Layer Land");
        assert_eq!(layer_list(&h).lift.map(|l| l.key), Some(land));
        // The order changes when the finger goes up.
        for i in 1..=6 {
            let pos = from.lerp(places + vec2(0.0, 6.0), i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        touch(&mut h, egui::TouchPhase::End, places, None);
        h.run_steps(3);
        assert_eq!(layer_list(&h).lift, None);
        // The rows of the tools of the layer change the room of a sheet,
        // and a user pulls it up again.
        sheet_up(&mut h);
        assert_eq!(
            layer_names(&h),
            ["Height", "Rivers", "Places", "Land"],
            "{size:?}"
        );
        assert_eq!(
            control(&h, "Layer Land").unwrap().center().y,
            places.y,
            "{size:?}"
        );

        // The row goes to the last row, the bottom of the drawing.
        let height = control(&h, "Layer Height").unwrap().center();
        let from = hold(&mut h, "Layer Land");
        touch(&mut h, egui::TouchPhase::Move, from.lerp(height, 0.5), None);
        h.step();
        touch(
            &mut h,
            egui::TouchPhase::Move,
            height + vec2(0.0, 6.0),
            None,
        );
        h.step();
        touch(&mut h, egui::TouchPhase::End, height + vec2(0.0, 6.0), None);
        h.run_steps(3);
        assert_eq!(
            layer_names(&h),
            ["Land", "Height", "Rivers", "Places"],
            "{size:?}"
        );
    }
}

#[test]
fn a_drag_moves_a_raster_row_past_a_vector_row_and_undo_puts_it_back() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        let before = ["Height", "Land", "Rivers", "Places"];
        assert_eq!(layer_names(&h), before, "{what}");
        let height = h.state().doc.project.rasters()[0].id;
        let layer = h.state().doc.project.raster_layer(height).unwrap().id;
        let saved = saves(&h);

        // The finger holds the raster row and moves it past two vector rows.
        let rivers = control(&h, "Layer Rivers").unwrap().center();
        let from = hold(&mut h, "Layer Height");
        assert_eq!(layer_list(&h).lift.map(|l| l.key), Some(layer));
        for i in 1..=6 {
            let pos = from.lerp(rivers + vec2(0.0, 6.0), i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            step_and_save(&mut h, true);
        }
        assert_eq!(layer_names(&h), before, "{what}");
        touch(&mut h, egui::TouchPhase::End, rivers, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        let after = ["Land", "Rivers", "Height", "Places"];
        assert_eq!(layer_names(&h), after, "{what}");
        assert_eq!(
            control(&h, "Layer Height").unwrap().center().y,
            rivers.y,
            "{what}"
        );
        // The map has the vector layers only, in their order.
        let entries = &h.state().doc.frame.entries;
        let on_map: Vec<_> = entries.iter().map(|e| e.layer).collect();
        assert_eq!(on_map, ["Land", "Rivers", "Places"].map(|n| vector(&h, n)));
        // The move is one undo step.
        assert_eq!(saves(&h), saved + 1, "{what}");

        tap(&mut h, "Undo");
        assert_eq!(layer_names(&h), before, "{what}");
        assert!(h.state().globe.raster_map(height).is_some(), "{what}");
        tap(&mut h, "Redo");
        assert_eq!(layer_names(&h), after, "{what}");

        // A vector row moves past the raster row.
        let land = control(&h, "Layer Land").unwrap().center();
        let from = hold(&mut h, "Layer Places");
        for i in 1..=6 {
            let pos = from.lerp(land, i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            step_and_save(&mut h, true);
        }
        touch(&mut h, egui::TouchPhase::End, land, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(
            layer_names(&h),
            ["Places", "Land", "Rivers", "Height"],
            "{what}"
        );
        tap(&mut h, "Undo");
        assert_eq!(layer_names(&h), after, "{what}");
    }
}

#[test]
fn a_quick_drag_does_not_lift_a_row() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let from = control(&h, "Layer Land").unwrap().center();
    let to = control(&h, "Layer Places").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    touch(&mut h, egui::TouchPhase::Move, from.lerp(to, 0.5), None);
    for _ in 0..8 {
        h.step();
        assert_eq!(layer_list(&h).lift, None);
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    // A tap makes the layer the selected layer.
    tap(&mut h, "Layer Rivers");
    let rivers = vector(&h, "Rivers");
    assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(rivers)));
}

/// A swipe that opens a row, and a tap on its Delete button.
fn swipe_and_delete(h: &mut Pad, name: &str) {
    swipe(h, name, -120.0);
    tap(h, &format!("Delete {name}"));
}

#[test]
fn a_right_click_on_a_layer_row_opens_no_menu_in_the_ipad_layout() {
    let mut h = pad(BOARDS[0]);
    open_layers(&mut h);
    let pos = control(&h, "Layer Rivers").unwrap().center();
    let events = &mut h.input_mut().events;
    events.push(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
    assert!(h.state().pad.cards.menu.is_none());
    assert!(h.query_by_label(vale_app::ui::pad::RENAME_LAYER).is_none());
}

#[test]
fn a_swipe_shows_delete_a_tap_deletes_and_undo_brings_it_back() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        assert!(control(&h, "Delete Rivers").is_none(), "{what}");
        swipe(&mut h, "Rivers", -120.0);
        let rivers = vector(&h, "Rivers");
        let open = layer_list(&h).open.unwrap();
        assert_eq!((open.row, open.moving), (rivers, false), "{what}");
        let delete = control(&h, "Delete Rivers").unwrap_or_else(|| panic!("{what}"));
        assert!(delete.width() >= 88.0 - 0.5, "{what}: {delete:?}");
        // The eye and the arrow of the open row take no touch.
        assert!(control(&h, "Hide Rivers").is_none(), "{what}");
        assert!(control(&h, "Open Rivers").is_none(), "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        check_controls(&h, &format!("{what} with an open row"));
        tap(&mut h, "Delete Rivers");
        assert_eq!(layer_names(&h), ["Height", "Land", "Places"], "{what}");
        assert_eq!(layer_list(&h).open, None, "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        assert!(control(&h, "Hide Rivers").is_some(), "{what}");

        // A long swipe only opens the row, and it deletes nothing.
        let height = h.state().doc.project.rasters()[0].id;
        let width = panel(&h, Panel::Layers).unwrap().width();
        swipe(&mut h, "Height", -0.9 * width);
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        let open = layer_list(&h).open.unwrap();
        assert_eq!(
            open.offset,
            -vale_app::ui::pad::widgets::RENAME_WIDTH,
            "{what}"
        );
        tap(&mut h, "Delete Height");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");
        assert_eq!(layer_names(&h), ["Land", "Rivers", "Places"], "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(raster_name(&h, height), "Height", "{what}");
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    }
}

#[test]
fn a_vertical_drag_on_the_list_scrolls_and_opens_no_row() {
    let mut h = pad(BOARDS[3]);
    for _ in 0..12 {
        h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    }
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    let top = control(&h, "Layer Lines 12").unwrap().center().y;
    let from = control(&h, "Layer Lines 10").unwrap().center();
    drag(&mut h, from, from - vec2(10.0, 150.0), None);
    assert_eq!(layer_list(&h).open, None);
    assert_eq!(layer_list(&h).lift, None);
    assert!(
        control(&h, "Layer Lines 12").is_none_or(|r| r.center().y < top - 50.0),
        "the list did not scroll"
    );
    assert_eq!(layer_names(&h).len(), 16);
    assert!(control(&h, "Delete Lines 10").is_none());
}

#[test]
fn a_tap_on_a_selected_layer_makes_it_the_active_layer() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    swipe_right(&mut h, "Layer Rivers");
    let rivers = vector(&h, "Rivers");
    assert_eq!(layer_list(&h).picked, [rivers]);
    // A `tap` lasts as long as a hold, and a hold clears the selection.
    quick_tap(&mut h, "Layer Land");
    let land = vector(&h, "Land");
    assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(land)));
    assert_eq!(layer_list(&h).picked, [rivers]);
}

#[test]
fn the_layer_below_a_form_covers_the_chrome() {
    type Open = fn(&mut AppState);
    let forms: [(&str, Open); 3] = [
        ("export-form", |s| s.export_form = Some(ExportForm::new(s))),
        ("world-form", |s| {
            s.world_form = Some(WorldForm::new_world())
        }),
        ("raster-form", |s| s.raster_form = Some(RasterForm::open(s))),
    ];
    for size in BOARDS {
        for workspace in [Workspace::Globe, Workspace::Atlas] {
            for (card, open) in forms {
                // The raster form opens from the Layers panel of the World
                // workspace.
                if card == "raster-form" && workspace == Workspace::Atlas {
                    continue;
                }
                let mut h = pad(size);
                h.state_mut().workspace = workspace;
                h.run_steps(3);
                open(h.state_mut());
                h.run_steps(3);
                let card = egui::Id::new(card);
                let scrim = card.with("scrim");
                let what = format!("{size:?} {workspace:?} {card:?}");
                let shown: Vec<egui::LayerId> = h.ctx.memory(|m| {
                    m.layer_ids()
                        .filter(|l| l.order == egui::Order::Foreground)
                        .filter(|l| m.areas().is_visible(l))
                        .collect()
                });
                let n = shown.len();
                assert!(n >= 2, "{what}");
                assert_eq!(shown[n - 1].id, card, "{what}");
                assert_eq!(shown[n - 2].id, scrim, "{what}");
            }
        }
    }
}

/// True if `r` is a dark fill over the screen: black, see-through, and at
/// least as wide as the screen in the safe area.
fn is_fill(r: &egui::epaint::RectShape) -> bool {
    let black = r.fill.r() == 0 && r.fill.g() == 0 && r.fill.b() == 0;
    black && r.fill.a() > 0 && r.fill.a() < 255 && r.rect.width() >= BOARDS[0].0
}

/// The layers of the middle and the foreground that the last frame
/// painted above the layer below the export form that takes the touches.
fn above_the_layer(h: &Pad) -> Vec<egui::Id> {
    let card = egui::Id::new(export_form::CARD);
    let scrim = card.with("scrim");
    h.ctx.memory(|m| {
        let shown: Vec<egui::LayerId> = (m.layer_ids())
            .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
            .filter(|l| m.areas().is_visible(l))
            .collect();
        let at = shown.iter().position(|l| l.id == scrim);
        at.map_or_else(Vec::new, |at| {
            shown[at + 1..].iter().map(|l| l.id).collect()
        })
    })
}

#[test]
fn a_form_does_not_dim_the_screen_while_the_menu_closes_and_the_form_opens() {
    let size = BOARDS[0];
    let mut h = pad(size);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: BANDS.0,
        bottom: BANDS.1,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(3);
    open_panel(&mut h, "Layers");
    assert!(h.state().pad.is_open(Panel::Layers));
    // The springs run.
    h.state_mut().headless = false;
    h.run_steps(30);
    open_worlds(&mut h);
    h.run_steps(30);
    let pos = control(&h, EXPORT).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    let card = egui::Id::new(export_form::CARD);
    for frame in 0..60 {
        h.step();
        let fill = (h.output().shapes.iter()).any(|c| match &c.shape {
            egui::Shape::Rect(r) => is_fill(r),
            _ => false,
        });
        assert!(!fill, "{frame}: a dark fill");
        let above = above_the_layer(&h);
        assert!(above.is_empty() || above == [card], "{frame}: {above:?}");
    }
    assert!(h.state().export_form.is_some());
}

#[test]
fn a_vertical_drag_on_a_name_a_share_or_sea_level_scrolls_the_page() {
    for size in [BOARDS[2], BOARDS[3]] {
        let mut h = long_stops(size);
        let stops = h.state().globe.map.bands.stops().to_vec();
        let sea = h.state().globe.map.bands.sea().unwrap();
        show_stop(&mut h, sea);
        let card = panel(&h, Panel::Layers).unwrap();
        let inside = |p: &Pos2| card.top() + 80.0 < p.y && p.y < card.bottom() - 80.0;
        let index = (0..stops.len() - 1)
            .find(|&i| inside(&band_rect(&h, i).center()))
            .unwrap();
        let name = |h: &Pad| pos2(band_rect(h, index).left() + 90.0, handle(h, index).y);
        let share = |h: &Pad| pos2(band_rect(h, index).right() - 16.0, handle(h, index).y);
        let level = seam(&h, sea);
        assert!(inside(&level), "{level:?}");
        // A drag up scrolls up, and a drag down scrolls back down.
        check_scrolls(&mut h, &format!("{size:?} sea level"), level, -30.0);
        let from = name(&h);
        check_scrolls(&mut h, &format!("{size:?} name"), from, 30.0);
        let from = share(&h);
        check_scrolls(&mut h, &format!("{size:?} share"), from, -30.0);
        assert_eq!(h.state().globe.preview.selected, None, "{size:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_change_in_the_panel_of_a_raster_layer_shows_on_the_globe_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[1]);
    let height = open_height(&mut h);
    assert!(h.state_mut().set_raster_rivers(height, false));
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    let meters = 1100.0;
    globe.map.fill(Elevation::default().level(meters));
    h.run_steps(3);
    let center = |h: &mut Pad| {
        let img = h.render().unwrap();
        let c = h.state().globe.rect.center();
        let p = img.get_pixel(c.x as u32, c.y as u32).0;
        [p[0], p[1], p[2]]
    };
    let card = panel(&h, Panel::Layers).unwrap();
    assert!(!card.contains(h.state().globe.rect.center()));
    // The color of the band of the height in the Bands display.
    let band_color = |h: &Pad| {
        let bands = h.state().globe.map.bands.bands();
        let band = bands.iter().find(|b| b.min <= meters && meters < b.max);
        band.unwrap().color
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    assert!(near(center(&mut h), band_color(&h)));

    // The frame of the tap on Grey draws the globe in grey.
    let pos = control(&h, "Grey").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.step();
    let display = h.state().doc.project.raster(height).unwrap().display;
    assert_eq!(display, RasterDisplay::Grey);
    let level = (f32::from(Elevation::default().level(meters)) / 65535.0 * 255.0).round() as u8;
    let grey = center(&mut h);
    assert!(near(grey, [level; 3]), "{grey:?}");
    tap(&mut h, "Bands");

    // Each frame of the drag of a stop draws the globe with the stop of
    // that frame.
    let bands = h.state().globe.map.bands.clone();
    let index = bands.stops().iter().position(|s| s.value > meters).unwrap();
    let to = bands.stops()[index - 1].value + 50.0;
    assert!(to < meters);
    open_stops(&mut h);
    show_stop(&mut h, index);
    // A drag down far moves the stop below `to`.
    let from = seam(&h, index);
    let to = pos2(from.x, from.y + 200.0);
    let before = band_color(&h);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(&mut h, egui::TouchPhase::Move, pos, None);
        h.step();
        let shown = center(&mut h);
        assert!(near(shown, band_color(&h)), "frame {i}: {shown:?}");
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.step();
    assert_ne!(band_color(&h), before);
}

#[test]
fn the_panel_of_a_layer_that_is_not_a_height_layer_changes_its_unit() {
    use vale_app::ui::pad::raster::UNIT;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
            rock_cell: vale_terrain::ROCK_CELL,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.run_steps(2);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rain");
        check_controls(&h, &format!("{what} in the panel of Rain"));
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(control(&h, UNIT).unwrap()), "{what}");
        tap(&mut h, UNIT);
        h.event(egui::Event::Text("/yr".to_string()));
        h.run_steps(2);
        let unit = &h.state().doc.project.raster(rain).unwrap().unit;
        assert_eq!(unit, "mm/yr", "{what}");
    }
}

#[test]
fn the_raster_heading_lists_the_raster_layers_of_the_project() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, SEARCH_FIELDS};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, ADD_CONDITION);
    tap(&mut h, ADD_CONDITION);
    scroll_to_control(&mut h, "Field 1");
    tap(&mut h, "Field 1");
    type_text(&mut h, SEARCH_FIELDS, "Hei");
    assert!(control(&h, "Height").is_some());
    tap(&mut h, "Height");
    // A point layer has no Stat menu.
    assert!(control(&h, "Stat 1").is_none());
    pick(&mut h, "Comparison 1", "is greater than");
    type_scrolled_keys(&mut h, "Value 1", "3000");
    let text = filter_text(&h, places);
    assert_eq!(text.as_deref(), Some("raster('Height') > 3000"));
}

/// Adds point features far from the picks, with these names.
fn add_named_points(h: &mut Pad, id: vale_store::LayerId, names: &[&str]) {
    use vale_store::{Feature, Geometry, Value};
    for (i, name) in names.iter().enumerate() {
        let at = [40.0 + i as f64, -40.0];
        let attributes = [("name".to_owned(), Value::Text((*name).into()))];
        let feature = Feature::new(Geometry::Points(vec![at]), attributes.into());
        assert!(h.state_mut().doc.project.add_feature(id, feature));
    }
    h.state_mut().save_waiting().unwrap();
    h.run_steps(2);
}

#[test]
fn a_field_lists_the_values_of_the_layer_and_a_tap_on_a_value_is_one_undo_step() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    add_named_points(&mut h, id, &["small", "large", "Medium", "small"]);
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.choices[0], ["large", "Medium", "small"]);
    let button = vale_app::ui::pad::widgets::choices_name("name");
    assert!(control(&h, &button).is_some());
    assert!(control(&h, "name: small").is_none());
    // The menu opens below the field.
    tap(&mut h, &button);
    let field = control(&h, "name").unwrap();
    let rows = ["name: large", "name: Medium", "name: small"].map(|r| control(&h, r).unwrap());
    assert!(rows.windows(2).all(|w| w[0].top() < w[1].top()));
    assert!(rows[0].top() >= field.bottom());
    check_controls(&h, "the list of values");
    assert_eq!(toggled(&h, "name: Medium"), Some(false));
    let saved = saves(&h);
    tap(&mut h, "name: Medium");
    let name = |h: &Pad| {
        let features = line_features(h, id);
        let feature = features.iter().find(|f| f.uuid() == picks.point.uuid);
        feature.unwrap().attributes["name"].clone()
    };
    assert_eq!(name(&h), Value::Text("Medium".into()));
    assert_eq!(saves(&h), saved + 1);
    assert!(control(&h, "name: small").is_none());
    // The mark shows the current value.
    tap(&mut h, &button);
    assert_eq!(toggled(&h, "name: Medium"), Some(true));
    assert_eq!(toggled(&h, "name: small"), Some(false));
    screenshot::save(&mut h, "pad-field-values");
    // A tap outside the menu closes it.
    tap(&mut h, "name");
    assert!(control(&h, "name: small").is_none());
    assert!(h.state().selection_form.as_ref().unwrap().open.is_none());
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(name(&h), Value::Null);
}

#[test]
fn a_field_with_no_values_or_with_too_many_values_has_no_list() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    let button = vale_app::ui::pad::widgets::choices_name("name");
    assert!(control(&h, "name").is_some());
    assert!(control(&h, &button).is_none());
    let names: Vec<String> = (0..=select::CHOICES).map(|i| format!("Town {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    add_named_points(&mut h, picks.point.layer, &names);
    finger_tap_at(&mut h, at);
    assert!(h.state().selection_form.as_ref().unwrap().choices[0].is_empty());
    assert!(control(&h, &button).is_none());
}

#[test]
fn a_swipe_renames_a_layer_in_the_list() {
    use vale_app::ui::pad::widgets::RENAME;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        swipe(&mut h, "Rivers", -120.0);
        assert!(control(&h, "Delete Rivers").is_some(), "{what}");
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-swipe");
        }
        tap(&mut h, &format!("{RENAME} Rivers"));
        assert!(control(&h, LAYER_NAME).is_some(), "{what}");
        check_controls(&h, &what);
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-rename");
        }
        // The name changes when the field loses the focus.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Streams".to_owned()));
        h.run_steps(1);
        assert!(layer_names(&h).contains(&"Rivers".to_string()), "{what}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(control(&h, LAYER_NAME).is_none(), "{what}");
        assert!(layer_names(&h).contains(&"Streams".to_string()), "{what}");

        // An empty name keeps the old name.
        swipe(&mut h, "Streams", -120.0);
        tap(&mut h, &format!("{RENAME} Streams"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.key_press(egui::Key::Backspace);
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(layer_names(&h).contains(&"Streams".to_string()), "{what}");
    }
}

#[test]
fn a_layer_too_large_to_show_shows_an_error_and_can_be_deleted() {
    use vale_app::ui::budget::{self, TOO_LARGE, TOO_LARGE_ABOUT};
    let (mut h, _) = islands_pad();
    let outputs = h.state_mut().polygonize().unwrap();
    let topo = outputs[0];
    // The harness paints no globe, so each frame takes the draw of the
    // layer by hand. Nothing fits in the frame.
    budget::set_limit(&h.ctx, (0, 0));
    let steps = |h: &mut Pad, n: usize| {
        for _ in 0..n {
            if h.state().doc.layer(topo).is_some() {
                budget::spend(&h.ctx, topo, (1, 1));
            }
            h.step();
        }
    };
    h.state_mut().pad.open(Panel::Layers);
    steps(&mut h, 3);
    let marks = |h: &Pad| h.query_all_by_label(TOO_LARGE).count();
    assert_eq!(marks(&h), 1);
    h.state_mut().pad.layer = Some(LayerRef::Vector(topo));
    steps(&mut h, 2);
    assert!(h.query_by_label(TOO_LARGE_ABOUT).is_some());
    // The layer goes, and the project keeps the other layers.
    let before = h.state().doc.project.layers().len();
    assert!(h.state_mut().remove_layer(topo));
    steps(&mut h, 3);
    assert_eq!(h.state().doc.project.layers().len(), before - 1);
    assert_eq!(marks(&h), 0);
}
