//! The dock, its panes, its tabs, and its handle.

use crate::*;

#[test]
fn a_swipe_to_the_right_selects_layers_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::DELETE_LAYERS;
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_panel(&mut h, "Layers");
        let picked = |h: &Pad| layer_list(h).picked.clone();
        assert!(control(&h, DELETE_LAYERS).is_none(), "{what}");
        swipe_right(&mut h, "Layer Places");
        swipe_right(&mut h, "Layer Land");
        let (land, places) = (vector(&h, "Land"), vector(&h, "Places"));
        assert_eq!(picked(&h), [places, land], "{what}");
        for name in [SELECT_ALL, DELETE_LAYERS, DESELECT_ALL, ADD_LAYER] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what} with selected layers"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-select");
        }
        // A second swipe deselects the layer.
        swipe_right(&mut h, "Layer Land");
        assert_eq!(picked(&h), [places], "{what}");
        tap(&mut h, SELECT_ALL);
        assert_eq!(picked(&h).len(), 4, "{what}");
        assert!(control(&h, SELECT_ALL).is_none(), "{what}");
        tap(&mut h, DESELECT_ALL);
        assert!(picked(&h).is_empty(), "{what}");
        assert!(control(&h, DELETE_LAYERS).is_none(), "{what}");

        // The group delete is one undo step, for a raster layer and a vector
        // layer.
        swipe_right(&mut h, "Layer Height");
        swipe_right(&mut h, "Layer Rivers");
        tap(&mut h, DELETE_LAYERS);
        assert_eq!(layer_names(&h), ["Land", "Places"], "{what}");
        assert!(picked(&h).is_empty(), "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places"],
            "{what}"
        );
    }
}

#[test]
fn the_small_ipads_show_the_sliders_in_the_tool_column() {
    // The small iPads in landscape have less room for the sliders.
    for (size, track) in [
        ((1133.0, 744.0), 101.5),
        ((744.0, 1133.0), 120.0),
        ((1024.0, 768.0), 113.5),
        ((768.0, 1024.0), 120.0),
    ] {
        let what = format!("{size:?}");
        let h = pad(size);
        let rects = h.state().pad.rects.unwrap();
        assert_eq!(rects.brush_card, BrushCard::Full(track), "{what}");
        assert_eq!(rects.tools.height(), rects.column_content, "{what}");
        for name in [STRIP_SIZE, STRIP_STRENGTH, "Brush settings"] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(rects.tools.contains_rect(rect), "{what}: {name}");
        }
        // The value is above the track, and the name is below it.
        assert_eq!(
            control(&h, STRIP_SIZE).unwrap().height(),
            track + 44.0,
            "{what}"
        );
        check_controls(&h, &what);
    }
}

#[test]
fn the_keypad_of_the_brush_size_stays_clear_of_the_dock() {
    let mut h = docked(BOARDS[1], &[&[Panel::Brush], &[Panel::Layers]]);
    for width in [340.0, 500.0] {
        h.state_mut().pad.docks.world.width = width;
        h.run_steps(2);
        tap(&mut h, "Brush size value");
        let keypad = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new("Brush size keypad")))
            .unwrap();
        let dock = h.state().pad.dock_ui.rect.unwrap();
        assert!(!keypad.intersects(dock), "{width}: {keypad:?} {dock:?}");
        tap(&mut h, "Brush size value Done");
    }
}

#[test]
fn on_an_iphone_a_panel_that_opens_is_a_new_tab_of_the_sheet() {
    use vale_app::ui::pad::dock_ui::{close_name, tab_name};
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Brush));
    open_panel(&mut h, "Layers");
    // The Layers panel is a new pane of the dock and a new tab of the
    // sheet, and the sheet shows it.
    assert!(h.state().pad.is_open(Panel::Layers));
    assert!(h.state().pad.is_open(Panel::Brush));
    assert_eq!(h.state().pad.dock().panes.len(), 2);
    assert_eq!(h.state().pad.panels.len(), 1);
    assert_eq!(h.state().pad.panels[0].0, Panel::Layers);
    assert!(control(&h, &tab_name("Brush")).is_some());
    check_controls(&h, "two tabs");
    // A tap on a tab shows its panel.
    quick_tap(&mut h, &tab_name("Brush"));
    assert_eq!(h.state().pad.panels[0].0, Panel::Brush);
    // The Close button closes only the panel that shows.
    tap(&mut h, &close_name("Brush"));
    assert!(!h.state().pad.is_open(Panel::Brush));
    assert!(h.state().pad.is_open(Panel::Layers));
    assert_eq!(h.state().pad.panels[0].0, Panel::Layers);
    // The sheet closes with the last panel.
    tap(&mut h, &close_name("Layers"));
    assert!(h.state().pad.dock().panes.is_empty());
    assert!(h.state().pad.rects.unwrap().sheet.is_none());
}

#[test]
fn the_panels_button_opens_a_menu_with_a_tile_for_each_panel() {
    use vale_app::ui::pad::panels_menu::{self, CLOSE_ALL, RESET_LAYOUT};
    let open_tiles = |h: &Pad| -> Vec<&'static str> {
        let groups = panels_menu::world(h.state());
        let tiles = groups.iter().flat_map(|g| g.tiles.iter());
        tiles.filter(|t| t.open).map(|t| t.name).collect()
    };
    for size in BOARDS {
        let mut h = pad(size);
        quick_tap(&mut h, "Pan");
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{size:?}");
        // The menu is on the right edge, below the top row. On a compact
        // screen, it floats 8 points from the edge, or from the rail.
        let menu = h.state().pad.panels_menu_rect.unwrap();
        let rects = h.state().pad.rects.unwrap();
        let right = match (rects.class, rects.rail) {
            (WidthClass::Compact, true) => rects.tools.left() - 8.0,
            (WidthClass::Compact, false) => size.0 - 8.0,
            _ => size.0,
        };
        assert_eq!(menu.right(), right, "{size:?}");
        assert!(menu.top() > rects.actions.bottom(), "{size:?}");
        for name in [
            "Layers",
            select::ATTRIBUTES,
            "Toolbox",
            "Brush",
            CLOSE_ALL,
            RESET_LAYOUT,
        ] {
            let tile = control(&h, name).unwrap_or_else(|| panic!("{size:?}: {name}"));
            assert!(menu.contains_rect(tile), "{size:?}: {name}");
        }
        // No tile is off, also the Brush tile with the Move tool.
        assert!(!disabled(&h, "Brush"), "{size:?}");
        check_controls(&h, &format!("{size:?} with the Panels menu"));

        // A tap on a tile opens its panel and closes the menu. A tap on
        // the tile of an open panel closes the panel.
        tap(&mut h, "Layers");
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        assert!(!h.state().pad.panels_menu, "{size:?}");
        assert_eq!(open_tiles(&h), ["Layers"], "{size:?}");
        open_panel(&mut h, "Toolbox");
        assert!(h.state().pad.is_open(Panel::Toolbox), "{size:?}");
        // On a compact screen, the panel is a new tab of the sheet.
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        open_panel(&mut h, "Toolbox");
        assert!(!h.state().pad.is_open(Panel::Toolbox), "{size:?}");
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        open_panel(&mut h, "Layers");
        assert!(h.state().pad.dock().panes.is_empty(), "{size:?}");

        // With a brush, the Brush tile opens the Brush panel.
        quick_tap(&mut h, SCULPT);
        open_panel(&mut h, "Brush");
        assert!(h.state().pad.is_open(Panel::Brush), "{size:?}");
        open_panel(&mut h, select::ATTRIBUTES);
        assert!(h.state().pad.is_open(Panel::Attributes), "{size:?}");

        // Close all closes each panel.
        open_panel(&mut h, CLOSE_ALL);
        assert!(open_tiles(&h).is_empty(), "{size:?}");
        assert!(h.state().pad.panels.is_empty(), "{size:?}");

        // A tap outside the menu closes it.
        tap(&mut h, PANELS);
        let outside = pos2(size.0 / 2.0, menu.bottom() + 40.0);
        finger_tap(&mut h, outside);
        assert!(!h.state().pad.panels_menu, "{size:?}");
        // The Panels button closes the menu too.
        tap(&mut h, PANELS);
        tap(&mut h, PANELS);
        assert!(!h.state().pad.panels_menu, "{size:?}");
    }
}

/// The panes of the dock of the World workspace, by their tabs.
fn dock_tabs(h: &Pad) -> Vec<Vec<Panel>> {
    let panes = &h.state().pad.docks.world.panes;
    panes.iter().map(|p| p.tabs.clone()).collect()
}

/// A layout with these panes in the dock.
fn docked(size: (f32, f32), panes: &[&[Panel]]) -> Pad {
    let mut h = pad(size);
    for tabs in panes {
        h.state_mut().pad.docks.world.open_tabs(tabs);
    }
    h.run_steps(3);
    h
}

#[test]
fn each_pane_has_a_bar_below_it_that_changes_its_height() {
    use vale_app::ui::pad::panes::BAR;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers], &[Panel::Attributes]]);
    let (layers, attributes) = (
        panel(&h, Panel::Layers).unwrap(),
        panel(&h, Panel::Attributes).unwrap(),
    );
    assert_eq!(layers.top(), h.state().pad.rects.unwrap().column_top);
    assert_eq!(attributes.top(), layers.bottom() + BAR);
    assert_eq!(
        (attributes.left(), attributes.right()),
        (layers.left(), 1194.0 - 10.0)
    );

    // The last pane has a bar too, at the bottom of the dock.
    let dock = h.state().pad.dock_ui.rect.unwrap();
    assert_eq!(dock.bottom(), attributes.bottom() + BAR + 10.0);

    // The pane above the bar gets shorter. The pane below it shows all its
    // content, so it keeps its height and moves up.
    let bar = pos2(layers.center().x, layers.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar - vec2(0.0, 40.0), None);
    let (above, below) = (
        panel(&h, Panel::Layers).unwrap(),
        panel(&h, Panel::Attributes).unwrap(),
    );
    assert!(
        (above.height() - (layers.height() - 40.0)).abs() < 1.0,
        "{above:?}"
    );
    assert!(
        (below.height() - attributes.height()).abs() < 1.0,
        "{below:?}"
    );
    assert_eq!(below.top(), above.bottom() + BAR);
    let panes = &h.state().pad.docks.world.panes;
    assert!(panes[0].height.is_some() && panes[1].height.is_none());

    // The bar takes a touch 44 points high. The last bar is at the bottom
    // of the dock, and its touch area ends there.
    let mut one = docked(BOARDS[0], &[&[Panel::Layers]]);
    let before = panel(&one, Panel::Layers).unwrap();
    let bottom = one.state().pad.dock_ui.rect.unwrap().bottom();
    assert_eq!(bottom, before.bottom() + BAR + 10.0);
    let at = pos2(before.center().x, bottom - 6.0);
    drag(&mut one, at, at - vec2(0.0, 30.0), None);
    // The first step of the drag goes to its start.
    let after = panel(&one, Panel::Layers).unwrap();
    let less = before.height() - after.height();
    assert!((20.0..=30.0).contains(&less), "{after:?}");

    // The pane grows back into the free room, and never past its content.
    let bar = pos2(above.center().x, above.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar + vec2(0.0, 200.0), None);
    let grown = panel(&h, Panel::Layers).unwrap();
    assert!((grown.height() - layers.height()).abs() < 1.0, "{grown:?}");
}

#[test]
fn the_handle_changes_the_width_of_the_dock_and_a_wide_dock_names_each_tab() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, tab_name};
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    let width = |h: &Pad| h.state().pad.docks.world.width;
    assert_eq!(width(&h), 340.0);
    assert_eq!(control(&h, &tab_name(TOOLBOX)).unwrap().width(), 44.0);

    // During the drag, the dock shows its width.
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, handle, None);
    h.step();
    for i in 1..=6 {
        let at = handle - vec2(50.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    assert!(h.state().pad.dock_ui.drag.is_some());
    touch(
        &mut h,
        egui::TouchPhase::End,
        handle - vec2(300.0, 0.0),
        None,
    );
    h.run_steps(3);
    assert_eq!(width(&h), 520.0);
    assert!(h.state().pad.dock_ui.drag.is_none());
    assert_eq!(panel(&h, Panel::Layers).unwrap().width(), 520.0);
    assert!(control(&h, &tab_name(TOOLBOX)).unwrap().width() > 44.0);

    // A drag that stops less than 40 points past the narrowest dock keeps
    // the dock.
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    drag(&mut h, handle, handle + vec2(240.0, 0.0), None);
    assert_eq!(width(&h), 300.0);
    assert!(!h.state().pad.docks.world.collapsed);
    for (dock, named) in [(419.0, false), (420.0, true)] {
        h.state_mut().pad.docks.world.width = dock;
        h.run_steps(2);
        let tab = control(&h, &tab_name(TOOLBOX)).unwrap();
        assert_eq!(tab.width() > 44.0, named, "{dock}");
    }
}

/// A tap of a finger on the canvas, at `pos`.
pub(crate) fn tap_at(h: &mut Pad, pos: Pos2) {
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

#[test]
fn a_tap_on_the_canvas_closes_no_pane() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    toolbox(&mut h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    pen_tap_at(&mut h, c);
    tap_at(&mut h, c);
    tap_at(&mut h, c + vec2(30.0, 30.0));
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
}

#[test]
fn a_long_press_on_a_tab_opens_its_menu() {
    use vale_app::ui::pad::dock_ui::{MOVE_TO_NEW_PANE, close_name, move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Attributes]],
    );
    // A header has no Pin button and no Close button.
    assert!(control(&h, "Pin Layers").is_none());
    assert!(control(&h, &close_name("Layers")).is_none());
    long_press(&mut h, &tab_name(TOOLBOX));
    let menu = h.state().pad.dock_ui.menu.expect("no menu");
    assert_eq!(menu.panel, Panel::Toolbox);
    // The release does not choose the tab.
    assert!(h.state().pad.shows(Panel::Layers));
    check_controls(&h, "the menu of a tab");
    screenshot::save(&mut h, "pad-tab-menu");
    tap(&mut h, MOVE_TO_NEW_PANE);
    assert_eq!(
        dock_tabs(&h),
        [
            vec![Panel::Layers],
            vec![Panel::Toolbox],
            vec![Panel::Attributes]
        ]
    );
    assert!(h.state().pad.dock_ui.menu.is_none());

    // A pane with one tab has the menu on its title, with no Move row.
    long_press(&mut h, &move_name(select::ATTRIBUTES));
    assert!(control(&h, MOVE_TO_NEW_PANE).is_none());
    tap(&mut h, &close_name(select::ATTRIBUTES));
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);

    // A tap outside closes the menu.
    long_press(&mut h, &move_name("Layers"));
    assert!(h.state().pad.dock_ui.menu.is_some());
    let c = h.state().globe.rect.center();
    tap_at(&mut h, c);
    assert!(h.state().pad.dock_ui.menu.is_none());
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
}

#[test]
fn a_drag_of_a_tab_opens_no_menu() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    drag(&mut h, from, pos2(from.x, dock.bottom() + 10.0), None);
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
    assert!(h.state().pad.dock_ui.menu.is_none());
}

#[test]
fn a_tap_on_the_open_tab_folds_the_pane_to_its_header() {
    use vale_app::ui::pad::dock_ui::{fold_name, tab_name};
    use vale_app::ui::pad::geometry::ROW;
    use vale_app::ui::pad::panes::BAR;
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let brush = panel(&h, Panel::Brush).unwrap();
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(folded(&h), [true, false]);
    // The folded pane is its header, and the pane below moves up.
    let layers = panel(&h, Panel::Layers).unwrap();
    assert_eq!(layers.height(), ROW);
    let below = panel(&h, Panel::Brush).unwrap();
    assert_eq!(below.top(), layers.bottom() + BAR);
    assert!(below.top() < brush.top());
    // The chevron points right, and a tap on it opens the pane.
    assert!(control(&h, &fold_name("Layers", false)).is_none());
    check_controls(&h, "a folded pane");
    screenshot::save(&mut h, "pad-folded-pane");
    quick_tap(&mut h, &fold_name("Layers", true));
    assert_eq!(folded(&h), [false, false]);
    // A tap on another tab shows it and opens the pane.
    quick_tap(&mut h, &tab_name("Layers"));
    quick_tap(&mut h, &tab_name(TOOLBOX));
    assert_eq!(folded(&h), [false, false]);
    assert!(h.state().pad.shows(Panel::Toolbox));
    // A tap on the title of a pane with one tab folds it, and the chevron
    // folds it too.
    use vale_app::ui::pad::dock_ui::move_name;
    quick_tap(&mut h, &move_name("Brush"));
    assert_eq!(folded(&h), [false, true]);
    quick_tap(&mut h, &move_name("Brush"));
    assert_eq!(folded(&h), [false, false]);
    quick_tap(&mut h, &fold_name("Brush", false));
    assert_eq!(folded(&h), [false, true]);
    // A folded pane has no resize bar.
    let brush = panel(&h, Panel::Brush).unwrap();
    let bar = pos2(brush.center().x, brush.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar + vec2(0.0, -60.0), None);
    assert_eq!(panel(&h, Panel::Brush).unwrap().height(), ROW);
    assert_eq!(h.state().pad.docks.world.panes[1].height, None);
}

#[test]
fn the_menu_of_a_tab_folds_and_opens_the_pane() {
    use vale_app::ui::pad::dock_ui::{COLLAPSE_PANE, EXPAND_PANE, move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    long_press(&mut h, &tab_name(TOOLBOX));
    assert!(control(&h, EXPAND_PANE).is_none());
    check_controls(&h, "the menu of a tab");
    tap(&mut h, COLLAPSE_PANE);
    assert_eq!(folded(&h), [true, false]);
    // The release did not choose the tab.
    assert!(h.state().pad.shows(Panel::Layers));
    long_press(&mut h, &move_name("Brush"));
    tap(&mut h, COLLAPSE_PANE);
    assert_eq!(folded(&h), [true, true]);
    long_press(&mut h, &tab_name("Layers"));
    tap(&mut h, EXPAND_PANE);
    assert_eq!(folded(&h), [false, true]);
}

#[test]
fn a_tile_opens_a_folded_pane() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(folded(&h), [true]);
    // The tile of the panel that shows opens the pane, and does not close
    // the panel.
    open_panel(&mut h, "Layers");
    assert_eq!(folded(&h), [false]);
    assert!(h.state().pad.shows(Panel::Layers));
    // The tile of a tab behind shows it and opens the pane.
    quick_tap(&mut h, &tab_name("Layers"));
    toolbox(&mut h);
    assert_eq!(folded(&h), [false]);
    assert!(h.state().pad.shows(Panel::Toolbox));
}

#[test]
fn a_swipe_to_the_right_on_a_header_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::{move_name, tab_name};
    for name in [tab_name("Layers"), tab_name(TOOLBOX), move_name("Brush")] {
        let mut h = docked(
            BOARDS[0],
            &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
        );
        let before = dock_tabs(&h);
        drag_header(&mut h, &name, vec2(240.0, 10.0));
        let dock = &h.state().pad.docks.world;
        assert!(dock.collapsed, "{name}");
        // The panes stay as they were.
        assert_eq!(dock_tabs(&h), before, "{name}");
        assert!(h.state().pad.panels.is_empty(), "{name}");
        assert!(h.state().pad.dock_ui.drag.is_none(), "{name}");
    }
}

#[test]
fn a_short_swipe_on_a_header_keeps_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let rect = panel(&h, Panel::Layers).unwrap();
    // During the swipe, the dock moves with the finger.
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=4 {
        let at = from + vec2(15.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    h.step();
    let moved = panel(&h, Panel::Layers).unwrap();
    assert!(moved.left() > rect.left() + 30.0, "{moved:?}");
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 0.0), None);
    h.run_steps(3);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(panel(&h, Panel::Layers), Some(rect));
    assert_eq!(
        dock_tabs(&h),
        [vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]]
    );
    assert!(h.state().pad.dock_ui.menu.is_none());
}

#[test]
fn a_vertical_drag_on_a_header_still_moves_the_pane() {
    use vale_app::ui::pad::dock_ui::{move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let dock = h.state().pad.dock_ui.rect.unwrap();
    // The empty part of the header moves the pane below the other pane.
    let name = move_name("Layers");
    let from = control(&h, &name).unwrap().center();
    drag(&mut h, from, pos2(from.x + 20.0, dock.bottom() - 4.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(
        dock_tabs(&h),
        [vec![Panel::Brush], vec![Panel::Layers, Panel::Toolbox]]
    );
    // A tab moves to a pane of its own.
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    drag(&mut h, from, pos2(from.x + 20.0, dock.bottom() - 4.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(
        dock_tabs(&h),
        [
            vec![Panel::Brush],
            vec![Panel::Layers],
            vec![Panel::Toolbox]
        ]
    );
}

#[test]
fn the_brush_pane_stays_with_a_tool_that_has_no_settings() {
    use vale_app::ui::pad::NO_SETTINGS;
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Brush));
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(3);
    assert!(h.state().pad.is_open(Panel::Brush));
    let hint = h.query_by_label(NO_SETTINGS);
    assert!(hint.is_some());
}

#[test]
fn a_drag_of_the_handle_to_the_edge_collapses_the_dock_and_the_edge_tab_shows_it() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, SHOW_DOCK};
    let mut h = docked(BOARDS[0], &[&[Panel::Layers]]);
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    drag(&mut h, handle, pos2(1194.0, handle.y), None);
    let dock = &h.state().pad.docks.world;
    assert!(dock.collapsed);
    assert_eq!(dock.panes.len(), 1);
    assert!(h.state().pad.panels.is_empty());
    assert!(control(&h, DOCK_WIDTH).is_none());
    check_controls(&h, "a collapsed dock");
    // A tap on the tab at the edge shows the dock.
    let tab = control(&h, SHOW_DOCK).unwrap();
    assert_eq!(tab.right(), 1194.0);
    assert!(tab.height() >= 44.0 && tab.width() >= 44.0);
    tap(&mut h, SHOW_DOCK);
    assert!(!h.state().pad.docks.world.collapsed);
    assert!(panel(&h, Panel::Layers).is_some());
    // A pull of the tab past the middle of the dock shows it too, and a
    // short pull leaves it hidden.
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(3);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    drag(&mut h, tab, tab - vec2(80.0, 0.0), None);
    assert!(h.state().pad.docks.world.collapsed);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    drag(&mut h, tab, tab - vec2(240.0, 0.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
}

#[test]
fn the_dock_stays_at_the_edge_of_the_screen_while_it_slides_in() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(60);
    // The springs run, as they do on a device.
    h.state_mut().headless = false;
    h.state_mut().pad.docks.world.collapsed = false;
    let mut shown = 0;
    for _ in 0..60 {
        h.step();
        if let Some(dock) = h.state().pad.dock_ui.rect {
            // The spring of the slide overshoots, and the dock keeps its
            // right side.
            assert!(dock.right() >= 1194.0 - 10.0, "{dock:?}");
            shown += 1;
        }
    }
    assert!(shown > 0);
}

#[test]
fn the_dock_button_hides_and_shows_the_dock_and_is_off_with_no_panes() {
    use vale_app::ui::pad::DOCK;
    use vale_app::ui::pad::dock_ui::{HIDE_DOCK, SHOW_DOCK};
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        let what = format!("{size:?}");
        // With no panes, the button is off.
        assert!(control(&h, DOCK).is_none(), "{what}");
        assert!(disabled(&h, DOCK), "{what}");
        // The Dock button is at the right end, after the Panels button.
        // Undo, Redo, and a line are at their left.
        let actions = h.state().pad.rects.unwrap().actions;
        open_panel(&mut h, "Layers");
        let button = control(&h, DOCK).expect("a Dock button");
        let panels = control(&h, PANELS).unwrap();
        assert_eq!(
            panels.left(),
            actions.left() + 4.0 + 2.0 * 48.0 + 9.0 + 4.0,
            "{what}"
        );
        assert_eq!(button.left(), panels.left() + 48.0, "{what}");
        assert_eq!(panels.right() + 4.0, button.left(), "{what}");
        assert_eq!(button.size(), vec2(44.0, 44.0), "{what}");
        assert_eq!(toggled(&h, DOCK), Some(true), "{what}");
        // The Panels menu has no row of the dock.
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{what}");
        for name in [HIDE_DOCK, SHOW_DOCK] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
            assert!(h.query_by_label(name).is_none(), "{what}: {name}");
        }
        tap(&mut h, PANELS);
        // A tap hides the dock, and a second tap shows it.
        tap(&mut h, DOCK);
        assert!(h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(toggled(&h, DOCK), Some(false), "{what}");
        assert!(h.state().pad.panels.is_empty(), "{what}");
        tap(&mut h, DOCK);
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(toggled(&h, DOCK), Some(true), "{what}");
        assert!(panel(&h, Panel::Layers).is_some(), "{what}");
        // A panel that opens shows the dock.
        tap(&mut h, DOCK);
        toolbox(&mut h);
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
        // The tile of an open panel of a collapsed dock shows it, and does
        // not close it.
        tap(&mut h, DOCK);
        open_panel(&mut h, "Layers");
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert!(h.state().pad.is_open(Panel::Layers), "{what}");
    }
    // A phone has no Dock button.
    let h = phone_pad();
    assert!(h.query_by_label(DOCK).is_none());
}

#[test]
fn the_globe_stays_in_place_when_the_dock_shows_and_hides() {
    use vale_app::ui::pad::DOCK;
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let mut h = pad(size);
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            let rect = h.state().globe.rect;
            assert_eq!(rect, screen, "{what}");
            let middle = |h: &Pad| {
                let globe = &h.state().globe;
                globe.unproject(globe.rect.center())
            };
            let center = middle(&h);
            open_panel(&mut h, "Layers");
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
            if WidthClass::of(size.0) == WidthClass::Compact {
                continue;
            }
            tap(&mut h, DOCK);
            assert!(h.state().pad.docks.world.collapsed, "{what}");
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
            tap(&mut h, DOCK);
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
        }
    }
}

#[test]
fn each_workspace_keeps_its_dock_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    h.state_mut().projects = Locations::single(dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    let docks = &mut h.state_mut().pad.docks;
    docks.world.width = 460.0;
    docks.world.collapsed = true;
    docks.atlas.open_new(Panel::Attributes);
    docks.atlas.width = 380.0;
    h.state_mut().save_resume();

    let mut next = state();
    next.projects = Locations::single(dir.path());
    next.restore();
    let world = &next.pad.docks.world;
    assert_eq!(world.panes.len(), 2);
    assert_eq!(world.panes[0].tabs, [Panel::Layers, Panel::Toolbox]);
    assert_eq!(world.panes[1].tabs, [Panel::Attributes]);
    assert_eq!(world.width, 460.0);
    assert!(world.collapsed);
    let atlas = &next.pad.docks.atlas;
    assert_eq!(atlas.panes[0].tabs, [Panel::Attributes]);
    assert_eq!(atlas.width, 380.0);
    assert!(!atlas.collapsed);
}

#[test]
fn on_a_phone_the_panes_are_the_tabs_of_one_sheet() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, close_name, tab_name};
    let mut h = phone_pad();
    h.state_mut().pad.docks.world.open_new(Panel::Layers);
    h.run_steps(3);
    // A panel that opens on a compact screen is a new pane of the dock.
    open_panel(&mut h, TOOLBOX);
    let panes = h.state().pad.dock().panes.clone();
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
    // The two panes are two tabs of one sheet, and the sheet shows the
    // panel that opened last.
    let sheet = sheet_panel(&h.state().pad.rects.unwrap());
    assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    for name in [tab_name("Layers"), tab_name(TOOLBOX)] {
        assert!(control(&h, &name).is_some(), "{name}");
    }
    assert!(control(&h, "Pin Layers").is_none());
    assert!(control(&h, DOCK_WIDTH).is_none());
    check_controls(&h, "the sheet with two tabs");
    // A tap on a tab shows its panel, and the panes do not change.
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(h.state().pad.panels, vec![(Panel::Layers, sheet)]);
    assert_eq!(h.state().pad.dock().panes, panes);
    // The Close button of the sheet closes only the panel that shows.
    tap(&mut h, &close_name("Layers"));
    assert_eq!(dock_tabs(&h), [[Panel::Toolbox]]);
    assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    tap(&mut h, &close_name(TOOLBOX));
    assert!(h.state().pad.docks.world.panes.is_empty());
    assert!(h.state().pad.rects.unwrap().sheet.is_none());
}

#[test]
fn the_tool_column_holds_the_tools_a_divider_and_the_controls_of_the_tool() {
    let mut h = pad(BOARDS[0]);
    let r = h.state().pad.rects.unwrap();
    let column = r.tools;
    assert!(!r.row);
    // The six tools are at the top, from Sculpt to Measure.
    let tools = [SCULPT, TERRAIN, VECTOR, select::TOOL, "Pan", MEASURE];
    let last = control(&h, MEASURE).unwrap();
    for pair in tools.windows(2) {
        let (a, b) = (h.get_by_label(pair[0]), h.get_by_label(pair[1]));
        let (a, b) = (a.rect(), b.rect());
        assert_eq!(a.bottom(), b.top(), "{pair:?}");
    }
    // Below a divider, the controls of the brush: the two sliders and the
    // Brush button.
    let size = control(&h, STRIP_SIZE).unwrap();
    assert_eq!(size.top(), last.bottom() + 13.0);
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    assert_eq!(flow.top(), size.bottom());
    let button = control(&h, "Brush settings").unwrap();
    assert_eq!(button.top(), flow.bottom());
    for rect in [size, flow, button] {
        assert!(column.contains_rect(rect));
    }
    // The Measure tool has its cells below the divider.
    quick_tap(&mut h, MEASURE);
    let column = h.state().pad.rects.unwrap().tools;
    let snap = control(&h, SNAP).unwrap();
    assert_eq!(snap.top(), control(&h, MEASURE).unwrap().bottom() + 13.0);
    for name in [SNAP, "Brush settings"] {
        assert!(column.contains_rect(control(&h, name).unwrap()), "{name}");
    }
    assert!(h.query_by_label(CLEAR_PATH).is_some());
    // The Move tool has no controls, so the column ends after the tools.
    quick_tap(&mut h, "Pan");
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.tools.height(), 12.0 + 6.0 * 44.0);
    assert_eq!(
        r.tools.bottom(),
        control(&h, MEASURE).unwrap().bottom() + 6.0
    );
    check_controls(&h, "the column of the Move tool");
}

#[test]
fn a_hold_on_a_control_of_the_column_shows_its_name() {
    let mut h = pad(BOARDS[0]);
    quick_tap(&mut h, MEASURE);
    let column = h.state().pad.rects.unwrap().tools;
    // The Snap cell opens the Snap panel after a hold, so the Brush button
    // shows the name.
    let brush = "Brush settings";
    let pos = control(&h, brush).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip_rect.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip_rect.expect("a tooltip");
    assert!(tip.left() > column.right());
    assert!(h.query_by_label(brush).is_some());
    h.run_steps(60);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().pad.flyouts.tip_rect, None);
    // A hold longer than a click does not open the panel.
    assert!(!h.state().pad.is_open(Panel::Brush));
}

#[test]
fn a_quick_flick_on_a_header_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = promotion_pad();
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    // 60 points in 10 frames: 720 points each second.
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=10 {
        let at = from + vec2(6.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 0.0), None);
    h.run_steps(3);
    assert!(h.state().pad.docks.world.collapsed);
}

#[test]
fn a_flick_that_moves_and_ends_in_one_frame_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = promotion_pad();
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    // A slow frame: the moves and the end of the flick come together.
    for dx in [20.0, 40.0, 60.0] {
        touch(&mut h, egui::TouchPhase::Move, from + vec2(dx, 2.0), None);
    }
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 2.0), None);
    h.run_steps(3);
    assert!(h.state().pad.docks.world.collapsed);
    // A tap on a tab hides nothing.
    h.state_mut().pad.docks.world.collapsed = false;
    h.run_steps(3);
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    touch(&mut h, egui::TouchPhase::End, from, None);
    h.run_steps(3);
    assert!(!h.state().pad.docks.world.collapsed);
}

/// A layout with a pane of two tabs, with the frames of a ProMotion screen:
/// 120 each second. The harness puts the end of a touch in a frame of its
/// own, so the steps of other tests are too long for a flick.
fn promotion_pad() -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h.state_mut()
        .pad
        .docks
        .world
        .open_tabs(&[Panel::Layers, Panel::Toolbox]);
    h.run_steps(3);
    h
}

#[test]
fn a_drag_on_the_edge_of_the_dock_takes_the_width_handle_and_a_tap_there_reaches_the_row() {
    use vale_app::ui::pad::dock_ui::DOCK_WIDTH;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers]]);
    let dock = h.state().pad.dock_ui.rect.unwrap();
    let handle = control(&h, DOCK_WIDTH).unwrap();
    // The handle is on the edge, with a part in the dock.
    assert!(handle.left() < dock.left() && handle.right() > dock.left() + 10.0);
    // A drag that starts just inside the dock changes its width.
    let at = pos2(dock.left() + 8.0, handle.center().y);
    drag(&mut h, at, at - vec2(60.0, 0.0), None);
    assert!(h.state().pad.docks.world.width > 380.0);
}

/// A ProMotion layout whose chrome moves on springs, as in the app.
fn springy_pad() -> Pad {
    let mut h = promotion_pad();
    h.state_mut().headless = false;
    h.run_steps(120);
    h
}

/// The left edges of the Layers pane in each of `frames` frames.
fn layers_lefts(h: &mut Pad, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            h.step();
            panel(h, Panel::Layers).map_or(f32::MAX, |r| r.left())
        })
        .collect()
}

#[test]
fn the_dock_springs_past_its_place_when_it_shows() {
    let mut h = springy_pad();
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(120);
    h.state_mut().pad.docks.world.collapsed = false;
    let lefts = layers_lefts(&mut h, 120);
    assert!(lefts[0] > rest + 50.0, "{lefts:?}");
    let least = lefts.iter().copied().fold(f32::MAX, f32::min);
    assert!(least < rest, "{lefts:?}");
    assert_eq!(lefts.last(), Some(&rest));
}

#[test]
fn with_reduce_motion_the_dock_shows_at_once() {
    let mut h = springy_pad();
    h.state_mut().reduce_motion = true;
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(2);
    h.state_mut().pad.docks.world.collapsed = false;
    assert_eq!(layers_lefts(&mut h, 2)[1], rest);
}

#[test]
fn a_new_pane_grows_from_zero_on_a_spring() {
    let mut h = springy_pad();
    let layers = panel(&h, Panel::Layers).unwrap();
    h.state_mut().pad.docks.world.open_tabs(&[Panel::Brush]);
    h.step();
    h.step();
    let first = panel(&h, Panel::Brush).unwrap();
    h.run_steps(120);
    let rest = panel(&h, Panel::Brush).unwrap();
    assert!(first.height() < rest.height() / 2.0, "{first:?} {rest:?}");
    // The pane above makes room on a spring too, and it rests.
    assert!(panel(&h, Panel::Layers).unwrap().height() <= layers.height());
}

#[test]
fn a_pull_of_the_edge_tab_brings_the_dock_out_with_the_finger() {
    use vale_app::ui::pad::dock_ui::SHOW_DOCK;
    let mut h = springy_pad();
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(120);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, tab, None);
    h.step();
    let mut lefts = Vec::new();
    for i in 1..=8 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            tab - vec2(20.0 * i as f32, 0.0),
            None,
        );
        h.step();
        lefts.push(panel(&h, Panel::Layers).map(|r| r.left()));
    }
    // The dock follows the finger, from the place where the pull started.
    let (a, b) = (lefts[3].unwrap(), lefts[7].unwrap());
    assert!((a - b - 80.0).abs() < 1.0, "{lefts:?}");
    touch(&mut h, egui::TouchPhase::End, tab - vec2(160.0, 0.0), None);
    h.run_steps(120);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(panel(&h, Panel::Layers).map(|r| r.left()), Some(rest));
}

#[test]
fn the_edge_tab_is_at_the_height_of_the_handle() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, SHOW_DOCK};
    let mut h = docked(BOARDS[0], &[&[Panel::Snap]]);
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    // The dock is shorter than its room, so its middle is higher.
    let room = h.state().pad.rects.unwrap().dock;
    assert!(handle.y < room.center().y - 50.0, "{handle:?} {room:?}");
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(3);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    assert_eq!(tab.y, handle.y);
}

#[test]
fn a_slow_pull_of_a_third_of_the_dock_shows_it() {
    use vale_app::ui::pad::dock_ui::SHOW_DOCK;
    for (reach, shows) in [(60.0, false), (140.0, true)] {
        let mut h = springy_pad();
        h.state_mut().pad.docks.world.collapsed = true;
        h.run_steps(120);
        let tab = control(&h, SHOW_DOCK).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, tab, None);
        h.step();
        for i in 1..=10 {
            let at = tab - vec2(reach * i as f32 / 10.0, 0.0);
            touch(&mut h, egui::TouchPhase::Move, at, None);
            h.step();
        }
        // The finger stops before it lifts, so the pull has no speed.
        h.run_steps(20);
        touch(&mut h, egui::TouchPhase::End, tab - vec2(reach, 0.0), None);
        h.run_steps(120);
        assert_eq!(!h.state().pad.docks.world.collapsed, shows, "{reach}");
    }
}

#[test]
fn a_swipe_opens_a_row_in_a_pane_above_another_pane() {
    for below in [Panel::Attributes, Panel::Toolbox, Panel::Brush] {
        let mut h = docked(BOARDS[0], &[&[Panel::Layers], &[below]]);
        swipe(&mut h, "Rivers", -120.0);
        let rivers = vector(&h, "Rivers");
        let open = layer_list(&h).open;
        assert_eq!(
            open.map(|o| (o.row, o.moving)),
            Some((rivers, false)),
            "{below:?}"
        );
        assert!(control(&h, "Delete Rivers").is_some(), "{below:?}");
        // A swipe to the right selects a row.
        swipe(&mut h, "Land", 80.0);
        let land = vector(&h, "Land");
        assert!(layer_list(&h).is_picked(land), "{below:?}");
    }
}
