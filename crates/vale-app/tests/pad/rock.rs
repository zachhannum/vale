//! The rock layers of a height layer: the row of the panel and its page.

use vale_app::memory;
use vale_app::settings::Feature;
use vale_app::ui::NO_ROCK_MEMORY;
use vale_app::ui::pad::height_range::TOO_LARGE;
use vale_app::ui::pad::rock::{APPLY, DETAILS, REMOVES, REMOVES_FOR_GOOD, ROCK_LAYERS};
use vale_app::ui::pad::{OVERLAY_OPACITY, OVERLAY_SETTINGS, PLAIN_ROCK, ROCK_OVERLAY, ViewList};
use vale_app::ui::section::{HARD, SOFT};
use vale_terrain::RockRule;

use crate::*;

fn shows(h: &Pad, text: &str) -> bool {
    painted_texts(h).iter().any(|(t, _)| t == text)
}

/// The tests of the rock layers with a project file in `dir`: a height layer
/// with some ground, and the panel of the layer.
fn rock_pad(size: (f32, f32), dir: &std::path::Path) -> (Pad, RasterId) {
    let mut h = empty_pad(size);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.join("w.gpkg"), &mut state.doc).unwrap());
    let id = state.add_height();
    let map = &mut state.globe.map;
    for i in 0..64 * 64 {
        let level = Elevation::default().level(200.0 + 40.0 * (i % 64) as f64);
        map.set(0, i % 64, i / 64, level);
    }
    state.save_waiting().unwrap();
    h.run_steps(2);
    assert_eq!(open_height(&mut h), id);
    (h, id)
}

fn experiment(h: &mut Pad, on: bool) {
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockLayers, on).unwrap();
    h.run_steps(2);
}

#[test]
fn the_page_of_the_rock_layers_turns_them_on_changes_the_detail_and_turns_them_off() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, id) = rock_pad(size, dir.path());
        assert!(control(&h, ROCK_LAYERS).is_none(), "{what}");
        experiment(&mut h, true);
        scroll_to(&mut h, ROCK_LAYERS);
        screenshot::save(&mut h, &format!("pad-rock-row-{}", size.0));
        tap(&mut h, ROCK_LAYERS);
        assert_eq!(h.state().pad.page, Some(Page::Rock), "{what}");
        for name in DETAILS {
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            assert!(rect.height() >= 44.0, "{what}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{what} with the page of the rock layers"));
        assert!(disabled(&h, APPLY), "{what}");

        // A tap on a choice changes nothing before Apply.
        tap(&mut h, DETAILS[2]);
        assert_eq!(h.state().rock_detail(id), None, "{what}");
        tap(&mut h, APPLY);
        assert_eq!(h.state().rock_detail(id), Some(2), "{what}");
        assert!(disabled(&h, APPLY), "{what}");
        tap(&mut h, DETAILS[1]);
        tap(&mut h, APPLY);
        assert_eq!(h.state().rock_detail(id), Some(4), "{what}");

        // Off warns first.
        assert!(!shows(&h, REMOVES), "{what}");
        tap(&mut h, DETAILS[0]);
        assert!(shows(&h, REMOVES), "{what}");
        check_controls(&h, &format!("{what} with the warning"));
        screenshot::save(&mut h, &format!("pad-rock-off-{}", size.0));
        tap(&mut h, APPLY);
        assert_eq!(h.state().rock_detail(id), None, "{what}");

        // The page follows an undo.
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(h.state().rock_detail(id), Some(4), "{what}");
        assert!(disabled(&h, APPLY) && !shows(&h, REMOVES), "{what}");
    }
}

#[test]
fn a_layer_with_rock_has_the_row_with_the_experiment_off() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, id) = rock_pad(BOARDS[0], dir.path());
    let state = h.state_mut();
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    h.run_steps(2);
    assert!(!h.state().settings.feature(Feature::RockLayers));
    scroll_to(&mut h, ROCK_LAYERS);
    assert!(shows(&h, DETAILS[3]));
    tap(&mut h, ROCK_LAYERS);
    tap(&mut h, DETAILS[0]);
    tap(&mut h, APPLY);
    // Without rock, the setting goes away.
    h.run_steps(2);
    assert_eq!(h.state().pad.page, None);
    assert!(control(&h, ROCK_LAYERS).is_none());
}

#[test]
fn the_page_of_the_rock_layers_warns_of_a_change_with_no_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, id) = rock_pad(BOARDS[3], dir.path());
    let state = h.state_mut();
    assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
    let map = &mut state.globe.map;
    map.begin_stroke_with(RockRule::New, 1, 0.003);
    for i in 0..64 * 64 {
        map.set(1, i % 64, i / 64, Elevation::default().level(900.0));
    }
    assert!(map.end_stroke());
    state.save_waiting().unwrap();
    state.session.as_mut().unwrap().set_undo_limit(10);
    h.run_steps(2);
    scroll_to(&mut h, ROCK_LAYERS);
    tap(&mut h, ROCK_LAYERS);
    tap(&mut h, DETAILS[1]);
    assert!(shows(&h, TOO_LARGE));
    tap(&mut h, DETAILS[0]);
    assert!(shows(&h, REMOVES_FOR_GOOD));
    screenshot::save(&mut h, "pad-rock-off-for-good");
}

#[test]
fn the_page_of_the_rock_layers_shows_why_they_do_not_fit() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, id) = rock_pad(BOARDS[0], dir.path());
    experiment(&mut h, true);
    scroll_to(&mut h, ROCK_LAYERS);
    tap(&mut h, ROCK_LAYERS);
    tap(&mut h, DETAILS[3]);
    memory::set_test_available(Some(memory::RESERVE));
    tap(&mut h, APPLY);
    memory::set_test_available(None);
    assert_eq!(h.state().rock_detail(id), None);
    assert!(shows(&h, NO_ROCK_MEMORY));
    screenshot::save(&mut h, "pad-rock-memory");
    tap(&mut h, DETAILS[1]);
    assert!(!shows(&h, NO_ROCK_MEMORY));
}

#[test]
fn the_view_popover_shows_and_hides_the_rock_overlay() {
    for size in [BOARDS[0], BOARDS[3]] {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, id) = rock_pad(size, dir.path());
        tap(&mut h, VIEW);
        assert!(control(&h, ROCK_OVERLAY).is_none(), "{size:?}");
        let state = h.state_mut();
        assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
        h.run_steps(2);
        assert_eq!(toggled(&h, ROCK_OVERLAY), Some(false), "{size:?}");
        let menu = h.state().pad.view_menu_rect.unwrap();
        assert!(menu.contains_rect(control(&h, ROCK_OVERLAY).unwrap()));
        check_controls(&h, &format!("{size:?} with the rock overlay"));
        tap(&mut h, ROCK_OVERLAY);
        assert_eq!(toggled(&h, ROCK_OVERLAY), Some(true), "{size:?}");
        assert!(h.state().globe.rock_overlay(), "{size:?}");
        for name in [SOFT, HARD] {
            assert!(shows(&h, name), "{size:?}: {name}");
        }
        screenshot::save(&mut h, &format!("pad-rock-overlay-{}", size.0));
        tap(&mut h, ROCK_OVERLAY);
        assert!(!h.state().globe.rock_overlay(), "{size:?}");
        assert!(!shows(&h, SOFT), "{size:?}");
        assert!(control(&h, OVERLAY_SETTINGS).is_none(), "{size:?}");
    }
}

#[test]
fn the_overlay_settings_have_a_card_of_their_own() {
    // The card is beside the popover on a wide screen, and in its place on
    // a narrow one.
    for (size, beside) in [(BOARDS[0], true), (BOARDS[3], false)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, id) = rock_pad(size, dir.path());
        assert_eq!(h.state_mut().set_rock_detail(id, Some(2)), Ok(true));
        h.state_mut().globe.preview.rock = true;
        tap(&mut h, VIEW);
        assert!(control(&h, OVERLAY_OPACITY).is_none(), "{size:?}");
        assert!(control(&h, PLAIN_ROCK).is_none(), "{size:?}");
        tap(&mut h, OVERLAY_SETTINGS);
        assert_eq!(h.state().pad.view_list, Some(ViewList::Overlay));
        assert_eq!(h.state().pad.view_menu_rect.is_some(), beside, "{size:?}");
        let card = h.state().pad.view_list_rect.unwrap();
        for name in [OVERLAY_OPACITY, PLAIN_ROCK] {
            let rect = control(&h, name).unwrap();
            assert!(card.contains_rect(rect), "{size:?}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{size:?} with the overlay settings"));
        tap(&mut h, PLAIN_ROCK);
        assert!(h.state().globe.preview.rock_look.plain, "{size:?}");
        let track = control(&h, OVERLAY_OPACITY).unwrap();
        drag(&mut h, track.center(), track.right_center(), None);
        h.run_steps(2);
        assert_eq!(h.state().globe.preview.rock_look.opacity, 1.0, "{size:?}");
        screenshot::save(&mut h, &format!("pad-overlay-settings-{}", size.0));
        // The card closes with the overlay.
        h.state_mut().globe.preview.rock = false;
        h.run_steps(2);
        assert_eq!(h.state().pad.view_list, None, "{size:?}");
    }
}
