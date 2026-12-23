//! The commands of the menus, the keys, and the rail, each with its name and
//! its key.

use eframe::egui::{Key, Modifiers};
use vale_store::LayerId;
use vale_terrain::Mode;

use super::{Platform, Theme, docks};
use crate::globe::Tool as GlobeTool;
use crate::ui::about;
use crate::ui::atlas::{self, AtlasTool, ItemKind};
use crate::ui::world_form::{self, WorldForm};
use crate::ui::{Action, AppState, Screen, Workspace, export_form, pad, panels, settings_page};

/// The name of the command that opens the list of the worlds.
pub const OPEN_WORLD: &str = "Open world…";
/// The name of the command that opens the properties of the world.
pub const WORLD_PROPERTIES: &str = "World properties…";

/// A tool that has a key.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Line,
    Point,
    Select,
    Vertex,
    Pan,
    Measure,
    Frame,
    Label,
}

/// The tools of each workspace, in the order of the Tools menu.
pub const WORLD_TOOLS: [Tool; 10] = [
    Tool::Pan,
    Tool::Raise,
    Tool::Lower,
    Tool::Smooth,
    Tool::Flatten,
    Tool::Line,
    Tool::Point,
    Tool::Select,
    Tool::Vertex,
    Tool::Measure,
];
pub const ATLAS_TOOLS: [Tool; 6] = [
    Tool::Pan,
    Tool::Select,
    Tool::Vertex,
    Tool::Frame,
    Tool::Label,
    Tool::Measure,
];

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Smooth => "Smooth",
            Tool::Flatten => "Flatten",
            Tool::Line => "Line",
            Tool::Point => "Point",
            Tool::Select => "Select",
            Tool::Vertex => "Vertex",
            Tool::Pan => "Pan",
            Tool::Measure => "Measure",
            Tool::Frame => "Frame",
            Tool::Label => "Label",
        }
    }

    /// The tools of `workspace`.
    pub fn of(workspace: Workspace) -> &'static [Tool] {
        match workspace {
            Workspace::Globe => &WORLD_TOOLS,
            Workspace::Atlas => &ATLAS_TOOLS,
        }
    }

    /// The tool of the World workspace for a tool of the globe and a mode of
    /// the brush.
    pub fn of_globe(tool: GlobeTool, mode: Mode) -> Option<Tool> {
        Some(match tool {
            GlobeTool::Brush => match mode {
                Mode::Raise => Tool::Raise,
                Mode::Lower => Tool::Lower,
                Mode::Smooth => Tool::Smooth,
                Mode::Flatten => Tool::Flatten,
                _ => return None,
            },
            GlobeTool::Line => Tool::Line,
            GlobeTool::Point => Tool::Point,
            GlobeTool::Select => Tool::Select,
            GlobeTool::Vertex => Tool::Vertex,
            GlobeTool::Pan => Tool::Pan,
            GlobeTool::Measure => Tool::Measure,
            _ => return None,
        })
    }

    /// The tool of the Atlas workspace for a tool of the page.
    pub fn of_atlas(tool: AtlasTool) -> Option<Tool> {
        Some(match tool {
            AtlasTool::Pan => Tool::Pan,
            AtlasTool::Frame => Tool::Frame,
            AtlasTool::Select => Tool::Select,
            AtlasTool::Vertex => Tool::Vertex,
            AtlasTool::Measure => Tool::Measure,
            AtlasTool::Furniture(ItemKind::Text) => Tool::Label,
            _ => return None,
        })
    }

    /// The active tool of the open workspace.
    pub fn active(state: &AppState) -> Option<Tool> {
        match state.workspace {
            Workspace::Globe => Tool::of_globe(state.globe.tool, state.globe.brush.mode),
            Workspace::Atlas => Tool::of_atlas(state.atlas.tool),
        }
    }
}

/// The key of a tool, as a tooltip shows it.
pub fn tool_key(tool: Tool) -> Option<&'static str> {
    Some(match tool {
        Tool::Raise => "R",
        Tool::Lower => "F",
        Tool::Smooth => "S",
        Tool::Flatten => "E",
        Tool::Line => "L",
        Tool::Point => "P",
        Tool::Select => "V",
        Tool::Vertex => "A",
        Tool::Pan => "H",
        Tool::Measure => "M",
        Tool::Frame => "F",
        Tool::Label => "T",
    })
}

/// The tool of `workspace` with the key `key`.
pub fn tool_for_key(workspace: Workspace, key: &str) -> Option<Tool> {
    Tool::of(workspace)
        .iter()
        .copied()
        .find(|&tool| tool_key(tool).is_some_and(|k| k.eq_ignore_ascii_case(key)))
}

/// A key with its modifiers. `command` is Command on macOS and Ctrl on
/// Windows and Linux.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Shortcut {
    pub const fn plain(key: Key) -> Shortcut {
        Shortcut {
            command: false,
            shift: false,
            alt: false,
            key,
        }
    }

    pub const fn command(key: Key) -> Shortcut {
        Shortcut {
            command: true,
            ..Shortcut::plain(key)
        }
    }

    pub const fn shift(self) -> Shortcut {
        Shortcut {
            shift: true,
            ..self
        }
    }

    pub const fn alt(self) -> Shortcut {
        Shortcut { alt: true, ..self }
    }

    /// The modifiers of egui.
    pub fn modifiers(self) -> Modifiers {
        let mut m = Modifiers::NONE;
        if self.command {
            m |= Modifiers::COMMAND;
        }
        if self.shift {
            m |= Modifiers::SHIFT;
        }
        if self.alt {
            m |= Modifiers::ALT;
        }
        m
    }

    /// The text of the shortcut in a menu on `platform`, for example "⇧⌘Z"
    /// or "Ctrl+Shift+Z".
    pub fn label(self, platform: Platform) -> String {
        let mac = platform == Platform::Mac;
        let key = match (self.key, mac) {
            (Key::Delete, true) => "⌫",
            (Key::Escape, true) => "⎋",
            (Key::Enter, true) => "↩",
            (Key::Delete, false) => "Delete",
            (Key::Escape, false) => "Esc",
            (Key::Enter, false) => "Enter",
            (key, _) => key.symbol_or_name(),
        };
        if mac {
            let mut text = String::new();
            if self.alt {
                text.push('⌥');
            }
            if self.shift {
                text.push('⇧');
            }
            if self.command {
                text.push('⌘');
            }
            text + key
        } else {
            let mut parts = Vec::new();
            if self.command {
                parts.push("Ctrl");
            }
            if self.alt {
                parts.push("Alt");
            }
            if self.shift {
                parts.push("Shift");
            }
            parts.push(key);
            parts.join("+")
        }
    }
}

/// A command of the desktop layout.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Command {
    NewWorld,
    WorldProperties,
    Save,
    /// Shows the worlds on the start screen.
    AllWorlds,
    /// Opens the list of the worlds.
    OpenWorld,
    Export,
    Undo,
    Redo,
    /// Delete and Backspace: deletes what the active tool selected.
    Delete,
    /// Esc: clears the path, the selection, or the entered frame.
    Clear,
    /// Return: closes the path of the Measure tool.
    ClosePath,
    Workspace(Workspace),
    LeftDock,
    RightDock,
    Theme(Theme),
    Tool(Tool),
    /// B: opens the panel of the brush.
    BrushPanel,
    /// Opens the Toolbox panel.
    Toolbox,
    /// Opens a closed panel, or closes an open panel.
    Panel(docks::PanelId),
    /// Puts each panel back at its default place.
    ResetPanels,
    /// Opens the Settings page.
    Settings,
    /// Opens the About card.
    About,
}

/// An entry of a menu.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Command(Command),
    /// The worlds of the folder of the projects. The open world has a tick.
    Worlds,
    Divider,
}

/// A menu of the menu bar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    World,
    Edit,
    View,
    Tools,
    Panels,
    /// The About card. On macOS, the app menu has it.
    Help,
}

impl Menu {
    pub const ALL: [Menu; 6] = [
        Menu::World,
        Menu::Edit,
        Menu::View,
        Menu::Tools,
        Menu::Panels,
        Menu::Help,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Menu::World => "World",
            Menu::Edit => "Edit",
            Menu::View => "View",
            Menu::Tools => "Tools",
            Menu::Panels => "Panels",
            Menu::Help => "Help",
        }
    }

    /// The items of the menu while `workspace` is open.
    pub fn items(self, workspace: Workspace) -> Vec<Item> {
        use Command as C;
        let c = Item::Command;
        match self {
            Menu::World => vec![
                Item::Worlds,
                c(C::NewWorld),
                c(C::WorldProperties),
                Item::Divider,
                c(C::Save),
                Item::Divider,
                c(C::AllWorlds),
                c(C::OpenWorld),
                Item::Divider,
                c(C::Export),
            ],
            Menu::Edit => vec![
                c(C::Undo),
                c(C::Redo),
                Item::Divider,
                c(C::Delete),
                c(C::Clear),
                c(C::ClosePath),
                Item::Divider,
                c(C::Settings),
            ],
            Menu::View => vec![
                c(C::Workspace(Workspace::Globe)),
                c(C::Workspace(Workspace::Atlas)),
                Item::Divider,
                c(C::LeftDock),
                c(C::RightDock),
                Item::Divider,
                c(C::Theme(Theme::Stone)),
                c(C::Theme(Theme::Fog)),
            ],
            Menu::Tools => {
                let mut items: Vec<Item> =
                    Tool::of(workspace).iter().map(|&t| c(C::Tool(t))).collect();
                items.push(Item::Divider);
                items.push(c(C::BrushPanel));
                if workspace == Workspace::Globe {
                    items.push(c(C::Toolbox));
                }
                items
            }
            Menu::Panels => {
                let panels = docks::PanelId::ALL.into_iter();
                let mut items: Vec<Item> = panels
                    .filter(|p| p.of(workspace))
                    .map(|p| c(C::Panel(p)))
                    .collect();
                items.push(Item::Divider);
                items.push(c(C::ResetPanels));
                items
            }
            Menu::Help => vec![c(C::About)],
        }
    }
}

/// Each command with a fixed name, for the menu bar of macOS. The tools of
/// both workspaces are in it.
pub fn all() -> Vec<Command> {
    let mut commands = vec![
        Command::NewWorld,
        Command::WorldProperties,
        Command::Save,
        Command::AllWorlds,
        Command::OpenWorld,
        Command::Export,
        Command::Undo,
        Command::Redo,
        Command::Delete,
        Command::Clear,
        Command::ClosePath,
        Command::Workspace(Workspace::Globe),
        Command::Workspace(Workspace::Atlas),
        Command::LeftDock,
        Command::RightDock,
        Command::Theme(Theme::Stone),
        Command::Theme(Theme::Fog),
        Command::BrushPanel,
        Command::Toolbox,
        Command::Settings,
    ];
    commands.extend(docks::PanelId::ALL.map(Command::Panel));
    commands.push(Command::ResetPanels);
    let mut tools = WORLD_TOOLS.to_vec();
    tools.extend(ATLAS_TOOLS.iter().filter(|t| !WORLD_TOOLS.contains(t)));
    commands.extend(tools.into_iter().map(Command::Tool));
    commands
}

impl Command {
    /// The name of the command in a menu or a tooltip.
    pub fn name(self) -> &'static str {
        match self {
            Command::NewWorld => world_form::NEW_WORLD,
            Command::WorldProperties => WORLD_PROPERTIES,
            Command::Save => pad::SAVE,
            Command::AllWorlds => panels::ALL_WORLDS,
            Command::OpenWorld => OPEN_WORLD,
            Command::Export => export_form::EXPORT,
            Command::Undo => "Undo",
            Command::Redo => "Redo",
            Command::Delete => "Delete",
            Command::Clear => "Clear selection",
            Command::ClosePath => "Close path",
            Command::Workspace(Workspace::Globe) => "World",
            Command::Workspace(Workspace::Atlas) => "Atlas",
            Command::LeftDock => "Show left dock",
            Command::RightDock => "Show right dock",
            Command::Theme(Theme::Stone) => "Stone theme",
            Command::Theme(Theme::Fog) => "Fog theme",
            Command::Tool(tool) => tool.name(),
            Command::BrushPanel => "Brush settings",
            Command::Toolbox => pad::TOOLBOX,
            Command::Panel(panel) => panel.name(),
            Command::ResetPanels => "Reset panels",
            Command::Settings => settings_page::SETTINGS,
            Command::About => about::TITLE,
        }
    }

    /// The name of the command in a menu now. A dock command says Hide while
    /// its dock is open.
    pub fn title(self, state: &AppState) -> &'static str {
        match self {
            Command::LeftDock if state.desk.docks.left_open => "Hide left dock",
            Command::RightDock if state.desk.docks.right_open => "Hide right dock",
            _ => self.name(),
        }
    }

    /// The key of the command. Delete also takes Backspace.
    pub fn key(self) -> Option<Shortcut> {
        let s = Shortcut::command;
        Some(match self {
            Command::NewWorld => s(Key::N),
            Command::WorldProperties => s(Key::I),
            Command::Save => s(Key::S),
            Command::AllWorlds => s(Key::O).shift(),
            Command::OpenWorld => s(Key::O),
            Command::Export => s(Key::E),
            Command::Undo => s(Key::Z),
            Command::Redo => s(Key::Z).shift(),
            Command::Delete => Shortcut::plain(Key::Delete),
            Command::Clear => Shortcut::plain(Key::Escape),
            Command::ClosePath => Shortcut::plain(Key::Enter),
            Command::Workspace(Workspace::Globe) => s(Key::Num1),
            Command::Workspace(Workspace::Atlas) => s(Key::Num2),
            Command::LeftDock => s(Key::L).alt(),
            Command::RightDock => s(Key::R).alt(),
            Command::Theme(_) => return None,
            Command::Tool(tool) => Shortcut::plain(Key::from_name(tool_key(tool)?)?),
            Command::BrushPanel => Shortcut::plain(Key::B),
            Command::Settings => s(Key::Comma),
            Command::Toolbox | Command::Panel(_) | Command::ResetPanels | Command::About => {
                return None;
            }
        })
    }

    /// True if the menu shows a check mark at the command.
    pub fn checked(self, state: &AppState) -> bool {
        match self {
            Command::Workspace(w) => state.workspace == w,
            Command::Theme(t) => state.desk.theme == t,
            Command::Tool(t) => Tool::active(state) == Some(t),
            Command::Panel(p) => docks::is_open(state, p),
            _ => false,
        }
    }

    /// True if the command can act now.
    pub fn enabled(self, state: &AppState) -> bool {
        // The start screen has no open world.
        if state.screen == Screen::Browser {
            return matches!(self, Command::NewWorld | Command::Settings);
        }
        let world = state.workspace == Workspace::Globe;
        match self {
            Command::Save => state.session.is_some(),
            Command::AllWorlds => state.projects.any(),
            Command::Undo => state.can_undo(),
            Command::Redo => state.can_redo(),
            Command::Delete => can_delete(state),
            Command::Clear => can_clear(state),
            Command::ClosePath => state.measuring(),
            Command::Tool(tool) if !Tool::of(state.workspace).contains(&tool) => false,
            Command::Tool(Tool::Raise | Tool::Lower | Tool::Smooth | Tool::Flatten) => {
                state.blocks().raster().is_none()
            }
            Command::Tool(Tool::Line) if world => state.blocks().tool(GlobeTool::Line).is_none(),
            Command::Tool(Tool::Point) if world => state.blocks().tool(GlobeTool::Point).is_none(),
            Command::Tool(Tool::Vertex) if world => {
                state.blocks().tool(GlobeTool::Vertex).is_none()
            }
            Command::BrushPanel => docks::show(state).panel(docks::PanelId::Tool),
            Command::Toolbox => world,
            Command::Panel(p) => p.of(state.workspace) && docks::can_toggle(state, p),
            _ => true,
        }
    }

    /// Runs the command if it can act now. Returns true if it ran.
    pub fn run(self, state: &mut AppState) -> bool {
        if !self.enabled(state) {
            return false;
        }
        match self {
            Command::NewWorld => {
                state.world_form = Some(WorldForm::new_world());
            }
            Command::WorldProperties => {
                state.world_form = Some(WorldForm::properties(&state.doc.project.world));
            }
            Command::Save => {
                state.actions.push(Action::Save);
            }
            Command::AllWorlds => {
                state.actions.push(Action::ShowProjects);
            }
            Command::OpenWorld => {
                state
                    .desk
                    .menu
                    .open_worlds(state.projects.paths(state.files.as_ref()));
            }
            Command::Export => {
                state.export_form = Some(export_form::ExportForm::new(state));
            }
            Command::Undo => {
                state.undo();
            }
            Command::Redo => {
                state.redo();
            }
            Command::Delete => {
                delete(state);
            }
            Command::Clear => {
                clear(state);
            }
            Command::ClosePath => {
                let _ = state.measure.close();
            }
            Command::Workspace(w) => {
                state.workspace = w;
            }
            Command::LeftDock => {
                state.desk.docks.left_open ^= true;
            }
            Command::RightDock => {
                state.desk.docks.right_open ^= true;
            }
            Command::Theme(t) => {
                state.desk.theme = t;
            }
            Command::Tool(tool) => {
                choose(state, tool);
            }
            Command::BrushPanel => docks::open(state, docks::PanelId::Tool),
            Command::Toolbox => docks::open(state, docks::PanelId::Toolbox),
            Command::Panel(p) => docks::toggle(state, p),
            Command::ResetPanels => docks::reset(state),
            Command::Settings => state.settings_page = Some(Default::default()),
            Command::About => state.about = true,
        }
        true
    }
}

/// Chooses a tool of the open workspace.
fn choose(state: &mut AppState, tool: Tool) {
    let brush = |state: &mut AppState, mode| {
        state.globe.tool = GlobeTool::Brush;
        state.globe.brush.mode = mode;
    };
    match (state.workspace, tool) {
        (_, Tool::Measure) => {
            if !state.measuring() {
                pad::toggle_measure(state);
            }
        }
        (Workspace::Globe, Tool::Raise) => brush(state, Mode::Raise),
        (Workspace::Globe, Tool::Lower) => brush(state, Mode::Lower),
        (Workspace::Globe, Tool::Smooth) => brush(state, Mode::Smooth),
        (Workspace::Globe, Tool::Flatten) => brush(state, Mode::Flatten),
        (Workspace::Globe, t) => {
            state.globe.tool = match t {
                Tool::Line => GlobeTool::Line,
                Tool::Point => GlobeTool::Point,
                Tool::Select => GlobeTool::Select,
                Tool::Vertex => GlobeTool::Vertex,
                _ => GlobeTool::Pan,
            }
        }
        (Workspace::Atlas, t) => {
            state.atlas.tool = match t {
                Tool::Frame => AtlasTool::Frame,
                Tool::Select => AtlasTool::Select,
                Tool::Vertex => AtlasTool::Vertex,
                Tool::Label => AtlasTool::Furniture(ItemKind::Text),
                _ => AtlasTool::Pan,
            }
        }
    }
}

/// True if Delete has something to delete.
fn can_delete(state: &AppState) -> bool {
    if layers_focused(state) {
        return !focused_layers(state).is_empty();
    }
    match state.workspace {
        Workspace::Globe if state.globe.selecting() => !state.feature_selection.is_empty(),
        Workspace::Globe if state.globe.vertexing() => !state.vertex_selection.is_empty(),
        Workspace::Globe => false,
        Workspace::Atlas => match state.atlas.tool {
            AtlasTool::Select if state.atlas.entered.is_some() => false,
            AtlasTool::Select | AtlasTool::Frame | AtlasTool::Furniture(_) => {
                atlas::has_selection(state)
            }
            AtlasTool::Vertex => !state.atlas.vertices.is_empty(),
            _ => false,
        },
    }
}

/// True if the layer list of the World workspace has the keyboard focus.
fn layers_focused(state: &AppState) -> bool {
    state.workspace == Workspace::Globe && state.pad.cards.focus
}

/// The layers that Delete deletes in the layer list: the picked layers, or
/// the selected layer.
fn focused_layers(state: &AppState) -> Vec<LayerId> {
    let picked = state.pad.cards.picked();
    if !picked.is_empty() {
        return picked;
    }
    let selected = state.selected_layer;
    let selected = selected.and_then(|l| pad::layer_id(state, l));
    selected.into_iter().collect()
}

/// Deletes the selection of the active tool.
fn delete(state: &mut AppState) {
    if layers_focused(state) {
        let layers = focused_layers(state);
        state
            .pad
            .cards
            .lists
            .values_mut()
            .for_each(|l| l.clear_for_change());
        state.remove_layers(&layers);
        return;
    }
    match state.workspace {
        Workspace::Globe if state.globe.selecting() => state.delete_selection(),
        Workspace::Globe => state.delete_vertices(),
        Workspace::Atlas if state.atlas.tool == AtlasTool::Vertex => {
            atlas::delete_vertices(state);
        }
        Workspace::Atlas => atlas::delete_selection(state),
    }
}

/// True if Esc has something to clear.
fn can_clear(state: &AppState) -> bool {
    if state.measuring() {
        return true;
    }
    match state.workspace {
        Workspace::Globe => state.globe.selecting() || state.globe.vertexing(),
        Workspace::Atlas => !matches!(state.atlas.tool, AtlasTool::Move),
    }
}

/// Clears the path, the selection, or the entered frame.
fn clear(state: &mut AppState) {
    if state.measuring() {
        state.measure.clear();
        return;
    }
    match state.workspace {
        Workspace::Globe if state.globe.selecting() => state.set_feature_selection(Vec::new()),
        Workspace::Globe => state.vertex_selection.clear(),
        Workspace::Atlas => match state.atlas.tool {
            AtlasTool::Select if state.atlas.entered.is_some() => atlas::exit_frame(state),
            AtlasTool::Select | AtlasTool::Vertex => atlas::deselect(state),
            _ => atlas::clear_selection(state),
        },
    }
}
