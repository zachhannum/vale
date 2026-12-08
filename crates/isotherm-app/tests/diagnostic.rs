//! The diagnostic climate in the app, with no GPU: it shows first, it
//! follows the settings, and the run stays as an option.

use egui_kittest::kittest::Queryable;
use isotherm_app::app::{DIM, IsothermApp, Layout, RUN_CLIMATE};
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

/// Changes the CO₂ as one undo step.
fn set_co2(app: &mut IsothermApp, ppm: f64) {
    app.edited();
    let old = app.doc.world.planet.clone();
    app.doc.world.planet.atmosphere.co2_ppm = ppm;
    app.doc.save_planet(&old).unwrap();
}

#[test]
fn the_world_shows_the_diagnostic_climate_first_in_each_layout() {
    for (size, layout, text) in [
        ((1194.0, 834.0), Layout::Pad, "Diagnostic climate"),
        ((1440.0, 900.0), Layout::Desktop, "Diagnostic climate"),
        ((393.0, 852.0), Layout::Pad, "Diagnostic"),
    ] {
        let mut h = harness_with(size, app(layout));
        h.run_steps(2);
        let app = h.state();
        assert!(app.maps().is_some(), "{size:?}");
        assert_eq!(app.capsule(), CapsuleState::Diagnostic, "{size:?}");
        assert!(!app.dimmed(), "{size:?}");
        assert!(!app.cards.iter().any(|(id, _)| *id == DIM), "{size:?}");
        assert!(h.query_by_label(text).is_some(), "{text} at {size:?}");
        assert!(h.query_by_label(RUN_CLIMATE).is_some(), "{size:?}");
    }
}

#[test]
fn run_climate_in_the_capsule_starts_the_run() {
    let mut h = harness_with((1194.0, 834.0), app(Layout::Pad));
    h.run_steps(2);
    h.get_by_label(RUN_CLIMATE).click();
    h.run_steps(1);
    assert!(h.state().has_run());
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
    assert_eq!(app.capsule(), CapsuleState::Diagnostic);
    let first = app.maps().cloned().unwrap();

    set_co2(&mut app, 560.0);
    assert_eq!(app.capsule(), CapsuleState::Computing);
    assert!(app.dimmed());
    assert_eq!(app.maps(), Some(&first));

    app.update_run();
    assert_eq!(app.capsule(), CapsuleState::Diagnostic);
    assert!(!app.dimmed());
    assert!(app.maps() != Some(&first));

    app.undo();
    assert_eq!(app.capsule(), CapsuleState::Diagnostic);
    app.update_run();
    assert!(!app.dimmed());
    assert!(app.maps() == Some(&first));
}

#[test]
fn run_climate_from_the_diagnostic_climate_prepares_a_run() {
    let mut app = app(Layout::Pad);
    app.update_run();
    let shown = app.maps().cloned();
    app.toggle_run();
    assert_eq!(app.capsule(), CapsuleState::Preparing);
    // The diagnostic climate shows until the first year of the run ends.
    assert_eq!(app.maps().cloned(), shown);
    assert!(!app.dimmed());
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
    assert_eq!(app.capsule(), CapsuleState::Diagnostic);
    assert!(app.maps().is_some());
}
