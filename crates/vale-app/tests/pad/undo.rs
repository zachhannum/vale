//! Touch, the pen, undo, and redo.

use crate::*;

#[test]
fn a_finger_hits_each_control_at_the_first_try() {
    let mut h = pad(BOARDS[0]);
    for (name, mode) in [
        ("Lower", Mode::Lower),
        ("Smooth", Mode::Smooth),
        ("Flatten", Mode::Flatten),
        ("Paint", Mode::Paint),
        ("Raise", Mode::Raise),
    ] {
        choose_mode(&mut h, name);
        assert_eq!(h.state().globe.tool, Tool::Brush);
        assert_eq!(h.state().globe.brush.mode, mode);
    }
    choose_mode(&mut h, "Carve");
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);

    for (name, which) in [
        ("Layers", Panel::Layers),
        (select::ATTRIBUTES, Panel::Attributes),
        ("Brush settings", Panel::Brush),
    ] {
        if which == Panel::Brush {
            tap(&mut h, name);
        } else {
            open_panel(&mut h, name);
        }
        assert!(h.state().pad.is_open(which), "{name}");
    }
    // Each panel stays.
    assert!(h.state().pad.is_open(Panel::Layers));

    // A touch at the top of a slider sets its largest value.
    h.state_mut().globe.brush.strength_m = 3000.0;
    h.state_mut().globe.brush.hardness = 0.6;
    for (name, at) in [(STRIP_STRENGTH, 0.0), ("Brush hardness", 1.0)] {
        let rect = control(&h, name).unwrap();
        let (from, to) = if at == 0.0 {
            (rect.center(), rect.center_top())
        } else {
            (rect.center(), rect.right_center())
        };
        drag(&mut h, from, to, None);
    }
    let most = *h.state().globe.brush.strength_limits().end();
    assert_eq!(h.state().globe.brush.strength_m, most);
    assert_eq!(h.state().globe.brush.hardness, 1.0);
    let size = h.state().globe.brush.size_points;
    let rect = control(&h, STRIP_SIZE).unwrap();
    drag(&mut h, rect.center(), rect.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);

    // The Move tool has no context strip, and the Brush panel stays.
    quick_tap(&mut h, "Pan");
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert!(control(&h, "Brush settings").is_none());
    assert!(h.state().pad.is_open(Panel::Brush));

    tap(&mut h, "Atlas");
    assert_eq!(h.state().workspace, Workspace::Atlas);
}

#[test]
fn the_globe_does_not_move_when_you_touch_a_card() {
    for size in BOARDS {
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        let before = h.state().globe.view;
        let screen = h.state().globe.rect;
        if control(&h, "Workspace").is_some() {
            tap(&mut h, "Workspace");
            let menu = h.state().pad.menu_rect.unwrap();
            drag(
                &mut h,
                menu.left_top() + vec2(3.0, 3.0),
                screen.center(),
                None,
            );
            assert_eq!(h.state().globe.view, before, "{size:?}: the menu");
            // A touch outside the menu closes it.
            assert!(h.state().pad.menu);
            tap(&mut h, "Close Layers");
            assert!(!h.state().pad.menu);
            open_panel(&mut h, "Layers");
        }
        // The Move tool has no context strip.
        h.state_mut().globe.tool = Tool::Pan;
        h.run_steps(2);
        for card in cards(&h) {
            for from in [card.center(), card.left_top() + vec2(3.0, 3.0)] {
                let to = screen.center();
                // A finger, and then a pen in the Move tool. Each one turns the globe on the canvas.
                h.state_mut().globe.tool = Tool::Pan;
                drag(&mut h, from, to, None);
                drag(&mut h, from, to, Some(0.5));
                assert_eq!(
                    h.state().globe.view,
                    before,
                    "{size:?}: {card:?} from {from:?}"
                );
            }
        }
        // The same touch on the canvas turns the globe.
        let from = pos2(screen.center().x + 20.0, 250.0);
        drag(&mut h, from, from + vec2(40.0, 30.0), None);
        assert_ne!(h.state().globe.view, before, "{size:?}");
    }
}

#[test]
fn one_finger_turns_the_globe_and_two_fingers_zoom_it() {
    let mut h = pad(BOARDS[0]);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    let c = h.state().globe.rect.center();
    let before = h.state().globe.view;
    drag(&mut h, c, c + vec2(60.0, 0.0), None);
    let turned = h.state().globe.view;
    assert_ne!(turned.rot, before.rot);
    assert_eq!(turned.zoom, before.zoom);

    let finger = |h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2| {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    let (a, b) = (c - vec2(50.0, 0.0), c + vec2(50.0, 0.0));
    finger(&mut h, 1, egui::TouchPhase::Start, a);
    finger(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::Move, a - vec2(50.0, 0.0));
    finger(&mut h, 2, egui::TouchPhase::Move, b + vec2(50.0, 0.0));
    h.step();
    finger(&mut h, 1, egui::TouchPhase::End, a - vec2(50.0, 0.0));
    finger(&mut h, 2, egui::TouchPhase::End, b + vec2(50.0, 0.0));
    h.step();
    assert!(h.state().globe.view.zoom > turned.zoom * 1.5);
}

#[test]
#[ignore = "gpu"]
fn the_pen_paints_on_the_canvas_and_a_panel_stays_open() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    let c = h.state().globe.rect.center();

    // A pen that starts on a card paints nothing.
    for card in cards(&h) {
        drag(&mut h, card.center(), c, Some(0.5));
        settle(&mut h);
        assert!(!h.state().globe.can_undo(), "{card:?}");
    }
    assert!(control(&h, "Undo").is_none());

    let before = h.state().globe.view;
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    assert!(h.state().globe.can_undo());
    assert_eq!(h.state().globe.view, before);
    assert!(h.state().pad.is_open(Panel::Layers));
    assert!(h.state().pad.is_open(Panel::Brush));

    tap(&mut h, "Undo");
    settle(&mut h);
    assert!(!h.state().globe.can_undo());

    // A panel closes with the menu of its tab and with the button that
    // opened it.
    close_panel(&mut h, "Layers");
    assert!(!h.state().pad.is_open(Panel::Layers));
    tap(&mut h, "Brush settings");
    assert!(!h.state().pad.is_open(Panel::Brush));
    toolbox(&mut h);
    toolbox(&mut h);
    assert!(h.state().pad.dock().panes.is_empty());
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_fingers_is_undo_and_a_tap_of_three_fingers_is_redo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    let levels = three_strokes(&mut h);
    let view = h.state().globe.view;
    for level in levels[..3].iter().rev() {
        tap_fingers(&mut h, 2);
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(!h.state().globe.can_undo());
    // One more tap does nothing.
    tap_fingers(&mut h, 2);
    assert_eq!(middle_level(&h), levels[0]);
    for level in &levels[1..] {
        tap_fingers(&mut h, 3);
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "redo");
    }
    assert!(!h.state().globe.can_redo());
    // A tap of one finger does nothing, and no tap moves the globe.
    tap_fingers(&mut h, 1);
    assert_eq!(middle_level(&h), levels[3]);
    assert_eq!(h.state().globe.view, view);
}

#[test]
#[ignore = "gpu"]
fn the_undo_button_and_the_redo_button_work() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    assert!(control(&h, "Undo").is_none() && control(&h, "Redo").is_none());
    let levels = three_strokes(&mut h);
    assert!(control(&h, "Redo").is_none());
    for level in levels[..3].iter().rev() {
        tap(&mut h, "Undo");
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(control(&h, "Undo").is_none());
    for level in &levels[1..] {
        tap(&mut h, "Redo");
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "redo");
    }
    assert!(control(&h, "Redo").is_none());
    // A new stroke removes the redo steps.
    tap(&mut h, "Undo");
    settle(&mut h);
    assert!(control(&h, "Redo").is_some());
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    assert!(control(&h, "Redo").is_none());
}

/// While an undo runs on the thread of the file, the pen does not paint.
/// A test frame does not call `save_tick`, so the undo runs until the test
/// calls it.
#[test]
#[ignore = "gpu"]
fn the_pen_does_not_paint_while_an_undo_runs() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = file_pad(&dir.path().join("project.gpkg"));
    h.state_mut().wait_steps = false;
    let level_at = |h: &Pad, pos: Pos2| {
        let globe = &h.state().globe;
        let first = h.state().doc.project.rasters().first();
        let map = first.and_then(|raster| globe.raster_map(raster.id));
        map.unwrap_or(&globe.map)
            .sample(globe.unproject(pos).unwrap())
    };
    let c = h.state().globe.rect.center();
    // The first stroke makes the height layer.
    let first = c - vec2(0.0, 120.0);
    drag(
        &mut h,
        first - vec2(40.0, 0.0),
        first + vec2(40.0, 0.0),
        Some(0.5),
    );
    settle_and_save(&mut h);
    let level = middle_level(&h);
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle_and_save(&mut h);
    assert!(middle_level(&h) > level);
    let away = c + vec2(0.0, 120.0);
    let level_away = level_at(&h, away);
    h.state_mut().undo();
    assert!(h.state().stepping());
    drag(
        &mut h,
        away - vec2(40.0, 0.0),
        away + vec2(40.0, 0.0),
        Some(0.5),
    );
    for _ in 0..20 {
        h.step();
    }
    assert!(!h.state().globe.busy());
    assert_eq!(level_at(&h, away), level_away);
    while h.state().stepping() {
        h.state_mut().save_tick(false, std::time::Instant::now());
        std::thread::sleep(vale_app::session::STEP_POLL);
    }
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), level);
    assert_eq!(level_at(&h, away), level_away);
    assert!(h.state().can_redo());
}

#[test]
fn a_pen_drag_makes_a_box_and_a_finger_drag_moves_the_view() {
    for view in WORLD_VIEWS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(view, dir.path());
        // The box holds the two points and crosses the line between its
        // vertices.
        let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
        drag(&mut h, from, to, Some(0.5));
        let mut found = selection(&h);
        found.sort_by_key(|f| f.uuid);
        let mut points = [picks.point, picks.second];
        points.sort_by_key(|f| f.uuid);
        assert_eq!(found, points, "{view:?}");
        select_layer(&mut h, picks.line.layer);
        drag(&mut h, from, to, Some(0.5));
        assert_eq!(selection(&h), [picks.line], "{view:?}");
        let before = screen_at(&h, 0.0, 0.0);
        drag(&mut h, from, from + vec2(80.0, 0.0), None);
        assert_ne!(screen_at(&h, 0.0, 0.0), before, "{view:?}");
        assert_eq!(selection(&h), [picks.line], "{view:?}");
    }
}

#[test]
fn a_second_finger_ends_the_stroke_of_the_first_and_zooms() {
    use egui::TouchPhase::{End, Move, Start};
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let zoom = h.state().globe.view.zoom;
    let c = h.state().globe.rect.center();
    finger(&mut h, 1, Start, c - vec2(80.0, 0.0));
    h.step();
    finger(&mut h, 1, Move, c - vec2(40.0, 0.0));
    h.step();
    finger(&mut h, 2, Start, c + vec2(40.0, 0.0));
    h.step();
    finger(&mut h, 1, Move, c - vec2(80.0, 0.0));
    finger(&mut h, 2, Move, c + vec2(80.0, 0.0));
    h.step();
    for id in [1, 2] {
        finger(&mut h, id, End, c);
    }
    h.run_steps(3);
    let features = line_features(&h, lines);
    assert_eq!(features.len(), 1);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "{after}");
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_or_three_fingers_is_undo_or_redo_of_a_finger_stroke() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), None);
    settle(&mut h);
    let level = middle_level(&h);
    assert!(level > before);
    tap_fingers(&mut h, 2);
    settle(&mut h);
    assert_eq!(middle_level(&h), before);
    tap_fingers(&mut h, 3);
    settle(&mut h);
    assert_eq!(middle_level(&h), level);
}

/// Closes a panel with the menu of its tab, or of the title of its pane.
fn close_panel(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::dock_ui::{close_name, move_name, tab_name};
    let tab = tab_name(name);
    let target = if control(h, &tab).is_some() {
        tab
    } else {
        move_name(name)
    };
    long_press(h, &target);
    tap(h, &close_name(name));
}

#[test]
fn a_lifted_card_stays_under_the_finger_while_the_cards_close() {
    use vale_app::ui::pad::collection::{chevron_name, header_name};
    let size = BOARDS[0];
    let mut h = Harness::builder()
        .with_size(vec2(size.0, size.1))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h.state_mut().add_height();
    h.run_steps(2);
    three_cards(&mut h);
    // The springs move, as on a device.
    h.state_mut().headless = false;
    h.run_steps(5);
    let header = control(&h, &header_name("World")).unwrap();
    let start = control(&h, &chevron_name("World", false)).unwrap().top();
    let finger = header.center();
    touch(&mut h, egui::TouchPhase::Start, finger, None);
    for _ in 0..60 {
        h.step();
        if h.state().pad.cards.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.cards.lift.is_some());
    // Each frame of the close keeps the header where it was, until the
    // cards are a list of header rows.
    let mut closing = 0;
    for _ in 0..60 {
        h.step();
        if h.state().pad.cards.stack.lift.is_some() {
            screenshot::save(&mut h, "pad-collection-restack-first");
            break;
        }
        screenshot::save(&mut h, "pad-collection-closing-last");
        let top = control(&h, &chevron_name("World", false)).unwrap().top();
        assert!(
            (top - start).abs() < 1.0,
            "frame {closing}: {top} and {start}"
        );
        closing += 1;
    }
    assert!(closing > 2, "the cards closed in {closing} frames");
    assert!(h.state().pad.cards.stack.lift.is_some());
    touch(&mut h, egui::TouchPhase::End, finger, None);
    h.run_steps(60);
}

#[test]
#[ignore = "gpu"]
fn pen_strokes_while_a_stroke_finishes_do_not_wait() {
    use vale_app::globe::math::lonlat_to_dir;
    let _gpu = one_gpu_test();
    let mut h = hotspot_pad();
    let edits = h.state().globe.edits();
    hotspot_pen_line(&mut h);
    h.step();
    assert!(h.state().globe.finishing().is_some());
    // Three more strokes while the first one works. None of them waits.
    for _ in 0..3 {
        let globe = &mut h.state_mut().globe;
        globe.pen_down();
        for i in 0..10 {
            let sample = vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(f64::from(i), 10.0)),
                flow: 0.8,
                radius: 0.08,
            };
            globe.pen_sample(sample, std::time::Instant::now());
        }
        globe.pen_up();
    }
    assert!(h.state().globe.finishing().is_some());
    settle(&mut h);
    assert_eq!(h.state().globe.edits(), edits + 1);
    // After the work, the pen draws again.
    hotspot_pen_line(&mut h);
    h.step();
    assert!(h.state().globe.busy());
    settle(&mut h);
    assert_eq!(h.state().globe.edits(), edits + 2);
}
