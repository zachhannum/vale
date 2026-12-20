//! The maps of the atlas and their styles.

use crate::*;

/// A layout of the sample world with a project file, so that each edit is an
/// undo step, and the first map of the atlas.
fn mapped_pad(dir: &std::path::Path) -> (Pad, vale_store::MapId) {
    let mut s = state();
    s.session = Some(Session::open(&dir.join("p.gpkg"), &mut s.doc).unwrap());
    let map = s.doc.project.atlas.maps[0].id;
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), s);
    h.run_steps(3);
    h.state_mut().save_waiting().unwrap();
    (h, map)
}

/// The width of the stroke of the first rule of Rivers: in the globe style,
/// or in the style of a map or a map style.
fn rivers_width_in(h: &Pad, target: Option<vale_app::document::Target>) -> f64 {
    let doc = &h.state().doc;
    let rivers = doc.project.layers().iter().find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    let style = match target {
        Some(target) => doc.map_style(target, rivers).unwrap(),
        None => doc.layer_style(rivers).unwrap(),
    };
    style.style.rules[0].stroke().unwrap().width
}

#[test]
fn copy_style_from_makes_the_style_of_a_map_the_globe_style() {
    use vale_app::document::Target;
    use vale_app::ui::pad::copy_style::{COPY_STYLE_FROM, map_row, map_style_row};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, map) = mapped_pad(dir.path());
    let rivers = h
        .state()
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    let before = rivers_width_in(&h, None);

    // The map style has the old width, and the map has a wider stroke.
    let style = h.state_mut().save_as_map_style(map).unwrap();
    let s = h.state_mut();
    let mut wide = s.doc.map_style(map, rivers).unwrap();
    let mut stroke = wide.style.rules[0].stroke().unwrap();
    stroke.width = before + 1.5;
    wide.style.rules[0].set_stroke(Some(stroke));
    assert!(s.doc.set_map_style(map, rivers, &wide));
    s.touch();
    s.save_waiting().unwrap();
    let (map_name, style_name) = {
        let atlas = &h.state().doc.project.atlas;
        (atlas.maps[0].name.clone(), atlas.map_styles[0].name.clone())
    };

    let s = h.state_mut();
    s.pad.open(Panel::Layers);
    s.pad.layer = Some(LayerRef::Vector(rivers));
    h.run_steps(2);
    scroll_to_control(&mut h, COPY_STYLE_FROM);
    check_controls(&h, "copy style from");
    tap(&mut h, COPY_STYLE_FROM);
    assert_eq!(h.state().pad.page, Some(Page::CopyStyle));
    check_controls(&h, "copy style page");
    // The map style has the globe style, so its row has a check.
    assert_eq!(toggled(&h, &map_row(&map_name)), Some(false));
    assert_eq!(toggled(&h, &map_style_row(&style_name)), Some(true));

    tap(&mut h, &map_row(&map_name));
    assert_eq!(h.state().pad.page, None);
    assert_eq!(rivers_width_in(&h, None), before + 1.5);
    // The maps and the map styles keep their styles.
    assert_eq!(rivers_width_in(&h, Some(Target::Map(map))), before + 1.5);
    assert_eq!(rivers_width_in(&h, Some(Target::Style(style))), before);

    // The copy is one undo step.
    h.state_mut().save_waiting().unwrap();
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rivers_width_in(&h, None), before);
    assert_eq!(rivers_width_in(&h, Some(Target::Map(map))), before + 1.5);
}

#[test]
fn copy_style_from_gives_a_raster_layer_the_look_of_the_map() {
    use vale_store::BlendMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, map) = mapped_pad(dir.path());
    let s = h.state_mut();
    let height = s.add_height();
    s.save_waiting().unwrap();
    let layer = s.doc.project.raster_layer(height).unwrap().id;
    let mut look = s.look(Some(map), layer).unwrap();
    look.opacity = 0.25;
    look.blend = BlendMode::Screen;
    look.display = RasterDisplay::Grey;
    s.set_look(Some(map), layer, look);
    assert_ne!(s.look(None, layer), Some(look));

    s.copy_to_globe_style(vale_app::document::Target::Map(map), layer);
    assert_eq!(s.look(None, layer), Some(look));
    let record = s.doc.project.raster(height).unwrap();
    assert_eq!(record.opacity, 0.25);
    assert_eq!(record.blend, BlendMode::Screen);
    assert_eq!(record.display, RasterDisplay::Grey);
    assert!(!s.differs_from_globe(map, layer));

    s.save_waiting().unwrap();
    s.undo();
    assert_eq!(s.doc.project.raster(height).unwrap().opacity, 1.0);
    assert_eq!(s.look(Some(map), layer), Some(look));
}

/// Gives the first map of a pad one regional frame, and adds a second map,
/// "Isles", with the collection "Travel" as its stack.
fn maps_pad(size: (f32, f32)) -> (Pad, [vale_store::MapId; 2]) {
    let mut h = pad(size);
    let state = h.state_mut();
    let first = state.doc.first_map();
    let spec = state.doc.projection(first);
    let projection = vale_sphere::Projection::new(spec, 6_371_000.0).unwrap();
    let project = &mut state.doc.project;
    let travel = project.add_collection("Travel").unwrap();
    let atlas = &mut project.atlas;
    let mut frame = vale_app::atlas::new_frame(&atlas.pages[0], &atlas.maps[0], &projection);
    frame.shape = vale_store::FrameShape::Rectangle([20.0, 20.0, 180.0, 120.0]);
    frame.center = [10.0, 45.0];
    frame.scale = 20_000_000.0;
    atlas.pages[0].frames = vec![frame];
    let isles = atlas.add_map();
    atlas.map_mut(isles).unwrap().name = "Isles".to_owned();
    assert!(project.set_map_stack(isles, vec![travel]));
    h.run_steps(2);
    (h, [first, isles])
}

#[test]
fn the_maps_side_lists_each_map_and_shows_a_map_on_the_globe() {
    use vale_app::ui::pad::collection::{MAPS_SIDE, map_row};
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, [first, isles]) = maps_pad(size);
        open_panel(&mut h, "Layers");
        open_collection_menu(&mut h);
        tap(&mut h, MAPS_SIDE);
        check_controls(&h, &format!("{what} on the Maps side"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-maps-side");
        }
        let menu = h.state().pad.collections_rect.unwrap();
        let names: Vec<String> = (h.state().doc.project.atlas.maps.iter())
            .map(|m| m.name.clone())
            .collect();
        for name in &names {
            let row = control(&h, &map_row(name)).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(
                row.height() >= 44.0 && menu.contains_rect(row),
                "{what}: {name}"
            );
        }
        assert!(control(&h, CLOSE_MAP).is_none(), "{what}");
        let before = h.state().doc.project.globe_collections().to_vec();

        tap(&mut h, &map_row("Isles"));
        assert_eq!(h.state().globe_map, Some(isles), "{what}");
        let travel = collection_id(&h, "Travel");
        let stack = h.state().doc.project.globe_collections().to_vec();
        assert_eq!(stack.last(), Some(&travel), "{what}");
        // The card shows the name of the map and a close button.
        h.get_by_label("Isles");
        let close = control(&h, CLOSE_MAP).unwrap_or_else(|| panic!("{what}: no close"));
        assert!(close.width() >= 44.0 && close.height() >= 44.0, "{what}");

        tap(&mut h, &map_row(&names[0]));
        assert_eq!(h.state().globe_map, Some(first), "{what}");
        assert!(h.state().globe.extent.is_some(), "{what}");

        // A tap on the map on the globe closes it and puts back the checks.
        tap(&mut h, &map_row(&names[0]));
        assert_eq!(h.state().globe_map, None, "{what}");
        assert!(h.state().globe.extent.is_none(), "{what}");
        assert_eq!(h.state().doc.project.globe_collections(), before, "{what}");
    }
}

#[test]
fn the_close_button_of_the_map_card_puts_back_the_checks() {
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    for size in [BOARDS[0], BOARDS[3], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let (mut h, [_, isles]) = maps_pad(size);
        let stack = h.state().doc.project.globe_collections().to_vec();
        h.state_mut().show_map_on_globe(isles);
        h.run_steps(2);
        check_controls(&h, &format!("{what} with the map card"));
        screenshot::save(&mut h, &format!("pad-map-card-{}", size.0));
        let card = h.state().pad.map_card.unwrap();
        let rects = h.state().pad.rects.unwrap();
        assert!(
            card.top() >= rects.column_top && card.left() >= 0.0,
            "{what}"
        );
        assert!(card.right() <= size.0, "{what}");
        tap(&mut h, CLOSE_MAP);
        assert_eq!(h.state().globe_map, None, "{what}");
        assert!(h.state().pad.map_card.is_none(), "{what}");
        assert_eq!(h.state().doc.project.globe_collections(), stack, "{what}");
    }
}

#[test]
fn a_clear_of_a_check_of_the_map_removes_the_card() {
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    let (mut h, [_, isles]) = maps_pad(BOARDS[0]);
    h.state_mut().show_map_on_globe(isles);
    h.run_steps(2);
    assert!(control(&h, CLOSE_MAP).is_some());
    open_panel(&mut h, "Layers");
    toggle_collection(&mut h, "Travel");
    assert_eq!(h.state().globe_map, None);
    assert!(control(&h, CLOSE_MAP).is_none());
}
