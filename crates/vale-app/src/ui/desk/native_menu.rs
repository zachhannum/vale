//! The menus in the menu bar of macOS. They hold the commands of
//! [`command::Menu`]. The menu bar runs the shortcuts with Command, and the
//! other keys go to [`super::keys`], so that no key runs a command twice. An
//! item with a key that has no Command has no shortcut in the menu bar,
//! because the menu bar would take the key from a text field.

use eframe::egui;

use crate::ui::AppState;

/// Puts the menus of the app in the menu bar of the system, on macOS.
pub fn install(ctx: &egui::Context, state: &mut AppState) {
    #[cfg(target_os = "macos")]
    mac::install(ctx, state);
    #[cfg(not(target_os = "macos"))]
    let _ = (ctx, state);
}

/// Runs the commands that the menu bar picked since the last frame, and
/// updates the check marks and the dim items.
pub fn poll(ctx: &egui::Context, state: &mut AppState) {
    #[cfg(target_os = "macos")]
    mac::poll(ctx, state);
    #[cfg(not(target_os = "macos"))]
    let _ = (ctx, state);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::sync::Mutex;

    use eframe::egui::{self, Key};
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{
        CheckMenuItem, IsMenuItem, Menu as Bar, MenuEvent, MenuId, MenuItem, PredefinedMenuItem,
        Submenu,
    };

    use super::super::command::{self, Command, Item, Menu, Shortcut};
    use crate::ui::{AppState, Workspace};

    /// An item of the menu bar and its command.
    enum Entry {
        Plain(MenuItem),
        Check(CheckMenuItem),
    }

    struct Installed {
        _bar: Bar,
        entries: Vec<(Command, Entry)>,
    }

    thread_local! {
        static INSTALLED: RefCell<Option<Installed>> = const { RefCell::new(None) };
    }

    /// The items that the menu bar picked, in order.
    static PICKED: Mutex<Vec<MenuId>> = Mutex::new(Vec::new());

    fn code(key: Key) -> Option<Code> {
        Some(match key {
            Key::O => Code::KeyO,
            Key::E => Code::KeyE,
            Key::Z => Code::KeyZ,
            Key::L => Code::KeyL,
            Key::R => Code::KeyR,
            Key::Num1 => Code::Digit1,
            Key::Num2 => Code::Digit2,
            Key::Comma => Code::Comma,
            _ => return None,
        })
    }

    fn accelerator(shortcut: Shortcut) -> Option<Accelerator> {
        if !shortcut.command {
            return None;
        }
        let mut modifiers = Modifiers::SUPER;
        if shortcut.shift {
            modifiers |= Modifiers::SHIFT;
        }
        if shortcut.alt {
            modifiers |= Modifiers::ALT;
        }
        Some(Accelerator::new(Some(modifiers), code(shortcut.key)?))
    }

    /// The items of a menu in both workspaces. The Tools menu holds the
    /// tools of both, and each tool is dim outside its workspace.
    fn items(menu: Menu) -> Vec<Item> {
        if menu == Menu::Panels {
            let mut items: Vec<Item> = (crate::ui::desk::docks::PanelId::ALL.into_iter())
                .map(|p| Item::Command(Command::Panel(p)))
                .collect();
            items.push(Item::Divider);
            items.push(Item::Command(Command::ResetPanels));
            return items;
        }
        if menu == Menu::Edit {
            // The app menu holds the settings.
            let mut items = menu.items(Workspace::Globe);
            items.retain(|item| *item != Item::Command(Command::Settings));
            while items.last() == Some(&Item::Divider) {
                items.pop();
            }
            return items;
        }
        if menu != Menu::Tools {
            return menu.items(Workspace::Globe);
        }
        let mut items = menu.items(Workspace::Globe);
        items.push(Item::Divider);
        for tool in command::ATLAS_TOOLS {
            if !command::WORLD_TOOLS.contains(&tool) {
                items.push(Item::Command(Command::Tool(tool)));
            }
        }
        items
    }

    pub fn install(ctx: &egui::Context, state: &mut AppState) {
        let bar = Bar::new();
        let app = Submenu::new("Vale", true);
        let about = MenuItem::new(Command::About.name(), true, None);
        let settings = Command::Settings;
        let accel = settings.key().and_then(accelerator);
        let settings_item = MenuItem::new(settings.name(), true, accel);
        let _ = app.append_items(&[
            &about,
            &PredefinedMenuItem::separator(),
            &settings_item,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(None),
        ]);
        let _ = bar.append(&app);
        let mut entries = vec![
            (Command::About, Entry::Plain(about)),
            (settings, Entry::Plain(settings_item)),
        ];
        // The app menu has the item of the Help menu.
        for menu in Menu::ALL.into_iter().filter(|m| *m != Menu::Help) {
            let sub = Submenu::new(menu.name(), true);
            // The menu bar has no list of the worlds. "Open world…" opens it.
            for item in items(menu) {
                let c = match item {
                    Item::Command(c) => c,
                    Item::Worlds => continue,
                    Item::Divider => {
                        let _ = sub.append(&PredefinedMenuItem::separator());
                        continue;
                    }
                };
                let accel = c.key().and_then(accelerator);
                let entry = match c {
                    Command::Workspace(_)
                    | Command::Theme(_)
                    | Command::Tool(_)
                    | Command::Panel(_) => {
                        Entry::Check(CheckMenuItem::new(c.name(), true, false, accel))
                    }
                    _ => Entry::Plain(MenuItem::new(c.title(state), true, accel)),
                };
                let item: &dyn IsMenuItem = match &entry {
                    Entry::Plain(i) => i,
                    Entry::Check(i) => i,
                };
                let _ = sub.append(item);
                entries.push((c, entry));
            }
            let _ = bar.append(&sub);
        }
        bar.init_for_nsapp();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if let Ok(mut picked) = PICKED.lock() {
                picked.push(event.id);
            }
            ctx.request_repaint();
        }));
        state.desk.keys.native_shortcuts = true;
        INSTALLED.with(|cell| *cell.borrow_mut() = Some(Installed { _bar: bar, entries }));
    }

    pub fn poll(_ctx: &egui::Context, state: &mut AppState) {
        let picked = PICKED
            .lock()
            .map(|mut p| std::mem::take(&mut *p))
            .unwrap_or_default();
        INSTALLED.with(|cell| {
            let cell = cell.borrow();
            let Some(installed) = cell.as_ref() else {
                return;
            };
            for id in picked {
                let found = installed.entries.iter().find(|(_, e)| match e {
                    Entry::Plain(i) => i.id() == &id,
                    Entry::Check(i) => i.id() == &id,
                });
                if let Some((command, _)) = found {
                    command.run(state);
                }
            }
            for (command, entry) in &installed.entries {
                let enabled = command.enabled(state);
                match entry {
                    Entry::Plain(item) => {
                        item.set_enabled(enabled);
                        item.set_text(command.title(state));
                    }
                    Entry::Check(item) => {
                        item.set_enabled(enabled);
                        item.set_checked(command.checked(state));
                    }
                }
            }
        });
    }
}
