//! The projection tab of a frame.

use crate::*;

fn first_projection(h: &Pad) -> ProjectionSpec {
    let doc = &h.state().doc;
    doc.projection(doc.first_map())
}

#[test]
fn a_change_of_the_projection_shows_in_each_frame_of_the_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).id);
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(inset)
        .unwrap()
        .map = main;
    h.run_steps(2);
    show_tab(&mut h, "Projection");
    assert_eq!(h.state().atlas.tab, FrameTab::Projection);
    let composes = h.state().atlas.composes;
    tap(&mut h, PROJECTION);
    tap(&mut h, ProjectionKind::Mercator.name());
    assert_eq!(first_projection(&h).kind, ProjectionKind::Mercator);
    assert_eq!(h.state().atlas.composes, composes + 2);

    // The projection centers on the place in the middle of the frame.
    let id = frame(&h, 1).id;
    let s = h.state_mut();
    s.doc.project.atlas.frame_mut(id).unwrap().center = [40.0, 20.0];
    h.run_steps(2);
    tap(&mut h, CENTER_ON_FRAME);
    assert_eq!(first_projection(&h).lon0, 40.0);
}

#[test]
fn a_frame_changes_the_projection_of_its_own_map_only() {
    let mut h = inset_pad(BOARDS[0]);
    let source = frame(&h, 0).map;
    let copy = frame(&h, 1).map;
    h.run_steps(2);
    show_tab(&mut h, "Projection");
    tap(&mut h, PROJECTION);
    tap(&mut h, ProjectionKind::Mercator.name());
    let doc = &h.state().doc;
    assert_eq!(doc.projection(copy).kind, ProjectionKind::Mercator);
    assert_ne!(doc.projection(source).kind, ProjectionKind::Mercator);
}

#[test]
fn a_custom_projection_is_saved_in_the_project_and_picked_again() {
    let mut h = inset_pad(BOARDS[0]);
    let map = frame(&h, 1).map;
    show_tab(&mut h, "Projection");
    tap(&mut h, PROJECTION);
    tap(&mut h, ProjectionKind::AlbersEqualArea.name());
    h.run_steps(2);
    assert!(h.state().atlas.preset_name.is_empty());
    h.state_mut().atlas.preset_name = "Home".into();
    h.run_steps(2);
    scroll_to(&mut h, SAVE_PROJECTION);
    tap(&mut h, SAVE_PROJECTION);
    let saved = h.state().doc.projection(map).to_proj();
    assert_eq!(h.state().doc.presets().len(), 1);
    assert_eq!(h.state().doc.presets()[0].projection, saved);

    // Another projection, and then the custom one again.
    tap_projection(&mut h, ProjectionKind::Mercator);
    assert_eq!(h.state().doc.projection(map).kind, ProjectionKind::Mercator);
    scroll_up_to(&mut h, PROJECTION);
    tap(&mut h, PROJECTION);
    scroll_to(&mut h, &custom_row("Home"));
    tap(&mut h, &custom_row("Home"));
    assert_eq!(h.state().doc.projection(map).to_proj(), saved);

    scroll_to(&mut h, DELETE_PROJECTION);
    tap(&mut h, DELETE_PROJECTION);
    assert!(h.state().doc.presets().is_empty());
    assert_eq!(h.state().doc.projection(map).to_proj(), saved);
}

#[test]
fn a_swipe_to_the_left_renames_and_deletes_a_custom_projection() {
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = inset_pad(BOARDS[0]);
    let map = frame(&h, 1).map;
    assert!(h.state_mut().doc.save_preset(map, "Home"));
    assert!(h.state_mut().doc.save_preset(map, "Away"));
    show_tab(&mut h, "Projection");
    tap(&mut h, PROJECTION);
    let presets = |h: &Pad| -> Vec<String> {
        (h.state().doc.presets().iter())
            .map(|p| p.name.clone())
            .collect()
    };

    // A name that another custom projection has does not apply.
    for (text, names) in [("Away", ["Home", "Away"]), ("Coast", ["Coast", "Away"])] {
        let from = presets(&h)[0].clone();
        scroll_to(&mut h, &custom_row(&from));
        swipe_row(&mut h, &custom_row(&from), -120.0);
        tap(&mut h, &format!("{RENAME} {from}"));
        assert!(control(&h, CUSTOM_PROJECTION_NAME).is_some());
        h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text(text.to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(presets(&h), names);
    }

    swipe_row(&mut h, &custom_row("Coast"), -120.0);
    tap(&mut h, "Delete Coast");
    assert_eq!(presets(&h), ["Away"]);
    assert!(control(&h, &custom_row("Coast")).is_none());
}

#[test]
fn the_reason_ends_when_the_projection_tab_closes() {
    let reason = vale_app::region::RegionKind::MidLatitude.reason();
    for leave in [FrameTab::Frame, FrameTab::Layers] {
        let mut h = pad();
        drag_region(&mut h);
        assert!(h.query_by_label(reason).is_some());
        h.state_mut().atlas.tab = leave;
        h.run_steps(3);
        h.state_mut().atlas.tab = FrameTab::Projection;
        h.run_steps(3);
        assert!(h.query_by_label(reason).is_none(), "{leave:?}");
    }
    let mut h = pad();
    drag_region(&mut h);
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    let id = open_page(&h).frames.last().unwrap().id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(id);
    h.run_steps(3);
    assert!(h.query_by_label(reason).is_none());
}

#[test]
fn a_finger_on_a_projection_slider_redraws_the_frame_during_the_drag() {
    for size in BOARDS {
        let mut h = conic_projection_tab(size);
        let inset = frame(&h, 1);
        let before = h.state().doc.projection(inset.map);
        let content = h.state().atlas.frame_content(inset.id);
        assert!(content.is_some(), "{size:?}");
        let at = hold_slider(&mut h, FIRST_PARALLEL, 60.0);
        h.run_steps(2);
        // The finger is still down.
        let during = h.state().doc.projection(inset.map);
        assert!(during.lat1 > before.lat1, "{size:?}");
        assert_eq!(during.lat2, before.lat2, "{size:?}");
        assert_ne!(h.state().atlas.frame_content(inset.id), content, "{size:?}");
        release(&mut h, at, Input::Finger);

        let at = hold_slider(&mut h, CENTER_LONGITUDE, -60.0);
        h.run_steps(2);
        assert!(
            h.state().doc.projection(inset.map).lon0 < before.lon0,
            "{size:?}"
        );
        release(&mut h, at, Input::Finger);
        check_controls(&h, "the Projection tab");
    }
}

#[test]
fn the_tissot_circles_show_while_the_projection_tab_is_open() {
    let mut h = conic_projection_tab(BOARDS[0]);
    let inset = frame(&h, 1);
    assert_eq!(atlas::tissot_frame(h.state()), Some(inset.id));
    let circles = {
        let s = h.state_mut();
        let projection = s.pipeline.projection(&s.doc, inset.map).unwrap();
        vale_app::distortion::tissot_circles(projection, &inset)
    };
    assert!(circles.len() >= 4);
    screenshot::save(&mut h, "pad-atlas-projection");

    scroll_to(&mut h, TISSOT_CIRCLES);
    tap(&mut h, TISSOT_CIRCLES);
    assert_eq!(atlas::tissot_frame(h.state()), None);
    tap(&mut h, TISSOT_CIRCLES);
    assert_eq!(atlas::tissot_frame(h.state()), Some(inset.id));

    show_tab(&mut h, "Frame");
    assert_eq!(atlas::tissot_frame(h.state()), None);
    show_tab(&mut h, "Projection");
    assert_eq!(atlas::tissot_frame(h.state()), Some(inset.id));
}
