//! The docks of the iPad layout: the panels of Vale, and the file that
//! keeps the docks of the two workspaces.

use std::path::Path;

use super::Panel;

pub use vale_shell::dock::{BAR, Drop, MAX_WIDTH, MIN_WIDTH, NAMES_WIDTH, PANE_MIN, WIDTH, fit};

/// The dock of one workspace.
pub type Dock = vale_shell::dock::Dock<Panel>;
/// A pane of the dock.
pub type Pane = vale_shell::dock::Pane<Panel>;
/// A group of the panels of a frame that share one pane.
pub type Group = vale_shell::dock::Group<Panel>;

/// The file of the docks in the state folder.
const FILE: &str = "panels.txt";

/// The names of panels that older files have and the app does not.
const REMOVED: [&str; 1] = ["maps"];

/// The names of the panels in the file.
const NAMES: [(Panel, &str); 9] = [
    (Panel::Brush, "brush"),
    (Panel::Snap, "snap"),
    (Panel::Layers, "layers"),
    (Panel::Toolbox, "toolbox"),
    (Panel::Attributes, "attributes"),
    (Panel::Properties, "properties"),
    (Panel::Projection, "projection"),
    (Panel::Labels, "labels"),
    (Panel::Pages, "pages"),
];

/// The names of panels of older files that are part of Properties now.
const PROPERTIES: [&str; 2] = ["frame", "item"];

/// The panels of a map frame in the Atlas workspace.
pub const FRAME_PANELS: [Panel; 4] = [
    Panel::Properties,
    Panel::Projection,
    Panel::Layers,
    Panel::Labels,
];

/// The first arrangement of the panels of a frame: each panel in a group of
/// its own.
pub fn first_arrangement() -> Vec<Group> {
    (FRAME_PANELS.iter())
        .map(|p| Group {
            tabs: vec![*p],
            active: 0,
        })
        .collect()
}

/// The dock of the Atlas workspace, whose panels of a frame open in the
/// panes of their groups.
pub fn atlas_dock() -> Dock {
    Dock::with_groups(first_arrangement())
}

/// The docks of the two workspaces.
#[derive(Clone, Debug, PartialEq)]
pub struct Docks {
    pub world: Dock,
    pub atlas: Dock,
}

impl Default for Docks {
    fn default() -> Docks {
        Docks {
            world: Dock::new(),
            atlas: atlas_dock(),
        }
    }
}

impl Docks {
    /// The text of the file: the width, the panes, the collapsed state,
    /// and the closed panels of each dock, and the arrangement of the
    /// panels of a frame in the Atlas.
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        for (key, dock) in [("world", &self.world), ("atlas", &self.atlas)] {
            lines.push(format!("{key} width {}", dock.width));
            if dock.collapsed {
                lines.push(format!("{key} collapsed"));
            }
            // The panel of a fit is open only while the fit is.
            for mut pane in dock.user_panes() {
                if let Some(i) = pane.tabs.iter().position(|t| *t == Panel::Fit) {
                    pane.tabs.remove(i);
                    if pane.active > i {
                        pane.active -= 1;
                    }
                    pane.active = pane.active.min(pane.tabs.len().saturating_sub(1));
                }
                if pane.tabs.is_empty() {
                    continue;
                }
                let active = pane.active;
                let names: Vec<&str> = pane.tabs.iter().map(|t| name(*t)).collect();
                let height = pane.height.map_or("auto".to_owned(), |h| h.to_string());
                let fold = if pane.folded { " folded" } else { "" };
                lines.push(format!(
                    "{key} pane {} {active} {height}{fold}",
                    names.join(",")
                ));
            }
            let closed: Vec<Panel> = (dock.closed.iter().copied())
                .filter(|t| *t != Panel::Fit)
                .collect();
            if !closed.is_empty() {
                let names: Vec<&str> = closed.iter().map(|t| name(*t)).collect();
                lines.push(format!("{key} closed {}", names.join(",")));
            }
        }
        for group in &self.atlas.arrangement {
            let names: Vec<&str> = group.tabs.iter().map(|t| name(*t)).collect();
            lines.push(format!("atlas group {} {}", names.join(","), group.active));
        }
        lines.join("\n")
    }

    /// Puts back the docks of the text of a file. A bad line has no effect.
    pub fn load(&mut self, text: &str) {
        let mut groups = Vec::new();
        for line in text.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            let dock = match words.first() {
                Some(&"world") => &mut self.world,
                Some(&"atlas") => &mut self.atlas,
                _ => continue,
            };
            match words[1..] {
                ["width", width] => {
                    if let Some(w) = width.parse::<f32>().ok().filter(|w| w.is_finite()) {
                        dock.set_width(w);
                    }
                }
                ["collapsed"] => dock.collapsed = true,
                ["closed", names] => {
                    let panels = names.split(',').filter_map(panel);
                    dock.remember(&panels.collect::<Vec<_>>());
                }
                // A fifth field other than "folded" is of an older file, and
                // has no effect.
                ["pane", tabs, active, height] | ["pane", tabs, active, height, _] => {
                    if let Some(mut pane) = parse_pane(tabs, active, height)
                        && pane.tabs.iter().all(|t| !dock.is_open(*t))
                    {
                        pane.folded = words.get(5) == Some(&"folded");
                        dock.panes.push(pane);
                    }
                }
                ["group", tabs, active] if words[0] == "atlas" => {
                    groups.push(parse_pane(tabs, active, "auto"));
                }
                _ => {}
            }
        }
        // The arrangement holds each panel of a frame one time, or the
        // first arrangement stays.
        let groups: Option<Vec<Group>> = groups
            .into_iter()
            .map(|g| {
                g.map(|p| Group {
                    tabs: p.tabs,
                    active: p.active,
                })
            })
            .collect();
        // The first arrangement of an older file is one group of all the
        // panels of a frame.
        let old = [Group {
            tabs: FRAME_PANELS.to_vec(),
            active: 0,
        }];
        if let Some(groups) = groups.filter(|g| g[..] != old) {
            let mut all: Vec<Panel> = groups.iter().flat_map(|g| g.tabs.clone()).collect();
            let count = all.len();
            all.sort_by_key(|p| FRAME_PANELS.iter().position(|f| f == p));
            all.dedup();
            if count == FRAME_PANELS.len() && all == FRAME_PANELS {
                self.atlas.arrangement = groups;
            }
        }
    }
}

fn name(panel: Panel) -> &'static str {
    NAMES
        .iter()
        .find_map(|(p, name)| (*p == panel).then_some(*name))
        .unwrap_or_default()
}

/// The panel with this name in the file.
fn panel(name: &str) -> Option<Panel> {
    if PROPERTIES.contains(&name) {
        return Some(Panel::Properties);
    }
    NAMES.iter().find_map(|(p, n)| (*n == name).then_some(*p))
}

/// A pane of the file. A tab of a panel that the app no longer has drops
/// out.
fn parse_pane(tabs: &str, active: &str, height: &str) -> Option<Pane> {
    let mut active = active.parse::<usize>().ok()?;
    let names: Vec<&str> = tabs.split(',').collect();
    if active >= names.len() {
        return None;
    }
    let mut panels = Vec::new();
    for (i, tab) in names.iter().enumerate() {
        // Frame and Item of an older file are one tab, Properties.
        let joined = PROPERTIES.contains(tab) && panels.contains(&Panel::Properties);
        if REMOVED.contains(tab) || joined {
            if i < active || (i == active && active > 0) {
                active -= 1;
            }
            continue;
        }
        let panel = panel(tab)?;
        if panels.contains(&panel) {
            return None;
        }
        panels.push(panel);
    }
    if panels.is_empty() {
        return None;
    }
    let active = active.min(panels.len() - 1);
    let height = match height {
        "auto" => None,
        h => Some(
            h.parse::<f32>()
                .ok()
                .filter(|h| h.is_finite() && *h > 0.0)?,
        ),
    };
    let mut pane = Pane::with_tabs(panels, active);
    pane.height = height;
    Some(pane)
}

/// The text of the file in the state folder `dir`. `None`: the folder has
/// no file.
pub fn read(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(FILE)).ok()
}

/// Writes the file to the state folder `dir`. A stop of the app during the
/// write leaves the old file.
pub fn write(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{FILE}.partial"));
    std::fs::write(&partial, text)?;
    std::fs::rename(partial, dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dock(panes: &[&[Panel]]) -> Dock {
        let mut dock = Dock::new();
        for tabs in panes {
            dock.panes.push(Pane::with_tabs(tabs.to_vec(), 0));
        }
        dock
    }

    fn tabs(dock: &Dock) -> Vec<Vec<Panel>> {
        dock.panes.iter().map(|p| p.tabs.clone()).collect()
    }

    #[test]
    fn a_panel_that_the_user_opens_shows_a_collapsed_dock() {
        let mut d = dock(&[&[Panel::Layers]]);
        d.collapsed = true;
        d.open(Panel::Toolbox);
        assert!(!d.collapsed);
        // A selection keeps the dock collapsed.
        let mut d = Dock {
            collapsed: true,
            ..atlas_dock()
        };
        d.follow_grouped(Panel::Properties);
        assert!(d.collapsed && d.is_open(Panel::Properties));
        // The tile of a panel in a hidden dock shows it.
        d.toggle(Panel::Properties);
        assert!(!d.collapsed && d.is_open(Panel::Properties));
    }

    #[test]
    fn the_text_keeps_the_panes_of_each_workspace() {
        let mut docks = Docks::default();
        docks.world.open_tabs(&[Panel::Layers, Panel::Toolbox]);
        docks.world.panes[0].active = 1;
        docks.world.panes[0].height = Some(320.0);
        docks.world.open_new(Panel::Brush);
        docks.world.open(Panel::Attributes);
        docks.world.width = 460.0;
        docks.world.collapsed = true;
        docks.atlas.open(Panel::Pages);
        let mut back = Docks::default();
        back.load(&docks.text());
        assert_eq!(back.world.width, 460.0);
        assert_eq!(
            tabs(&back.world),
            vec![
                vec![Panel::Layers, Panel::Toolbox],
                vec![Panel::Brush],
                vec![Panel::Attributes]
            ]
        );
        assert_eq!(back.world.panes[0].active, 1);
        assert_eq!(back.world.panes[0].height, Some(320.0));
        assert!(back.world.collapsed);
        assert_eq!(tabs(&back.atlas), vec![vec![Panel::Pages]]);
        assert_eq!(back.atlas.width, WIDTH);
        assert!(!back.atlas.collapsed);
    }

    #[test]
    fn a_pane_of_an_older_file_loads() {
        let mut docks = Docks::default();
        docks.load("world pane layers,toolbox 1 auto pinned\nworld pane brush 0 200");
        assert_eq!(
            tabs(&docks.world),
            vec![vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]]
        );
        assert_eq!(docks.world.panes[0].active, 1);
        assert_eq!(docks.world.panes[1].height, Some(200.0));
    }

    #[test]
    fn the_text_keeps_a_folded_pane_and_an_older_file_has_open_panes() {
        let mut docks = Docks::default();
        docks.world.open_tabs(&[Panel::Layers, Panel::Toolbox]);
        docks.world.open(Panel::Brush);
        docks.world.fold(0);
        let mut back = Docks::default();
        back.load(&docks.text());
        let folded: Vec<bool> = back.world.panes.iter().map(|p| p.folded).collect();
        assert_eq!(folded, [true, false]);
        let mut old = Docks::default();
        old.load("world pane layers,toolbox 1 auto\nworld pane brush 0 200 pinned");
        assert!(old.world.panes.iter().all(|p| !p.folded));
        assert_eq!(old.world.panes.len(), 2);
    }

    #[test]
    fn a_selection_opens_a_folded_pane_only_for_a_panel_that_it_opens() {
        let mut d = atlas_dock();
        d.open(Panel::Properties);
        d.fold(0);
        d.follow(Panel::Properties);
        assert!(d.panes[0].folded);
        // Projection joins the pane of its group, which opens.
        d.arrangement = vec![Group {
            tabs: vec![Panel::Properties, Panel::Projection],
            active: 0,
        }];
        d.follow(Panel::Projection);
        assert_eq!(tabs(&d), vec![vec![Panel::Properties, Panel::Projection]]);
        assert!(!d.panes[0].folded);
        // A tile opens the pane of an open panel, and does not close it.
        d.fold(0);
        d.toggle(Panel::Projection);
        assert!(!d.panes[0].folded && d.shows(Panel::Projection));
    }

    #[test]
    fn a_bad_line_has_no_effect() {
        let mut docks = Docks::default();
        docks.load(
            "world width wide\nworld pane moon 0 auto\nworld pane layers 3 auto\n\
             world pane layers,layers 0 auto\nmoon width 400\nworld pane layers 0 -5\n\
             world width 9000\nworld pane toolbox 0 auto",
        );
        assert_eq!(tabs(&docks.world), vec![vec![Panel::Toolbox]]);
        assert_eq!(docks.world.width, MAX_WIDTH);
    }

    #[test]
    fn a_selected_frame_opens_only_the_frame_panel() {
        let mut d = atlas_dock();
        d.follow_grouped(Panel::Properties);
        assert_eq!(tabs(&d), vec![vec![Panel::Properties]]);
        assert_eq!(d.focus, Some(Panel::Properties));
        // An open panel of a frame keeps a second pane from opening.
        d.close(Panel::Properties);
        d.open(Panel::Labels);
        d.closed.clear();
        d.follow_grouped(Panel::Properties);
        assert_eq!(tabs(&d), vec![vec![Panel::Labels]]);
    }

    #[test]
    fn a_selection_does_not_open_a_panel_that_the_user_closed() {
        let mut d = atlas_dock();
        d.follow_grouped(Panel::Properties);
        d.close(Panel::Properties);
        d.follow_grouped(Panel::Properties);
        assert!(d.panes.is_empty());
        d.follow(Panel::Pages);
        d.close_pane(0);
        d.follow(Panel::Pages);
        d.follow(Panel::Attributes);
        d.close_all();
        d.follow(Panel::Attributes);
        assert!(d.panes.is_empty());
        assert_eq!(
            d.closed,
            vec![Panel::Properties, Panel::Pages, Panel::Attributes]
        );
        // Its tile opens it and forgets that the user closed it.
        d.open(Panel::Properties);
        assert_eq!(tabs(&d), vec![vec![Panel::Properties]]);
        assert_eq!(d.closed, vec![Panel::Pages, Panel::Attributes]);
    }

    #[test]
    fn a_selection_keeps_the_tab_that_shows() {
        let mut d = atlas_dock();
        d.open_tabs(&[Panel::Properties, Panel::Pages]);
        d.panes[0].active = 1;
        d.collapsed = true;
        d.follow(Panel::Properties);
        assert_eq!(d.panes[0].active, 1);
        // A panel that a selection opens does not show a hidden dock. A
        // panel that the user opens does.
        d.follow(Panel::Attributes);
        assert!(d.collapsed && d.is_open(Panel::Attributes));
        d.open(Panel::Labels);
        assert!(!d.collapsed);
    }

    #[test]
    fn the_frame_and_the_item_of_an_older_file_are_properties() {
        let mut docks = Docks::default();
        docks.load("atlas pane frame,item,pages 1 auto\natlas pane item 0 auto");
        assert_eq!(
            tabs(&docks.atlas),
            vec![vec![Panel::Properties, Panel::Pages]]
        );
        assert_eq!(docks.atlas.panes[0].active, 0);
    }

    #[test]
    fn reset_forgets_the_closed_panels_and_the_arrangement() {
        let mut d = atlas_dock();
        d.open(Panel::Properties);
        d.open(Panel::Labels);
        d.move_tab(Panel::Labels, Drop::Merge { pane: 0, index: 1 });
        d.learn();
        assert_eq!(
            d.arrangement[0].tabs,
            vec![Panel::Properties, Panel::Labels]
        );
        d.close_all();
        d.reset();
        assert!(d.closed.is_empty());
        assert_eq!(d.arrangement, first_arrangement());
        d.follow_grouped(Panel::Properties);
        assert_eq!(tabs(&d), vec![vec![Panel::Properties]]);
    }

    #[test]
    fn a_panel_of_a_frame_opens_in_the_pane_of_its_group() {
        let mut d = atlas_dock();
        d.open(Panel::Properties);
        d.open(Panel::Projection);
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Properties], vec![Panel::Projection]]
        );
        // Projection joins Frame as a tab, and Projection is the open tab.
        d.move_tab(Panel::Projection, Drop::Merge { pane: 0, index: 1 });
        d.learn();
        // A closed panel stays in its group, and opens in its pane again.
        d.close(Panel::Projection);
        d.learn();
        assert_eq!(
            d.arrangement[0].tabs,
            vec![Panel::Properties, Panel::Projection]
        );
        d.open(Panel::Projection);
        assert_eq!(tabs(&d), vec![vec![Panel::Properties, Panel::Projection]]);
        // With no panel of its group open, a panel opens in a new pane.
        d.open(Panel::Labels);
        assert_eq!(d.panes.len(), 2);
    }

    #[test]
    fn the_text_keeps_the_closed_panels() {
        let mut docks = Docks::default();
        docks.atlas.open(Panel::Pages);
        docks.atlas.close(Panel::Pages);
        docks.atlas.close(Panel::Properties);
        docks.atlas.open(Panel::Properties);
        docks.atlas.close(Panel::Properties);
        docks.world.open(Panel::Brush);
        docks.world.close_all();
        let mut back = Docks::default();
        back.load(&docks.text());
        assert_eq!(back.atlas.closed, vec![Panel::Pages, Panel::Properties]);
        assert_eq!(back.world.closed, vec![Panel::Brush]);
    }

    #[test]
    fn an_older_file_loads() {
        let mut docks = Docks::default();
        docks.load(
            "atlas width 400\natlas pane frame,maps,labels 2 auto\natlas pane maps 0 auto\n\
             atlas group frame,projection,layers,labels 0",
        );
        assert_eq!(
            tabs(&docks.atlas),
            vec![vec![Panel::Properties, Panel::Labels]]
        );
        assert!(docks.atlas.shows(Panel::Labels));
        assert!(docks.atlas.closed.is_empty());
        // The one group of four tabs of an older file gives way to the first
        // arrangement.
        assert_eq!(docks.atlas.arrangement, first_arrangement());
        docks.load("atlas closed maps,pages");
        assert_eq!(docks.atlas.closed, vec![Panel::Pages]);
    }

    #[test]
    fn the_text_keeps_the_arrangement_of_the_atlas() {
        let mut docks = Docks::default();
        docks.atlas.arrangement = vec![
            Group {
                tabs: vec![Panel::Labels, Panel::Properties],
                active: 1,
            },
            Group {
                tabs: vec![Panel::Projection, Panel::Layers],
                active: 0,
            },
        ];
        let mut back = Docks::default();
        back.load(&docks.text());
        assert_eq!(back.atlas.arrangement, docks.atlas.arrangement);
        // An arrangement without each panel of a frame has no effect.
        let mut back = Docks::default();
        back.load("atlas group frame,projection 0\natlas group layers 0");
        assert_eq!(back.atlas.arrangement, first_arrangement());
    }
}
