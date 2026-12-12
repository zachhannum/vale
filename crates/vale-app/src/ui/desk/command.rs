//! The commands of the menus, the keys, and the rail, each with its name and
//! its key.

use crate::ui::AppState;

/// A command of the desktop layout.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Command {}

impl Command {
    /// The name of the command in a menu or a tooltip.
    pub fn name(self) -> &'static str {
        match self {}
    }

    /// True if the command can act now.
    pub fn enabled(self, _state: &AppState) -> bool {
        match self {}
    }

    /// Runs the command.
    pub fn run(self, _state: &mut AppState) {
        match self {}
    }
}
