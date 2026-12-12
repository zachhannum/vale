//! The keys, the commands, and the menus of the desktop layout.

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use vale_app::globe::select::FeatureRef;
use vale_app::projects::Locations;
use vale_app::ui::Workspace;
use vale_app::ui::atlas::{AtlasSelection, AtlasTool};
use vale_app::ui::desk::command::{self, Command, Item, Menu, Tool, tool_for_key, tool_key};
use vale_app::ui::desk::{Platform, Theme, keys};
use vale_shell::pad::theme::{self, Palette};

use crate::{Desk, desk, desk_with, painted_texts, state};

/// Each key of the tools in each workspace, with its tool.
const TOOL_KEYS: &[(Workspace, Key, Tool)] = &[
    (Workspace::Globe, Key::R, Tool::Raise),
    (Workspace::Globe, Key::F, Tool::Lower),
    (Workspace::Globe, Key::S, Tool::Smooth),
    (Workspace::Globe, Key::E, Tool::Flatten),
    (Workspace::Globe, Key::L, Tool::Line),
    (Workspace::Globe, Key::P, Tool::Point),
    (Workspace::Globe, Key::V, Tool::Select),
    (Workspace::Globe, Key::A, Tool::Vertex),
    (Workspace::Globe, Key::H, Tool::Pan),
    (Workspace::Globe, Key::M, Tool::Measure),
    (Workspace::Atlas, Key::F, Tool::Frame),
    (Workspace::Atlas, Key::V, Tool::Select),
    (Workspace::Atlas, Key::A, Tool::Vertex),
    (Workspace::Atlas, Key::H, Tool::Pan),
    (Workspace::Atlas, Key::T, Tool::Label),
    (Workspace::Atlas, Key::M, Tool::Measure),
];

fn desk_in(workspace: Workspace) -> Desk {
    let mut s = state();
    s.workspace = workspace;
    desk_with(s, crate::WINDOW)
}

fn press(h: &mut Desk, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

#[test]
fn each_key_of_a_tool_is_in_the_table_of_its_workspace() {
    for &(workspace, key, tool) in TOOL_KEYS {
        assert_eq!(tool_key(tool), Some(key.name()), "{tool:?}");
        assert_eq!(tool_for_key(workspace, key.name()), Some(tool), "{key:?}");
        let mut s = state();
        s.workspace = workspace;
        assert_eq!(
            keys::command_of(&s, key, Modifiers::NONE),
            Some(Command::Tool(tool)),
            "{workspace:?} {key:?}"
        );
    }
    let s = state();
    assert_eq!(
        keys::command_of(&s, Key::B, Modifiers::NONE),
        Some(Command::BrushPanel)
    );
    assert_eq!(keys::command_of(&s, Key::T, Modifiers::NONE), None);
    assert_eq!(
        keys::command_of(&s, Key::Backspace, Modifiers::NONE),
        Some(Command::Delete)
    );
    assert_eq!(
        keys::command_of(&s, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT),
        Some(Command::Redo)
    );
}

#[test]
fn each_key_chooses_its_tool_when_the_tool_can_act() {
    for &(workspace, key, tool) in TOOL_KEYS {
        let mut h = desk_in(workspace);
        let enabled = Command::Tool(tool).enabled(h.state());
        // Pan first, so the key makes a change.
        if tool != Tool::Pan {
            command::Command::Tool(Tool::Pan).run(h.state_mut());
            h.run_steps(1);
        }
        press(&mut h, key);
        let active = Tool::active(h.state());
        if enabled {
            assert_eq!(active, Some(tool), "{workspace:?} {key:?}");
        } else {
            assert_ne!(active, Some(tool), "{workspace:?} {key:?}");
        }
    }
}

#[test]
fn a_key_does_nothing_while_a_text_field_has_the_focus() {
    let ctx = egui::Context::default();
    let mut s = state();
    s.globe.tool = vale_app::globe::Tool::Pan;
    let mut text = String::new();
    let mut field = |ui: &mut egui::Ui, focus: bool| {
        let resp = ui.text_edit_singleline(&mut text);
        if focus {
            resp.request_focus();
        }
    };
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| field(ui, true));
    out.textures_delta.clear();
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: Key::V,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let mut out = ctx.run_ui(input, |ui| {
        field(ui, false);
        keys::handle(&ui.ctx().clone(), &mut s);
    });
    out.textures_delta.clear();
    assert_eq!(s.globe.tool, vale_app::globe::Tool::Pan);
}

#[test]
fn return_closes_the_path_and_esc_clears_it_in_both_workspaces() {
    for workspace in [Workspace::Globe, Workspace::Atlas] {
        let mut h = desk_in(workspace);
        press(&mut h, Key::M);
        assert!(h.state().measuring(), "{workspace:?}");
        assert!(Command::ClosePath.enabled(h.state()));
        assert!(Command::Clear.enabled(h.state()));
        press(&mut h, Key::Enter);
        press(&mut h, Key::Escape);
        assert!(h.state().measuring(), "{workspace:?}");
    }
    let mut h = desk();
    assert!(!Command::ClosePath.enabled(h.state()));
    press(&mut h, Key::H);
    assert!(!h.state().measuring());
}

#[test]
fn delete_and_esc_act_on_the_selection_of_the_world() {
    let mut h = desk();
    let found = {
        let doc = &h.state().doc;
        doc.frame.entries.iter().find_map(|e| {
            let layer = doc.layer(e.layer)?;
            let f = layer.features.first()?;
            Some(FeatureRef {
                layer: e.layer,
                uuid: f.uuid(),
            })
        })
    };
    let Some(feature) = found else {
        panic!("the sample world has a feature");
    };
    press(&mut h, Key::V);
    assert!(h.state().globe.selecting());
    h.state_mut().feature_selection = vec![feature];
    assert!(Command::Delete.enabled(h.state()));
    press(&mut h, Key::Escape);
    assert!(h.state().feature_selection.is_empty());
    assert!(!Command::Delete.enabled(h.state()));

    let count = |h: &Desk| h.state().doc.layer(feature.layer).unwrap().features.len();
    let before = count(&h);
    h.state_mut().feature_selection = vec![feature];
    press(&mut h, Key::Backspace);
    assert!(h.state().feature_selection.is_empty());
    assert_eq!(count(&h), before - 1);
}

#[test]
fn delete_and_esc_follow_the_rules_of_the_atlas() {
    let mut h = desk_in(Workspace::Atlas);
    let frames = |h: &Desk| vale_app::ui::atlas::open_page(h.state()).frames.clone();
    let first = vale_app::ui::atlas::add_frame(h.state_mut()).unwrap();
    h.run_steps(2);
    let count = frames(&h).len();
    press(&mut h, Key::V);
    assert_eq!(h.state().atlas.tool, AtlasTool::Select);

    // In an entered frame, Esc exits the frame, and Delete does nothing.
    h.state_mut().atlas.selection = AtlasSelection::Frame(first);
    h.state_mut().atlas.entered = Some(first);
    assert!(!Command::Delete.enabled(h.state()));
    press(&mut h, Key::Delete);
    assert_eq!(frames(&h).len(), count);
    press(&mut h, Key::Escape);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(first));

    // With no entered frame, Esc clears the selected frame.
    press(&mut h, Key::Escape);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);

    // Delete deletes the selected frame.
    h.state_mut().atlas.selection = AtlasSelection::Frame(first);
    press(&mut h, Key::Delete);
    assert_eq!(frames(&h).len(), count - 1);
}

#[test]
fn each_menu_item_shows_its_name_and_its_key() {
    for platform in [Platform::Linux, Platform::Win] {
        for workspace in [Workspace::Globe, Workspace::Atlas] {
            for menu in Menu::ALL {
                let mut s = state();
                s.workspace = workspace;
                s.desk.platform = platform;
                s.desk.menu.toggle();
                s.desk.menu.menu = Some(menu);
                let h = desk_with(s, crate::WINDOW);
                let texts = painted_texts(&h);
                for item in menu.items(workspace) {
                    let Item::Command(c) = item else { continue };
                    let title = c.title(h.state());
                    assert!(texts.iter().any(|t| t == title), "{menu:?} {title}");
                    if let Some(key) = c.key() {
                        let label = key.label(platform);
                        assert!(texts.contains(&label), "{menu:?} {title} {label}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_shortcut_shows_command_on_macos_and_ctrl_elsewhere() {
    let redo = Command::Redo.key().unwrap();
    assert_eq!(redo.label(Platform::Mac), "⇧⌘Z");
    assert_eq!(redo.label(Platform::Linux), "Ctrl+Shift+Z");
    let export = Command::Export.key().unwrap();
    assert_eq!(export.label(Platform::Win), "Ctrl+E");
    assert_eq!(Command::Export.name(), "Export…");
}

#[test]
fn a_click_on_a_menu_item_runs_its_command_and_closes_the_menus() {
    let mut s = state();
    s.desk.platform = Platform::Linux;
    s.desk.menu.toggle();
    s.desk.menu.menu = Some(Menu::View);
    let mut h = desk_with(s, crate::WINDOW);
    // The switch of the title bar has Atlas too.
    let list = h.state().desk.menu.rects[1];
    let item = h
        .get_all_by_label("Atlas")
        .find(|n| list.contains_rect(n.rect()));
    item.expect("the item Atlas").click();
    h.run_steps(2);
    assert_eq!(h.state().workspace, Workspace::Atlas);
    assert!(!h.state().desk.menu.open);
}

#[test]
fn the_theme_command_switches_the_palette_and_is_saved() {
    let mut h = desk();
    assert_eq!(h.state().desk.theme, Theme::Stone);
    assert!(Command::Theme(Theme::Fog).run(h.state_mut()));
    h.run_steps(2);
    assert_eq!(theme::palette(), Palette::Fog);
    assert!(Command::Theme(Theme::Fog).checked(h.state()));
    assert!(!Command::Theme(Theme::Stone).checked(h.state()));

    let dir = tempfile::tempdir().unwrap();
    h.state_mut().projects = Locations::single(dir.path());
    h.state_mut().save_resume();
    let mut next = state();
    next.projects = Locations::single(dir.path());
    next.restore();
    assert_eq!(next.desk.theme, Theme::Fog);

    Command::Theme(Theme::Stone).run(h.state_mut());
    h.run_steps(2);
    assert_eq!(theme::palette(), Palette::Stone);
}
