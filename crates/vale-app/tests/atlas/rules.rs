//! The masks, the style rules, the ramps, and classify in a frame.

use crate::*;

/// A swipe of a finger to the left on the row `name`, which opens the
/// buttons behind it.
fn swipe_left(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.right_center() - vec2(10.0, 0.0);
    drag(h, from, from - vec2(120.0, 0.0), Input::Finger);
}

#[test]
fn selected_rules_of_a_frame_change_in_the_map_only() {
    use vale_app::ui::pad::rules::{ADD_RULE, EDIT_RULES, STROKE_WIDTH};
    use vale_app::ui::pad::selectable::SELECT_ALL;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let inset = frame(&h, 1).map;
        let rivers = layer_id(&h, "Rivers");
        let widths = |h: &Pad, map: Option<MapId>| -> Vec<f64> {
            let doc = &h.state().doc;
            let style = match map {
                Some(map) => doc.map_style(map, rivers).unwrap(),
                None => doc.entry(rivers).unwrap().style.clone(),
            };
            let rules = style.style.rules;
            rules.iter().map(|r| r.stroke().unwrap().width).collect()
        };
        let globe = widths(&h, None);
        show_tab(&mut h, FRAME_TABS[2]);
        scroll_to(&mut h, "Open Rivers");
        tap(&mut h, "Open Rivers");
        for _ in 0..2 {
            scroll_to(&mut h, ADD_RULE);
            tap(&mut h, ADD_RULE);
            tap(&mut h, "Back to Rivers");
        }
        scroll_to(&mut h, "Default");
        swipe_right(&mut h, "Default");
        assert_eq!(h.state().pad.rules.picked(rivers), [0], "{what}");
        tap(&mut h, SELECT_ALL);
        check_controls(&h, &format!("{what}: select rules"));
        tap(&mut h, EDIT_RULES);
        assert_eq!(
            h.state().atlas.layer_page,
            Some(vale_app::ui::pad::Page::Rules),
            "{what}"
        );
        check_controls(&h, &format!("{what}: edit rules"));
        let increase = format!("Increase {STROKE_WIDTH}");
        scroll_to(&mut h, &increase);
        tap(&mut h, &increase);
        let after = widths(&h, Some(inset));
        assert_eq!(after.len(), globe.len() + 2, "{what}");
        assert!(after.iter().all(|w| *w == after[0]), "{what}: {after:?}");
        assert!(after[0] > globe[0], "{what}: {after:?}");
        assert_eq!(widths(&h, None), globe, "{what}");
        // The selection stays after the page closes.
        tap(&mut h, "Back to Rivers");
        assert_eq!(h.state().pad.rules.picked(rivers).len(), after.len());
    }
}

#[test]
fn the_eye_of_a_rule_of_a_frame_hides_it_in_the_map_only() {
    let mut h = inset_pad(BOARDS[1]);
    let inset = frame(&h, 1).map;
    let rivers = layer_id(&h, "Rivers");
    let shown = |h: &Pad, map: Option<MapId>| -> bool {
        let doc = &h.state().doc;
        let style = match map {
            Some(map) => doc.map_style(map, rivers).unwrap(),
            None => doc.entry(rivers).unwrap().style.clone(),
        };
        style.style.rules[0].enabled
    };
    show_tab(&mut h, FRAME_TABS[2]);
    scroll_to(&mut h, "Open Rivers");
    tap(&mut h, "Open Rivers");
    scroll_to(&mut h, "Hide Default");
    tap(&mut h, "Hide Default");
    assert!(!shown(&h, Some(inset)));
    assert!(shown(&h, None));
}

#[test]
fn a_change_of_the_globe_style_does_not_change_a_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    assert_ne!(main, inset);
    let rgb = rivers_rgb(&h);
    let before = rivers_width(&h, None);
    assert!(strokes(&mut h, 0, rgb, before) > 0);
    assert!(strokes(&mut h, 1, rgb, before) > 0);
    assert!(flat_strokes(&mut h, rgb, before) > 0);

    // A change of the width in the World workspace.
    let rivers = layer_id(&h, "Rivers");
    let s = h.state_mut();
    let rule = &mut s.doc.entry_mut(rivers).unwrap().style.style.rules[0];
    let mut stroke = rule.stroke().unwrap();
    stroke.width = before + 1.5;
    rule.set_stroke(Some(stroke));
    s.touch();
    h.run_steps(2);
    let after = rivers_width(&h, None);
    assert_ne!(after, before);
    // The globe and the flat view draw the globe style, and the maps keep
    // their own style.
    assert!(flat_strokes(&mut h, rgb, after) > 0);
    assert_eq!(rivers_width(&h, Some(main)), before);
    assert_eq!(rivers_width(&h, Some(inset)), before);
    for i in 0..2 {
        assert!(strokes(&mut h, i, rgb, before) > 0, "frame {i}");
        assert_eq!(strokes(&mut h, i, rgb, after), 0, "frame {i}");
    }

    // Copy globe style copies the globe style into the map of the inset.
    show_tab(&mut h, FRAME_TABS[2]);
    scroll_to(&mut h, "Open Rivers");
    tap(&mut h, "Open Rivers");
    scroll_to(&mut h, COPY_GLOBE_STYLE);
    tap(&mut h, COPY_GLOBE_STYLE);
    assert_eq!(rivers_width(&h, Some(inset)), after);
    assert_eq!(rivers_width(&h, Some(main)), before);
    assert!(strokes(&mut h, 1, rgb, after) > 0);
    assert!(strokes(&mut h, 0, rgb, before) > 0);

    // In a linked map, the copy is a local change of the map. Update map
    // style moves it into the map style, and each map of the map style
    // changes.
    let style = h.state_mut().save_as_map_style(main).unwrap();
    h.state_mut().set_map_style_link(inset, Some(style));
    h.run_steps(2);
    assert_eq!(rivers_width(&h, Some(inset)), before);
    h.state_mut().copy_globe_style(inset, rivers);
    h.run_steps(2);
    assert_eq!(rivers_width(&h, Some(main)), before);
    assert_eq!(rivers_width(&h, Some(inset)), after);
    assert!(own_rivers(&h, Target::Map(inset)).is_some());
    h.state_mut().update_map_style(inset);
    h.run_steps(2);
    assert_eq!(rivers_width(&h, Some(main)), after);
    assert_eq!(rivers_width(&h, Some(inset)), after);
    assert_eq!(own_rivers(&h, Target::Map(inset)), None);
}

#[test]
fn a_mask_in_a_frame_changes_only_its_map() {
    use vale_app::ui::pad::rules::MASK;
    use vale_style::Mask;
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let (rivers, land) = (layer_id(&h, "Rivers"), layer_id(&h, "Land"));
    let mask = |h: &Pad, map: Option<MapId>| {
        let doc = &h.state().doc;
        let style = match map {
            Some(map) => doc.map_style(map, rivers).unwrap(),
            None => doc.layer_style(rivers).unwrap(),
        };
        style.style.mask
    };
    let before = [look(&mut h, 0), look(&mut h, 1)];
    show_tab(&mut h, FRAME_TABS[2]);
    scroll_to(&mut h, "Open Rivers");
    tap(&mut h, "Open Rivers");
    find(&mut h, MASK);
    tap(&mut h, MASK);
    find(&mut h, "Land");
    tap(&mut h, "Land");
    let by_land = Some(Mask::Polygons { layer: land });
    assert_eq!(mask(&h, Some(inset)), by_land);
    assert_eq!(mask(&h, Some(main)), None);
    assert_eq!(mask(&h, None), None);
    same_look(&look(&mut h, 0), &before[0], "main");
    assert_ne!(look(&mut h, 1), before[1]);

    // A mask of the globe style does not reach a map.
    let masked = look(&mut h, 1);
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .style
        .mask = by_land;
    h.state_mut().touch();
    h.run_steps(2);
    assert_eq!(mask(&h, Some(main)), None);
    same_look(&look(&mut h, 0), &before[0], "main after the globe mask");
    same_look(&look(&mut h, 1), &masked, "inset after the globe mask");
}

/// The names of the rules of Rivers: in the globe style, or in a map.
fn rivers_rule_names(h: &Pad, map: Option<MapId>) -> Vec<String> {
    let rivers = layer_id(h, "Rivers");
    let doc = &h.state().doc;
    let style = match map {
        Some(map) => doc.map_style(map, rivers).unwrap(),
        None => doc.layer_style(rivers).unwrap(),
    };
    style.style.rules.iter().map(|r| r.name.clone()).collect()
}

/// Adds a rule in the panel of Rivers of the selected frame, moves it up,
/// and deletes it. After each step, `check` gets the rules that the panel
/// shows.
fn add_move_and_delete(h: &mut Pad, map: MapId, check: &dyn Fn(&Pad, &str)) {
    use vale_app::ui::pad::rules::{ADD_RULE, DELETE_RULE};
    let globe = rivers_rule_names(h, None);
    let n = globe.len();
    show_tab(h, FRAME_TABS[2]);
    scroll_to(h, "Open Rivers");
    tap(h, "Open Rivers");
    scroll_to(h, ADD_RULE);
    tap(h, ADD_RULE);
    let added = rivers_rule_names(h, Some(map));
    assert_eq!(added.len(), n + 1);
    assert_eq!(added[..n], globe[..]);
    check(h, "add");

    // A hold and a drag move the new rule up.
    tap(h, "Back to Rivers");
    scroll_to(h, &added[n]);
    let from = control(h, &added[n]).unwrap().center();
    let to = control(h, &added[n - 1]).unwrap().center();
    touch(h, 1, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.rules.list.lift.is_some() {
            break;
        }
    }
    for i in 1..=6 {
        touch(
            h,
            1,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    touch(h, 1, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    let moved = rivers_rule_names(h, Some(map));
    assert_eq!(moved[n - 1], added[n]);
    assert_eq!(moved[n], added[n - 1]);
    check(h, "move");

    quick_tap(h, &added[n]);
    scroll_to(h, DELETE_RULE);
    tap(h, DELETE_RULE);
    assert_eq!(rivers_rule_names(h, Some(map)), globe);
    check(h, "delete");
}

#[test]
fn a_rule_added_moved_and_deleted_in_a_frame_changes_only_that_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let globe = rivers_rule_names(&h, None);
    let main_text = own_rivers(&h, Target::Map(main));
    add_move_and_delete(&mut h, inset, &|h, what| {
        assert_eq!(rivers_rule_names(h, None), globe, "{what}");
        assert_eq!(rivers_rule_names(h, Some(main)), globe, "{what}");
        assert_eq!(own_rivers(h, Target::Map(main)), main_text, "{what}");
    });

    // In a linked map, the change is a local change of the map. Update map
    // style moves it into each map of the map style.
    let mut h = inset_pad(BOARDS[0]);
    add_frame(&mut h);
    let maps = [0, 1, 2].map(|i| frame(&h, i).map);
    let style = h.state_mut().save_as_map_style(maps[1]).unwrap();
    h.state_mut().set_map_style_link(maps[2], Some(style));
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame(&h, 1).id);
    h.run_steps(2);
    add_move_and_delete(&mut h, maps[1], &|h, what| {
        assert_eq!(rivers_rule_names(h, Some(maps[2])), globe, "{what}");
        assert_eq!(rivers_rule_names(h, Some(maps[0])), globe, "{what}");
        assert_eq!(rivers_rule_names(h, None), globe, "{what}");
    });
    let rivers = layer_id(&h, "Rivers");
    h.state_mut().edit_map_style(maps[1], rivers, |s| {
        let kind = s.doc.layer(rivers).unwrap().geometry().unwrap();
        s.doc.entry_mut(rivers).unwrap().style.add_rule(kind);
    });
    assert_eq!(rivers_rule_names(&h, Some(maps[2])), globe);
    h.state_mut().update_map_style(maps[1]);
    let added = rivers_rule_names(&h, Some(maps[1]));
    assert_eq!(added.len(), globe.len() + 1);
    assert_eq!(rivers_rule_names(&h, Some(maps[2])), added);
    assert_eq!(rivers_rule_names(&h, Some(maps[0])), globe);
}

#[test]
fn a_swipe_to_the_right_selects_ramps_in_a_frame_and_the_header_deletes_them() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::classify::CLASSIFY;
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    use vale_app::ui::pad::raster::DELETE_RAMPS;
    let mut h = inset_pad(BOARDS[0]);
    for name in ["Sand", "Moss", "Ash"] {
        let colors = vec![[33, 113, 181], [140, 81, 10]];
        h.state_mut().ramps.add(name, colors).unwrap();
    }
    show_tab(&mut h, FRAME_TABS[2]);
    scroll_to(&mut h, "Open Places");
    tap(&mut h, "Open Places");
    scroll_to(&mut h, CLASSIFY);
    tap(&mut h, CLASSIFY);
    scroll_to(&mut h, "Bold");
    tap(&mut h, "Bold");
    assert_eq!(h.state().atlas.layer_page, Some(Page::Ramps));
    for name in ["Sand", "Ash"] {
        scroll_to(&mut h, name);
        swipe_right(&mut h, name);
    }
    for name in [SELECT_ALL, DELETE_RAMPS, DESELECT_ALL] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "selected ramps in a frame");
    tap(&mut h, DELETE_RAMPS);
    let custom: Vec<_> = (h.state().ramps.custom().iter())
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(custom, ["Moss"]);
    assert!(control(&h, DELETE_RAMPS).is_none());
}

#[test]
fn the_ramp_editor_works_in_a_frame() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::classify::CLASSIFY;
    use vale_app::ui::pad::ramp_editor::{RAMP_NAME, SAVE_RAMP};
    use vale_app::ui::pad::raster::{COLOR_STOPS, DUPLICATE, SAVE_AS_RAMP};
    for size in [BOARDS[0], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let height = h.state_mut().add_height();
        let name = h
            .state()
            .doc
            .project
            .raster_layer(height)
            .unwrap()
            .name
            .clone();
        h.run_steps(2);
        show_tab(&mut h, FRAME_TABS[2]);
        let open = format!("Open {name}");
        scroll_to(&mut h, &open);
        tap(&mut h, &open);
        scroll_to(&mut h, COLOR_STOPS);
        tap(&mut h, COLOR_STOPS);
        wait_areas(&mut h);

        // Back from "Save as ramp…" goes to the color stops.
        scroll_to(&mut h, SAVE_AS_RAMP);
        tap(&mut h, SAVE_AS_RAMP);
        assert_eq!(h.state().atlas.layer_page, Some(Page::RampEditor), "{what}");
        check_controls(&h, &format!("{what}: ramp editor"));
        tap(&mut h, "Back to Color stops");
        assert_eq!(h.state().atlas.layer_page, Some(Page::Stops), "{what}");
        assert_eq!(h.state().ramp_draft, None, "{what}");

        scroll_to(&mut h, SAVE_AS_RAMP);
        tap(&mut h, SAVE_AS_RAMP);
        scroll_to(&mut h, RAMP_NAME);
        type_text(&mut h, RAMP_NAME, "Frame ramp");
        scroll_to(&mut h, SAVE_RAMP);
        tap(&mut h, SAVE_RAMP);
        assert_eq!(h.state().atlas.layer_page, Some(Page::Ramps), "{what}");
        let ramp = h.state().ramps.custom().last().unwrap().name.clone();
        assert_eq!(ramp, "Frame ramp", "{what}");

        // A copy from the Classify form goes back to its ramps.
        tap(&mut h, "Back to Color stops");
        tap(&mut h, &format!("Back to {name}"));
        tap(&mut h, &format!("Back to {}", FRAME_TABS[2]));
        scroll_to(&mut h, "Open Places");
        tap(&mut h, "Open Places");
        scroll_to(&mut h, CLASSIFY);
        tap(&mut h, CLASSIFY);
        scroll_to(&mut h, "Bold");
        tap(&mut h, "Bold");
        scroll_to(&mut h, "Viridis");
        swipe_left(&mut h, "Viridis");
        tap(&mut h, &format!("{DUPLICATE} Viridis"));
        assert_eq!(h.state().atlas.layer_page, Some(Page::RampEditor), "{what}");
        assert!(control(&h, "Back to Color ramps").is_some(), "{what}");
        scroll_to(&mut h, SAVE_RAMP);
        tap(&mut h, SAVE_RAMP);
        assert_eq!(h.state().atlas.layer_page, Some(Page::Ramps), "{what}");
        let ramp = h.state().ramps.custom().last().unwrap().name.clone();
        assert_eq!(ramp, "Viridis copy", "{what}");
    }
}

#[test]
fn neighbors_differ_in_a_frame_colors_only_that_map() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::classify::{CLASSIFY, NEIGHBORS_DIFFER, REPLACE_RULES};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let mut s = state();
    s.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut s.doc).unwrap());
    // A grid of 3 by 3 squares of 10 degrees.
    let id = s.doc.add_layer(vale_store::GeometryKind::Polygon);
    for i in 0..9 {
        let (x, y) = ((i % 3) as f64 * 10.0, (i / 3) as f64 * 10.0);
        let ring = vec![[x, y], [x + 10.0, y], [x + 10.0, y + 10.0], [x, y + 10.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        assert!(s.doc.project.add_feature(id, feature));
    }
    let name = s.doc.layer(id).unwrap().name.clone();
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let rule_names = |h: &Pad, map: Option<MapId>| -> Vec<String> {
        let doc = &h.state().doc;
        let style = match map {
            Some(map) => doc.map_style(map, id).unwrap(),
            None => doc.layer_style(id).unwrap(),
        };
        style.style.rules.iter().map(|r| r.name.clone()).collect()
    };
    let before = rule_names(&h, Some(map));
    let globe = rule_names(&h, None);

    show_tab(&mut h, FRAME_TABS[2]);
    scroll_to(&mut h, &format!("Open {name}"));
    tap(&mut h, &format!("Open {name}"));
    scroll_to(&mut h, CLASSIFY);
    tap(&mut h, CLASSIFY);
    assert_eq!(h.state().atlas.layer_page, Some(Page::Classify));
    tap(&mut h, NEIGHBORS_DIFFER);
    check_controls(&h, "neighbors differ in a frame");
    scroll_to(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    h.run_steps(3);
    h.state_mut().save_waiting().unwrap();
    assert_eq!(h.state().atlas.layer_page, None);

    let made = rule_names(&h, Some(map));
    assert_eq!(
        made.first().map(String::as_str),
        Some("Color 1"),
        "{made:?}"
    );
    assert_eq!(
        made.last().map(String::as_str),
        Some(vale_app::classify::OTHER_VALUES)
    );
    assert_eq!(rule_names(&h, None), globe);
    let layer = h.state().doc.layer(id).unwrap();
    assert!(layer.fields.iter().any(|f| f.name == "color_group"));

    // One undo takes back the rules of the map and the field.
    tap(&mut h, "Undo");
    assert_eq!(rule_names(&h, Some(map)), before);
    let layer = h.state().doc.layer(id).unwrap();
    assert!(layer.fields.iter().all(|f| f.name != "color_group"));
}

#[test]
fn the_ramp_card_in_a_frame_starts_on_the_mode_of_the_page() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::raster::SCOPE_NAMES;
    use vale_app::ui::pad::stops::ALL_BANDS;
    let (mut h, height, _) = frame_stops_pad(45.0);
    let w = stops_window(&h);
    let bands = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let land = bands.part_bands(vale_terrain::Part::Land).len();
    assert_ne!(land, w.bands.len());
    open_ramp_card(&mut h, "Scope one", LAND_RAMP.to_vec());
    screenshot::save(&mut h, "pad-atlas-frame-ramp-card");
    check_controls(&h, "ramp card in a frame");
    assert_eq!(toggled(&h, SCOPE_NAMES[0]), Some(true));
    assert_eq!(toggled(&h, SCOPE_NAMES[1]), Some(false));
    let fit = |n: usize| format!("Fit to {n} land bands");
    assert!(control(&h, &fit(w.bands.len())).is_some());

    // On "All", the card starts on all bands.
    tap(&mut h, "Scope one");
    h.state_mut().atlas.layer_page = Some(Page::Stops);
    h.run_steps(2);
    tap(&mut h, ALL_BANDS);
    open_ramp_card(&mut h, "Scope two", LAND_RAMP.to_vec());
    assert_eq!(toggled(&h, SCOPE_NAMES[1]), Some(true));
    assert!(control(&h, &fit(land)).is_some());
    // The choice changes the counts.
    tap(&mut h, SCOPE_NAMES[0]);
    assert_eq!(toggled(&h, SCOPE_NAMES[0]), Some(true));
    assert!(control(&h, &fit(w.bands.len())).is_some());
}
