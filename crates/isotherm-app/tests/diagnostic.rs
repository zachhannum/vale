//! The diagnostic climate in the app, with no GPU: it is the climate of a
//! planet that it applies to, it follows the settings, and the run is only
//! for the other planets.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    CAPSULE_TEXT, DIM, GLOBAL_MEAN, IsothermApp, Layout, NEEDS_RUN, Panel, RUN, RUN_CLIMATE,
    TIME_MODEL, TIME_PER_YEAR,
};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_app::run::CapsuleState;
use isotherm_store::WorldFile;

/// The face size of the grid of the tests.
const GRID: usize = 8;

fn app_with(layout: Layout, edit: impl FnOnce(&mut isotherm_world::Planet)) -> IsothermApp {
    let mut doc = Document::sample().unwrap();
    edit(&mut doc.world.planet);
    let mut app = IsothermApp::new(doc, layout);
    app.grid = GRID;
    app.diag.enabled = true;
    app
}

fn app(layout: Layout) -> IsothermApp {
    app_with(layout, |_| {})
}

/// The texts that the last frame painted.
fn painted(h: &egui_kittest::Harness<'_, IsothermApp>) -> Vec<String> {
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Changes the CO₂ as one undo step.
fn set_co2(app: &mut IsothermApp, ppm: f64) {
    app.edited();
    let old = app.doc.world.planet.clone();
    app.doc.world.planet.atmosphere.co2_ppm = ppm;
    app.doc.save_planet(&old).unwrap();
}

/// The sizes of the iPad, the desktop, and the compact layout.
const LAYOUTS: [((f32, f32), Layout); 3] = [
    ((1194.0, 834.0), Layout::Pad),
    ((1440.0, 900.0), Layout::Desktop),
    ((393.0, 852.0), Layout::Pad),
];

#[test]
fn the_world_shows_the_climate_with_no_capsule_in_each_layout() {
    for (size, layout) in LAYOUTS {
        let mut h = harness_with(size, app(layout));
        h.run_steps(2);
        let app = h.state();
        assert!(app.maps().is_some(), "{size:?}");
        assert_eq!(app.capsule(), CapsuleState::Ready, "{size:?}");
        assert!(!app.dimmed(), "{size:?}");
        assert!(!app.cards.iter().any(|(id, _)| *id == DIM), "{size:?}");
        assert!(
            !app.cards.iter().any(|(id, _)| *id == "capsule"),
            "{size:?}"
        );
        assert!(!app.cards.iter().any(|(id, _)| *id == CAPSULE_TEXT));
        for label in [RUN_CLIMATE, RUN, "Diagnostic", "Diagnostic climate"] {
            assert!(h.query_by_label(label).is_none(), "{label} at {size:?}");
        }
    }
}

#[test]
fn the_run_panel_of_the_climate_has_no_run() {
    for (size, layout) in LAYOUTS {
        let mut app = app(layout);
        app.update_run();
        app.open_panel(Panel::Model);
        let mut h = harness_with(size, app);
        h.run_steps(2);
        let texts = painted(&h);
        assert!(texts.iter().any(|t| t == GLOBAL_MEAN), "{size:?}");
        assert!(!texts.iter().any(|t| t == TIME_PER_YEAR), "{size:?}");
        for label in [TIME_MODEL, NEEDS_RUN] {
            assert!(h.query_by_label(label).is_none(), "{label} at {size:?}");
        }
        assert!(!h.state().has_run());
    }
}

#[test]
fn a_change_computes_again_and_an_undo_shows_the_kept_result_at_once() {
    // The undo log is in the world file.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = Document::sample().unwrap().world;
    WorldFile::create(&path, &world, "").unwrap();
    let mut app = IsothermApp::new(Document::open(&path).unwrap(), Layout::Pad);
    app.grid = GRID;
    app.diag.enabled = true;
    app.update_run();
    assert_eq!(app.capsule(), CapsuleState::Ready);
    let first = app.maps().cloned().unwrap();

    set_co2(&mut app, 560.0);
    assert_eq!(app.capsule(), CapsuleState::Computing);
    assert!(app.dimmed());
    assert_eq!(app.maps(), Some(&first));

    app.update_run();
    assert_eq!(app.capsule(), CapsuleState::Ready);
    assert!(!app.dimmed());
    assert!(app.maps() != Some(&first));

    app.undo();
    assert_eq!(app.capsule(), CapsuleState::Ready);
    app.update_run();
    assert!(!app.dimmed());
    assert!(app.maps() == Some(&first));
}

#[test]
fn the_capsule_of_the_climate_starts_no_run() {
    let mut app = app(Layout::Pad);
    app.update_run();
    let shown = app.maps().cloned();
    app.toggle_run();
    assert!(!app.has_run());
    assert_eq!(app.capsule(), CapsuleState::Ready);
    assert_eq!(app.maps().cloned(), shown);
}

#[test]
fn a_locked_world_and_a_slow_rotator_keep_only_the_run() {
    let locked = app_with(Layout::Pad, |planet| planet.lock());
    let slow = app_with(Layout::Pad, |planet| {
        planet.set_solar_day_s(100.0 * 86_400.0)
    });
    for mut app in [locked, slow] {
        app.update_run();
        assert_eq!(app.capsule(), CapsuleState::NoRun);
        assert!(app.maps().is_none());
    }
}

#[test]
fn a_locked_world_tells_why_it_needs_a_run_and_runs_from_the_capsule() {
    for (size, layout) in LAYOUTS {
        let mut app = app_with(layout, |planet| planet.lock());
        app.open_panel(Panel::Model);
        let mut h = harness_with(size, app);
        h.run_steps(2);
        assert!(h.query_by_label(NEEDS_RUN).is_some(), "{size:?}");
        assert!(h.query_by_label(TIME_MODEL).is_some(), "{size:?}");
        h.get_by_label(RUN_CLIMATE).click();
        h.run_steps(1);
        assert!(h.state().has_run(), "{size:?}");
    }
}

#[test]
fn a_run_of_a_locked_world_gives_way_to_the_climate_when_the_planet_turns() {
    let mut app = app_with(Layout::Pad, |planet| planet.lock());
    app.toggle_run();
    assert_eq!(app.capsule(), CapsuleState::Preparing);
    app.edited();
    let old = app.doc.world.planet.clone();
    app.doc.world.planet = Document::sample().unwrap().world.planet;
    app.doc.save_planet(&old).unwrap();
    app.update_run();
    assert!(!app.running());
    assert_eq!(app.capsule(), CapsuleState::Ready);
    assert!(app.maps().is_some());
}

#[test]
fn a_window_computes_the_climate_on_a_worker() {
    let mut app = app(Layout::Pad);
    app.set_threaded();
    let start = std::time::Instant::now();
    app.update_run();
    assert_eq!(app.capsule(), CapsuleState::Computing);
    assert!(app.maps().is_none());
    while app.capsule() == CapsuleState::Computing {
        app.update_run();
        assert!(
            start.elapsed().as_secs() < 300,
            "the climate takes too long"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.capsule(), CapsuleState::Ready);
    assert!(app.maps().is_some());
}
