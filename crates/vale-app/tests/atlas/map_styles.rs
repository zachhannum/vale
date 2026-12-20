//! The map styles and the styles of the frames.

use crate::*;

#[test]
fn the_styles_of_the_maps_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    open_rivers_rule(&mut h);
    widen(&mut h);
    let width = rivers_width(&h, Some(inset));
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let rivers = layer_id(&h, "Rivers");
    let style = doc.map_style(inset, rivers).unwrap();
    assert_eq!(style.style.rules[0].stroke().unwrap().width, width);
    let main_style = doc.map_style(main, rivers).unwrap();
    assert_eq!(Some(main_style), doc.layer_style(rivers));
}

#[test]
fn the_panel_of_a_raster_layer_changes_its_opacity_and_blend_mode_in_this_map() {
    use vale_app::ui::pad::OPACITY;
    use vale_app::ui::pad::raster::BLEND;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
        let height = h.state_mut().add_height();
        let layer = h.state().doc.project.raster_layer(height).unwrap();
        let (layer, name) = (layer.id, layer.name.clone());
        h.run_steps(2);
        show_tab(&mut h, FRAME_TABS[2]);
        let open = format!("Open {name}");
        scroll_to(&mut h, &open);
        tap(&mut h, &open);
        assert_eq!(h.state().atlas.open_layer(), Some(layer), "{what}");
        check_controls(&h, &format!("{what}: look"));
        let rect = control(&h, OPACITY).unwrap();
        let y = rect.center().y;
        let (from, to) = (pos2(rect.right() - 20.0, y), pos2(rect.left() + 40.0, y));
        drag(&mut h, from, to, Input::Finger);
        let look = h.state().look(Some(inset), layer).unwrap();
        assert!(look.opacity < 0.5, "{what}: {look:?}");
        assert_eq!(h.state().doc.project.raster(height).unwrap().opacity, 1.0);
        assert_eq!(h.state().look(Some(main), layer).unwrap().opacity, 1.0);

        scroll_to(&mut h, BLEND);
        tap(&mut h, BLEND);
        check_controls(&h, &format!("{what}: blend"));
        let multiply = format!("{BLEND} Multiply");
        scroll_to(&mut h, &multiply);
        tap(&mut h, &multiply);
        let look = h.state().look(Some(inset), layer).unwrap();
        assert_eq!(look.blend, vale_store::BlendMode::Multiply, "{what}");
        assert!(look.opacity < 0.5, "{what}: {look:?}");
        let main_look = h.state().look(Some(main), layer).unwrap();
        assert_eq!(main_look.blend, vale_store::BlendMode::Normal, "{what}");
        assert_eq!(
            h.state().look(None, layer).unwrap().blend,
            vale_store::BlendMode::Normal
        );
    }
}

#[test]
fn a_band_name_in_a_map_is_a_local_change() {
    use vale_app::ui::gradient::band_row;
    use vale_app::ui::pad::raster::{BAND_NAME, COLOR_STOPS};
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let height = h.state_mut().add_height();
    let layer = h.state().doc.project.raster_layer(height).unwrap();
    let (layer, name) = (layer.id, layer.name.clone());
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[2]);
    let open = format!("Open {name}");
    scroll_to(&mut h, &open);
    tap(&mut h, &open);
    scroll_to(&mut h, COLOR_STOPS);
    tap(&mut h, COLOR_STOPS);
    wait_areas(&mut h);
    tap(&mut h, vale_app::ui::pad::stops::ALL_BANDS);
    scroll_to(&mut h, &band_row(1));
    tap(&mut h, &band_row(1));
    type_text(&mut h, BAND_NAME, "Shelf");

    assert_eq!(raster_style(&h, Some(inset), layer).names[1], "Shelf");
    assert!(raster_style(&h, Some(main), layer).names.is_empty());
    assert!(raster_style(&h, None, layer).names.is_empty());
    let record = h.state().doc.project.raster(height).unwrap();
    assert!(record.names.is_empty());
    assert_eq!(h.state_mut().globe.bands_mut(height).unwrap().name(1), "");
}

#[test]
fn the_raster_panel_changes_a_band_color_and_the_hillshade_in_this_map_only() {
    use vale_app::ui::gradient::band_row;
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::raster::{COLOR_STOPS, FILL_COLOR, HILLSHADE, HILLSHADE_ON};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
        let height = h.state_mut().add_height();
        let layer = h.state().doc.project.raster_layer(height).unwrap();
        let (layer, name) = (layer.id, layer.name.clone());
        h.run_steps(2);
        let base_colors = h
            .state_mut()
            .globe
            .bands_mut(height)
            .unwrap()
            .colors()
            .to_vec();
        show_tab(&mut h, FRAME_TABS[2]);
        let open = format!("Open {name}");
        scroll_to(&mut h, &open);
        tap(&mut h, &open);
        check_controls(&h, &format!("{what}: raster"));

        // A band color.
        scroll_to(&mut h, COLOR_STOPS);
        tap(&mut h, COLOR_STOPS);
        wait_areas(&mut h);
        assert_eq!(h.state().atlas.layer_page, Some(Page::Stops), "{what}");
        check_controls(&h, &format!("{what}: stops"));
        // The new layer is flat, so the frame shows one band.
        tap(&mut h, vale_app::ui::pad::stops::ALL_BANDS);
        scroll_to(&mut h, &band_row(0));
        tap(&mut h, &band_row(0));
        tap(&mut h, FILL_COLOR);
        let shade = format!("{FILL_COLOR} shade");
        // Above a sheet, the card has little room, and the page scrolls.
        for _ in 0..3 {
            let card = h.state().pad.style.card;
            if let (None, Some(card)) = (control(&h, &shade), card) {
                let from = card.left_top() + vec2(30.0, 40.0);
                drag(&mut h, from, from - vec2(0.0, 120.0), Input::Finger);
            }
        }
        let square = control(&h, &shade).unwrap_or_else(|| panic!("{what}: no band card"));
        check_controls(&h, &format!("{what}: band card"));
        tap_with(&mut h, square.center() + vec2(40.0, 30.0), Input::Finger);
        let colors = raster_style(&h, Some(inset), layer).colors;
        assert_ne!(colors[0], base_colors[0], "{what}");
        assert_eq!(colors[1..], base_colors[1..], "{what}");
        assert_eq!(raster_style(&h, None, layer).colors, base_colors, "{what}");
        assert_eq!(
            raster_style(&h, Some(main), layer).colors,
            base_colors,
            "{what}"
        );
        let globe_colors = h
            .state_mut()
            .globe
            .bands_mut(height)
            .unwrap()
            .colors()
            .to_vec();
        assert_eq!(globe_colors, base_colors, "{what}");

        // The hillshade.
        // In a narrow sheet, the card can cover the back button, and a tap
        // outside the card closes it.
        let back = format!("Back to {name}");
        let state = h.state_mut();
        state.pad.style = Default::default();
        state.globe.preview.selected = None;
        h.run_steps(2);
        tap(&mut h, &back);
        assert_eq!(h.state().atlas.layer_page, None, "{what}");
        scroll_to(&mut h, HILLSHADE);
        tap(&mut h, HILLSHADE);
        assert_eq!(h.state().atlas.layer_page, Some(Page::Hillshade), "{what}");
        tap(&mut h, HILLSHADE_ON);
        check_controls(&h, &format!("{what}: hillshade"));
        assert!(raster_style(&h, Some(inset), layer).hillshade.on, "{what}");
        assert!(!raster_style(&h, None, layer).hillshade.on, "{what}");
        assert!(!h.state().doc.project.raster(height).unwrap().hillshade.on);
        assert_eq!(
            raster_style(&h, Some(inset), layer).colors,
            colors,
            "{what}"
        );
    }
}

/// Widens the first rule of Rivers in the target of a map.
fn widen_in(h: &mut Pad, map: MapId) {
    let rivers = layer_id(h, "Rivers");
    h.state_mut().edit_map_style(map, rivers, |s| {
        let rule = &mut s.doc.entry_mut(rivers).unwrap().style.style.rules[0];
        let mut stroke = rule.stroke().unwrap();
        stroke.width += 0.5;
        rule.set_stroke(Some(stroke));
    });
    h.run_steps(2);
}

fn is_plain(record: &vale_store::MapRecord) -> bool {
    record.hidden.is_empty()
        && record.shown.is_empty()
        && record.styles.is_empty()
        && record.labels.is_empty()
}

#[test]
fn update_map_style_shows_a_change_in_each_map_that_links_to_it() {
    let mut h = inset_pad(BOARDS[0]);
    add_frame(&mut h);
    let maps = [0, 1, 2].map(|i| frame(&h, i).map);
    let style = h.state_mut().save_as_map_style(maps[2]).unwrap();
    h.state_mut().set_map_style_link(maps[1], Some(style));
    h.run_steps(2);
    let before = rivers_width(&h, None);
    let rgb = rivers_rgb(&h);

    // The selected frame shows the map of frame 2. A change in its panel
    // is a local change of that map.
    open_rivers_rule(&mut h);
    widen(&mut h);
    let width = rivers_width(&h, Some(maps[2]));
    assert_ne!(width, before);
    assert_eq!(rivers_width(&h, Some(maps[1])), before);
    let land = layer_id(&h, "Land");
    h.state_mut().set_map_shown(maps[2], land, false);
    assert!(shows(&h, maps[1], "Land"));

    // Update map style moves the local changes into the map style.
    frame_tab_of(&mut h, 2);
    find(&mut h, UPDATE_MAP_STYLE);
    tap(&mut h, UPDATE_MAP_STYLE);
    assert!(is_plain(&own_settings(&h, maps[2])));
    assert!(control(&h, UPDATE_MAP_STYLE).is_none());
    assert_eq!(rivers_width(&h, Some(maps[1])), width);
    assert_eq!(rivers_width(&h, Some(maps[2])), width);
    assert_eq!(rivers_width(&h, Some(maps[0])), before);
    assert_eq!(rivers_width(&h, None), before);
    let rivers = layer_id(&h, "Rivers");
    let doc = &h.state().doc;
    let styled = doc.map_style(Target::Style(style), rivers).unwrap();
    assert_eq!(styled.style.rules[0].stroke().unwrap().width, width);
    assert!(!shows(&h, maps[1], "Land") && !shows(&h, maps[2], "Land"));
    assert!(shows(&h, maps[0], "Land"));
    assert!(strokes(&mut h, 1, rgb, width) > 0);
    assert!(strokes(&mut h, 2, rgb, width) > 0);
    assert_eq!(strokes(&mut h, 0, rgb, width), 0);
}

#[test]
fn a_linked_map_holds_its_own_style_for_a_layer() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    h.state_mut().set_map_style_link(main, Some(style));
    let styled = rivers_width(&h, Some(inset));
    let style_text = own_rivers(&h, Target::Style(style));
    open_rivers_rule(&mut h);
    widen(&mut h);
    let own = rivers_width(&h, Some(inset));
    assert!(own > styled);
    assert_eq!(rivers_width(&h, Some(main)), styled);
    assert_eq!(own_rivers(&h, Target::Style(style)), style_text);
    assert!(own_rivers(&h, Target::Map(inset)).is_some());
    assert!(own_rivers(&h, Target::Map(main)).is_none());

    // Reset to map style in the panel of the layer takes the own style away.
    tap(&mut h, "Back to Rivers");
    scroll_to(&mut h, RESET_TO_MAP_STYLE);
    tap(&mut h, RESET_TO_MAP_STYLE);
    assert_eq!(rivers_width(&h, Some(inset)), styled);
    assert!(own_rivers(&h, Target::Map(inset)).is_none());
    assert!(control(&h, RESET_TO_MAP_STYLE).is_none());

    // A switch of the map changes only the map.
    let land = layer_id(&h, "Land");
    h.state_mut().set_map_shown(inset, land, false);
    assert!(shows(&h, main, "Land") && !shows(&h, inset, "Land"));
    assert!(h.state().doc.shown(Target::Style(style), land));
    // A switch that is the switch of the map style is no local change.
    h.state_mut().set_map_shown(inset, land, true);
    assert!(is_plain(&own_settings(&h, inset)));
    // The map shows a layer that its map style hides.
    h.state_mut().set_map_shown(main, land, false);
    h.state_mut().update_map_style(main);
    assert!(!shows(&h, main, "Land") && !shows(&h, inset, "Land"));
    h.state_mut().set_map_shown(inset, land, true);
    assert!(shows(&h, inset, "Land") && !shows(&h, main, "Land"));
    assert!(own_settings(&h, inset).shown.contains(&land));
}

/// A map frame with a style of its own for Rivers, a layer that is off,
/// and a label class of its own. The inset is selected.
fn styled_pad() -> Pad {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).map;
    widen_in(&mut h, inset);
    let land = layer_id(&h, "Land");
    h.state_mut().set_map_shown(inset, land, false);
    h.state_mut().add_label_class(inset).unwrap();
    h.run_steps(2);
    h
}

#[test]
fn save_as_map_style_keeps_the_look_of_the_frames() {
    let mut h = styled_pad();
    let inset = frame(&h, 1).map;
    let before = look(&mut h, 1);
    let record = own_settings(&h, inset);
    assert!(!record.hidden.is_empty() && !record.styles.is_empty());
    assert!(!record.labels.is_empty());
    let drawn = record.styles.clone();
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    h.run_steps(2);
    same_look(&look(&mut h, 1), &before, "save as");
    let record = own_settings(&h, inset);
    assert_eq!(record.style, Some(style));
    assert!(is_plain(&record));
    let s = h.state().doc.project.atlas.map_style(style).unwrap();
    assert_eq!(s.name, "Map style");
    assert!(!s.hidden.is_empty() && !s.labels.is_empty());
    // The map style holds a style for each layer.
    assert_eq!(s.styles, drawn);
    let layers = h.state().doc.project.layers().iter();
    assert!(layers.into_iter().all(|l| s.styles.contains_key(&l.id)));

    // A second save gives the map a new map style with the same look.
    let second = h.state_mut().save_as_map_style(inset).unwrap();
    assert_ne!(second, style);
    same_look(&look(&mut h, 1), &before, "second save");
    let names: Vec<String> = (h.state().doc.project.atlas.map_styles.iter())
        .map(|s| s.name.clone())
        .collect();
    assert_eq!(names, ["Map style", "Map style 2"]);
}

#[test]
fn unlinking_a_map_style_keeps_the_look_of_the_frames() {
    let mut h = styled_pad();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    // A map style that hides Rivers, from the main map.
    let other = h.state_mut().save_as_map_style(main).unwrap();
    let rivers = layer_id(&h, "Rivers");
    h.state_mut().set_map_shown(main, rivers, false);
    h.state_mut().update_map_style(main);

    // A link to another map style changes the look.
    let before = look(&mut h, 1);
    h.state_mut().set_map_style_link(inset, Some(other));
    assert_ne!(look(&mut h, 1), before);
    assert!(!shows(&h, inset, "Rivers") && shows(&h, inset, "Land"));
    h.state_mut().set_map_style_link(inset, Some(style));
    same_look(&look(&mut h, 1), &before, "link back");

    // A style of the map stays through the unlink.
    widen_in(&mut h, inset);
    let width = rivers_width(&h, Some(inset));
    let before = look(&mut h, 1);
    h.state_mut().set_map_style_link(inset, None);
    same_look(&look(&mut h, 1), &before, "unlink");
    assert_eq!(rivers_width(&h, Some(inset)), width);
    let record = own_settings(&h, inset);
    assert_eq!(record.style, None);
    assert!(!record.hidden.is_empty() && !record.labels.is_empty());
    assert!(h.state().doc.project.atlas.map_style(style).is_some());
}

#[test]
fn deleting_a_map_style_copies_its_settings_into_each_map() {
    let mut h = styled_pad();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    h.state_mut().set_map_style_link(main, Some(style));
    widen_in(&mut h, inset);
    let before = [look(&mut h, 0), look(&mut h, 1)];
    assert_ne!(before[0], before[1]);
    let layers: Vec<LayerId> = (h.state().doc.project.layers().iter())
        .map(|l| l.id)
        .collect();
    let drawn = |h: &Pad, map: MapId| -> Vec<_> {
        let doc = &h.state().doc;
        layers.iter().map(|l| doc.map_style(map, *l)).collect()
    };
    let styles = [drawn(&h, main), drawn(&h, inset)];
    h.state_mut().delete_map_style(style);
    h.run_steps(2);
    same_look(&look(&mut h, 0), &before[0], "main");
    same_look(&look(&mut h, 1), &before[1], "inset");
    let atlas = &h.state().doc.project.atlas;
    assert!(atlas.map_styles.is_empty());
    assert!(atlas.maps.iter().all(|m| m.style.is_none()));
    assert!(!is_plain(&own_settings(&h, main)));
    // Each map holds a copy of each style that it drew.
    for (map, styles) in [main, inset].into_iter().zip(&styles) {
        let record = own_settings(&h, map);
        assert!(layers.iter().all(|l| record.styles.contains_key(l)));
        assert_eq!(&drawn(&h, map), styles);
    }
}

#[test]
fn map_styles_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    h.state_mut().set_map_style_link(main, Some(style));
    widen_in(&mut h, inset);
    h.state_mut().update_map_style(inset);
    // A local change of the inset.
    widen_in(&mut h, inset);
    assert!(atlas::rename_map_style(h.state_mut(), style, "Coast"));
    let width = rivers_width(&h, Some(main));
    let own = rivers_width(&h, Some(inset));
    assert!(own > width);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let rivers = layer_id(&h, "Rivers");
    let style = doc.map_style(main, rivers).unwrap();
    assert_eq!(style.style.rules[0].stroke().unwrap().width, width);
    let style = doc.map_style(inset, rivers).unwrap();
    assert_eq!(style.style.rules[0].stroke().unwrap().width, own);
    assert_eq!(doc.local_changes(inset), [rivers].into());
    assert_eq!(doc.project.atlas.map_styles[0].name, "Coast");
}

#[test]
fn a_map_style_gets_a_name_that_no_other_map_style_has() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let a = h.state_mut().save_as_map_style(main).unwrap();
    let b = h.state_mut().save_as_map_style(inset).unwrap();
    let s = h.state_mut();
    assert!(atlas::rename_map_style(s, a, "  Coast "));
    assert!(!atlas::rename_map_style(s, b, "Coast"));
    assert!(!atlas::rename_map_style(s, b, "   "));
    let names: Vec<&str> = (s.doc.project.atlas.map_styles.iter())
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Coast", "Map style 2"]);
}

#[test]
fn each_change_of_a_map_style_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let settings = |h: &Pad| {
        let atlas = &h.state().doc.project.atlas;
        (atlas.maps.clone(), atlas.map_styles.clone())
    };
    let check = |h: &mut Pad, what: &str, change: &dyn Fn(&mut Pad)| {
        let before = settings(h);
        change(h);
        h.state_mut().save_waiting().unwrap();
        let after = settings(h);
        assert_ne!(after, before, "{what}");
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(settings(h), before, "{what}");
        assert!(h.state().can_redo(), "{what}");
        h.state_mut().redo();
        h.run_steps(2);
        assert_eq!(settings(h), after, "{what}");
    };
    check(&mut h, "save as", &|h| {
        h.state_mut().save_as_map_style(inset).unwrap();
    });
    let style = h.state().doc.project.atlas.map_styles[0].id;
    // A link drops the own switches, styles, and label classes of the map.
    let land = layer_id(&h, "Land");
    h.state_mut().set_map_shown(main, land, false);
    h.state_mut().add_label_class(main).unwrap();
    h.state_mut().save_waiting().unwrap();
    let own = own_settings(&h, main);
    assert!(!own.hidden.is_empty() && !own.styles.is_empty() && !own.labels.is_empty());
    check(&mut h, "link", &|h| {
        h.state_mut().set_map_style_link(main, Some(style))
    });
    assert!(is_plain(&own_settings(&h, main)));
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(own_settings(&h, main), own);
    h.state_mut().redo();
    h.run_steps(2);
    check(&mut h, "local change", &|h| widen_in(h, inset));
    check(&mut h, "update map style", &|h| {
        h.state_mut().update_map_style(inset)
    });
    check(&mut h, "own style", &|h| widen_in(h, inset));
    let rivers = layer_id(&h, "Rivers");
    check(&mut h, "reset a layer", &|h| {
        h.state_mut().reset_layer_to_map_style(inset, rivers)
    });
    check(&mut h, "own switch", &|h| {
        h.state_mut().set_map_shown(inset, land, false)
    });
    check(&mut h, "reset to map style", &|h| {
        h.state_mut().reset_to_map_style(inset)
    });
    check(&mut h, "copy globe style", &|h| {
        h.state_mut().copy_globe_style(inset, rivers)
    });
    check(&mut h, "mask", &|h| {
        h.state_mut().edit_map_style(inset, rivers, |s| {
            let mask = vale_style::Mask::Polygons { layer: land };
            s.doc.entry_mut(rivers).unwrap().style.style.mask = Some(mask);
        });
        h.run_steps(2);
    });
    check(&mut h, "add rule", &|h| {
        h.state_mut().edit_map_style(inset, rivers, |s| {
            let kind = s.doc.layer(rivers).unwrap().geometry().unwrap();
            s.doc.entry_mut(rivers).unwrap().style.add_rule(kind);
        });
        h.run_steps(2);
    });
    let globe = rivers_rules(&h, None);
    assert_eq!(rivers_rules(&h, Some(inset)), globe + 1);
    assert_eq!(rivers_rules(&h, Some(main)), globe);
    check(&mut h, "rename", &|h| {
        assert!(atlas::rename_map_style(h.state_mut(), style, "Coast"));
    });
    check(&mut h, "unlink", &|h| {
        h.state_mut().set_map_style_link(main, None)
    });
    check(&mut h, "delete", &|h| h.state_mut().delete_map_style(style));
}

/// Selects frame `index` of the open page and shows its Frame tab.
fn frame_tab_of(h: &mut Pad, index: usize) {
    let atlas = &mut h.state_mut().atlas;
    atlas.layer = None;
    atlas.map_styles = None;
    let id = frame(h, index).id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(id);
    h.run_steps(2);
    show_tab(h, FRAME_TABS[0]);
}

/// Opens the Map style page of frame `index`.
fn map_style_page_of(h: &mut Pad, index: usize) {
    frame_tab_of(h, index);
    find(h, MAP_STYLE);
    tap(h, MAP_STYLE);
    assert_eq!(h.state().atlas.open_map_styles(), Some(frame(h, index).id));
}

#[test]
fn the_map_style_page_saves_and_links_a_map_style() {
    let mut h = styled_pad();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let before = look(&mut h, 1);
    map_style_page_of(&mut h, 1);
    find(&mut h, SAVE_AS_MAP_STYLE);
    tap(&mut h, SAVE_AS_MAP_STYLE);
    let style = linked(&h, inset).expect("the inset links a map style");
    assert!(is_plain(&own_settings(&h, inset)));
    same_look(&look(&mut h, 1), &before, "save as");

    // The main frame picks the map style from the page.
    map_style_page_of(&mut h, 0);
    let row = map_style_row("Map style");
    find(&mut h, &row);
    tap(&mut h, &row);
    assert_eq!(linked(&h, main), Some(style));
    assert!(!shows(&h, main, "Land"));
    assert_eq!(rivers_width(&h, Some(main)), rivers_width(&h, Some(inset)));

    // None unlinks the map, and its frame keeps its look.
    let before = look(&mut h, 0);
    find(&mut h, NO_MAP_STYLE_ROW);
    tap(&mut h, NO_MAP_STYLE_ROW);
    assert_eq!(linked(&h, main), None);
    assert!(!is_plain(&own_settings(&h, main)));
    same_look(&look(&mut h, 0), &before, "none");
    assert_eq!(linked(&h, inset), Some(style));

    // Back goes to the Frame tab.
    tap(&mut h, &format!("Back to {PROPERTIES}"));
    assert_eq!(h.state().atlas.open_map_styles(), None);
    assert!(control(&h, MAP_NAME).is_some());
}

#[test]
fn the_map_style_page_renames_a_map_style_and_a_swipe_deletes_it() {
    let mut h = styled_pad();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    map_style_page_of(&mut h, 1);
    assert!(control(&h, MAP_STYLE_NAME).is_none());
    find(&mut h, SAVE_AS_MAP_STYLE);
    tap(&mut h, SAVE_AS_MAP_STYLE);
    // Return keeps the name that the new map style gets.
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let style = linked(&h, inset).unwrap();
    h.state_mut().set_map_style_link(main, Some(style));
    h.run_steps(2);

    let first = h
        .state()
        .doc
        .project
        .atlas
        .map_style(style)
        .unwrap()
        .name
        .clone();
    rename_by_swipe(&mut h, &first, "Coast");
    let name = |h: &Pad| {
        h.state()
            .doc
            .project
            .atlas
            .map_style(style)
            .unwrap()
            .name
            .clone()
    };
    assert_eq!(name(&h), "Coast");
    // An empty name keeps the old name.
    rename_by_swipe(&mut h, "Coast", "");
    assert_eq!(name(&h), "Coast");
    rename_by_swipe(&mut h, "Coast", "Coast map");
    assert_eq!(name(&h), "Coast map");

    // A swipe shows the Delete button of the row, and a tap deletes the map
    // style. Each map keeps its look.
    let before = [look(&mut h, 0), look(&mut h, 1)];
    let row = map_style_row("Coast map");
    find(&mut h, &row);
    // A short swipe snaps shut.
    swipe_row(&mut h, &row, -30.0);
    assert_eq!(h.state().atlas.map_style_list.open, None);
    assert!(control(&h, "Delete Coast map").is_none());
    swipe_row(&mut h, &row, -120.0);
    let open = h.state().atlas.map_style_list.open.unwrap();
    assert_eq!((open.row, open.moving), (style, false));
    assert_eq!(linked(&h, inset), Some(style));
    tap(&mut h, "Delete Coast map");
    assert!(h.state().doc.project.atlas.map_styles.is_empty());
    assert_eq!((linked(&h, main), linked(&h, inset)), (None, None));
    same_look(&look(&mut h, 0), &before[0], "main");
    same_look(&look(&mut h, 1), &before[1], "inset");
    assert!(control(&h, &row).is_none());
    assert!(control(&h, MAP_STYLE_NAME).is_none());
}

/// The names of the map styles, in their order.
fn map_style_names(h: &Pad) -> Vec<String> {
    (h.state().doc.project.atlas.map_styles.iter())
        .map(|s| s.name.clone())
        .collect()
}

#[test]
fn a_swipe_to_the_right_selects_map_styles_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    let dir = tempfile::tempdir().unwrap();
    let mut s = state();
    s.session = Some(Session::open(&dir.path().join("project.gpkg"), &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let a = h.state_mut().save_as_map_style(main).unwrap();
    let b = h.state_mut().save_as_map_style(inset).unwrap();
    h.state_mut().save_waiting().unwrap();
    let names = map_style_names(&h);
    map_style_page_of(&mut h, 1);
    let picked = |h: &Pad| h.state().atlas.map_style_list.picked.clone();

    // None has no swipe.
    find(&mut h, NO_MAP_STYLE_ROW);
    swipe_row(&mut h, NO_MAP_STYLE_ROW, 120.0);
    assert!(picked(&h).is_empty());
    assert!(control(&h, DELETE_MAP_STYLES).is_none());
    swipe_row(&mut h, NO_MAP_STYLE_ROW, -120.0);
    assert!(control(&h, &format!("Delete {NO_MAP_STYLE}")).is_none());
    assert!(control(&h, &format!("Rename {NO_MAP_STYLE}")).is_none());

    // A swipe to the right selects a map style, and a second one deselects
    // it.
    swipe_row(&mut h, &map_style_row(&names[1]), 120.0);
    assert_eq!(picked(&h), [b]);
    for name in [SELECT_ALL, DELETE_MAP_STYLES, DESELECT_ALL] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "selected map styles");
    swipe_row(&mut h, &map_style_row(&names[1]), 120.0);
    assert!(picked(&h).is_empty());
    assert!(control(&h, DELETE_MAP_STYLES).is_none());

    // The group delete is one undo step.
    swipe_row(&mut h, &map_style_row(&names[0]), 120.0);
    tap(&mut h, SELECT_ALL);
    assert_eq!(picked(&h), [a, b]);
    tap(&mut h, DELETE_MAP_STYLES);
    assert!(map_style_names(&h).is_empty());
    assert!(picked(&h).is_empty());
    h.state_mut().save_waiting().unwrap();
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(map_style_names(&h), names);
}

#[test]
fn a_rename_of_a_map_style_refuses_the_name_of_another_map_style() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    h.state_mut().save_as_map_style(main).unwrap();
    h.state_mut().save_as_map_style(inset).unwrap();
    let names = map_style_names(&h);
    map_style_page_of(&mut h, 1);
    rename_by_swipe(&mut h, &names[1], &names[0]);
    assert_eq!(map_style_names(&h), names);
    rename_by_swipe(&mut h, &names[1], "Coast");
    assert_eq!(map_style_names(&h), [names[0].clone(), "Coast".to_owned()]);
}

#[test]
fn the_frame_tab_updates_and_resets_the_map_style() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(inset).unwrap();
    h.state_mut().set_map_style_link(main, Some(style));
    h.run_steps(2);
    frame_tab_of(&mut h, 1);
    assert!(control(&h, UPDATE_MAP_STYLE).is_none());
    assert!(control(&h, RESET_TO_MAP_STYLE).is_none());
    let before = [look(&mut h, 0), look(&mut h, 1)];

    // A change in a frame is a local change.
    widen_in(&mut h, inset);
    assert!(control(&h, UPDATE_MAP_STYLE).is_some());
    find(&mut h, RESET_TO_MAP_STYLE);
    tap(&mut h, RESET_TO_MAP_STYLE);
    assert!(is_plain(&own_settings(&h, inset)));
    same_look(&look(&mut h, 1), &before[1], "reset");
    assert!(control(&h, RESET_TO_MAP_STYLE).is_none());

    widen_in(&mut h, inset);
    let width = rivers_width(&h, Some(inset));
    assert_ne!(rivers_width(&h, Some(main)), width);
    find(&mut h, UPDATE_MAP_STYLE);
    tap(&mut h, UPDATE_MAP_STYLE);
    assert!(is_plain(&own_settings(&h, inset)));
    assert_eq!(rivers_width(&h, Some(main)), width);
    assert_ne!(look(&mut h, 0), before[0]);
    assert!(control(&h, UPDATE_MAP_STYLE).is_none());
}

#[test]
fn the_map_style_controls_work_with_a_finger() {
    use vale_app::ui::pad::rules::MASK;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
        let style = h.state_mut().save_as_map_style(inset).unwrap();
        h.state_mut().set_map_style_link(main, Some(style));
        h.state_mut().save_as_map_style(main).unwrap();
        h.state_mut().set_map_style_link(main, Some(style));
        widen_in(&mut h, inset);
        let land = layer_id(&h, "Land");
        h.state_mut().set_map_shown(inset, land, false);
        h.run_steps(2);

        // The Frame tab of a linked map with local changes.
        frame_tab_of(&mut h, 1);
        find(&mut h, RESET_TO_MAP_STYLE);
        assert!(control(&h, UPDATE_MAP_STYLE).is_some(), "{what}");
        check_controls(&h, &format!("{what}: frame tab"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-frame-edited");
        }

        // The Map style page.
        tap(&mut h, MAP_STYLE);
        let row = map_style_row("Map style");
        find(&mut h, &row);
        check_controls(&h, &format!("{what}: map style page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-map-styles");
        }
        swipe_row(&mut h, &row, -120.0);
        assert!(control(&h, "Delete Map style").is_some(), "{what}");
        assert!(control(&h, "Rename Map style").is_some(), "{what}");
        check_controls(&h, &format!("{what}: open row"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-map-style-swipe");
        }
        tap(&mut h, "Rename Map style");
        assert!(control(&h, MAP_STYLE_NAME).is_some(), "{what}");
        check_controls(&h, &format!("{what}: rename"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-map-style-rename");
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        find(&mut h, SAVE_AS_MAP_STYLE);
        check_controls(&h, &format!("{what}: map style buttons"));
        tap(&mut h, &format!("Back to {PROPERTIES}"));

        // The Layers tab with the marks of the local changes.
        show_tab(&mut h, FRAME_TABS[2]);
        assert_eq!(h.query_all_by_label(EDITED).count(), 2, "{what}");
        check_controls(&h, &format!("{what}: layers tab"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-frame-layers-edited");
        }
        scroll_to(&mut h, "Open Rivers");
        tap(&mut h, "Open Rivers");
        find(&mut h, RESET_TO_MAP_STYLE);
        check_controls(&h, &format!("{what}: layer panel"));

        // The Mask page of the layer in the frame.
        find(&mut h, MASK);
        tap(&mut h, MASK);
        assert_eq!(
            h.state().atlas.layer_page,
            Some(vale_app::ui::pad::Page::Mask),
            "{what}"
        );
        check_controls(&h, &format!("{what}: mask page"));
        tap(&mut h, "Back to Rivers");
        assert_eq!(h.state().atlas.layer_page, None, "{what}");
    }
}

#[test]
fn linking_and_unlinking_in_the_map_style_page_keep_the_look() {
    let mut h = styled_pad();
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let before = look(&mut h, 1);
    map_style_page_of(&mut h, 1);
    find(&mut h, SAVE_AS_MAP_STYLE);
    tap(&mut h, SAVE_AS_MAP_STYLE);
    let style = linked(&h, inset).unwrap();
    same_look(&look(&mut h, 1), &before, "save as");

    // None gives the map a copy of the settings that it drew.
    find(&mut h, NO_MAP_STYLE_ROW);
    tap(&mut h, NO_MAP_STYLE_ROW);
    assert_eq!(linked(&h, inset), None);
    let own = own_settings(&h, inset);
    assert!(!own.hidden.is_empty() && !own.styles.is_empty() && !own.labels.is_empty());
    same_look(&look(&mut h, 1), &before, "none");

    // A link drops the settings of the map, and the map style draws the
    // same look.
    let row = map_style_row("Map style");
    find(&mut h, &row);
    tap(&mut h, &row);
    assert_eq!(linked(&h, inset), Some(style));
    assert!(is_plain(&own_settings(&h, inset)));
    same_look(&look(&mut h, 1), &before, "link");

    // The main map drops its own switches, styles, and label classes too.
    let rivers = layer_id(&h, "Rivers");
    h.state_mut().set_map_shown(main, rivers, false);
    h.state_mut().add_label_class(main).unwrap();
    h.run_steps(2);
    assert!(!is_plain(&own_settings(&h, main)));
    map_style_page_of(&mut h, 0);
    find(&mut h, &row);
    tap(&mut h, &row);
    assert_eq!(linked(&h, main), Some(style));
    assert!(is_plain(&own_settings(&h, main)));
    assert!(shows(&h, main, "Rivers") && !shows(&h, main, "Land"));
}

/// Renames a map style on the Map style page: a swipe on its row, a tap on
/// Rename, the new text, and Return.
fn rename_by_swipe(h: &mut Pad, name: &str, text: &str) {
    use vale_app::ui::pad::widgets::RENAME;
    let row = map_style_row(name);
    find(h, &row);
    swipe_row(h, &row, -120.0);
    tap(h, &format!("{RENAME} {name}"));
    assert!(control(h, MAP_STYLE_NAME).is_some());
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    match text {
        "" => h.key_press(egui::Key::Backspace),
        text => h.event(egui::Event::Text(text.to_owned())),
    }
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(control(h, MAP_STYLE_NAME).is_none());
}

#[test]
fn the_name_of_a_map_style_takes_one_key_at_a_time() {
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = styled_pad();
    let inset = frame(&h, 1).map;
    map_style_page_of(&mut h, 1);
    find(&mut h, SAVE_AS_MAP_STYLE);
    tap(&mut h, SAVE_AS_MAP_STYLE);
    // Return keeps the name that the new map style gets.
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let style = linked(&h, inset).unwrap();
    let name = |h: &Pad| {
        h.state()
            .doc
            .project
            .atlas
            .map_style(style)
            .unwrap()
            .name
            .clone()
    };
    let before = name(&h);
    let row = map_style_row(&before);
    find(&mut h, &row);
    swipe_row(&mut h, &row, -120.0);
    tap(&mut h, &format!("{RENAME} {before}"));
    h.key_press(egui::Key::End);
    h.run_steps(1);
    for _ in 0..before.chars().count() {
        h.key_press(egui::Key::Backspace);
        h.run_steps(1);
    }
    // The name changes when the field loses the focus.
    for c in "Coast".chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run_steps(1);
    }
    assert_eq!(name(&h), before);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(name(&h), "Coast");
}

#[test]
fn save_as_map_style_asks_for_the_name() {
    let mut h = styled_pad();
    let inset = frame(&h, 1).map;
    map_style_page_of(&mut h, 1);
    find(&mut h, SAVE_AS_MAP_STYLE);
    tap(&mut h, SAVE_AS_MAP_STYLE);
    let style = linked(&h, inset).unwrap();
    // The row of the new map style is its name field, with the name
    // selected, so the first key replaces it.
    assert!(control(&h, MAP_STYLE_NAME).is_some());
    h.run_steps(1);
    h.event(egui::Event::Text("Coast".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(control(&h, MAP_STYLE_NAME).is_none());
    let name = &h.state().doc.project.atlas.map_style(style).unwrap().name;
    assert_eq!(name, "Coast");
    assert!(control(&h, &map_style_row("Coast")).is_some());
}
