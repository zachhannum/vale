//! The world menu and the world form.

use vale_app::build_info::BuildInfo;
use vale_app::ui::about;

use crate::*;

#[test]
fn the_brush_size_uses_the_radius_and_the_units_of_the_world() {
    let mut h = pad(BOARDS[0]);
    let km = |h: &Pad| {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let earth = km(&h);
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} km", three_significant(earth))
    );

    // The brush covers the same angle on a small world, and thus less ground.
    h.state_mut().doc.set_radius_km(200.0);
    h.run_steps(2);
    let small = km(&h);
    assert!((small - earth * 200.0 / 6371.0).abs() < 1e-9);
    assert_eq!(h.state().globe.world_km, 200.0);
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} km", three_significant(small))
    );

    // The slider reaches the same angles on each world.
    let globe = &h.state().globe;
    let range = globe.brush.radius_km_range(globe.radius(), 200.0);
    let earth_range = globe.brush.radius_km_range(globe.radius(), 6371.0);
    assert!((range.end() / earth_range.end() - 200.0 / 6371.0).abs() < 1e-12);

    h.state_mut().doc.project.world.units = Units::Imperial;
    h.run_steps(2);
    let miles = small / 1.609_344;
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} mi", three_significant(miles))
    );
}

#[test]
#[ignore = "gpu"]
fn a_new_world_has_an_empty_heightmap_on_the_gpu() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    let levels = three_strokes(&mut h);
    assert!(h.state().has_raster() && h.state().globe.can_undo());

    h.state_mut().run_action(Action::NewWorld(World::default()));
    h.run_steps(3);
    assert!(!h.state().has_raster() && !h.state().globe.can_undo());
    assert_eq!(middle_level(&h), levels[0]);
    // A stroke on a height layer of the new world starts from the base
    // level and not from the old ground.
    h.state_mut().add_height();
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    let level = middle_level(&h);
    assert!(
        levels[0] < level && level < levels[2],
        "{level} of {levels:?}"
    );
}

#[test]
fn the_menu_of_the_worlds_opens_another_world() {
    for size in BOARDS {
        let dir = tempfile::tempdir().unwrap();
        let earth = dir.path().join("Earth.gpkg");
        let mut h = painted_pad(size);
        let state = h.state_mut();
        state.projects = Locations::single(dir.path());
        state.session = Some(Session::open(&earth, &mut state.doc).unwrap());
        let layers = state.doc.project.layers().len();
        let world = World {
            name: "Pebble".to_string(),
            radius_km: 200.0,
            units: Units::Metric,
            ..World::default()
        };
        state.run_action(Action::NewWorld(world));
        assert!(!state.has_raster());
        h.run_steps(2);

        // The menu lists the two worlds, and the open world is not a new row.
        open_worlds(&mut h);
        let menu = h.state().pad.worlds_rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(
            screen.shrink(16.0).contains_rect(menu),
            "{size:?}: {menu:?}"
        );
        let rows = ["Pebble", "Earth (sample)", NEW_WORLD, WORLD_PROPERTIES];
        let tops = rows.map(|name| {
            let row = control(&h, name).unwrap_or_else(|| panic!("{size:?}: no {name}"));
            assert!(menu.contains_rect(row) && row.height() >= 44.0, "{name}");
            row.top()
        });
        assert!(tops.is_sorted(), "{size:?}: {tops:?}");

        tap(&mut h, "Earth (sample)");
        assert!(h.state().pad.worlds.is_none());
        let actions = std::mem::take(&mut h.state_mut().actions);
        assert_eq!(actions, [Action::OpenWorld(earth.clone())]);
        h.state_mut().run_action(actions[0].clone());
        h.run_steps(2);
        let state = h.state();
        assert_eq!(state.doc.project.world.name, "Earth (sample)");
        assert_eq!(state.doc.project.layers().len(), layers);
        assert!(state.has_raster(), "{size:?}");
        assert_eq!(state.session.as_ref().unwrap().path(), earth);

        // A touch off the menu closes it.
        open_worlds(&mut h);
        let off = h.state().globe.rect.right_bottom() - vec2(30.0, 120.0);
        touch(&mut h, egui::TouchPhase::Start, off, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, off, None);
        h.run_steps(2);
        assert!(h.state().pad.worlds.is_none(), "{size:?}");
    }
}

#[test]
fn the_menu_of_the_worlds_fits_on_each_screen_of_the_duo() {
    let inner = DUO_INNER.map(|(pose, size, safe)| (pose, size, safe, None));
    let outer = DUO_OUTER.map(|(pose, size, safe, camera)| (pose, size, safe, Some(camera)));
    for (pose, size, safe, camera) in inner.into_iter().chain(outer) {
        for worlds in [1, 5, 12] {
            let what = format!("{pose} {size:?}, {worlds} worlds");
            let dir = tempfile::tempdir().unwrap();
            let mut h = match camera {
                Some(camera) => duo_outer(size, safe, camera, false),
                None => duo_inner(size, safe, false),
            };
            let state = h.state_mut();
            state.projects = Locations::single(dir.path());
            for i in 0..worlds {
                state.run_action(Action::NewWorld(World {
                    name: format!("World {i}"),
                    ..World::default()
                }));
            }
            h.run_steps(2);
            open_worlds(&mut h);
            h.run_steps(5);
            screenshot::save(&mut h, &format!("worlds-{pose}-{}-{worlds}", size.0));
            let menu = h.state().pad.worlds_rect.unwrap();
            let rects = h.state().pad.rects.unwrap();
            assert!(
                menu.bottom() <= rects.panel_bottom + 0.5,
                "{what}: {menu:?}"
            );
            assert!(rects.screen.contains_rect(menu), "{what}: {menu:?}");

            // The open world is the first row, and each row of a world is
            // whole at the start.
            let row = |name: String| control(&h, &name);
            let first = row(format!("World {}", worlds - 1)).expect(&what);
            let shown = (0..worlds).filter_map(|i| row(format!("World {i}")));
            let shown: Vec<Rect> = shown.collect();
            assert!((worlds.min(2)..=8).contains(&shown.len()), "{what}");
            for rect in &shown {
                assert!(menu.contains_rect(*rect), "{what}: {rect:?}");
                assert!(first.top() <= rect.top(), "{what}");
            }

            // A drag on the commands brings the last row into the menu.
            for _ in 0..4 {
                let low = menu.center_bottom() - vec2(0.0, 30.0);
                drag(&mut h, low, low - vec2(0.0, 90.0), None);
                h.run_steps(5);
            }
            let last = control(&h, about::TITLE).unwrap_or_else(|| panic!("{what}: no last row"));
            assert!(menu.contains_rect(last), "{what}: {last:?} {menu:?}");
            tap(&mut h, about::TITLE);
            assert!(h.state().about, "{what}");
        }
    }
}

#[test]
fn the_world_form_makes_a_new_world_with_a_small_radius() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        let earth = brush_size_text(h.state());
        open_worlds(&mut h);
        tap(&mut h, WORLD_PROPERTIES);
        assert!(h.state().pad.worlds.is_none());
        let form = h.state().world_form.clone().unwrap();
        assert_eq!(form.mode, FormMode::Properties);
        assert_eq!(
            (form.name.as_str(), form.radius.as_str()),
            ("Earth (sample)", "6371")
        );
        check_form(&h, &format!("{size:?} properties"));

        tap(&mut h, "Close World");
        assert!(h.state().world_form.is_none());
        open_worlds(&mut h);
        tap(&mut h, NEW_WORLD);
        assert_eq!(h.state().world_form.as_ref().unwrap().mode, FormMode::New);
        check_form(&h, &format!("{size:?} new"));
        drag_radius(&mut h, 1737.4);
        assert_eq!(h.state().world_form.as_ref().unwrap().radius, "1737.4");
        type_text(&mut h, NAME, "Pebble");
        type_text(&mut h, "Radius (km)", "200");
        let form = h.state().world_form.as_ref().unwrap();
        assert_eq!(form.radius_km(), Some(200.0), "{size:?}: {:?}", form.radius);
        assert_eq!(form.preset(), None);

        tap(&mut h, CREATE);
        assert!(h.state().world_form.is_none());
        let world = World {
            name: "Pebble".to_string(),
            radius_km: 200.0,
            units: Units::Metric,
            ..World::default()
        };
        let actions = std::mem::take(&mut h.state_mut().actions);
        assert_eq!(actions, [Action::NewWorld(world.clone())]);
        h.state_mut().run_action(actions[0].clone());
        h.run_steps(2);

        let state = h.state();
        assert_eq!(state.doc.project.world, world);
        assert!(state.doc.project.layers().is_empty());
        assert!(state.doc.project.rasters().is_empty());
        assert!(!state.has_raster() && !state.globe.can_undo());
        // The brush has the same size on the screen, and less ground under it.
        let km = state.globe.brush.radius_km(state.globe.radius(), 200.0);
        assert_eq!(
            brush_size_text(state),
            format!("{} km", three_significant(km))
        );
        assert_ne!(brush_size_text(state), earth);
        assert_eq!(state.globe.world_km, 200.0);

        // The menu of the worlds also opens the form of a new world, and
        // the first form of an app with no project does not close.
        open_worlds(&mut h);
        tap(&mut h, NEW_WORLD);
        let form = h.state_mut().world_form.as_mut().unwrap();
        assert_eq!(form.mode, FormMode::New);
        form.required = true;
        h.run_steps(2);
        tap(&mut h, "Close New world");
        assert!(h.state().world_form.is_some(), "{size:?}");
        tap(&mut h, CREATE);
        assert_eq!(h.state().actions.len(), 1, "{size:?}");
    }
}

#[test]
fn the_properties_of_the_world_apply_at_once_and_a_touch_does_not_reach_the_canvas() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().world_form = Some(WorldForm::properties(&World::default()));
    h.run_steps(2);
    let view = h.state().globe.view;
    let layers = h.state().doc.project.layers().to_vec();
    drag(&mut h, pos2(900.0, 600.0), pos2(700.0, 500.0), None);
    assert!(h.state().globe.view == view);

    drag_radius(&mut h, 3389.5);
    tap(&mut h, "Miles");
    let world = &h.state().doc.project.world;
    assert_eq!((world.radius_km, world.units), (3389.5, Units::Imperial));
    assert_eq!(h.state().world_form.as_ref().unwrap().radius, "2106.1");
    // The change of the units keeps the radius.
    tap(&mut h, "Kilometers");
    assert_eq!(h.state().doc.project.world.radius_km, 3389.5);
    // A radius that is too small does not go to the world.
    type_text(&mut h, "Radius (km)", "5");
    assert_eq!(h.state().doc.project.world.radius_km, 3389.5);
    assert!(h.query_by_label_contains("From 100 to 100000 km").is_some());
    type_text(&mut h, "Radius (km)", "500");
    assert_eq!(h.state().doc.project.world.radius_km, 500.0);
    assert_eq!(h.state().doc.project.layers(), layers);
    tap(&mut h, "Close World");
    assert!(h.state().world_form.is_none());
}

#[test]
fn a_new_world_opens_the_layers_panel_with_its_empty_state() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        h.state_mut().pad.close(Panel::Layers);
        h.run_steps(2);
        assert!(!h.state().pad.shows(Panel::Layers), "{size:?}");

        h.state_mut().run_action(Action::NewWorld(World::default()));
        h.run_steps(3);
        assert!(h.state().pad.shows(Panel::Layers), "{size:?}");
        assert!(h.state().doc.project.layers().is_empty());
        assert!(control(&h, ADD_HEIGHT).is_some(), "{size:?}");
        screenshot::save(&mut h, &format!("pad-new-world-{}", size.0));

        tap(&mut h, ADD_HEIGHT);
        let form = h.state().raster_form.as_ref().expect("no raster form");
        assert!(form.height(), "{size:?}");
    }
}

#[test]
fn the_about_card_shares_the_log_and_shows_the_files_on_android() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().set_android_host();
        h.state_mut().about = true;
        h.run_steps(3);
        assert!(control(&h, about::SHOW_LOG).is_none(), "{size:?}");
        tap(&mut h, about::SHARE_LOG);
        let share = control(&h, about::SHARE_LOG).unwrap();
        assert_eq!(h.state().actions.last(), Some(&Action::ShareLog(share)));
        tap(&mut h, about::SHOW_FILES);
        assert_eq!(h.state().actions.last(), Some(&Action::ShowFiles));
    }
}

#[test]
fn the_world_menu_opens_the_about_card() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().share_exports = true;
        open_worlds(&mut h);
        tap(&mut h, about::TITLE);
        assert!(h.state().pad.worlds.is_none());
        assert!(h.state().about, "{size:?}");
        let info = BuildInfo::current();
        let texts: Vec<String> = painted_texts(&h).into_iter().map(|(t, _)| t).collect();
        for text in [&info.version, &info.build, &info.commit] {
            assert!(texts.contains(text), "{size:?}: {text} {texts:?}");
        }
        for name in [about::COPY_VERSION, about::SHARE_LOG] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        assert!(control(&h, about::SHOW_LOG).is_none());

        tap(&mut h, about::COPY_VERSION);
        assert_eq!(vale_app::clipboard::get(), Some(info.line()));
        tap(&mut h, about::SHARE_LOG);
        let share = control(&h, about::SHARE_LOG).unwrap();
        assert_eq!(h.state().actions.last(), Some(&Action::ShareLog(share)));

        tap(&mut h, &format!("Close {}", about::TITLE));
        assert!(!h.state().about, "{size:?}");
    }
}
