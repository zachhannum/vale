//! The panes and the panels of the atlas.

use crate::*;

#[test]
fn the_link_changes_from_the_panel() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).id, frame(&h, 1).id);
    add_item(&mut h, ItemKind::ScaleBar);
    let id = item(&h, 0).id;
    assert_eq!(item(&h, 0).item.frame(), Some(main));
    tap(&mut h, ITEM_MAP_FRAME);
    assert_eq!(h.state().atlas.item_page, Some(ItemPage::Frame));
    check_controls(&h, "frame page");
    let names = atlas::frame_names(h.state());
    assert_eq!(names, [(main, "Map".into()), (inset, "Map 2".into())]);
    tap(&mut h, "Map 2");
    assert_eq!(h.state().atlas.item_page, None);
    assert_eq!(item(&h, 0).item.frame(), Some(inset));

    // The scale follows the scale of the linked frame.
    let text = |h: &mut Pad| {
        let rows = atlas::bar_rows(h.state_mut(), id);
        rows[0].numbers.clone()
    };
    let before = text(&mut h);
    assert!(before.len() >= 2, "{before:?}");
    let content = h.state().atlas.item_rect(id);
    assert!(content.is_some());
    let scale = frame(&h, 1).scale;
    atlas::set_scale(h.state_mut(), inset, scale * 2.0);
    h.run_steps(2);
    let after = text(&mut h);
    assert_ne!(before, after);
    // A change of the main frame does not change it.
    let scale = frame(&h, 0).scale;
    atlas::set_scale(h.state_mut(), main, scale * 3.0);
    assert_eq!(text(&mut h), after);
}

#[test]
fn the_legend_panel_renames_and_hides_its_entries() {
    let mut h = pad();
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Legend);
    let id = item(&h, 0).id;
    let legend = |h: &Pad| match &item(h, 0).item {
        Furniture::Legend(l) => l.clone(),
        _ => panic!("not a legend"),
    };
    let legend_rows = |h: &mut Pad| {
        let l = legend(h);
        atlas::legend_rows(h.state_mut(), &l)
    };
    let rows = legend_rows(&mut h);
    assert!(rows.len() >= 2, "{rows:?}");
    let labels: Vec<String> = rows.iter().map(|r| r.label.clone()).collect();
    let names = entry_names(&labels);
    let key = (rows[0].layer, rows[0].rule.clone());

    // The eye hides the entry, and a second tap shows it again.
    tap(&mut h, ENTRIES);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Text(TextPart::Entries))
    );
    scroll_to(&mut h, &eye_name(&names[0], true));
    check_controls(&h, "legend panel");
    tap(&mut h, &eye_name(&names[0], true));
    assert!(legend(&h).entries[&key].hidden);
    let rows = legend_rows(&mut h);
    assert!(rows[0].hidden);
    tap(&mut h, &eye_name(&names[0], false));
    assert!(!legend(&h).entries.contains_key(&key));

    // A tap on the name opens its page, where a new name replaces it.
    tap(&mut h, &names[0]);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Entry(key.0, key.1.clone()))
    );
    check_controls(&h, "entry page");
    type_text(&mut h, ENTRY_NAME, "Roads");
    assert_eq!(legend(&h).entries[&key].name.as_deref(), Some("Roads"));
    let rows = legend_rows(&mut h);
    assert_eq!(rows[0].label, "Roads");
    // An empty name clears the name.
    tap(&mut h, ENTRY_NAME);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert!(!legend(&h).entries.contains_key(&key));
    type_text(&mut h, ENTRY_NAME, "Roads");
    tap(&mut h, "Back to Entries");
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(id));
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Text(TextPart::Entries))
    );

    // Reset entries takes away each change.
    scroll_to(&mut h, RESET_ENTRIES);
    tap(&mut h, RESET_ENTRIES);
    assert!(legend(&h).entries.is_empty());
}

#[test]
fn the_legend_rows_ignore_swipes_and_holds() {
    let mut h = pad();
    add_frame(&mut h);
    add_item(&mut h, ItemKind::Legend);
    let legend = |h: &Pad| match &item(h, 0).item {
        Furniture::Legend(l) => l.clone(),
        _ => panic!("not a legend"),
    };
    let l = legend(&h);
    let rows = atlas::legend_rows(h.state_mut(), &l);
    let labels: Vec<String> = rows.iter().map(|r| r.label.clone()).collect();
    let names = entry_names(&labels);
    let key = (rows[0].layer, rows[0].rule.clone());
    tap(&mut h, ENTRIES);
    scroll_to(&mut h, &names[0]);
    let page = Some(ItemPage::Text(TextPart::Entries));
    for dx in [120.0, -120.0] {
        swipe_row(&mut h, &names[0], dx);
        assert!(
            control(&h, &format!("Delete {}", names[0])).is_none(),
            "{dx}"
        );
        assert_eq!(h.state().atlas.item_page, page, "{dx}");
    }
    hold_and_drag(&mut h, &names[0]);
    assert_eq!(legend(&h), l);

    // The eye and a tap still work.
    scroll_to(&mut h, &eye_name(&names[0], true));
    tap(&mut h, &eye_name(&names[0], true));
    assert!(legend(&h).entries[&key].hidden);
    tap(&mut h, &names[0]);
    assert_eq!(
        h.state().atlas.item_page,
        Some(ItemPage::Entry(key.0, key.1.clone()))
    );
}

#[test]
fn the_top_row_has_undo_redo_the_panels_button_and_the_dock_button() {
    use vale_app::ui::pad::{DOCK, PANELS};
    for size in BOARDS.into_iter().chain([(393.0, 852.0), (852.0, 393.0)]) {
        let h = pad_with(state(), size);
        check_controls(&h, "top row");
        // The buttons of the top row do not overlap.
        let controls = h.state().pad.controls.clone();
        let top: Vec<_> = controls.iter().filter(|c| c.rect.top() < 90.0).collect();
        for (i, a) in top.iter().enumerate() {
            for b in &top[i + 1..] {
                let overlap = a.rect.intersect(b.rect);
                assert!(
                    overlap.width() <= 0.0 || overlap.height() <= 0.0,
                    "{size:?}: {} and {}",
                    a.name,
                    b.name
                );
            }
        }
        assert!(
            h.state()
                .pad
                .controls
                .iter()
                .all(|c| c.name != GRID || c.rect.top() > 90.0),
            "{size:?}"
        );
        assert!(
            control(&h, vale_app::ui::select::ATTRIBUTES).is_none(),
            "{size:?}"
        );
        let x = |name: &str| control(&h, name).map(|r| r.left());
        // Undo and Redo, which are off here, are at the left end. On a
        // phone, the buttons are 6 points inside the card, so the last
        // button is on the last column of the tools.
        let compact = size.0 < 600.0;
        let inset = if compact { 6.0 } else { 4.0 };
        let redo = h.state().pad.rects.unwrap().actions.left() + inset + 48.0;
        let panels = x(PANELS).unwrap_or_else(|| panic!("{size:?}"));
        // The Dock button is at the right end of the card, 10 points from
        // the edge, and on a phone, which has no Dock button, the Panels
        // button is, 16 points from the edge. Beside the rail, the card
        // ends 8 points at the left of the column of the rail.
        let rects = h.state().pad.rects.unwrap();
        let end = match (rects.rail, compact) {
            (true, _) => rects.tools.left() - 8.0,
            (false, true) => size.0 - 16.0,
            (false, false) => size.0 - 10.0,
        };
        assert_eq!(rects.actions.right(), end, "{size:?}");
        let last = if compact { panels } else { panels + 48.0 };
        assert_eq!(last + 44.0 + inset, end, "{size:?}");
        // The top row adds no frame and no item of furniture.
        assert!(control(&h, "Add").is_none(), "{size:?}");
        // Undo, Redo, a line, and then the Panels button, as in the World
        // workspace.
        assert_eq!(panels, redo + 44.0 + 4.0 + 9.0 + 4.0, "{size:?}");
        // The Dock button, which is off with no panes, is at the right of
        // the Panels button. A phone has no Dock button.
        assert_eq!(h.query_by_label(DOCK).is_some(), !compact, "{size:?}");
    }
}

#[test]
fn the_tile_of_an_open_frame_pane_is_tinted() {
    use vale_app::ui::pad::{PANELS, Panel, panels_menu};
    let open = |h: &Pad| -> Vec<&'static str> {
        let groups = panels_menu::atlas(h.state());
        let tiles = groups.iter().flat_map(|g| g.tiles.iter());
        tiles.filter(|t| t.open).map(|t| t.name).collect()
    };
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 1).id;
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(id));
    assert_eq!(open(&h), [PROPERTIES]);
    tap(&mut h, PANELS);
    tap_tile(&mut h, FRAME_TABS[3]);
    assert!(h.state().pad.shows(Panel::Labels));
    assert_eq!(h.state().atlas.tab, FrameTab::Labels);
    assert_eq!(open(&h), [PROPERTIES, FRAME_TABS[3]]);
    // A tap on the tile of the panel that shows closes it.
    tap(&mut h, PANELS);
    tap_tile(&mut h, FRAME_TABS[3]);
    assert!(!h.state().pad.is_open(Panel::Labels));
    assert_eq!(open(&h), [PROPERTIES]);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(id));
}

#[test]
fn attributes_and_the_frame_panes_show_together() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::select::ATTRIBUTES;
    let mut h = inset_pad(BOARDS[0]);
    open_panel(&mut h, ATTRIBUTES);
    let panels: Vec<Panel> = h.state().pad.panels.iter().map(|p| p.0).collect();
    assert!(panels.contains(&Panel::Properties) && panels.contains(&Panel::Attributes));
    assert_eq!(h.state().pad.dock().panes.len(), 2);
    // Another panel opens below them, and each pane stays.
    open_panel(&mut h, vale_app::ui::pad::panels_menu::PAGES);
    assert!(h.state().pad.is_open(Panel::Attributes));
    assert!(h.state().pad.is_open(Panel::Pages));
    assert!(h.state().pad.is_open(Panel::Properties));
}

#[test]
fn a_frame_pane_that_the_user_closed_stays_closed() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::pad::dock_ui::{close_name, move_name};
    let mut h = inset_pad(BOARDS[0]);
    let main = frame(&h, 0).id;
    // A pane with one tab has its menu on its title.
    long_press(&mut h, &move_name(PROPERTIES));
    tap(&mut h, &close_name(PROPERTIES));
    assert!(h.state().pad.dock().panes.is_empty());
    atlas::open_frame(h.state_mut(), main);
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(main));
    assert!(h.state().pad.dock().panes.is_empty());
    // Its tile opens it again.
    open_panel(&mut h, PROPERTIES);
    assert!(h.state().pad.shows(Panel::Properties));
    assert!(h.state().pad.dock().closed.is_empty());
}

#[test]
fn a_frame_panel_opens_from_its_tile_with_no_frame_and_fills_with_a_frame() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::pad::atlas::frame_hint;
    let mut h = inset_pad(BOARDS[0]);
    let main = frame(&h, 0).id;
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.state_mut().pad.dock_mut().close_all();
    h.run_steps(2);
    open_panel(&mut h, FRAME_TABS[3]);
    assert!(h.state().pad.shows(Panel::Labels));
    assert!(h.query_by_label(frame_hint(Panel::Labels)).is_some());
    let at = middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(main));
    assert!(h.query_by_label(frame_hint(Panel::Labels)).is_none());
    // The open Labels pane keeps the Frame panel from opening.
    let tabs: Vec<Vec<Panel>> = (h.state().pad.dock().panes.iter())
        .map(|p| p.tabs.clone())
        .collect();
    assert_eq!(tabs, [vec![Panel::Labels]]);
}

#[test]
fn a_merged_frame_panel_opens_from_its_tile_in_the_pane_of_its_group() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::pad::panes::Drop;
    let mut h = inset_pad(BOARDS[0]);
    open_panel(&mut h, FRAME_TABS[3]);
    h.state_mut()
        .pad
        .dock_mut()
        .move_tab(Panel::Labels, Drop::Merge { pane: 0, index: 1 });
    h.run_steps(2);
    h.state_mut().pad.close(Panel::Labels);
    h.run_steps(2);
    open_panel(&mut h, FRAME_TABS[3]);
    let tabs: Vec<Vec<Panel>> = (h.state().pad.dock().panes.iter())
        .map(|p| p.tabs.clone())
        .collect();
    assert_eq!(tabs, [vec![Panel::Properties, Panel::Labels]]);
}

#[test]
fn with_no_frame_the_frame_panes_stay_and_show_a_hint() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::pad::atlas::frame_hint;
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().pad.dock_mut().open(Panel::Projection);
    h.run_steps(2);
    let page = h.state().atlas.place.unwrap().rect;
    tap_with(&mut h, page.left_center() - vec2(4.0, 0.0), Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert_eq!(h.state().pad.dock().panes.len(), 2);
    assert!(h.query_by_label(frame_hint(Panel::Projection)).is_some());
    assert!(control(&h, PROJECTION).is_none());
}

#[test]
fn the_panels_button_and_the_frame_pane_fit_on_each_screen() {
    use vale_app::ui::pad::PANELS;
    let phones = [(393.0, 852.0), (852.0, 393.0)];
    for size in BOARDS.into_iter().chain(phones) {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        h.state_mut().atlas.selection = AtlasSelection::None;
        h.run_steps(2);
        let button = control(&h, PANELS).unwrap_or_else(|| panic!("{what}"));
        check_controls(&h, &what);
        for c in &h.state().pad.controls {
            if c.name != PANELS {
                assert!(!c.rect.intersects(button.shrink(1.0)), "{what}: {}", c.name);
            }
        }
        let names = atlas::frame_names(h.state());
        atlas::open_frame(h.state_mut(), names[1].0);
        h.run_steps(2);
        let selected = AtlasSelection::Frame(names[1].0);
        assert_eq!(h.state().atlas.selection, selected, "{what}");
        check_controls(&h, &format!("{what}: panel"));
    }
}

#[test]
fn a_drag_on_the_rows_scrolls_a_short_layers_pane() {
    use vale_app::ui::pad::Panel;
    let mut h = inset_pad(BOARDS[0]);
    let dock = h.state_mut().pad.dock_mut();
    dock.open(Panel::Layers);
    dock.open_new(Panel::Pages);
    dock.open_new(Panel::Attributes);
    h.run_steps(3);
    // The pane is too short for its rows.
    assert!(control(&h, "Layer Land").is_none());
    let rect = (h.state().pad.panels.iter())
        .find(|(p, _)| *p == Panel::Layers)
        .unwrap()
        .1;
    let places = control(&h, "Layer Places").unwrap();
    drag(
        &mut h,
        places.center(),
        places.center() - vec2(0.0, 80.0),
        Input::Finger,
    );
    let land = control(&h, "Layer Land").expect("a row that scrolled into view");
    assert!(rect.contains_rect(land), "{land:?}");
}
