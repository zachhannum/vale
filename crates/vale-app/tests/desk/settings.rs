//! The Settings page of the desktop layout.

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use vale_app::globe::Tool;
use vale_app::gpu_info::GpuInfo;
use vale_app::session::Session;
use vale_app::settings::{GraphicsBackend, Settings};
use vale_app::ui::desk::command::{Command, Menu};
use vale_app::ui::pad::widgets::choice_row_name;
use vale_app::ui::settings_page::RESTART_NOW;
use vale_app::ui::settings_page::{
    self, BACKEND, COPY, OVERRIDDEN, RESTART, SETTINGS, failed_note,
};
use vale_app::ui::{Action, Screen};

use crate::{Desk, WINDOW, desk, desk_with, painted_texts, state};

fn click(h: &mut Desk, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

fn gpu() -> GpuInfo {
    GpuInfo {
        name: "Test GPU".to_owned(),
        driver: "Test driver 1.2".to_owned(),
        backend: "DirectX 12",
    }
}

/// The open page with these settings.
fn page(settings: Settings) -> Desk {
    let mut s = state();
    s.gpu = gpu();
    s.settings = settings;
    s.settings_page = Some(Default::default());
    desk_with(s, WINDOW)
}

/// Chooses a backend in the drop-down.
fn choose(h: &mut Desk, backend: GraphicsBackend) {
    click(h, BACKEND);
    click(h, &choice_row_name(BACKEND, backend.name()));
}

fn shows(h: &Desk, text: &str) -> bool {
    painted_texts(h).iter().any(|t| t == text)
}

#[test]
fn the_edit_menu_opens_the_page_and_the_button_copies_the_gpu() {
    let mut s = state();
    s.gpu = gpu();
    s.desk.platform = vale_app::ui::desk::Platform::Win;
    s.desk.menu.toggle();
    s.desk.menu.menu = Some(Menu::Edit);
    let mut h = desk_with(s, WINDOW);
    click(&mut h, SETTINGS);
    assert!(h.state().settings_page.is_some());
    let card = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(settings_page::CARD)));
    let card = card.expect("the card of the page");
    assert!(card.contains_rect(h.get_by_label(COPY).rect()), "{card:?}");
    let gpu = gpu();
    for text in ["Graphics", &gpu.name, &gpu.driver, gpu.backend] {
        assert!(shows(&h, text), "{text}");
    }
    click(&mut h, COPY);
    assert_eq!(vale_app::clipboard::get(), Some(gpu.report()));
}

#[test]
fn the_shortcut_opens_the_page_and_esc_closes_it() {
    let mut h = desk();
    // Esc also clears the selection of this tool.
    h.state_mut().globe.tool = Tool::Select;
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    assert!(h.state().settings_page.is_some());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().settings_page.is_none());
}

#[test]
fn the_start_screen_opens_the_page() {
    let mut s = state();
    s.screen = Screen::Browser;
    let mut h = desk_with(s, WINDOW);
    assert!(!Command::Export.enabled(h.state()));
    click(&mut h, SETTINGS);
    assert!(h.state().settings_page.is_some());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().settings_page.is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run_steps(2);
    assert!(h.state().settings_page.is_some());
}

#[test]
fn a_new_backend_is_saved_and_needs_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = || Some(dir.path().to_path_buf());
    let mut h = page(Settings::start(path(), true, false));
    assert!(!shows(&h, RESTART));
    choose(&mut h, GraphicsBackend::Vulkan);
    assert!(shows(&h, GraphicsBackend::Vulkan.name()));
    assert!(shows(&h, RESTART));
    assert_eq!(Settings::open(path()).backend(), GraphicsBackend::Vulkan);
    crate::screenshot::save(&mut h, "settings-restart");
    click(&mut h, RESTART_NOW);
    assert_eq!(h.state().actions.last(), Some(&Action::Restart));
    choose(&mut h, GraphicsBackend::Automatic);
    assert!(!shows(&h, RESTART));
    assert!(h.query_by_label(RESTART_NOW).is_none());

    // Esc closes the menu and then the page.
    click(&mut h, BACKEND);
    crate::screenshot::save(&mut h, "settings-menu");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().settings_page.as_ref().unwrap().menu);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().settings_page.is_none());
}

#[test]
fn a_platform_with_one_backend_has_no_choice() {
    let h = page(Settings::start(None, false, false));
    assert!(!shows(&h, BACKEND));
    assert!(h.query_by_label(BACKEND).is_none());
}

#[test]
fn the_page_tells_why_the_chosen_backend_is_not_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let path = || Some(dir.path().to_path_buf());
    let mut settings = Settings::start(path(), true, false);
    settings.set_backend(GraphicsBackend::Vulkan).unwrap();
    let h = page(Settings::start(path(), true, true));
    assert!(shows(&h, OVERRIDDEN));

    // This start does not reach a frame.
    drop(Settings::start(path(), true, false));
    let mut h = page(Settings::start(path(), true, false));
    assert!(shows(&h, &failed_note(GraphicsBackend::Vulkan)));
    crate::screenshot::save(&mut h, "settings-failed-start");
}

#[test]
fn a_restart_saves_the_world_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Pebble.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    s.doc.project.world.name = "Boulder".to_owned();
    s.run_action(Action::Restart);
    assert!(s.restart);
    drop(s);
    let (_, project) = vale_store::ProjectFile::open(&path).unwrap();
    assert_eq!(project.world.name, "Boulder");
}
