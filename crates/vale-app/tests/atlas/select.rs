//! The select tool and the inspector in the atlas.

use crate::*;

#[test]
fn with_no_selection_the_panes_show_no_controls() {
    let mut h = inset_pad(BOARDS[0]);
    assert!(h.state().atlas.panel_rect.is_some());
    // A tap off the page clears the selection.
    let page = h.state().atlas.place.unwrap().rect;
    tap_with(&mut h, page.left_center() - vec2(4.0, 0.0), Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(h.state().atlas.panel_rect.is_some());
    assert!(control(&h, SCALE).is_none() && control(&h, ADD_PAGE).is_none());
}

#[test]
fn undo_of_a_frame_delete_selects_the_frame_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let inset = frame(&h, 1);
    h.state_mut().save_waiting().unwrap();
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset.id));
    tap(&mut h, DELETE_SELECTION);
    h.state_mut().save_waiting().unwrap();
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    tap(&mut h, "Undo");
    assert_eq!(open_page(&h).frames.len(), 2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset.id));
    tap(&mut h, "Redo");
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

#[test]
fn deselect_clears_the_atlas_selection() {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    // Deselect in the context strip clears the selected frame.
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(control(&h, DESELECT).is_none());
    assert!(control(&h, DELETE_SELECTION).is_none());
    assert_eq!(open_page(&h).frames.len(), 2);
    // It clears a selected item of furniture.
    add_item(&mut h, ItemKind::NorthArrow);
    assert!(matches!(h.state().atlas.selection, AtlasSelection::Item(_)));
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert_eq!(open_page(&h).furniture.len(), 1);
    // Esc clears the selection on the desktop.
    h.state_mut().atlas.selection = AtlasSelection::Frame(inset);
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
}

/// Adds a point to the layer of `found` at a screen position in a frame.
fn add_town(
    h: &mut Pad,
    layer: LayerId,
    index: usize,
    pos: Pos2,
) -> vale_app::globe::select::FeatureRef {
    let lonlat = place_at(h, index, pos);
    let s = h.state_mut();
    let town = Feature::new(Geometry::Points(vec![lonlat]), Default::default());
    let found = vale_app::globe::select::FeatureRef {
        layer,
        uuid: town.uuid(),
    };
    assert!(s.doc.project.add_feature(layer, town));
    s.pipeline.forget(layer);
    s.touch();
    h.run_steps(2);
    found
}

#[test]
fn with_the_select_tool_a_tap_selects_the_feature_in_reach_and_its_frame() {
    for (input, near, far) in [
        (Input::Finger, 20.0, 25.0),
        (Input::Pen, 10.0, 15.0),
        (Input::Mouse, 6.0, 11.0),
    ] {
        let (mut h, at, town) = towns_pad(BOARDS[0]);
        let inset = frame(&h, 1).id;
        tap_with(&mut h, at + vec2(near, 0.0), input);
        assert_eq!(h.state().feature_selection, vec![town], "{input:?}");
        assert_eq!(
            h.state().atlas.selection,
            AtlasSelection::Frame(inset),
            "{input:?}"
        );
        tap_with(&mut h, at + vec2(0.0, far), input);
        assert!(h.state().feature_selection.is_empty(), "{input:?}");
        assert_eq!(
            h.state().atlas.selection,
            AtlasSelection::Frame(inset),
            "{input:?}"
        );
    }
}

#[test]
fn with_the_select_tool_a_held_finger_or_shift_adds_and_a_second_tap_makes_the_key() {
    use vale_app::ui::select::ADD_TO_SELECTION;
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let other_at = at + vec2(30.0, 20.0);
    let other = add_town(&mut h, town.layer, 1, other_at);
    tap_with(&mut h, at, Input::Finger);
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, [town]);
    // A finger holds still off the page, and the pen taps the other town.
    // The release of the held finger is not a tap.
    let held = margin(&h);
    touch(&mut h, 1, egui::TouchPhase::Start, held, None);
    h.run_steps(40);
    touch(&mut h, 2, egui::TouchPhase::Start, other_at, Some(0.5));
    h.step();
    touch(&mut h, 2, egui::TouchPhase::End, other_at, Some(0.5));
    h.run_steps(2);
    touch(&mut h, 1, egui::TouchPhase::End, held, None);
    h.run_steps(3);
    assert_eq!(h.state().feature_selection, [town, other]);
    // A second tap makes the key.
    tap_with(&mut h, at, Input::Pen);
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, [town, other]);
    assert_eq!(h.state().key_feature(), Some(town));
    // Shift with the mouse takes the other town out.
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    tap_with(&mut h, other_at, Input::Mouse);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, [town]);
    assert_eq!(h.state().key_feature(), None);
    // With Add, a tap adds.
    tap(&mut h, ADD_TO_SELECTION);
    tap_with(&mut h, other_at, Input::Finger);
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, [town, other]);
}

#[test]
fn with_the_select_tool_a_layer_that_the_map_hides_has_no_hit() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let map = frame(&h, 1).map;
    h.state_mut().set_map_shown(map, town.layer, false);
    h.run_steps(2);
    tap_with(&mut h, at, Input::Finger);
    assert!(h.state().feature_selection.is_empty());
}

#[test]
fn with_the_select_tool_a_tap_on_the_paper_exits_the_frame_and_keeps_the_features() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    let paper = margin(&h);
    tap_with(&mut h, paper, Input::Finger);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn with_the_select_tool_a_pen_or_a_mouse_selects_in_a_box_and_a_finger_pans() {
    for input in [Input::Pen, Input::Mouse] {
        let (mut h, at, town) = towns_pad(BOARDS[0]);
        let other = add_town(&mut h, town.layer, 1, at + vec2(30.0, 20.0));
        drag(&mut h, at - vec2(15.0, 15.0), at + vec2(45.0, 35.0), input);
        let mut selected = h.state().feature_selection.clone();
        selected.sort_by_key(|f| f.uuid);
        let mut both = vec![town, other];
        both.sort_by_key(|f| f.uuid);
        assert_eq!(selected, both, "{input:?}");
        assert_eq!(
            h.state().atlas.selection,
            AtlasSelection::Frame(frame(&h, 1).id),
            "{input:?}"
        );
    }
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    let offset = h.state().atlas.view.offset;
    drag(
        &mut h,
        at - vec2(15.0, 15.0),
        at + vec2(45.0, 35.0),
        Input::Finger,
    );
    assert_ne!(h.state().atlas.view.offset, offset);
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn the_selection_shows_in_each_frame_that_shows_the_layer_cut_at_the_frames() {
    use vale_app::ui::LayerRef;
    let (mut h, at, _) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    let place = place(&h);
    let shown = atlas::features::highlight(h.state_mut(), place);
    assert!(!shown.points.is_empty());
    // A river from the town to far outside the inset.
    let start = place_at(&mut h, 1, at);
    let s = h.state_mut();
    let rivers = s.doc.add_layer(GeometryKind::Line);
    let line = Feature::new(
        Geometry::Lines(vec![vec![start, [start[0] + 60.0, start[1]]]]),
        Default::default(),
    );
    let river = vale_app::globe::select::FeatureRef {
        layer: rivers,
        uuid: line.uuid(),
    };
    assert!(s.doc.project.add_feature(rivers, line));
    s.pipeline.forget(rivers);
    s.touch();
    s.select(Some(LayerRef::Vector(rivers)));
    s.set_feature_selection(vec![river]);
    h.run_steps(2);
    let shown = atlas::features::highlight(h.state_mut(), place);
    assert!(!shown.lines.is_empty());
    let page = open_page(&h);
    let inside = |p: Pos2| {
        let mm = place.to_mm(p);
        // A point on the edge of a frame is in the frame.
        page.frames.iter().any(|f| {
            let at = |d: f64| vale_app::atlas::contains(&f.shape, mm + kurbo::Vec2::new(d, d));
            at(0.0) || at(0.05) || at(-0.05)
        })
    };
    for line in &shown.lines {
        for p in line {
            assert!(inside(*p), "{p:?}");
        }
    }
    for map in page.frames.iter().map(|f| f.map) {
        h.state_mut().set_map_shown(map, rivers, false);
    }
    h.run_steps(2);
    let shown = atlas::features::highlight(h.state_mut(), place);
    assert!(shown.lines.is_empty());
}

#[test]
fn the_selection_of_the_atlas_is_the_selection_of_the_world() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    tap(&mut h, "World");
    assert_eq!(h.state().workspace, Workspace::Globe);
    h.run_steps(2);
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn in_an_entered_frame_the_card_has_add_exit_and_deselect_and_no_edits() {
    use vale_app::ui::pad::selectable::SELECTABLE;
    use vale_app::ui::select::{ADD_TO_SELECTION, SUBTRACT};
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    for name in [ADD_TO_SELECTION, EXIT_FRAME, DESELECT] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    for name in [SNAP_TO_LAYOUT, DELETE_SELECTION, DELETE_VERTEX, SUBTRACT] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    let frames = open_page(&h).frames.len();
    for key in [egui::Key::Delete, egui::Key::Backspace] {
        h.key_press(key);
        h.run_steps(2);
    }
    assert_eq!(open_page(&h).frames.len(), frames);
    assert_eq!(h.state().feature_selection, vec![town]);
    let layer = h.state().doc.layer(town.layer).unwrap();
    assert!(layer.features.iter().any(|f| f.uuid() == town.uuid));
    let inset = frame(&h, 1).id;
    tap(&mut h, DESELECT);
    assert!(h.state().feature_selection.is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    assert!(control(&h, DESELECT).is_none());
    // Outside the frame, the card edits the frame.
    tap(&mut h, EXIT_FRAME);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    for name in [SNAP_TO_LAYOUT, DELETE_SELECTION, DESELECT] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    for name in [SELECTABLE, ADD_TO_SELECTION, EXIT_FRAME] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(control(&h, DESELECT).is_none());
}

#[test]
fn a_row_of_the_layers_tab_selects_its_vector_layer() {
    let (mut h, _, town) = towns_pad(BOARDS[0]);
    h.state_mut().select(None);
    tap(&mut h, FRAME_TOOL);
    let inset = middle(&h, 1);
    tap_with(&mut h, inset, Input::Finger);
    show_tab(&mut h, FRAME_TABS[2]);
    let name = h.state().doc.layer(town.layer).unwrap().name.clone();
    tap(&mut h, &format!("Layer {name}"));
    assert_eq!(h.state().selected_vector(), Some(town.layer));
}

#[test]
fn the_frame_tool_does_not_box_select_features() {
    let (mut h, at, _) = towns_pad(BOARDS[0]);
    tap(&mut h, FRAME_TOOL);
    let off = margin(&h);
    drag(&mut h, off, at + vec2(10.0, 10.0), Input::Pen);
    assert!(h.state().feature_selection.is_empty());
}

#[test]
fn the_attributes_button_opens_the_inspector_of_the_world_in_the_atlas() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::select::{ATTRIBUTES, FOCUS_NEW, NO_SELECTION};
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    // A selection does not open the inspector.
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    assert!(control(&h, "name").is_none());
    assert!(h.state().pad.shows(Panel::Properties));
    // The Attributes tile opens the inspector in a pane of its own, beside
    // the pane of the frame.
    open_panel(&mut h, ATTRIBUTES);
    assert!(h.state().pad.is_open(Panel::Attributes));
    assert!(control(&h, "name").is_some());
    assert!(control(&h, FOCUS_NEW).is_some());
    assert!(h.state().pad.shows(Panel::Properties));
    // It follows the selection, and it shows the empty state.
    h.state_mut().set_feature_selection(Vec::new());
    h.run_steps(2);
    assert!(h.query_by_label(NO_SELECTION).is_some());
    // A second tap closes it, and the pane of the frame stays.
    open_panel(&mut h, ATTRIBUTES);
    assert!(!h.state().pad.is_open(Panel::Attributes));
    assert!(h.state().pad.shows(Panel::Properties));
}

#[test]
fn a_frame_that_the_frame_tool_selects_keeps_the_inspector_open() {
    use vale_app::ui::pad::Panel;
    let (mut h, at, _) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    open_panel(&mut h, vale_app::ui::select::ATTRIBUTES);
    let main = middle(&h, 0);
    tap_with(&mut h, main, Input::Finger);
    assert!(h.state().pad.is_open(Panel::Attributes));
    tap(&mut h, FRAME_TOOL);
    let inset = middle(&h, 1);
    tap_with(&mut h, inset, Input::Finger);
    assert!(matches!(
        h.state().atlas.selection,
        AtlasSelection::Frame(_)
    ));
    assert!(h.state().pad.is_open(Panel::Attributes));
    assert!(h.state().pad.shows(Panel::Properties));
}

#[test]
fn the_selection_of_the_atlas_shows_in_the_inspector_of_the_world() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    open_panel(&mut h, vale_app::ui::select::ATTRIBUTES);
    let form = h.state().selection_form.as_ref().unwrap();
    assert_eq!(form.features, [town]);
    // The selection is one selection: the inspector of the World workspace
    // shows it too. Each workspace has its own dock.
    h.state_mut().workspace = Workspace::Globe;
    h.run_steps(3);
    assert!(!h.state().pad.is_open(Panel::Attributes));
    open_panel(&mut h, vale_app::ui::select::ATTRIBUTES);
    assert_eq!(h.state().feature_selection, vec![town]);
    let form = h.state().selection_form.as_ref().unwrap();
    assert_eq!(form.features, [town]);
    assert!(control(&h, "name").is_some());
}

#[test]
fn the_features_row_of_the_layers_tab_opens_the_attribute_table() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::table::FEATURES;
    use vale_app::ui::table::cell_name;
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let other = add_town(&mut h, town.layer, 1, at + vec2(30.0, 20.0));
    tap(&mut h, FRAME_TOOL);
    let inset = middle(&h, 1);
    tap_with(&mut h, inset, Input::Finger);
    show_tab(&mut h, FRAME_TABS[2]);
    let name = h.state().doc.layer(town.layer).unwrap().name.clone();
    tap(&mut h, &format!("Layer {name}"));
    tap(&mut h, FEATURES);
    assert_eq!(h.state().atlas.layer_page, Some(Page::Table));
    assert_eq!(h.state().table.as_ref().unwrap().layer, town.layer);
    // A tap on a row selects its feature, and the frames show it.
    tap(&mut h, &cell_name("name", town.uuid));
    assert_eq!(h.state().feature_selection, vec![town]);
    // The table follows a selection that the table did not make.
    h.state_mut().set_feature_selection(vec![other]);
    h.run_steps(2);
    let seen = h.state().table_selection();
    assert!(seen.contains(&other.uuid) && !seen.contains(&town.uuid));
    // Back goes to the page of the layer, and the table closes.
    tap(&mut h, &format!("Back to {name}"));
    assert_eq!(h.state().atlas.layer_page, None);
    assert!(h.state().table.is_none());
    assert!(control(&h, FEATURES).is_some());
}

/// `towns_pad` with a second point layer, Wells, above Towns, and a well
/// 30 points right of the town. Towns stays the active layer.
fn wells_pad() -> (
    Pad,
    Pos2,
    vale_app::globe::select::FeatureRef,
    vale_app::globe::select::FeatureRef,
) {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let wells = h.state_mut().doc.add_layer(GeometryKind::Point);
    let well = add_town(&mut h, wells, 1, at + vec2(30.0, 0.0));
    assert_eq!(h.state().selected_vector(), Some(town.layer));
    (h, at, town, well)
}

#[test]
fn by_default_the_atlas_select_tool_selects_in_the_active_layer() {
    let (mut h, at, town, well) = wells_pad();
    tap_with(&mut h, at + vec2(30.0, 0.0), Input::Finger);
    assert!(h.state().feature_selection.is_empty());
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    let _ = well;
}

#[test]
fn with_checked_layers_the_atlas_select_tool_selects_in_each_checked_layer() {
    let (mut h, at, town, well) = wells_pad();
    h.state_mut().toggle_selectable(town.layer);
    h.state_mut().toggle_selectable(well.layer);
    tap_with(&mut h, at + vec2(30.0, 0.0), Input::Finger);
    assert_eq!(h.state().feature_selection, vec![well]);
    // A selection in one layer makes that layer the active layer.
    assert_eq!(h.state().selected_vector(), Some(well.layer));
    let place = place(&h);
    let one = atlas::features::highlight(h.state_mut(), place)
        .points
        .len();
    assert!(one > 0);
    drag(
        &mut h,
        at - vec2(15.0, 15.0),
        at + vec2(45.0, 15.0),
        Input::Pen,
    );
    let mut selected = h.state().feature_selection.clone();
    selected.sort_by_key(|f| (f.layer, f.uuid));
    let mut both = vec![town, well];
    both.sort_by_key(|f| (f.layer, f.uuid));
    assert_eq!(selected, both);
    assert_eq!(h.state().selected_vector(), Some(well.layer));
    // The highlight shows the features of both layers.
    let shown = atlas::features::highlight(h.state_mut(), place);
    assert_eq!(shown.points.len(), 2 * one);
    // A layer that the map hides has no hit.
    let map = frame(&h, 1).map;
    h.state_mut().set_map_shown(map, well.layer, false);
    h.run_steps(2);
    tap_with(&mut h, at + vec2(30.0, 0.0), Input::Finger);
    assert!(h.state().feature_selection.is_empty());
}

#[test]
fn the_selectable_list_of_the_select_tool_chooses_the_layers() {
    use vale_app::ui::pad::selectable::{
        ACTIVE_LAYER, DESELECT_ALL, SELECT_ALL, SELECTABLE, layer_row_name,
    };
    use vale_app::ui::select::Selectable;
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap(&mut h, SELECTABLE);
    assert!(h.state().pad.selectable);
    let name = h.state().doc.layer(town.layer).unwrap().name.clone();
    let row = layer_row_name(&name);
    for name in [ACTIVE_LAYER, SELECT_ALL, DESELECT_ALL, row.as_str()] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("no row {name}"));
        assert!(rect.height() >= 44.0, "{name}");
    }
    tap(&mut h, DESELECT_ALL);
    assert!(h.state().selectable_layers().is_empty());
    assert!(h.state().pad.selectable, "the list stays open");
    // A tap outside the list closes it.
    tap_with(&mut h, at, Input::Finger);
    assert!(!h.state().pad.selectable);
    tap_with(&mut h, at, Input::Finger);
    assert!(h.state().feature_selection.is_empty());
    tap(&mut h, SELECTABLE);
    tap(&mut h, &row);
    assert!(h.state().selectable_checked(town.layer));
    screenshot::save(&mut h, "pad-atlas-selectable");
    tap_with(&mut h, at, Input::Finger);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    tap(&mut h, SELECTABLE);
    tap(&mut h, ACTIVE_LAYER);
    assert_eq!(h.state().selectable, Selectable::Active);
    tap(&mut h, SELECT_ALL);
    assert!(h.state().selectable_checked(town.layer));
}

#[test]
fn the_selectable_cell_and_list_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::pad::selectable::{ACTIVE_LAYER, SELECTABLE};
    let phones = [(393.0, 852.0), (852.0, 393.0)];
    for size in BOARDS.into_iter().chain(phones) {
        let what = format!("{size:?}");
        let (mut h, _, _) = towns_pad(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        scroll_column_to(&mut h, SELECTABLE);
        let cell = control(&h, SELECTABLE).unwrap_or_else(|| panic!("{what}"));
        assert!(screen.contains_rect(cell), "{what}");
        check_controls(&h, &what);
        tap(&mut h, SELECTABLE);
        assert!(h.state().pad.selectable, "{what}");
        let row = control(&h, ACTIVE_LAYER).unwrap_or_else(|| panic!("{what}"));
        assert!(screen.contains_rect(row), "{what}");
        assert!(!row.intersects(cell), "{what}");
        screenshot::save(
            &mut h,
            &format!("pad-atlas-selectable-{}x{}", size.0, size.1),
        );
    }
}

#[test]
fn the_panels_button_and_the_inspector_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::pad::PANELS;
    use vale_app::ui::select::ATTRIBUTES;
    let phones = [(393.0, 852.0), (852.0, 393.0)];
    for size in BOARDS.into_iter().chain(phones) {
        let what = format!("{size:?}");
        let (mut h, _, town) = towns_pad(size);
        h.state_mut().set_feature_selection(vec![town]);
        h.run_steps(2);
        let button = control(&h, PANELS).unwrap_or_else(|| panic!("{what}"));
        check_controls(&h, &what);
        // No other control of the top row overlaps the button.
        for c in &h.state().pad.controls {
            if c.name != PANELS {
                assert!(!c.rect.intersects(button.shrink(1.0)), "{what}: {}", c.name);
            }
        }
        open_panel(&mut h, ATTRIBUTES);
        assert!(control(&h, "name").is_some(), "{what}");
        check_controls(&h, &what);
    }
}

#[test]
fn a_selected_frame_opens_one_pane_with_only_the_frame_panel() {
    use vale_app::ui::pad::Panel;
    let mut h = pad();
    assert!(h.state().pad.dock().panes.is_empty());
    add_frame(&mut h);
    let dock = h.state().pad.dock();
    assert_eq!(dock.panes.len(), 1);
    assert_eq!(dock.panes[0].tabs, [Panel::Properties]);
    assert!(h.state().pad.shows(Panel::Properties));
    check_controls(&h, "frame pane");
    // The next frame opens no second pane.
    add_frame(&mut h);
    assert_eq!(h.state().pad.dock().panes.len(), 1);
}

#[test]
fn the_properties_pane_stays_and_shows_a_hint_with_no_selection() {
    use vale_app::ui::pad::Panel;
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.state_mut().pad.dock_mut().open(Panel::Properties);
    h.run_steps(2);
    let hint = vale_app::ui::pad::atlas::frame_hint(Panel::Properties);
    assert_eq!(hint, "Select a map frame or an item to see its properties.");
    assert!(h.query_by_label(hint).is_some());
}

#[test]
fn a_new_selection_keeps_a_sheet_at_its_title_row() {
    let mut h = iphone_pad();
    add_frame(&mut h);
    add_frame(&mut h);
    let travel = h.state().pad.rects.unwrap().sheet_travel;
    h.state_mut().pad.sheet.offset = travel;
    h.run_steps(3);
    let selections = [
        AtlasSelection::Frame(frame(&h, 0).id),
        AtlasSelection::Frame(frame(&h, 1).id),
        AtlasSelection::Page,
    ];
    for selection in selections {
        h.state_mut().atlas.selection = selection;
        h.run_steps(3);
        let rects = h.state().pad.rects.unwrap();
        assert!(rects.sheet.is_some(), "{selection:?}");
        assert_eq!(
            h.state().pad.sheet.offset,
            rects.sheet_travel,
            "{selection:?}"
        );
    }
    // A sheet above its title row goes to its half height.
    h.state_mut().pad.sheet.offset = -10_000.0;
    h.run_steps(3);
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame(&h, 1).id);
    h.run_steps(3);
    assert_eq!(h.state().pad.sheet.offset, 0.0);
}

#[test]
fn with_the_select_tool_delete_selection_and_deselect_act_on_the_frame_and_the_features() {
    let (_dir, s) = session_state();
    let (mut h, at, town) = towns_pad_with(s, BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    tap(&mut h, EXIT_FRAME);
    // Deselect clears the frame, and then the features.
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert_eq!(h.state().feature_selection, vec![town]);
    assert!(control(&h, DELETE_SELECTION).is_none());
    tap(&mut h, DESELECT);
    assert!(h.state().feature_selection.is_empty());
    assert!(control(&h, DESELECT).is_none());
    // "Delete selection" deletes the selected frame in one undo step.
    let m1 = middle(&h, 1);
    tap_with(&mut h, m1, Input::Finger);
    h.state_mut().save_waiting().unwrap();
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(open_page(&h).frames.len(), 1);
    undo(&mut h);
    assert_eq!(open_page(&h).frames.len(), 2);
}

#[test]
fn an_entered_frame_shows_no_handles() {
    let (mut h, _, _) = towns_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    assert!(h.state().atlas.handles.is_empty());
    screenshot::save(&mut h, "pad-atlas-entered-frame");
}

#[test]
fn in_an_entered_frame_a_box_selects_only_in_that_frame() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    // The main frame shows the town too, outside the inset.
    let lonlat = place_at(&mut h, 1, at);
    let main = pos_of(&mut h, 0, lonlat);
    assert!(!vale_app::atlas::contains(
        &frame(&h, 1).shape,
        place(&h).to_mm(main)
    ));
    let d = vec2(10.0, 10.0);
    drag(&mut h, main - d, main + d, Input::Pen);
    assert!(h.state().feature_selection.is_empty());
    drag(&mut h, at - d, at + d, Input::Pen);
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn a_tap_outside_the_entered_frame_exits_it_and_selects_what_is_under_it() {
    let (mut h, _, _) = towns_pad(BOARDS[0]);
    let main = frame(&h, 0).id;
    let m0 = middle(&h, 0);
    tap_with(&mut h, m0, Input::Finger);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(main));
    let inset = frame(&h, 1).id;
    atlas::enter_frame(h.state_mut(), inset);
    add_item(&mut h, ItemKind::NorthArrow);
    let item_id = item(&h, 0).id;
    let item_m0 = item_middle(&h, 0);
    tap_with(&mut h, item_m0, Input::Finger);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Item(item_id));
}

#[test]
fn an_undo_that_selects_another_frame_exits_the_entered_frame() {
    let (_dir, s) = session_state();
    let (mut h, _, _) = towns_pad_with(s, BOARDS[0]);
    atlas::exit_frame(h.state_mut());
    h.run_steps(2);
    h.state_mut().save_waiting().unwrap();
    let main = frame(&h, 0).id;
    let m1 = middle(&h, 1);
    drag(&mut h, m1, m1 + vec2(30.0, 20.0), Input::Pen);
    atlas::enter_frame(h.state_mut(), main);
    h.run_steps(2);
    undo(&mut h);
    assert_ne!(h.state().atlas.selection, AtlasSelection::Frame(main));
    assert_eq!(h.state().atlas.entered, None);
}

#[test]
fn the_card_of_the_select_tool_fits_outside_and_in_an_entered_frame() {
    use vale_app::ui::pad::selectable::SELECTABLE;
    let phones = [(393.0, 852.0), (852.0, 393.0)];
    for size in BOARDS.into_iter().chain(phones) {
        let what = format!("{size:?}");
        let (mut h, _, town) = towns_pad(size);
        h.state_mut().set_feature_selection(vec![town]);
        h.run_steps(2);
        scroll_column_to(&mut h, EXIT_FRAME);
        assert!(control(&h, EXIT_FRAME).is_some(), "{what}");
        assert!(control(&h, SNAP_TO_LAYOUT).is_none(), "{what}");
        check_controls(&h, &what);
        atlas::exit_frame(h.state_mut());
        h.run_steps(2);
        scroll_column_to(&mut h, DELETE_SELECTION);
        for name in [SNAP_TO_LAYOUT, GRID, DELETE_SELECTION, DESELECT] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        assert!(control(&h, SELECTABLE).is_none(), "{what}");
        check_controls(&h, &what);
    }
}

#[test]
fn the_selected_features_show_outside_an_entered_frame() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    tap(&mut h, EXIT_FRAME);
    let place = place(&h);
    let shown = atlas::features::highlight(h.state_mut(), place);
    assert!(!shown.points.is_empty());
}

#[test]
fn a_held_finger_tap_outside_the_entered_frame_does_not_exit_it() {
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    tap_with(&mut h, at, Input::Finger);
    let held = margin(&h);
    let main = middle(&h, 0);
    touch(&mut h, 1, egui::TouchPhase::Start, held, None);
    h.run_steps(40);
    touch(&mut h, 2, egui::TouchPhase::Start, main, Some(0.5));
    h.step();
    touch(&mut h, 2, egui::TouchPhase::End, main, Some(0.5));
    h.run_steps(2);
    touch(&mut h, 1, egui::TouchPhase::End, held, None);
    h.run_steps(3);
    assert_eq!(h.state().atlas.entered, Some(inset));
    assert_eq!(h.state().feature_selection, vec![town]);
}

#[test]
fn cancel_keeps_the_features_and_puts_back_the_tool_and_the_selection() {
    use vale_app::globe::Tool;
    use vale_app::ui::frame_break_pick::CANCEL;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, id, land) = pick_pad(BOARDS[0], dir.path());
    let before = frame(&h, 0).frame_break.features.clone();
    let other = layer_id(&h, "Rivers");
    let kept = FeatureRef {
        layer: other,
        uuid: h.state().doc.project.layer(other).unwrap().features[0].uuid(),
    };
    h.state_mut()
        .select(Some(vale_app::ui::LayerRef::Vector(other)));
    h.state_mut().feature_selection = vec![kept];
    h.run_steps(2);
    start_pick(&mut h);
    let feature = h.state().doc.project.layer(land).unwrap().features[1].uuid();
    let s = h.state_mut();
    s.feature_selection.push(FeatureRef {
        layer: land,
        uuid: feature,
    });
    h.run_steps(2);
    h.get_by_label("Land: 2 features");
    tap(&mut h, CANCEL);
    let s = h.state();
    assert!(s.frame_break_pick.is_none());
    assert_eq!(s.workspace, Workspace::Atlas);
    assert_eq!(s.globe.tool, Tool::Pan);
    assert_eq!(s.feature_selection, vec![kept]);
    assert_eq!(s.selectable, vale_app::ui::select::Selectable::Active);
    assert!(!s.select_add);
    assert_eq!(
        s.atlas.open_frame_break(),
        Some((id, atlas::FrameBreakPage::Main))
    );
    assert_eq!(frame(&h, 0).frame_break.features, before);
}

#[test]
fn select_features_is_off_while_the_layer_is_hidden() {
    use vale_app::ui::pad::frame_break::SELECT_FEATURES;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, id, land) = pick_pad(BOARDS[0], dir.path());
    h.state_mut().doc.project.set_layer_visible(land, false);
    h.run_steps(2);
    open_frame_break(&mut h);
    scroll_to(&mut h, SELECT_FEATURES);
    assert!(control(&h, SELECT_FEATURES).is_none());
    vale_app::ui::frame_break_pick::start(h.state_mut(), id);
    assert!(h.state().frame_break_pick.is_none());
    assert_eq!(h.state().workspace, Workspace::Atlas);
}
