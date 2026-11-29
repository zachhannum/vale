//! The start screen of the Worlds workspace, with no GPU.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    ALL_PLACES, CANCEL, DELETE, DELETE_BUTTON, DUPLICATE, IsothermApp, Layout, NAME, NEW_WORLD,
    OUT_OF_DATE, PAUSED, RENAME, RENAME_BUTTON, SEARCH, SORT, STABLE, Sort, Workspace,
    actions_name, open_name,
};
use isotherm_app::headless::harness_with;
use isotherm_app::worlds::{Folders, Location};
use isotherm_store::RunStatus;
use isotherm_world::Planet;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);
const PHONE: (f32, f32) = (393.0, 852.0);
const DESKTOP: (f32, f32) = (1440.0, 900.0);

/// A world file named `name` in `dir`.
fn create(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.gpkg"));
    let world = isotherm_world::World::flat(name, Planet::earth(), 16);
    isotherm_store::WorldFile::create(&path, &world, "").unwrap();
    path
}

/// A world file named `name` in `dir` with a saved run, so that its run
/// is paused.
fn create_paused(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.gpkg"));
    let world = isotherm_world::World::flat(name, Planet::earth(), 16);
    let mut file = isotherm_store::WorldFile::create(&path, &world, "").unwrap();
    let mut sim = isotherm_app::sim::Simulation::new(&world, 8, false);
    let mut state = sim.snapshot().unwrap();
    state.settings_key = file.settings_key(8).unwrap();
    file.save_run(&state).unwrap();
    path
}

/// Sets the time of the last change of a file to `minutes` before now.
fn age(path: &Path, minutes: u64) {
    let time = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * minutes);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// The start screen of the sample world, with the worlds of `dir`.
fn start(dir: &Path) -> H {
    start_in(dir, Layout::Pad, PAD)
}

fn start_in(dir: &Path, layout: Layout, size: (f32, f32)) -> H {
    let mut app = IsothermApp::sample(layout).unwrap();
    app.folders = Some(Folders::new(dir.to_path_buf(), dir.to_path_buf()));
    app.state_dir = Some(dir.to_path_buf());
    app.workspace = Workspace::Worlds;
    let mut h = harness_with(size, app);
    h.run_steps(3);
    h
}

fn shown(h: &H, world: &str) -> bool {
    h.query_by_label(&open_name(world)).is_some()
}

fn worlds(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            let path = e.as_ref().unwrap().path();
            path.extension().is_some_and(|x| x == "gpkg")
        })
        .count()
}

fn menu(h: &mut H, world: &str) {
    h.get_by_label(&actions_name(world)).click();
    h.run_steps(3);
}

#[test]
fn the_grid_shows_each_world() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    create(dir.path(), "B");
    let h = start(dir.path());
    h.get_by_label(&open_name("A"));
    h.get_by_label(&open_name("B"));
    h.get_by_label(NEW_WORLD);
}

#[test]
fn a_tap_on_a_card_opens_the_world() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    let b = create(dir.path(), "B");
    let mut h = start(dir.path());
    h.get_by_label(&open_name("B")).click();
    h.run_steps(3);
    assert_eq!(h.state().doc.path, Some(b));
    assert_ne!(h.state().workspace, Workspace::Worlds);
}

#[test]
fn the_actions_menu_has_rename_duplicate_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    let mut h = start(dir.path());
    menu(&mut h, "A");
    h.get_by_label(RENAME);
    h.get_by_label(DUPLICATE);
    h.get_by_label(DELETE);
}

#[test]
fn rename_in_the_dialog_changes_the_name_of_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let a = create(dir.path(), "A");
    let mut h = start(dir.path());
    menu(&mut h, "A");
    h.get_by_label(RENAME).click();
    h.run_steps(3);
    h.get_by_label(NAME);
    // The field has the focus and its text is selected, so the text
    // replaces the old name.
    h.event(egui::Event::Text("Borea".to_owned()));
    h.run_steps(2);
    h.get_by_label(RENAME_BUTTON).click();
    h.run_steps(3);
    assert_eq!(h.state().status, None);
    assert_eq!(isotherm_store::summary(&a).unwrap().name, "Borea");
    assert!(h.state().start.dialog.is_none());
    h.get_by_label(&open_name("Borea"));
}

#[test]
fn rename_with_an_empty_name_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let a = create(dir.path(), "A");
    let mut h = start(dir.path());
    menu(&mut h, "A");
    h.get_by_label(RENAME).click();
    h.run_steps(3);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    h.get_by_label(RENAME_BUTTON).click();
    h.run_steps(2);
    assert!(h.state().start.dialog.is_some());
    h.get_by_label(CANCEL).click();
    h.run_steps(2);
    assert!(h.state().start.dialog.is_none());
    assert_eq!(isotherm_store::summary(&a).unwrap().name, "A");
}

#[test]
fn duplicate_adds_a_world_file() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    let mut h = start(dir.path());
    menu(&mut h, "A");
    h.get_by_label(DUPLICATE).click();
    h.run_steps(3);
    assert_eq!(worlds(dir.path()), 2);
    h.get_by_label(&open_name("A copy"));
}

#[test]
fn delete_after_the_question_removes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let a = create(dir.path(), "A");
    let mut h = start(dir.path());
    menu(&mut h, "A");
    h.get_by_label(DELETE).click();
    h.run_steps(3);
    assert!(a.exists());
    h.get_by_label(DELETE_BUTTON).click();
    h.run_steps(3);
    assert!(!a.exists());
    assert!(!shown(&h, "A"));
}

#[test]
fn the_new_world_card_opens_the_new_world_form() {
    let dir = tempfile::tempdir().unwrap();
    for (layout, size) in [(Layout::Pad, PAD), (Layout::Pad, PHONE)] {
        let mut h = start_in(dir.path(), layout, size);
        assert!(h.state().new_world.is_none());
        h.get_by_label(NEW_WORLD).click();
        h.run_steps(2);
        assert!(h.state().new_world.is_some(), "{size:?}");
    }
}

#[test]
fn the_desktop_new_world_button_and_card_open_the_new_world_form() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..2 {
        let mut h = start_in(dir.path(), Layout::Desktop, DESKTOP);
        let buttons: Vec<_> = h.get_all_by_label(NEW_WORLD).collect();
        assert_eq!(buttons.len(), 2);
        buttons[i].click();
        h.run_steps(2);
        assert!(h.state().new_world.is_some());
    }
}

#[test]
fn with_no_worlds_only_the_new_world_card_shows() {
    let dir = tempfile::tempdir().unwrap();
    let h = start(dir.path());
    h.get_by_label(NEW_WORLD);
    assert!(h.query_by_label_contains("Open ").is_none());
}

#[test]
fn each_card_shows_the_icon_of_its_run_state() {
    let dir = tempfile::tempdir().unwrap();
    create_paused(dir.path(), "A");
    create(dir.path(), "B");
    let mut h = start(dir.path());
    assert_eq!(h.get_all_by_label(PAUSED).count(), 1);
    assert!(h.query_by_label(STABLE).is_none());
    assert!(h.query_by_label(OUT_OF_DATE).is_none());

    // A world file has no stable and no out of date state yet.
    for entry in &mut h.state_mut().start.entries {
        entry.run = match entry.name.as_str() {
            "A" => RunStatus::Stable,
            _ => RunStatus::OutOfDate,
        };
    }
    h.run_steps(2);
    assert_eq!(h.get_all_by_label(STABLE).count(), 1);
    assert_eq!(h.get_all_by_label(OUT_OF_DATE).count(), 1);
    assert!(h.query_by_label(PAUSED).is_none());

    // No run shows no mark.
    for entry in &mut h.state_mut().start.entries {
        entry.run = RunStatus::None;
    }
    h.run_steps(2);
    for mark in [STABLE, PAUSED, OUT_OF_DATE] {
        assert!(h.query_by_label(mark).is_none(), "{mark}");
    }
}

#[test]
fn search_filters_the_cards_by_name() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["Borea", "Austral", "Boreal Sea"] {
        create(dir.path(), name);
    }
    let mut h = start(dir.path());
    h.get_by_label(SEARCH).click();
    h.run_steps(1);
    h.event(egui::Event::Text("bOr".to_owned()));
    h.run_steps(2);
    assert_eq!(h.state().start.search, "bOr");
    assert!(shown(&h, "Borea"));
    assert!(shown(&h, "Boreal Sea"));
    assert!(!shown(&h, "Austral"));
    h.get_by_label(NEW_WORLD);
}

#[test]
fn sort_orders_the_cards_by_last_change_or_by_name() {
    let dir = tempfile::tempdir().unwrap();
    for (name, minutes) in [("cirra", 30), ("Borea", 10), ("Austral", 20)] {
        let path = create(dir.path(), name);
        age(&path, minutes);
    }
    let mut h = start(dir.path());
    assert_eq!(h.state().start.sort, Sort::Recent);
    assert_eq!(h.state().start.shown(), ["Borea", "Austral", "cirra"]);
    h.get_by_label(SORT).click();
    h.run_steps(2);
    h.get_by_label("Name").click();
    h.run_steps(2);
    assert_eq!(h.state().start.sort, Sort::Name);
    assert!(h.state().start.sort_menu.is_none());
    assert_eq!(h.state().start.shown(), ["Austral", "Borea", "cirra"]);
    h.get_by_label(SORT).click();
    h.run_steps(2);
    h.get_by_label("Recent").click();
    h.run_steps(2);
    assert_eq!(h.state().start.shown(), ["Borea", "Austral", "cirra"]);
}

#[test]
fn the_desktop_sidebar_counts_and_filters_the_places() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    let cloud = dir.path().join("cloud");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&cloud).unwrap();
    create(&local, "A");
    create(&local, "B");
    create(&cloud, "C");
    let mut app = IsothermApp::sample(Layout::Desktop).unwrap();
    let mut folders = Folders::new(local, dir.path().join("state"));
    folders.set_cloud(Some(cloud));
    app.folders = Some(folders);
    app.state_dir = Some(dir.path().join("state"));
    app.workspace = Workspace::Worlds;
    let mut h = harness_with(DESKTOP, app);
    h.run_steps(3);
    let start = &h.state().start;
    assert_eq!(start.count(None), 3);
    assert_eq!(start.count(Some(Location::Local)), 2);
    assert_eq!(start.count(Some(Location::Cloud)), 1);

    h.get_by_label(Location::Cloud.label(false)).click();
    h.run_steps(2);
    assert_eq!(h.state().start.place, Some(Location::Cloud));
    assert!(shown(&h, "C"));
    assert!(!shown(&h, "A") && !shown(&h, "B"));
    h.get_by_label(Location::Local.label(false)).click();
    h.run_steps(2);
    assert!(shown(&h, "A") && shown(&h, "B"));
    assert!(!shown(&h, "C"));
    h.get_by_label(ALL_PLACES).click();
    h.run_steps(2);
    assert!(shown(&h, "A") && shown(&h, "B") && shown(&h, "C"));
}

#[test]
fn a_recent_world_of_the_desktop_sidebar_opens() {
    let dir = tempfile::tempdir().unwrap();
    let a = create(dir.path(), "A");
    create(dir.path(), "B");
    let mut h = start_in(dir.path(), Layout::Desktop, DESKTOP);
    h.get_by_label("A").click();
    h.run_steps(3);
    assert_eq!(h.state().doc.path, Some(a));
    assert_ne!(h.state().workspace, Workspace::Worlds);
}

#[test]
fn a_long_press_on_a_phone_card_opens_its_menu() {
    let dir = tempfile::tempdir().unwrap();
    let a = create(dir.path(), "A");
    let mut h = start_in(dir.path(), Layout::Pad, PHONE);
    let at = h.get_by_label(&open_name("A")).rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    for _ in 0..40 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert_eq!(h.state().start.menu, Some(a.clone()));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    // The release does not open the world.
    assert_eq!(h.state().workspace, Workspace::Worlds);
    h.get_by_label(RENAME);
}

#[test]
fn the_phone_card_has_a_menu_button() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    let mut h = start_in(dir.path(), Layout::Pad, PHONE);
    menu(&mut h, "A");
    h.get_by_label(DUPLICATE);
}

#[test]
fn the_picture_of_the_open_world_follows_the_globe_on_the_start_screen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("A.gpkg");
    let mut world = isotherm_app::document::Document::sample().unwrap().world;
    world.name = "A".into();
    isotherm_store::WorldFile::create(&path, &world, "").unwrap();
    let mut h = start(dir.path());
    h.get_by_label(&open_name("A")).click();
    h.run_steps(3);
    assert_ne!(h.state().workspace, Workspace::Worlds);
    let before = isotherm_store::summary(&path).unwrap().thumbnail;
    h.state_mut().globe.view = vale_globe::view::GlobeView::centered(150.0, -60.0);
    h.state_mut().workspace = Workspace::Worlds;
    h.run_steps(3);
    let after = isotherm_store::summary(&path).unwrap().thumbnail;
    assert!(after.is_some());
    assert!(before != after, "the picture did not change");
}

#[test]
fn a_tap_on_the_open_world_goes_back_to_its_workspace_and_view() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "A");
    let mut h = start(dir.path());
    h.get_by_label(&open_name("A")).click();
    h.run_steps(3);
    h.state_mut().workspace = Workspace::Planet;
    h.state_mut().globe.view = vale_globe::view::GlobeView::centered(150.0, -60.0);
    h.run_steps(2);
    let view = h.state().globe.view;
    h.get_by_label(isotherm_app::app::WORLDS).click();
    h.run_steps(3);
    assert_eq!(h.state().workspace, Workspace::Worlds);
    // The next start opens the world, not the start screen.
    assert_eq!(h.state().view().workspace, Workspace::Planet);
    h.get_by_label(&open_name("A")).click();
    h.run_steps(3);
    assert_eq!(h.state().workspace, Workspace::Planet);
    assert_eq!(h.state().globe.view, view);
}
