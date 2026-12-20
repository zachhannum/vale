//! The collections of layers and their checks.

use crate::*;

#[test]
fn a_tap_on_an_off_cell_of_a_layer_of_no_checked_collection_says_to_check_one() {
    let mut h = pad(BOARDS[0]);
    let world = h.state().doc.project.world_collection();
    assert!(h.state_mut().check_collection(world, false));
    h.run_steps(2);
    assert_eq!(why_off(&mut h, SCULPT), "Check a collection of the layer");
}

/// A swipe to the left on the row of a collection in the popover.
fn swipe_collection(h: &mut Pad, name: &str) {
    let row = collection_row(name);
    let rect = control(h, &row).unwrap_or_else(|| panic!("no control `{row}`"));
    let from = rect.center();
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// The names of the cards of the Layers panel, from the top.
fn card_order(h: &Pad) -> Vec<String> {
    use vale_app::ui::pad::collection::chevron_name;
    let project = &h.state().doc.project;
    let mut cards: Vec<(f32, String)> = (project.collections().iter())
        .filter_map(|c| {
            let collapsed = project.is_collapsed(c.id);
            let rect = control(h, &chevron_name(&c.name, collapsed))?;
            Some((rect.top(), c.name.clone()))
        })
        .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0));
    cards.into_iter().map(|c| c.1).collect()
}

#[test]
fn the_cards_of_the_checked_collections_are_in_the_stacking_order() {
    use vale_app::ui::pad::collection::{chevron_name, dim_row, header_name, layer_row};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        three_cards(&mut h);
        check_controls(&h, &format!("{what} with three cards"));
        assert_eq!(card_order(&h), ["Water", "Travel", "World"], "{what}");
        for name in ["Water", "Travel", "World"] {
            for control_name in [chevron_name(name, false), header_name(name)] {
                let rect = control(&h, &control_name).unwrap();
                assert!(rect.width() >= 44.0 && rect.height() >= 44.0, "{what}");
            }
        }
        // On a short screen, the rows of World are below the panel.
        if size != BOARDS[0] {
            continue;
        }
        // The rows of a card are from the top.
        let top = |h: &Pad, name: &str| control(h, name).unwrap().top();
        assert!(top(&h, &layer_row("Rivers")) < top(&h, &layer_row("Height")));
        assert!(top(&h, &layer_row("Places")) < top(&h, &layer_row("Land")));

        // A layer that a higher card draws has a dim row with no controls.
        for (layer, card) in [
            ("Rivers", "Travel"),
            ("Rivers", "World"),
            ("Height", "World"),
        ] {
            let row = control(&h, &dim_row(layer, card)).unwrap();
            let inside = h.state().pad.controls.iter();
            let others = inside.filter(|c| c.rect.intersects(row.shrink(1.0)));
            assert_eq!(others.count(), 1, "{what}: {layer} in {card}");
        }
        for name in ["Open Rivers", "Hide Rivers", "Open Height", "Open Places"] {
            let count = h.state().pad.controls.iter().filter(|c| c.name == name);
            assert_eq!(count.count(), 1, "{what}: {name}");
        }
        // A tap on a dim row does not select the layer.
        h.state_mut().select(None);
        tap(&mut h, &dim_row("Rivers", "World"));
        assert_eq!(h.state().selected_layer, None, "{what}");

        // With Water below Travel, Travel draws Rivers.
        let water = collection_id(&h, "Water");
        h.state_mut().move_globe_collection(water, 0);
        h.run_steps(2);
        assert!(
            control(&h, &dim_row("Rivers", "Travel")).is_none(),
            "{what}"
        );
        assert!(control(&h, &dim_row("Rivers", "Water")).is_some(), "{what}");
    }
}

#[test]
fn a_collection_has_no_card_and_its_rows_are_indented() {
    use vale_app::ui::pad::collection::{ROW_INDENT, chevron_name, header_name, layer_row};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        three_cards(&mut h);
        h.state_mut().select(None);
        h.run_steps(2);
        let chevron = |h: &Pad, name: &str| control(h, &chevron_name(name, false)).unwrap();
        // A fill that starts near the left edge of the list or to its right
        // is the fill of a card or of a band. The panel starts further to
        // the left.
        let fills = |h: &Pad, rect: Rect, left: f32| {
            (h.output().shapes.iter())
                .filter(|c| match &c.shape {
                    egui::Shape::Rect(r) => {
                        r.fill.a() > 0 && r.rect.left() >= left - 6.0 && r.rect.intersects(rect)
                    }
                    _ => false,
                })
                .count()
        };
        let water = chevron(&h, "Water");
        let left = water.left();
        for name in ["Water", "Travel"] {
            let head = control(&h, &header_name(name))
                .unwrap()
                .union(chevron(&h, name));
            assert_eq!(fills(&h, head, left), 0, "{what}: header of {name}");
        }
        let rivers = control(&h, &layer_row("Rivers")).unwrap();
        assert_eq!(fills(&h, rivers.shrink(2.0), left), 0, "{what}: Rivers");
        // The icon of a layer row is below the name of the header row.
        assert!(
            (rivers.left() - left - ROW_INDENT).abs() < 8.5,
            "{what}: {rivers:?} {left}"
        );
        // No space divides the last row of Water from the header of
        // Travel.
        let travel = chevron(&h, "Travel");
        let pitch = travel.center().y - water.center().y;
        assert_eq!(pitch, 3.0 * PANEL_ROW, "{what}");
        // The highlight of a selected row reaches both edges of the list.
        let right = control(&h, &header_name("Water")).unwrap().right();
        tap(&mut h, &layer_row("Rivers"));
        let rivers = control(&h, &layer_row("Rivers")).unwrap();
        let highlight = (h.output().shapes.iter()).find_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.contains(rivers.center()) => {
                (r.rect.left() >= left - 6.0).then_some(r.rect)
            }
            _ => None,
        });
        let highlight = highlight.unwrap_or_else(|| panic!("{what}"));
        assert!(
            (highlight.left() - left).abs() < 1.0,
            "{what}: {highlight:?}"
        );
        assert!(highlight.right() >= right - 1.0, "{what}: {highlight:?}");
    }
}

#[test]
fn a_collapsed_card_shows_its_header_and_the_count_of_its_layers() {
    use vale_app::ui::pad::collection::{chevron_name, dim_row, layer_row};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    step_and_save(&mut h, false);
    let steps = h.state().session.as_ref().unwrap().can_undo();
    tap(&mut h, &chevron_name("World", false));
    assert!(control(&h, &chevron_name("World", true)).is_some());
    assert!(control(&h, &layer_row("Land")).is_none());
    assert!(control(&h, &dim_row("Height", "World")).is_none());
    // The header row has no count of layers.
    assert!(h.query_by_label("4").is_none());
    let project = &h.state().doc.project;
    assert!(project.is_collapsed(project.world_collection()));
    // A tap on the header row opens the card again, and a second tap
    // collapses it.
    tap(&mut h, &vale_app::ui::pad::collection::header_name("World"));
    assert!(control(&h, &layer_row("Land")).is_some());
    tap(&mut h, &chevron_name("World", false));
    check_controls(&h, "a collapsed card");
    assert_eq!(h.state().session.as_ref().unwrap().can_undo(), steps);
    step_and_save(&mut h, false);
    drop(h);

    let mut doc = Document::sample();
    let session = Session::open(&dir.path().join("w.gpkg"), &mut doc).unwrap();
    let project = &doc.project;
    assert!(project.is_collapsed(project.world_collection()));
    drop(session);
}

/// Holds a row or a grip and drags it to `to`, in small steps.
fn hold_and_drag(h: &mut Pad, name: &str, to: Pos2) {
    let from = hold(h, name);
    for i in 1..=8 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 8.0),
            None,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn a_drag_in_a_card_changes_the_order_of_its_collection_in_one_step() {
    use vale_app::ui::pad::collection::layer_row;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    let world = ["Height", "Land", "Rivers", "Places"];
    assert_eq!(members_of(&h, "World"), world);
    step_and_save(&mut h, false);
    // Places goes from the top of Travel to its bottom.
    let rivers = control(&h, "Layer Rivers in Travel").unwrap().center();
    hold_and_drag(&mut h, &layer_row("Places"), rivers + vec2(0.0, 6.0));
    assert_eq!(members_of(&h, "Travel"), ["Places", "Rivers"]);
    assert_eq!(members_of(&h, "World"), world);
    assert_eq!(members_of(&h, "Water"), ["Height", "Rivers"]);
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"]);
    h.state_mut().redo();
    h.run_steps(2);
    assert_eq!(members_of(&h, "Travel"), ["Places", "Rivers"]);
}

#[test]
fn a_drop_outside_its_own_card_springs_back() {
    use vale_app::ui::pad::collection::{chevron_name, layer_row};
    let mut h = pad(BOARDS[0]);
    three_cards(&mut h);
    let before: Vec<Vec<String>> = ["World", "Travel", "Water"]
        .map(|c| members_of(&h, c))
        .into();
    let order = layer_names(&h);
    let land = control(&h, &layer_row("Land")).unwrap();
    // Land drops on the card of Water.
    let water = control(&h, &chevron_name("Water", false)).unwrap();
    hold_and_drag(&mut h, &layer_row("Land"), water.center() + vec2(0.0, 50.0));
    let after: Vec<Vec<String>> = ["World", "Travel", "Water"]
        .map(|c| members_of(&h, c))
        .into();
    assert_eq!(after, before);
    assert_eq!(layer_names(&h), order);
    assert_eq!(layer_list(&h).lift, None);
    h.run_steps(30);
    assert_eq!(control(&h, &layer_row("Land")).unwrap(), land);
}

/// Holds the header row of a card until the card lifts, and drags it to
/// `to`.
fn hold_card(h: &mut Pad, name: &str, to: Pos2) {
    use vale_app::ui::pad::collection::header_name;
    let from = control(h, &header_name(name)).unwrap().center();
    touch(h, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.cards.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.cards.lift.is_some(), "{name} did not lift");
    for i in 1..=8 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 8.0),
            None,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn a_drag_of_a_card_restacks_the_collections_in_one_step() {
    use vale_app::ui::pad::collection::{chevron_name, header_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        three_cards(&mut h);
        // Collapsed cards fit on each screen.
        for name in ["Water", "Travel", "World"] {
            tap(&mut h, &chevron_name(name, false));
        }
        step_and_save(&mut h, false);
        let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
        let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
        assert_eq!(stack(&h), ids, "{what}");
        // A hold on the header of World, and a drag to the top of the
        // panel.
        let top = control(&h, &chevron_name("Water", true)).unwrap();
        hold_card(
            &mut h,
            "World",
            pos2(top.center().x + 80.0, top.top() + 4.0),
        );
        assert_eq!(h.state().pad.cards.lift, None, "{what}");
        assert_eq!(card_order(&h), ["World", "Water", "Travel"], "{what}");
        assert_eq!(stack(&h), [ids[1], ids[2], ids[0]], "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(stack(&h), ids, "{what}");

        // A drop next to the card itself changes nothing.
        let travel = control(&h, &header_name("Travel")).unwrap().center();
        hold_card(&mut h, "Travel", travel + vec2(0.0, 10.0));
        assert_eq!(stack(&h), ids, "{what}");
    }
}

#[test]
fn the_collection_popover_checks_and_clears_collections() {
    use vale_app::ui::pad::collection::{COLLECTIONS_SIDE, MAPS_SIDE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        check_controls(&h, &format!("{what} with the collection popover"));
        let menu = h.state().pad.collections_rect.unwrap();
        for name in ["World", "Travel", "Water"].map(collection_row) {
            let row = control(&h, &name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(row.height() >= 44.0 && menu.contains_rect(row), "{what}");
        }
        assert!(!disabled(&h, COLLECTIONS_SIDE), "{what}");
        assert!(!disabled(&h, MAPS_SIDE), "{what}");
        // A new collection is checked on top of the stack.
        let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
        let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
        assert_eq!(stack(&h), ids, "{what}");
        // The popover lists the checked collections from the top.
        let top = |h: &Pad, name: &str| control(h, &collection_row(name)).unwrap().top();
        assert!(top(&h, "Water") < top(&h, "Travel"), "{what}");
        assert!(top(&h, "Travel") < top(&h, "World"), "{what}");

        toggle_collection(&mut h, "Travel");
        assert!(h.state().pad.collections_menu, "{what}");
        assert_eq!(stack(&h), [ids[0], ids[2]], "{what}");
        toggle_collection(&mut h, "Travel");
        assert_eq!(stack(&h), [ids[0], ids[2], ids[1]], "{what}");
        close_collection_menu(&mut h);
        assert_eq!(card_order(&h), ["Travel", "Water", "World"], "{what}");
    }
}

#[test]
fn the_collections_page_keeps_each_layer_in_a_collection() {
    use vale_app::ui::pad::collection::{COLLECTIONS, switch_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        let rivers = vector(&h, "Rivers");
        let world = h.state().doc.project.world_collection();
        let names = |h: &Pad| -> Vec<String> {
            let project = &h.state().doc.project;
            let of = project.collections_of(rivers);
            of.iter().map(|c| c.name.clone()).collect()
        };
        // A layer that is only in World cannot leave World.
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page of World"));
        assert!(disabled(&h, &switch_name("World")), "{what}");
        tap(&mut h, "Back to Rivers");
        tap(&mut h, "Back to Layers");

        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page"));
        tap(&mut h, &switch_name("Travel"));
        tap(&mut h, &switch_name("Water"));
        assert_eq!(names(&h), ["World", "Travel", "Water"], "{what}");
        tap(&mut h, &switch_name("Water"));
        tap(&mut h, &switch_name("World"));
        assert_eq!(names(&h), ["Travel"], "{what}");
        // Out of its last collection, the layer goes on top of World.
        tap(&mut h, &switch_name("Travel"));
        assert_eq!(names(&h), ["World"], "{what}");
        let project = &h.state().doc.project;
        let top = project.collection(world).unwrap().layers.last();
        assert_eq!(top, Some(&rivers), "{what}");
        assert!(disabled(&h, &switch_name("World")), "{what}");
        assert!(!disabled(&h, &switch_name("Travel")), "{what}");
    }
}

#[test]
fn the_collections_page_is_a_checklist_with_search_and_new_collection() {
    use vale_app::ui::pad::collection::{
        COLLECTION_NAME, COLLECTIONS, NEW_COLLECTION, SEARCH_COLLECTIONS, page_rows, switch_name,
    };
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        for name in ["Water", "Climate", "Travel"] {
            new_collection(&mut h, name);
        }
        close_collection_menu(&mut h);
        let rivers = vector(&h, "Rivers");
        let travel = collection_id(&h, "Travel");
        h.state_mut().set_in_collection(travel, rivers, true);
        h.run_steps(2);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page"));
        // The collections of the layer come first, then the others, each
        // group by name.
        let names = |h: &Pad, search: &str| -> Vec<String> {
            let project = &h.state().doc.project;
            (page_rows(project, rivers, search).iter())
                .map(|(id, _, _)| project.collection(*id).unwrap().name.clone())
                .collect()
        };
        assert_eq!(
            names(&h, ""),
            ["Travel", "World", "Climate", "Water"],
            "{what}"
        );
        let top = |h: &Pad, name: &str| control(h, &switch_name(name)).unwrap().top();
        assert!(top(&h, "Travel") < top(&h, "World"), "{what}");
        assert!(top(&h, "World") < top(&h, "Climate"), "{what}");
        for name in ["Travel", "World", "Climate", "Water"] {
            assert!(
                control(&h, &switch_name(name)).unwrap().height() >= 44.0,
                "{what}"
            );
        }

        // The search field keeps the rows whose names hold its text.
        tap(&mut h, SEARCH_COLLECTIONS);
        h.event(egui::Event::Text("wa".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &switch_name("Water")).is_some(), "{what}");
        assert!(control(&h, &switch_name("Travel")).is_none(), "{what}");
        tap(&mut h, &switch_name("Water"));
        let of = |h: &Pad| h.state().doc.project.collections_of(rivers).len();
        assert_eq!(of(&h), 3, "{what}");

        // "New collection…" makes a collection that holds the layer, in one
        // step, and its row is a name field.
        tap(&mut h, NEW_COLLECTION);
        assert!(control(&h, COLLECTION_NAME).is_some(), "{what}");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Coast".to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let coast = collection_id(&h, "Coast");
        assert!(
            h.state()
                .doc
                .project
                .collection(coast)
                .unwrap()
                .layers
                .contains(&rivers)
        );
        assert!(
            h.state().doc.project.globe_collections().contains(&coast),
            "{what}"
        );
        assert_eq!(of(&h), 4, "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(of(&h), 3, "{what}");
        assert!(h.state().doc.project.collection(coast).is_none(), "{what}");
    }
}

#[test]
fn each_change_of_a_collection_is_one_undo_step() {
    use vale_app::ui::pad::widgets::RENAME;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    let names = |h: &Pad| -> Vec<String> {
        let collections = h.state().doc.project.collections().iter();
        collections.map(|c| c.name.clone()).collect()
    };
    let checks = |h: &Pad| h.state().doc.project.globe_collections().len();
    let undo = |h: &mut Pad| {
        step_and_save(h, false);
        h.state_mut().undo();
        h.run_steps(2);
    };
    let redo = |h: &mut Pad| {
        h.state_mut().redo();
        h.run_steps(2);
    };
    // The new collection and its check are one step, and its name is one
    // more.
    new_collection(&mut h, "Travel");
    assert_eq!(names(&h), ["World", "Travel"]);
    assert_eq!(checks(&h), 2);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Collection 1"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World"]);
    assert_eq!(checks(&h), 1);
    redo(&mut h);
    redo(&mut h);
    assert_eq!(names(&h), ["World", "Travel"]);
    assert_eq!(checks(&h), 2);

    // A rename by a swipe.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "Travel");
    tap(&mut h, &format!("{RENAME} Travel"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Trade".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h), ["World", "Trade"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Travel"]);
    redo(&mut h);

    // A tap in the popover clears a check.
    toggle_collection(&mut h, "Trade");
    assert_eq!(checks(&h), 1);
    undo(&mut h);
    assert_eq!(checks(&h), 2);

    // World has no delete action.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "World");
    assert!(control(&h, "Delete World").is_none());
    assert!(control(&h, &format!("{RENAME} World")).is_none());
    close_collection_menu(&mut h);

    // A delete by a swipe keeps the layers.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "Trade");
    check_controls(&h, "an open collection row");
    tap(&mut h, "Delete Trade");
    assert_eq!(names(&h), ["World"]);
    assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Trade"]);
}

#[test]
fn a_reopened_project_has_the_same_checks() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    new_collection(&mut h, "Water");
    toggle_collection(&mut h, "World");
    toggle_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    assert_eq!(card_order(&h), ["Water"]);
    step_and_save(&mut h, false);
    drop(h);

    let mut doc = Document::sample();
    let session = Session::open(&dir.path().join("w.gpkg"), &mut doc).unwrap();
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.session = Some(session);
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[1].0, BOARDS[1].1))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    let project = &h.state().doc.project;
    let water = project.collections().iter().find(|c| c.name == "Water");
    assert_eq!(project.globe_collections(), [water.unwrap().id]);
    open_panel(&mut h, "Layers");
    assert_eq!(card_order(&h), ["Water"]);
}

#[test]
fn manual_collection_screenshots() {
    use vale_app::ui::pad::collection::{COLLECTIONS, chevron_name, header_name};
    for (size, what) in [(BOARDS[0], "landscape"), (BOARDS[3], "narrow")] {
        let mut h = pad(size);
        three_cards(&mut h);
        screenshot::save(&mut h, &format!("pad-collection-cards-{what}"));
        tap(&mut h, "Layer Rivers");
        swipe(&mut h, "Rivers", -120.0);
        screenshot::save(&mut h, &format!("pad-collection-row-swipe-{what}"));
        swipe(&mut h, "Rivers", 120.0);
        swipe(&mut h, "Height", -120.0);
        screenshot::save(&mut h, &format!("pad-collection-last-swipe-{what}"));
        swipe(&mut h, "Height", 120.0);
        // A card in the middle of a restack, with the springs on.
        h.state_mut().headless = false;
        let world = control(&h, &header_name("World")).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, world, None);
        for _ in 0..2 {
            h.step();
        }
        screenshot::save(&mut h, &format!("pad-collection-closing-{what}"));
        for _ in 0..4 {
            h.step();
        }
        for i in 1..=4 {
            let pos = world - vec2(0.0, 20.0 * i as f32);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
        screenshot::save(&mut h, &format!("pad-collection-restack-{what}"));
        touch(&mut h, egui::TouchPhase::End, world, None);
        h.step();
        h.step();
        screenshot::save(&mut h, &format!("pad-collection-opening-{what}"));
        h.run_steps(30);
        h.state_mut().headless = true;
        tap(&mut h, &chevron_name("Travel", false));
        screenshot::save(&mut h, &format!("pad-collection-collapsed-{what}"));
        open_collection_menu(&mut h);
        screenshot::save(&mut h, &format!("pad-collection-menu-{what}"));
        swipe_collection(&mut h, "Water");
        screenshot::save(&mut h, &format!("pad-collection-swipe-{what}"));
        close_collection_menu(&mut h);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        screenshot::save(&mut h, &format!("pad-collections-page-{what}"));
    }
}

/// A swipe to the left on the row with this name.
fn swipe_row(h: &mut Pad, row: &str) {
    let rect = control(h, row).unwrap_or_else(|| panic!("no control `{row}`"));
    let from = rect.right_center() - vec2(10.0, 0.0);
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// Opens the management page from the collection popover.
fn open_manage(h: &mut Pad) {
    use vale_app::ui::pad::manage::{MANAGE_COLLECTIONS, ManagePage};
    open_collection_menu(h);
    tap(h, MANAGE_COLLECTIONS);
    assert_eq!(h.state().pad.manage.page, Some(ManagePage::Manage));
    assert!(!h.state().pad.collections_menu);
}

/// The names of the collections of a layer.
fn collections_of(h: &Pad, layer: vale_store::LayerId) -> Vec<String> {
    let of = h.state().doc.project.collections_of(layer);
    of.iter().map(|c| c.name.clone()).collect()
}

#[test]
fn the_page_of_a_collection_adds_and_removes_its_layers() {
    use vale_app::ui::pad::collection::layer_row;
    use vale_app::ui::pad::list::TWO_LINE_ROW;
    use vale_app::ui::pad::manage::{
        ADD_LAYERS, ManagePage, SEARCH, add_row, add_rows, collection_entry, collections_line,
    };
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        let (travel, water) = (collection_id(&h, "Travel"), collection_id(&h, "Water"));
        let world = h.state().doc.project.world_collection();
        let [rivers, places] = ["Rivers", "Places"].map(|n| vector(&h, n));
        assert!(h.state_mut().set_in_collection(water, rivers, true));
        h.run_steps(2);

        open_manage(&mut h);
        tap(&mut h, &collection_entry("Travel"));
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(travel)),
            "{what}"
        );
        check_controls(&h, &format!("{what} on the page of a collection"));

        // "Add layers…" lists each layer by name, with its collections.
        tap(&mut h, ADD_LAYERS);
        check_controls(&h, &format!("{what} on Add layers"));
        let project = &h.state().doc.project;
        let names: Vec<String> = (add_rows(project, travel, "").iter())
            .map(|(l, _, _)| project.layer(*l).unwrap().name.clone())
            .collect();
        assert_eq!(names, ["Height", "Land", "Places", "Rivers"], "{what}");
        assert_eq!(collections_line(project, rivers), "World, Water", "{what}");
        for name in &names {
            let rect = control(&h, &add_row(name)).unwrap();
            assert!(rect.height() >= TWO_LINE_ROW - 1.0, "{what} {name}");
        }
        // A check adds the layer and keeps its other collections.
        tap(&mut h, &add_row("Rivers"));
        tap(&mut h, &add_row("Places"));
        assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"], "{what}");
        assert_eq!(
            collections_of(&h, rivers),
            ["World", "Travel", "Water"],
            "{what}"
        );
        let project = &h.state().doc.project;
        let checks: Vec<bool> = (add_rows(project, travel, "").iter())
            .map(|r| r.1)
            .collect();
        assert_eq!(checks, [false, false, true, true], "{what}");
        // The search field keeps the layers whose names hold its text.
        tap(&mut h, SEARCH);
        h.event(egui::Event::Text("pla".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &add_row("Places")).is_some(), "{what}");
        assert!(control(&h, &add_row("Rivers")).is_none(), "{what}");
        tap(&mut h, "Back to Travel");

        // The page lists the layers of the collection from the top, and a
        // swipe shows Remove.
        let top = |h: &Pad, name: &str| control(h, &layer_row(name)).unwrap().top();
        assert!(top(&h, "Places") < top(&h, "Rivers"), "{what}");
        swipe_row(&mut h, &layer_row("Places"));
        check_controls(&h, &format!("{what} with an open row"));
        tap(&mut h, "Remove Places");
        assert_eq!(members_of(&h, "Travel"), ["Rivers"], "{what}");
        undo_step(&mut h);
        assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"], "{what}");
        redo_step(&mut h);
        assert_eq!(members_of(&h, "Travel"), ["Rivers"], "{what}");

        // A layer that is only in World has no Remove in World, and its row
        // in "Add layers…" cannot be cleared.
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("World"));
        swipe_row(&mut h, &layer_row("Places"));
        assert!(control(&h, "Remove Places").is_none(), "{what}");
        tap(&mut h, ADD_LAYERS);
        assert!(disabled(&h, &add_row("Places")), "{what}");
        assert!(!disabled(&h, &add_row("Rivers")), "{what}");
        tap(&mut h, "Back to World");

        // Out of its last collection, a layer goes on top of World.
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        assert_eq!(collections_of(&h, rivers), ["Travel", "Water"], "{what}");
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("Travel"));
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("Water"));
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        assert_eq!(collections_of(&h, rivers), ["World"], "{what}");
        let project = &h.state().doc.project;
        let top = project.collection(world).unwrap().layers.last();
        assert_eq!(top, Some(&rivers), "{what}");
        let _ = places;
    }
}

#[test]
fn delete_collection_puts_its_layers_in_world_in_one_step() {
    use vale_app::ui::pad::collection::{COLLECTION_NAME, layer_row};
    use vale_app::ui::pad::manage::{DELETE_COLLECTION, ManagePage, collection_entry};
    use vale_app::ui::pad::widgets::RENAME;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    let travel = collection_id(&h, "Travel");
    let world = h.state().doc.project.world_collection();
    let rivers = vector(&h, "Rivers");
    let state = h.state_mut();
    assert!(state.set_in_collection(travel, rivers, true));
    assert!(state.set_in_collection(world, rivers, false));
    h.run_steps(2);
    assert_eq!(collections_of(&h, rivers), ["Travel"]);

    // World has no Delete collection.
    open_manage(&mut h);
    tap(&mut h, &collection_entry("World"));
    assert!(control(&h, DELETE_COLLECTION).is_none());
    tap(&mut h, "Back to Collections");

    // A rename on the management page shows on the page of the collection.
    swipe_row(&mut h, &collection_entry("Travel"));
    tap(&mut h, &format!("{RENAME} Travel"));
    assert!(control(&h, COLLECTION_NAME).is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Trade".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(
        h.state().doc.project.collection(travel).unwrap().name,
        "Trade"
    );
    tap(&mut h, &collection_entry("Trade"));
    assert_eq!(
        h.state().pad.manage.page,
        Some(ManagePage::Collection(travel))
    );
    assert!(control(&h, &layer_row("Rivers")).is_some());

    tap(&mut h, DELETE_COLLECTION);
    assert!(h.state().doc.project.collection(travel).is_none());
    assert_eq!(collections_of(&h, rivers), ["World"]);
    assert_eq!(h.state().pad.manage.page, Some(ManagePage::Manage));
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["Trade"]);
}

#[test]
fn the_management_page_lists_the_collections() {
    use vale_app::ui::pad::collection::{COLLECTION_NAME, NEW_COLLECTION};
    use vale_app::ui::pad::manage::{ManagePage, SEARCH, collection_entry, collection_rows};
    use vale_app::ui::pad::widgets::RENAME;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        let rivers = vector(&h, "Rivers");
        let water = collection_id(&h, "Water");
        assert!(h.state_mut().set_in_collection(water, rivers, true));
        h.run_steps(2);
        open_manage(&mut h);
        check_controls(&h, &format!("{what} on the management page"));

        // The segment Collections lists each collection with its count.
        let names = |h: &Pad, search: &str| -> Vec<String> {
            let project = &h.state().doc.project;
            (collection_rows(project, search).iter())
                .map(|id| project.collection(*id).unwrap().name.clone())
                .collect()
        };
        assert_eq!(names(&h, ""), ["Water", "Travel", "World"], "{what}");
        for name in ["Water", "Travel", "World"] {
            assert!(control(&h, &collection_entry(name)).is_some(), "{what}");
        }
        tap(&mut h, SEARCH);
        h.event(egui::Event::Text("wa".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &collection_entry("Water")).is_some(), "{what}");
        assert!(control(&h, &collection_entry("Travel")).is_none(), "{what}");
        type_text(&mut h, SEARCH, "");
        h.key_press(egui::Key::Backspace);
        h.run_steps(2);
        assert!(control(&h, &collection_entry("Travel")).is_some(), "{what}");

        // World has no Rename and no Delete on its swipe.
        swipe_row(&mut h, &collection_entry("World"));
        assert!(control(&h, "Delete World").is_none(), "{what}");
        assert!(control(&h, &format!("{RENAME} World")).is_none(), "{what}");

        // Rename and Delete on a swipe.
        swipe_row(&mut h, &collection_entry("Travel"));
        tap(&mut h, &format!("{RENAME} Travel"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Trade".to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(names(&h, ""), ["Water", "Trade", "World"], "{what}");
        swipe_row(&mut h, &collection_entry("Water"));
        tap(&mut h, "Delete Water");
        assert_eq!(names(&h, ""), ["Trade", "World"], "{what}");
        assert_eq!(collections_of(&h, rivers), ["World"], "{what}");

        // "New collection…" makes a collection, and its row is a name field.
        tap(&mut h, NEW_COLLECTION);
        assert!(control(&h, COLLECTION_NAME).is_some(), "{what}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(names(&h, "").len(), 3, "{what}");

        // A tap on a collection opens its page.
        tap(&mut h, &collection_entry("Trade"));
        let trade = collection_id(&h, "Trade");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(trade)),
            "{what}"
        );
        tap(&mut h, "Back to Collections");

        // The arrow of a layer on the page of a collection opens the panel
        // of the layer, and back goes to the page.
        tap(&mut h, &collection_entry("World"));
        tap(&mut h, "Open Rivers");
        assert_eq!(
            h.state().pad.layer,
            Some(LayerRef::Vector(rivers)),
            "{what}"
        );
        tap(&mut h, "Back to World");
        assert_eq!(h.state().pad.layer, None, "{what}");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(
                h.state().doc.project.world_collection()
            )),
            "{what}"
        );
        tap(&mut h, "Back to Collections");
        assert_eq!(h.state().pad.layer, None, "{what}");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Manage),
            "{what}"
        );
        tap(&mut h, "Back to Layers");
        assert_eq!(h.state().pad.manage.page, None, "{what}");
    }
}

#[test]
fn a_check_on_the_collections_page_of_a_layer_is_one_step() {
    use vale_app::ui::pad::collection::{COLLECTIONS, switch_name};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    let rivers = vector(&h, "Rivers");
    tap(&mut h, "Open Rivers");
    tap(&mut h, COLLECTIONS);
    tap(&mut h, &switch_name("Travel"));
    assert_eq!(collections_of(&h, rivers), ["World", "Travel"]);
    tap(&mut h, &switch_name("World"));
    assert_eq!(collections_of(&h, rivers), ["Travel"]);
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["World", "Travel"]);
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["World"]);
}

#[test]
fn manual_collection_page_screenshots() {
    use vale_app::ui::pad::collection::layer_row;
    use vale_app::ui::pad::manage::{ADD_LAYERS, collection_entry};
    for (size, what) in [(BOARDS[0], "landscape"), (BOARDS[3], "narrow")] {
        let mut h = pad(size);
        three_cards(&mut h);
        open_manage(&mut h);
        screenshot::save(&mut h, &format!("pad-manage-collections-{what}"));
        swipe_row(&mut h, &collection_entry("Travel"));
        screenshot::save(&mut h, &format!("pad-manage-swipe-{what}"));
        // The first tap shuts the open row, and the second opens the page.
        tap(&mut h, &collection_entry("Travel"));
        tap(&mut h, &collection_entry("Travel"));
        swipe_row(&mut h, &layer_row("Rivers"));
        screenshot::save(&mut h, &format!("pad-collection-page-{what}"));
        tap(&mut h, ADD_LAYERS);
        screenshot::save(&mut h, &format!("pad-add-layers-{what}"));
    }
}

/// A collection that the globe does not check, made with no undo step.
fn unchecked_collection(h: &mut Pad, name: &str) -> vale_store::CollectionId {
    let id = h.state_mut().doc.project.add_collection(name).unwrap();
    h.run_steps(1);
    id
}

/// The layer of the panel that the Layers panel shows.
fn shown_vector(h: &Pad) -> vale_store::LayerId {
    match h.state().pad.layer {
        Some(LayerRef::Vector(id)) => id,
        other => panic!("no vector layer: {other:?}"),
    }
}

#[test]
fn each_form_that_makes_a_layer_has_a_collection_row() {
    use vale_app::ui::pad::collection_choice::COLLECTION;
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, _) = islands_pad();
        h.set_size(vec2(size.0, size.1));
        h.run_steps(2);
        open_add_menu(&mut h);
        let row = control(&h, COLLECTION).unwrap_or_else(|| panic!("{what}: menu"));
        assert!(h.state().pad.add_rect.unwrap().contains_rect(row), "{what}");
        h.state_mut().pad.add = false;
        h.run_steps(2);
        open_raster_form(&mut h);
        form_scroll_to(&mut h, COLLECTION);
        assert!(control(&h, COLLECTION).is_some(), "{what}: raster form");
        h.state_mut().raster_form = None;
        h.run_steps(2);
        open_polygonize(&mut h);
        for _ in 0..8 {
            if control(&h, COLLECTION).is_some() {
                break;
            }
            let card = panel(&h, Panel::Toolbox).unwrap();
            let from = pos2(card.left() + 6.0, card.bottom() - 60.0);
            drag(&mut h, from, from - vec2(0.0, 200.0), None);
        }
        assert!(control(&h, COLLECTION).is_some(), "{what}: Polygonize");
    }
}

#[test]
fn the_collection_row_starts_on_the_top_collection_of_the_map_on_the_globe() {
    let mut h = pad(BOARDS[0]);
    let roads = unchecked_collection(&mut h, "Roads");
    h.state_mut().add_collection("Coast");
    let state = h.state_mut();
    let world = state.doc.project.world_collection();
    let map = state.doc.project.atlas.add_map();
    assert!(state.doc.project.set_map_stack(map, vec![roads, world]));
    state.globe_map = Some(map);
    assert_eq!(state.collection_choice_name(None), "World");
    assert!(state.doc.project.set_map_stack(map, vec![world, roads]));
    assert_eq!(state.collection_choice_name(None), "Roads");
    // The map on the globe checks its collections, so it stays.
    state.show_map_on_globe(map);
    open_add_menu(&mut h);
    tap(&mut h, "Lines");
    let id = shown_vector(&h);
    assert_eq!(collections_of(&h, id), ["Roads"]);
    // The globe checks the collection of the new layer.
    let project = &h.state().doc.project;
    assert_eq!(project.globe_collections().last(), Some(&roads));
}

#[test]
fn the_collection_row_starts_on_the_topmost_checked_collection_or_world() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    assert_eq!(h.state().collection_choice_name(None), "Travel");
    open_add_menu(&mut h);
    tap(&mut h, "Lines");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Travel"]);

    // With no check, the row starts on World, and the globe checks World.
    let world = h.state().doc.project.world_collection();
    h.state_mut().doc.project.set_globe_collections(vec![]);
    h.run_steps(1);
    assert_eq!(h.state().collection_choice_name(None), "World");
    open_add_menu(&mut h);
    tap(&mut h, "Points");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["World"]);
    assert_eq!(h.state().doc.project.globe_collections(), [world]);
}

#[test]
fn a_choice_in_the_collection_row_replaces_the_default() {
    use vale_app::ui::pad::collection_choice::{COLLECTION, row_name};
    let mut h = pad(BOARDS[0]);
    h.state_mut().add_collection("Coast");
    h.state_mut().add_collection("Travel");
    open_add_menu(&mut h);
    tap(&mut h, COLLECTION);
    assert!(h.state().pad.add_picking);
    tap(&mut h, &row_name("Coast"));
    // The pick closes the picker, and the menu keeps the choice.
    assert!(!h.state().pad.add_picking);
    tap(&mut h, "Lines");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Coast"]);

    // The next menu starts on the default again.
    open_add_menu(&mut h);
    tap(&mut h, "Polygons");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Travel"]);
}

#[test]
fn the_globe_checks_the_collection_of_the_output_of_polygonize() {
    use vale_app::ui::pad::collection_choice::{COLLECTION, row_name};
    use vale_app::ui::pad::toolbox::RUN;
    let (mut h, _) = islands_pad();
    let rivers = unchecked_collection(&mut h, "Rivers");
    open_polygonize(&mut h);
    tap(&mut h, COLLECTION);
    tap(&mut h, &row_name("Rivers"));
    assert!(control(&h, RUN).is_some());
    tap(&mut h, RUN);
    h.run_steps(2);
    let project = &h.state().doc.project;
    let outputs = h.state().polygonize_outputs();
    assert!(!outputs.is_empty());
    for id in outputs {
        assert_eq!(collections_of(&h, id), ["Rivers"]);
    }
    assert_eq!(project.globe_collections().last(), Some(&rivers));
}

#[test]
fn a_swipe_on_a_header_row_takes_the_collection_off_the_globe_in_one_step() {
    use vale_app::ui::pad::collection::header_name;
    use vale_app::ui::pad::list::REMOVE;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    step_and_save(&mut h, false);
    let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
    let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
    assert_eq!(stack(&h), ids);
    swipe_row(&mut h, &header_name("Travel"));
    h.run_steps(5);
    tap(&mut h, &format!("{REMOVE} Travel"));
    assert_eq!(stack(&h), [ids[0], ids[2]]);
    assert!(h.state().doc.project.collection(ids[1]).is_some());
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(stack(&h), ids);
}
