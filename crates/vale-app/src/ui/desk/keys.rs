//! The keys of the tools and the shortcuts of the commands.

use eframe::egui::{self, Key};

use super::command::{self, Command, Shortcut};
use crate::ui::AppState;

/// The state of the keys.
#[derive(Default)]
pub struct KeysState {
    /// The menu bar of the system runs the shortcuts with Command, so the
    /// keys leave them.
    pub native_shortcuts: bool,
}

/// The command of a key press in the open workspace, if any. Delete and
/// Backspace are one command.
pub fn command_of(state: &AppState, key: Key, modifiers: egui::Modifiers) -> Option<Command> {
    let key = if key == Key::Backspace {
        Key::Delete
    } else {
        key
    };
    // Command+Y also redoes.
    if key == Key::Y && modifiers.command && !modifiers.shift && !modifiers.alt {
        return Some(Command::Redo);
    }
    let pressed = Shortcut {
        command: modifiers.command,
        shift: modifiers.shift,
        alt: modifiers.alt,
        key,
    };
    let in_workspace = |c: &Command| match c {
        Command::Tool(tool) => command::Tool::of(state.workspace).contains(tool),
        _ => true,
    };
    command::all()
        .into_iter()
        .filter(in_workspace)
        .find(|c| c.key() == Some(pressed))
}

/// Reads the keys of this frame and runs their commands. A key that runs a
/// command leaves the input, so the canvas does not run it again. While a
/// text field has the focus, the keys go to the field.
pub fn handle(ctx: &egui::Context, state: &mut AppState) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let presses: Vec<(Key, egui::Modifiers)> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    for (key, modifiers) in presses {
        if modifiers.command && state.desk.keys.native_shortcuts {
            continue;
        }
        let Some(command) = command_of(state, key, modifiers) else {
            continue;
        };
        if command.run(state) {
            ctx.input_mut(|i| i.consume_key(modifiers, key));
        }
    }
}
