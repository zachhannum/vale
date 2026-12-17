//! The start screen of the desktop layout: the sidebar of the places, the
//! grid of the worlds, and the menu of a world.

use std::path::Path;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use vale_app::document::Document;
use vale_app::projects::Locations;
use vale_app::session::new_project_path;
use vale_app::ui::browser::Dialog;
use vale_app::ui::desk::start::{OPEN, OPEN_FILE, RECENT, menu_items, show_in_folder};
use vale_app::ui::desk::{Platform, frame};
use vale_app::ui::pad::browser::{COPY, DELETE, RENAME, open_name};
use vale_app::ui::{Action, AppState, Layout, Screen};
use vale_store::{Project, ProjectFile, World};

use crate::{Desk, WINDOW, desk_with};

const WORLDS: [&str; 3] = ["Aldmere", "Corrin Deep", "Hesper"];

/// The start screen of a folder with the three worlds, and of a second
/// folder as iCloud Drive.
fn screen(dir: &Path, cloud: Option<&Path>) -> Desk {
    for name in WORLDS {
        let world = World {
            name: name.to_string(),
            ..World::default()
        };
        let path = new_project_path(dir, name);
        ProjectFile::create(&path, &Project::new(world)).unwrap();
    }
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Desktop);
    state.desk.platform = Platform::Mac;
    state.projects = Locations::single(dir);
    state.projects.set_cloud(cloud.map(Path::to_path_buf));
    state.file_buttons = true;
    state.show_projects();
    desk_with(state, WINDOW)
}

/// Runs frames, and runs the actions of the UI as the window does.
fn run(h: &mut Desk) {
    for _ in 0..3 {
        h.run_steps(2);
        for action in std::mem::take(&mut h.state_mut().actions) {
            h.state_mut().run_action(action);
        }
    }
    h.run_steps(2);
}

/// Opens the menu of a world with a secondary click on its globe.
fn open_menu(h: &mut Desk, world: &str) {
    h.get_by_label(&open_name(world)).click_secondary();
    h.run_steps(2);
    assert!(h.state().desk.start.menu.is_some());
}

fn names(h: &Desk) -> Vec<String> {
    let entries = &h.state().browser.entries;
    let mut names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    names
}

#[test]
fn the_title_bar_has_only_the_window_buttons() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    h.state_mut().desk.platform = Platform::Linux;
    run(&mut h);
    for button in [frame::MINIMIZE, frame::MAXIMIZE, frame::CLOSE] {
        assert!(h.query_by_label(button).is_some(), "no {button}");
    }
    assert!(h.query_by_label(frame::LEFT_DOCK).is_none());
    assert!(h.query_by_label(frame::WORLD_MENU).is_none());
}

#[test]
fn the_sidebar_has_a_row_for_each_place() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = tempfile::tempdir().unwrap();
    let h = screen(dir.path(), Some(cloud.path()));
    for label in [RECENT, "On this Mac", "iCloud Drive", OPEN_FILE] {
        assert!(h.query_by_label(label).is_some(), "no row {label}");
    }

    let dir = tempfile::tempdir().unwrap();
    let h = screen(dir.path(), None);
    assert!(h.query_by_label("iCloud Drive").is_none());
}

#[test]
fn a_place_shows_only_its_worlds() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), Some(cloud.path()));
    h.get_by_label("iCloud Drive").click();
    h.run_steps(2);
    assert!(h.query_by_label(&open_name("Aldmere")).is_none());
    h.get_by_label(RECENT).click();
    h.run_steps(2);
    assert!(h.query_by_label(&open_name("Aldmere")).is_some());
}

#[test]
fn the_grid_shows_each_world() {
    let dir = tempfile::tempdir().unwrap();
    let h = screen(dir.path(), None);
    assert_eq!(h.state().screen, Screen::Browser);
    for name in WORLDS {
        assert!(h.query_by_label(&open_name(name)).is_some(), "no {name}");
    }
}

#[test]
fn open_in_the_menu_opens_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    open_menu(&mut h, "Hesper");
    h.get_by_label(OPEN).click();
    h.run_steps(2);
    let actions = &h.state().actions;
    let opens = actions.iter().any(|a| matches!(a, Action::OpenWorld(_)));
    assert!(opens, "{actions:?}");
}

#[test]
fn the_menu_of_a_world_has_the_items_of_the_mockup() {
    let labels: Vec<_> = menu_items(Platform::Mac)
        .into_iter()
        .map(|i| i.map(|(label, _)| label))
        .collect();
    let want = [
        Some(OPEN),
        Some(RENAME),
        Some(COPY),
        Some("Show in Finder"),
        None,
        Some(DELETE),
    ];
    assert_eq!(labels, want);
    assert_eq!(show_in_folder(Platform::Win), "Show in Explorer");
    assert_eq!(show_in_folder(Platform::Linux), "Show in Files");

    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    open_menu(&mut h, "Aldmere");
    for label in want.into_iter().flatten() {
        assert!(h.query_by_label(label).is_some(), "no item {label}");
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().desk.start.menu, None);
}

#[test]
fn rename_in_the_menu_renames_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    open_menu(&mut h, "Corrin Deep");
    h.get_by_label(RENAME).click();
    run(&mut h);
    match &mut h.state_mut().browser.dialog {
        Some(Dialog::Rename { name, .. }) => *name = "Saltreach".to_string(),
        dialog => panic!("no rename dialog: {dialog:?}"),
    }
    h.run_steps(1);
    h.get_by_label("Save name").click();
    run(&mut h);
    assert_eq!(h.state().browser.dialog, None);
    assert_eq!(names(&h), ["Aldmere", "Hesper", "Saltreach"]);
}

#[test]
fn delete_in_the_menu_deletes_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    open_menu(&mut h, "Hesper");
    h.get_by_label(DELETE).click();
    run(&mut h);
    assert!(matches!(
        h.state().browser.dialog,
        Some(Dialog::Delete { .. })
    ));
    h.get_by_label("Delete world").click();
    run(&mut h);
    assert_eq!(names(&h), ["Aldmere", "Corrin Deep"]);
    assert!(h.query_by_label(&open_name("Hesper")).is_none());
}

#[test]
fn duplicate_in_the_menu_copies_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = screen(dir.path(), None);
    open_menu(&mut h, "Aldmere");
    h.get_by_label(COPY).click();
    run(&mut h);
    assert_eq!(h.state().browser.entries.len(), 4);
}

#[test]
fn a_world_of_a_development_build_shows_why_it_does_not_open() {
    use vale_app::ui::browser::{BLOCKED_TITLE, TRY_OPEN};
    let dir = tempfile::tempdir().unwrap();
    let path = new_project_path(dir.path(), "Hesper");
    let mut h = screen(dir.path(), None);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "UPDATE vale_meta SET key = 'format_version', value = '47' WHERE key = 'format'",
    )
    .unwrap();
    drop(conn);
    h.state_mut().show_projects();
    run(&mut h);
    open_menu(&mut h, "Hesper");
    h.get_by_label(OPEN).click();
    run(&mut h);
    h.get_by_label(BLOCKED_TITLE);
    h.get_by_label("This world is from a development build of Vale.");
    assert!(h.query_by_label(TRY_OPEN).is_none());
    assert_eq!(h.state().screen, Screen::Browser);
}
