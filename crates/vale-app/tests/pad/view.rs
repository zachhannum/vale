//! The view popover and the readout.

use crate::*;

#[test]
fn the_view_popover_switches_the_view_and_the_tool_and_the_panels_stay() {
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, "Lower");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    let panels = h.state().pad.panels.clone();
    assert_eq!(panels.len(), 2);
    for (name, view) in [("Flat", WorldView::Flat), ("Globe", WorldView::Globe)] {
        tap_in_view(&mut h, name);
        let s = h.state();
        assert_eq!(s.globe.world_view, view);
        assert_eq!(toggled(&h, name), Some(true));
        assert_eq!(s.workspace, Workspace::Globe);
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Lower)
        );
        assert_eq!(s.pad.panels, panels);
        // The popover stays open.
        assert!(s.pad.view_menu);
    }
}

#[test]
fn the_view_popover_opens_the_list_of_the_projections_of_the_flat_view() {
    use vale_sphere::ProjectionKind;
    let mut h = pad(BOARDS[0]);
    assert!(control(&h, PROJECTION).is_none());
    choose_mode(&mut h, "Lower");
    tap(&mut h, VIEW);
    assert!(control(&h, PROJECTION).is_none());
    tap(&mut h, "Flat");
    // The popover is above the card of the readout, at its left edge.
    let menu = h.state().pad.view_menu_rect.unwrap();
    let card = h.state().pad.view_rect.unwrap();
    assert_eq!(menu.left(), card.left());
    assert!(menu.bottom() < card.top());
    assert!(menu.contains_rect(control(&h, PROJECTION).unwrap()));

    tap(&mut h, PROJECTION);
    // On a wide screen, the list is at the right of the popover.
    let list = h.state().pad.view_list_rect.unwrap();
    assert!(list.left() > menu.right());
    assert_eq!(list.bottom(), menu.bottom());
    for kind in ProjectionKind::ALL {
        assert!(list.contains_rect(control(&h, kind.name()).unwrap()));
    }
    check_controls(&h, "with the projections");
    tap(&mut h, "Equal Earth");
    let s = h.state();
    assert_eq!(s.globe.flat.spec().kind, ProjectionKind::EqualEarth);
    assert!(s.pad.view_list.is_none() && s.pad.view_list_rect.is_none());
    assert!(s.pad.view_menu);
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Lower)
    );

    // A touch off the list closes it, and the popover stays. The globe
    // has no list.
    tap(&mut h, PROJECTION);
    tap(&mut h, GRATICULE);
    assert!(h.state().pad.view_list.is_none() && h.state().pad.view_menu);
    tap(&mut h, PROJECTION);
    tap(&mut h, "Globe");
    assert!(h.state().pad.view_list.is_none() && control(&h, PROJECTION).is_none());
}

/// Each card of the View popover closes to the popover: by its row on a wide
/// screen, by its first row on a narrow one, and by a touch outside.
#[test]
fn a_card_of_the_view_popover_closes_before_the_popover() {
    use vale_app::ui::pad::{BACK_TO_VIEW, OVERLAY_SETTINGS};
    for (size, back) in [(BOARDS[0], None), (BOARDS[3], Some(BACK_TO_VIEW))] {
        let mut h = pad(size);
        let state = h.state_mut();
        let id = state.add_height();
        assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
        state.globe.preview.rock = true;
        state.globe.world_view = WorldView::Flat;
        h.run_steps(2);
        tap(&mut h, VIEW);
        for row in [PROJECTION, OVERLAY_SETTINGS] {
            let what = format!("{size:?} {row}");
            tap(&mut h, row);
            let card = h.state().pad.view_list_rect.expect(&what);
            if let Some(back) = back {
                assert!(card.contains_rect(control(&h, back).unwrap()), "{what}");
            }
            check_controls(&h, &what);
            screenshot::save(&mut h, &format!("pad-view-card-{row}-{}", size.0));
            tap(&mut h, back.unwrap_or(row));
            assert!(h.state().pad.view_list.is_none(), "{what}");
            assert!(h.state().pad.view_menu_rect.is_some(), "{what}");

            tap(&mut h, row);
            let card = h.state().pad.view_list_rect.expect(&what);
            let outside = pos2(card.center().x, card.bottom() + 6.0);
            drag(&mut h, outside, outside, None);
            h.run_steps(2);
            assert!(h.state().pad.view_list.is_none(), "{what}");
            assert!(h.state().pad.view_menu_rect.is_some(), "{what}");
        }
    }
}

#[test]
fn the_view_popover_has_the_views_and_the_graticule_switch() {
    use vale_app::ui::pad::raster::{self, RIVERS};
    for size in BOARDS {
        let mut h = painted_pad(size);
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let rects = h.state().pad.rects.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            // A compact screen has the View button in the actions card, and
            // no readout card.
            match rects.top_overlay() {
                true => assert!(rects.actions.contains_rect(card), "{what}"),
                false => assert!(rects.readout.unwrap().contains_rect(card), "{what}"),
            }
            // At rest, the card has the View button and no rows.
            assert!(card.contains_rect(control(&h, VIEW).unwrap()), "{what}");
            for name in view_rows() {
                assert!(control(&h, name).is_none(), "{what}: {name}");
            }
            tap(&mut h, VIEW);
            assert_eq!(toggled(&h, VIEW), Some(true), "{what}");
            let menu = h.state().pad.view_menu_rect.unwrap();
            assert!(rects.screen.contains_rect(menu), "{what}");
            // The rows of the flat view show in the flat view only.
            let flat = view == WorldView::Flat;
            for name in view_rows() {
                let shows = !matches!(name, PROJECTION | RECENTER | RESET) || flat;
                if let Some(row) = control(&h, name) {
                    assert!(menu.contains_rect(row), "{what}: {name}");
                } else if name != RECENTER && name != RESET {
                    // Recenter and Reset view are off until the view moves.
                    assert!(!shows, "{what}: no {name}");
                }
                if !shows {
                    assert!(control(&h, name).is_none(), "{what}: {name}");
                }
            }
            check_controls(&h, &format!("{what} with the View popover"));
            let before = h.state().globe.preview.graticule;
            tap(&mut h, GRATICULE);
            assert_eq!(h.state().globe.preview.graticule, !before, "{what}");
            assert_eq!(toggled(&h, GRATICULE), Some(!before), "{what}");
            tap(&mut h, GRATICULE);
            assert_eq!(h.state().globe.preview.graticule, before, "{what}");
            // The segments change the view.
            let other = if flat { "Globe" } else { "Flat" };
            tap(&mut h, other);
            assert_ne!(h.state().globe.world_view, view, "{what}");
            assert_eq!(toggled(&h, other), Some(true), "{what}");
            // A second tap on the View button closes the popover.
            tap(&mut h, VIEW);
            assert!(!h.state().pad.view_menu, "{what}");
            assert!(h.state().pad.view_menu_rect.is_none(), "{what}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
        }

        // The panel of the height layer has the rivers and no graticule.
        open_height(&mut h);
        sheet_up(&mut h);
        let mut rivers = control(&h, RIVERS).is_some();
        for _ in 0..8 {
            if rivers {
                break;
            }
            let card = scroll_part(&h, panel(&h, Panel::Layers).unwrap());
            // A drag up on a row or on the gradient scrolls.
            let inside = |p: &Pos2| p.y > card.top() + 60.0 && p.y < card.bottom() - 10.0;
            let rows = [IMPORT_HEIGHTMAP, EXPORT_LAYER, raster::COLOR_STOPS];
            let points: Vec<Pos2> = rows
                .into_iter()
                .filter_map(|name| control(&h, name))
                .map(|rect| rect.center())
                .collect();
            let from = points
                .into_iter()
                .filter(inside)
                .max_by(|a, b| a.y.total_cmp(&b.y))
                // The margin at the left of the rows scrolls too.
                .unwrap_or(pos2(card.left() + 6.0, card.bottom() - 60.0));
            let to = pos2(from.x, (from.y - 400.0).max(40.0));
            drag(&mut h, from, to, None);
            rivers = control(&h, RIVERS).is_some();
        }
        assert!(rivers, "{size:?}: the panel has no rivers");
    }
}

#[test]
fn the_flat_view_has_rows_that_move_the_center_of_the_projection_and_reset_it() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().globe.world_view = WorldView::Flat;
        h.run_steps(2);
        let rects = h.state().pad.rects.unwrap();
        // The card of the readout is at the lower left of the canvas. A
        // compact screen has the View button in the top row.
        let card = h.state().pad.view_rect.unwrap();
        match rects.readout {
            Some(readout) => assert_eq!(card.left_bottom(), readout.left_bottom(), "{size:?}"),
            None => assert!(
                rects.top_overlay() && rects.actions.contains_rect(card),
                "{size:?}"
            ),
        }
        assert!(!card.intersects(rects.tools), "{size:?}");
        // The middle of the view is the center of the projection, and the
        // view shows the whole map, so the two actions are off.
        tap(&mut h, VIEW);
        assert!(control(&h, PROJECTION).is_some(), "{size:?}");
        assert!(control(&h, RECENTER).is_none() && control(&h, RESET).is_none());

        // A drag moves the map at the first zoom, with no zoom before it.
        tap(&mut h, VIEW);
        let canvas = h.state().globe.rect;
        let from = canvas.center();
        drag(&mut h, from, from + vec2(-60.0, 0.0), None);
        tap(&mut h, VIEW);
        let menu = h.state().pad.view_menu_rect.unwrap();
        let (recenter, reset) = (control(&h, RECENTER).unwrap(), control(&h, RESET).unwrap());
        assert!(menu.contains_rect(recenter) && menu.contains_rect(reset));
        assert_eq!(recenter.top(), control(&h, PROJECTION).unwrap().bottom());
        assert_eq!(reset.top(), recenter.bottom());
        check_controls(&h, &format!("{size:?} with the center rows"));
        tap(&mut h, RECENTER);
        let flat = &h.state().globe.flat;
        assert!(flat.spec().lon0 > 1.0, "{size:?}: {:?}", flat.spec());
        assert!(control(&h, RECENTER).is_none());

        tap(&mut h, RESET);
        let flat = &h.state().globe.flat;
        assert_eq!((flat.spec().lon0, flat.zoom), (0.0, 1.0));
        assert!(control(&h, RESET).is_none());

        // The globe has no such rows.
        h.state_mut().globe.world_view = WorldView::Globe;
        h.run_steps(2);
        assert!(h.state().pad.view_menu, "{size:?}");
        assert!(control(&h, RECENTER).is_none() && control(&h, RESET).is_none());
        assert!(control(&h, PROJECTION).is_none());
    }
}

#[test]
fn the_readout_at_rest_has_the_view_button_and_the_scale_bar_and_no_place() {
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            let mut h = pad(size);
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let rects = h.state().pad.rects.unwrap();
            if rects.top_overlay() {
                // A compact screen has no readout card. The View button is
                // in the actions card, and the scale bar is on the canvas.
                assert_eq!(rects.readout, None, "{what}");
                let view = h.state().pad.view_rect.unwrap();
                assert!(rects.actions.contains_rect(view), "{what}");
                assert_eq!(control(&h, VIEW).unwrap().size(), vec2(44.0, 44.0));
                let scale = h.state().pad.readout_scale.clone();
                assert!(scale.is_some_and(|s| s.ends_with("km")), "{what}");
                assert_eq!(h.state().pad.place_rect, None, "{what}");
                continue;
            }
            let band = rects.readout.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            // One row at the bottom of the band.
            assert_eq!(card.height(), 52.0, "{what}");
            assert_eq!(card.left_bottom(), band.left_bottom(), "{what}");
            let button = control(&h, VIEW).unwrap();
            assert_eq!(button.size(), vec2(44.0, 44.0), "{what}");
            assert!(card.contains_rect(button), "{what}");
            let scale = h.state().pad.readout_scale.clone();
            assert!(scale.is_some_and(|s| s.ends_with("km")), "{what}");
            assert_eq!(h.state().pad.place_rect, None, "{what}");

            // While a finger is down on the canvas, the place shows at the
            // right of the card. A test has no clock, so the place goes when the
            // finger lifts.
            let at = h.state().globe.rect.center() + vec2(30.0, 0.0);
            touch(&mut h, egui::TouchPhase::Start, at, None);
            h.run_steps(2);
            let place = h.state().pad.place_rect.unwrap();
            assert_eq!(place.height(), 34.0, "{what}");
            assert!(place.left() > card.right(), "{what}");
            assert_eq!(place.center().y, card.center().y, "{what}");
            assert!(place.width() < band.width(), "{what}");
            touch(&mut h, egui::TouchPhase::End, at, None);
            h.run_steps(2);
            assert_eq!(h.state().pad.place_rect, None, "{what}");
        }
    }
}

#[test]
fn the_place_shows_the_point_under_a_hovering_pen() {
    let mut h = pad(BOARDS[0]);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
    let hover = |phase, pos: Pos2| PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: 0.0,
        altitude: None,
        azimuth: None,
        height: Some(0.4),
        time: 0.0,
        touch: 0,
    };
    let center = h.state().globe.rect.center();
    queue.push([hover(PenPhase::Hover, center)]);
    h.run_steps(2);
    assert!(h.state().pad.place_rect.is_some());
    let [lon, lat] = h.state().cursor_lonlat.unwrap();
    let first = (lon, lat);
    queue.push([hover(PenPhase::Hover, center + vec2(60.0, 0.0))]);
    h.run_steps(2);
    let [lon, _] = h.state().cursor_lonlat.unwrap();
    assert!(lon > first.0, "{lon} {first:?}");
    // A test has no clock, so the place goes when the hover ends.
    queue.push([hover(PenPhase::HoverEnd, center)]);
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
}

#[test]
fn a_tap_outside_the_view_popover_closes_it() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        tap(&mut h, VIEW);
        assert!(h.state().pad.view_menu, "{size:?}");
        // A tap on the canvas closes it.
        let at = h.state().globe.rect.center() + vec2(0.0, -200.0);
        finger_tap_at(&mut h, at);
        assert!(!h.state().pad.view_menu, "{size:?}");
        assert!(control(&h, GRATICULE).is_none(), "{size:?}");
        // A tap on another card closes it.
        tap(&mut h, VIEW);
        tap(&mut h, PANELS);
        assert!(!h.state().pad.view_menu, "{size:?}");
        h.state_mut().pad.panels_menu = false;
        h.run_steps(2);
        // The Atlas workspace has no popover.
        tap(&mut h, VIEW);
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(3);
        assert!(!h.state().pad.view_menu, "{size:?}");
        assert!(h.state().pad.view_menu_rect.is_none(), "{size:?}");
        h.state_mut().workspace = Workspace::Globe;
        h.run_steps(3);
        assert!(control(&h, GRATICULE).is_none(), "{size:?}");
    }
}

#[test]
fn the_readout_shows_the_place_and_the_elevation() {
    assert_eq!(
        readout_text(Some([24.6, 31.2]), Some("640 m")),
        "24.6°E 31.2°N   640 m"
    );
    assert_eq!(
        readout_text(Some([-70.04, -8.0]), Some("-120 m")),
        "70.0°W 8.0°S   -120 m"
    );
    assert_eq!(readout_text(None, None), "–");
}

#[test]
fn the_style_editor_opens_on_the_globe_and_the_flat_view_and_fits_a_finger() {
    use vale_app::ui::pad::rules::{ADD_RULE, FILL_COLOR, MIN_SCALE, STROKE, STROKE_COLOR};
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            let mut h = pad(size);
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            open_panel(&mut h, "Layers");
            tap(&mut h, "Open Land");
            scroll_to_control(&mut h, ADD_RULE);
            assert!(control(&h, "Default").is_some(), "{what}");
            check_controls(&h, &format!("{what} with the Style section"));
            quick_tap(&mut h, "Default");
            for name in [STROKE, STROKE_COLOR, FILL_COLOR, "Back to Land"] {
                scroll_to_control(&mut h, name);
                assert!(control(&h, name).is_some(), "{what}: {name}");
            }
            check_controls(&h, &format!("{what} on the page of a rule"));
            scroll_to_control(&mut h, FILL_COLOR);
            tap(&mut h, FILL_COLOR);
            check_controls(&h, &format!("{what} with the color picker"));
            close_picker(&mut h);
            scroll_to_control(&mut h, MIN_SCALE);
            tap(&mut h, MIN_SCALE);
            scroll_to_control(&mut h, &format!("{MIN_SCALE} 5"));
            check_controls(&h, &format!("{what} with the keypad"));
        }
    }
}

#[test]
fn the_form_reads_the_darkest_and_the_brightest_level_of_an_image() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        form_with_image(
            &mut h,
            "Custom",
            band_image("levels16.png", 1000, 60000, true),
        );
        let form = h.state().raster_form.clone().unwrap();
        let probe = form.probe().unwrap();
        assert_eq!((probe.levels, probe.image.bits), ((1000, 60000), 16));
        check_controls(&h, &format!("{what} with the levels of an image"));
        for name in [
            raster_form::IMAGE,
            raster_form::DARKEST_VALUE,
            raster_form::BRIGHTEST_VALUE,
        ] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        // Only a height layer from an image has the fit.
        assert!(control(&h, raster_form::ADJUST).is_none(), "{what}");
        // The tap on the image row opens the file picker again.
        tap(&mut h, raster_form::IMAGE);
        assert_eq!(h.state().actions, [Action::RasterImageDialog]);
        h.state_mut().actions.clear();

        // An 8-bit image shows its levels in 8-bit values.
        h.state_mut().run_action(Action::RasterImage(band_image(
            "levels8.png",
            10,
            200,
            false,
        )));
        h.run_steps(2);
        let form = h.state().raster_form.clone().unwrap();
        let probe = form.probe().unwrap();
        assert_eq!((probe.levels, probe.image.bits), ((10 * 257, 200 * 257), 8));
        assert_eq!(raster_form::level_text(probe.levels.0, 8), "10 of 255");
        assert_eq!(raster_form::level_text(1000, 16), "1,000 of 65,535");
    }
}

#[test]
fn on_a_compact_screen_the_scale_bar_and_the_place_are_capsules_below_the_world_menu() {
    let (_, size, safe, camera) = DUO_OUTER[0];
    for (what, mut h) in [
        ("iphone", phone_pad()),
        ("duo", duo_outer(size, safe, camera, false)),
    ] {
        h.state_mut().pad.close(Panel::Layers);
        h.run_steps(3);
        let rects = h.state().pad.rects.unwrap();
        assert!(rects.top_overlay(), "{what}");
        // The capsule of the scale bar is at the left margin, below the
        // World menu, as high as the card of the place.
        // Beside the rail, the left side is on the line of the sheet.
        let scale = h.state().pad.scale_rect.expect(what);
        let left = if what == "duo" { 22.0 } else { 16.0 };
        assert_eq!(scale.left(), left, "{what}");
        assert_eq!(rects.left_margin(), left, "{what}");
        assert_eq!(scale.top(), rects.column_top, "{what}");
        assert!(scale.top() > rects.workspace.bottom(), "{what}");
        assert_eq!(scale.height(), 34.0, "{what}");
        assert!(scale.width() < 200.0, "{what}: {scale:?}");
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        // While a finger is down, the place is a capsule below it.
        let at = h.state().globe.rect.center() + vec2(30.0, 0.0);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.run_steps(2);
        let place = h.state().pad.place_rect.expect(what);
        assert_eq!(place.left(), scale.left(), "{what}");
        assert_eq!(place.top(), scale.bottom() + 6.0, "{what}");
        assert_eq!(place.height(), 34.0, "{what}");
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(2);
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        // A sheet at its full height covers both capsules, also while a
        // finger is down on the canvas.
        h.state_mut().pad.open(Panel::Layers);
        h.run_steps(3);
        sheet_up(&mut h);
        let sheet = h.state().pad.rects.unwrap().sheet.expect(what);
        assert!(sheet.intersects(scale), "{what}");
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.run_steps(2);
        assert_eq!(h.state().pad.scale_rect, None, "{what}");
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(2);
    }
}

#[test]
fn the_readout_is_one_card_with_the_view_button_and_the_scale_bar() {
    for size in BOARDS.into_iter().chain([(393.0, 852.0)]) {
        for view in WORLD_VIEWS {
            let mut h = pad(size);
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            let center = h.state().globe.rect.center();
            h.event(egui::Event::PointerMoved(center));
            h.run_steps(2);
            assert!(h.state().pad.readout_scale.is_some(), "{what}");
            let rects = h.state().pad.rects.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            let button = control(&h, VIEW).unwrap();
            if rects.top_overlay() {
                // A compact screen has no readout card. The View button is
                // in the actions card, and the scale bar is on the canvas.
                assert_eq!(rects.readout, None, "{what}");
                assert!(rects.actions.contains_rect(card), "{what}");
                assert_eq!(button, card, "{what}");
                check_controls(&h, &what);
                continue;
            }
            let band = rects.readout.unwrap();
            assert!(band.contains_rect(card), "{what}");
            assert_eq!(card.left_bottom(), band.left_bottom(), "{what}");
            assert_eq!(card.height(), 52.0, "{what}");
            assert_eq!(button.min, card.min + vec2(4.0, 4.0), "{what}");
            // The scale bar is at the right of the button.
            assert!(card.right() >= button.right() + 60.0, "{what}");
            check_controls(&h, &what);
        }
    }
}

#[test]
fn the_readout_shows_the_place_and_a_scale_bar_with_a_round_distance() {
    for size in BOARDS {
        let mut h = pad(size);
        let what = format!("{size:?}");
        // A pointer over the globe gives the place.
        let center = h.state().globe.rect.center();
        h.event(egui::Event::PointerMoved(center));
        h.run_steps(2);
        let place = readout_line(h.state());
        assert!(place.contains('°') && place != "–", "{what}: {place}");
        let label = h.state().pad.readout_scale.clone().expect("a scale bar");
        let (value, unit) = label.split_once(' ').unwrap();
        assert!(["km", "m"].contains(&unit), "{what}: {label}");
        let value: f64 = value.parse().unwrap();
        let lead = value / 10f64.powf(value.log10().floor());
        assert!(
            [1.0, 2.0, 5.0].iter().any(|r| (lead - r).abs() < 1e-9),
            "{what}: {label}"
        );
        // A closer view has a shorter distance.
        h.state_mut().globe.view.zoom *= 4.0;
        h.run_steps(2);
        let closer = h.state().pad.readout_scale.clone().unwrap();
        assert_ne!(closer, label, "{what}");
        // Miles in the imperial units.
        h.state_mut().doc.project.world.units = Units::Imperial;
        h.run_steps(2);
        let miles = h.state().pad.readout_scale.clone().unwrap();
        assert!(
            miles.ends_with(" mi") || miles.ends_with(" ft"),
            "{what}: {miles}"
        );
        // The readout is at the lower left of the canvas, below the tool
        // column.
        // A compact screen has the scale bar on the canvas, and no readout
        // card.
        let r = h.state().pad.rects.unwrap();
        match r.top_overlay() {
            true => assert_eq!(r.readout, None, "{what}"),
            false => {
                let readout = r.readout.unwrap();
                assert_eq!(readout.left(), r.tools.left(), "{what}");
                assert_eq!(readout.bottom(), size.1 - 20.0 - 8.0, "{what}");
            }
        }
    }
}

#[test]
fn the_workspace_switch_has_icons_and_a_hold_names_them() {
    use vale_app::ui::pad::flyout::Place;
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        let what = format!("{size:?}");
        for name in ["World", "Atlas"] {
            let button = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert_eq!(button.size(), vec2(44.0, 44.0), "{what}: {name}");
        }
        assert_eq!(toggled(&h, "World"), Some(true), "{what}");
        // A hold shows the name below the button.
        let pos = control(&h, "Atlas").unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, pos, None);
        let mut steps = 0;
        while h.state().pad.flyouts.tip.is_none() && steps < 120 {
            h.step();
            steps += 1;
        }
        let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
        assert_eq!((tip.name.as_str(), tip.place), ("Atlas", Place::Below));
        let card = h.state().pad.flyouts.tip_rect.unwrap();
        assert!(
            card.top() > control(&h, "Atlas").unwrap().bottom(),
            "{what}"
        );
        touch(&mut h, egui::TouchPhase::End, pos, None);
        h.run_steps(3);
        assert_eq!(h.state().pad.flyouts.tip, None, "{what}");
        // A tap switches the workspace.
        tap(&mut h, "Atlas");
        assert_eq!(h.state().workspace, Workspace::Atlas, "{what}");
        assert_eq!(toggled(&h, "Atlas"), Some(true), "{what}");
        tap(&mut h, "World");
        assert_eq!(h.state().workspace, Workspace::Globe, "{what}");
    }
}
