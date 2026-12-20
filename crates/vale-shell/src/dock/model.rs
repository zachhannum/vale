//! The model of the dock: the panes in one column on the right edge. A pane
//! holds one or more panels as tabs. This model has no egui.

use std::fmt::Debug;
use std::hash::Hash;

use crate::pad::metrics::ROW;

/// The id of a panel. The app owns its panels and gives each one an id.
pub trait PanelId: Copy + Eq + Hash + Debug + Send + Sync + 'static {}

impl<T: Copy + Eq + Hash + Debug + Send + Sync + 'static> PanelId for T {}

/// The width of the dock at first.
pub const WIDTH: f32 = 340.0;
/// The narrowest dock.
pub const MIN_WIDTH: f32 = 300.0;
/// The widest dock.
pub const MAX_WIDTH: f32 = 520.0;
/// From this width, each tab shows its name.
pub const NAMES_WIDTH: f32 = 420.0;
/// The height of the bar below each pane, which sets its height.
pub const BAR: f32 = 24.0;
/// A pane is never shorter than its header and two rows.
pub const PANE_MIN: f32 = ROW + 2.0 * 48.0;
/// A panel that opens gets a new pane only if each pane keeps its header
/// and five rows.
pub const PANE_NEW: f32 = ROW + 5.0 * 48.0;

/// A group of panels that share one pane. A panel of a group that opens
/// goes into the pane of an open panel of its group.
#[derive(Clone, Debug, PartialEq)]
pub struct Group<P> {
    pub tabs: Vec<P>,
    /// The index of the open tab.
    pub active: usize,
}

/// A pane of the dock.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane<P> {
    pub tabs: Vec<P>,
    /// The index of the open tab.
    pub active: usize,
    /// The height that the user gave the pane. `None`: the height of its
    /// content.
    pub height: Option<f32>,
    /// The panes that joined this pane as tabs because the dock had no room
    /// for them. They come back when the room is there.
    pub joined: Vec<Pane<P>>,
    /// The pane shows only its header.
    pub folded: bool,
}

impl<P: PanelId> Pane<P> {
    pub fn new(panel: P) -> Pane<P> {
        Pane {
            tabs: vec![panel],
            active: 0,
            height: None,
            joined: Vec::new(),
            folded: false,
        }
    }

    /// A pane with these tabs.
    pub fn with_tabs(tabs: Vec<P>, active: usize) -> Pane<P> {
        Pane {
            tabs,
            active,
            height: None,
            joined: Vec::new(),
            folded: false,
        }
    }

    /// The pane as the user arranged it, and the panes that joined it for
    /// lack of room. A tab that left the pane leaves its joined pane too.
    fn split(&self) -> Vec<Pane<P>> {
        let joined: Vec<P> = self.joined.iter().flat_map(|p| p.tabs.clone()).collect();
        let own: Vec<P> = (self.tabs.iter())
            .filter(|t| !joined.contains(t))
            .copied()
            .collect();
        let mut out = Vec::new();
        let shown = self.panel();
        for (tabs, pane) in std::iter::once((own, self)).chain(self.joined.iter().map(|j| {
            let tabs = (j.tabs.iter())
                .filter(|t| self.tabs.contains(t))
                .copied()
                .collect();
            (tabs, j)
        })) {
            if tabs.is_empty() {
                continue;
            }
            let active = match tabs.iter().position(|t| *t == shown) {
                Some(i) => i,
                None => (pane.tabs.get(pane.active))
                    .and_then(|a| tabs.iter().position(|t| t == a))
                    .unwrap_or(0),
            };
            out.push(Pane {
                tabs,
                active,
                height: pane.height,
                joined: Vec::new(),
                folded: pane.folded,
            });
        }
        out
    }

    /// The open tab.
    pub fn panel(&self) -> P {
        self.tabs[self.active.min(self.tabs.len() - 1)]
    }

    /// The least height of the pane: its header if it is folded.
    fn least(&self) -> f32 {
        if self.folded { ROW } else { PANE_MIN }
    }
}

/// Where a tab goes at the end of a drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drop {
    /// Into the pane with this index, as the tab with this index.
    Merge { pane: usize, index: usize },
    /// Into a new pane, at this index of the column.
    Split { at: usize },
}

/// The panes of the dock, its width, and its open or collapsed state.
#[derive(Clone, Debug, PartialEq)]
pub struct Dock<P> {
    pub width: f32,
    pub panes: Vec<Pane<P>>,
    /// The panel that opened or that the user chose last. A compact screen
    /// shows its pane.
    pub focus: Option<P>,
    /// The height of the room for the panes in the last frame.
    pub room: f32,
    /// The groups of the panels that share a pane, in the order of the
    /// dock.
    pub arrangement: Vec<Group<P>>,
    /// The first arrangement. Its panels are the grouped panels.
    pub first: Vec<Group<P>>,
    /// The dock is off the right edge, with its panes as they were.
    pub collapsed: bool,
    /// The panels that the user closed. A selection does not open them.
    pub closed: Vec<P>,
}

impl<P: PanelId> Default for Dock<P> {
    fn default() -> Dock<P> {
        Dock {
            width: WIDTH,
            panes: Vec::new(),
            focus: None,
            room: f32::INFINITY,
            arrangement: Vec::new(),
            first: Vec::new(),
            collapsed: false,
            closed: Vec::new(),
        }
    }
}

impl<P: PanelId> Dock<P> {
    /// A dock with no groups of panels.
    pub fn new() -> Dock<P> {
        Dock::default()
    }

    /// A dock whose panels in `first` open in the panes of their groups.
    pub fn with_groups(first: Vec<Group<P>>) -> Dock<P> {
        Dock {
            arrangement: first.clone(),
            first,
            ..Dock::default()
        }
    }

    /// The panel is in a group.
    fn grouped(&self, panel: &P) -> bool {
        self.first.iter().any(|g| g.tabs.contains(panel))
    }

    /// The index of the pane of a panel, and the index of its tab.
    pub fn find(&self, panel: P) -> Option<(usize, usize)> {
        self.panes.iter().enumerate().find_map(|(i, pane)| {
            let tab = pane.tabs.iter().position(|p| *p == panel)?;
            Some((i, tab))
        })
    }

    /// The panel is a tab of a pane.
    pub fn is_open(&self, panel: P) -> bool {
        self.find(panel).is_some()
    }

    /// The panel is the open tab of its pane.
    pub fn shows(&self, panel: P) -> bool {
        self.find(panel)
            .is_some_and(|(i, tab)| self.panes[i].active == tab)
    }

    /// The panes fit in the room. A folded pane needs only its header.
    fn fits(&self) -> bool {
        let need: f32 = self.panes.iter().map(|p| p.least() + BAR).sum();
        self.panes.len() <= 1 || need <= self.room
    }

    /// The room holds one more pane, and each unfolded pane keeps
    /// `PANE_NEW`.
    fn has_room_for_new(&self) -> bool {
        let least = |p: &Pane<P>| if p.folded { ROW } else { PANE_NEW };
        let need: f32 = self.panes.iter().map(|p| least(p) + BAR).sum();
        self.panes.is_empty() || need + PANE_NEW + BAR <= self.room
    }

    /// The pane of a panel is folded.
    pub fn folded(&self, panel: P) -> bool {
        self.find(panel).is_some_and(|(i, _)| self.panes[i].folded)
    }

    /// Folds the pane with index `i`, or opens a folded pane.
    pub fn fold(&mut self, i: usize) {
        if let Some(pane) = self.panes.get_mut(i) {
            pane.folded = !pane.folded;
        }
    }

    /// A tap on a tab. A tap on the open tab folds or opens the pane, and a
    /// tap on another tab shows that tab in the open pane.
    pub fn tap_tab(&mut self, pane: usize, tab: usize) {
        let Some(p) = self.panes.get_mut(pane) else {
            return;
        };
        if tab == p.active {
            p.folded = !p.folded;
        } else {
            p.folded = false;
        }
        self.focus(pane, tab);
    }

    /// Shows a panel at the request of the user, and forgets that the user
    /// closed it.
    pub fn open(&mut self, panel: P) {
        self.closed.retain(|p| *p != panel);
        self.collapsed = false;
        self.place(panel);
    }

    /// Opens a panel for a new selection, if the user did not close it. An
    /// open panel stays as it is, so its pane keeps the tab that shows.
    pub fn follow(&mut self, panel: P) {
        if !self.is_open(panel) && !self.closed.contains(&panel) {
            self.place(panel);
        }
    }

    /// Opens a grouped panel for a new selection, if no grouped panel is
    /// open and the user did not close the panel.
    pub fn follow_grouped(&mut self, panel: P) {
        let open = (self.first.iter()).any(|g| g.tabs.iter().any(|p| self.is_open(*p)));
        if !open {
            self.follow(panel);
        }
    }

    /// Shows a panel. An open panel becomes the open tab of its pane. A
    /// closed grouped panel joins the pane of the other panels of its
    /// group. Another closed panel opens in a new pane at the bottom if each
    /// pane keeps `PANE_NEW`, and else as a tab of the last pane. The pane of
    /// the panel opens if it is folded.
    fn place(&mut self, panel: P) {
        self.add(panel);
        if let Some((i, _)) = self.find(panel) {
            self.panes[i].folded = false;
        }
    }

    fn add(&mut self, panel: P) {
        self.focus = Some(panel);
        if let Some((i, tab)) = self.find(panel) {
            self.panes[i].active = tab;
            return;
        }
        if let Some(group) = self.arrangement.iter().find(|g| g.tabs.contains(&panel))
            && let Some((i, _)) = (group.tabs.iter())
                .filter(|p| **p != panel)
                .find_map(|p| self.find(*p))
        {
            // The tab goes after the open tabs that are before it in the
            // group.
            let before: Vec<P> = (group.tabs.iter())
                .take_while(|p| **p != panel)
                .copied()
                .collect();
            let pane = &mut self.panes[i];
            let at = (pane.tabs.iter())
                .rposition(|t| before.contains(t))
                .map_or(0, |p| p + 1);
            pane.tabs.insert(at, panel);
            pane.active = at;
            return;
        }
        if !self.has_room_for_new()
            && let Some(last) = self.panes.last_mut()
        {
            last.tabs.push(panel);
            last.active = last.tabs.len() - 1;
            return;
        }
        self.panes.push(Pane::new(panel));
        self.keep_in(self.room);
    }

    /// Takes the arrangement of the grouped panels from the panes. A
    /// closed panel stays in the group of the panels that it was with.
    pub fn learn(&mut self) {
        let mut groups: Vec<Group<P>> = Vec::new();
        for pane in self.user_panes() {
            let tabs: Vec<P> = (pane.tabs.iter())
                .filter(|t| self.grouped(t))
                .copied()
                .collect();
            if tabs.is_empty() {
                continue;
            }
            let active = tabs.iter().position(|t| *t == pane.panel()).unwrap_or(0);
            groups.push(Group { tabs, active });
        }
        if groups.is_empty() {
            return;
        }
        for old in &self.arrangement {
            let has = |groups: &[Group<P>], p: &P| groups.iter().any(|g| g.tabs.contains(p));
            let closed: Vec<P> = (old.tabs.iter())
                .filter(|p| !has(&groups, p))
                .copied()
                .collect();
            if closed.is_empty() {
                continue;
            }
            let mate =
                (old.tabs.iter()).find_map(|m| groups.iter().position(|g| g.tabs.contains(m)));
            match mate {
                Some(i) => groups[i].tabs.extend(closed),
                None => groups.push(Group {
                    tabs: closed,
                    active: 0,
                }),
            }
        }
        self.arrangement = groups;
    }

    /// The panes as the user arranged them, with the panes that joined
    /// another pane for lack of room on their own.
    pub fn user_panes(&self) -> Vec<Pane<P>> {
        self.panes.iter().flat_map(Pane::split).collect()
    }

    /// Opens a panel in a new pane at the bottom.
    pub fn open_new(&mut self, panel: P) {
        self.remove(panel);
        self.closed.retain(|p| *p != panel);
        self.panes.push(Pane::new(panel));
        self.focus = Some(panel);
        self.collapsed = false;
    }

    /// Opens the panels as the tabs of one new pane.
    pub fn open_tabs(&mut self, panels: &[P]) {
        for panel in panels {
            self.remove(*panel);
        }
        self.closed.retain(|p| !panels.contains(p));
        let mut tabs = panels.to_vec();
        tabs.dedup();
        if tabs.is_empty() {
            return;
        }
        self.focus = tabs.first().copied();
        self.collapsed = false;
        self.panes.push(Pane::with_tabs(tabs, 0));
    }

    /// Closes a panel at the request of the user. A selection does not
    /// open it again.
    pub fn close(&mut self, panel: P) {
        if self.remove(panel) {
            self.remember(&[panel]);
        }
    }

    /// Takes a panel out of its pane. Returns true if it was open.
    fn remove(&mut self, panel: P) -> bool {
        let Some((i, tab)) = self.find(panel) else {
            return false;
        };
        self.remove_tab(i, tab);
        if self.focus == Some(panel) {
            self.focus = self.panes.last().map(Pane::panel);
        }
        true
    }

    /// Keeps the panels as closed by the user.
    pub fn remember(&mut self, panels: &[P]) {
        for panel in panels {
            if !self.closed.contains(panel) {
                self.closed.push(*panel);
            }
        }
    }

    /// Closes the pane with this index, at the request of the user.
    pub fn close_pane(&mut self, i: usize) {
        if i < self.panes.len() {
            let pane = self.panes.remove(i);
            self.remember(&pane.tabs);
            if self.focus.is_some_and(|f| pane.tabs.contains(&f)) {
                self.focus = self.panes.last().map(Pane::panel);
            }
        }
    }

    /// Closes all panes at the request of the user.
    pub fn close_all(&mut self) {
        let open: Vec<P> = self.panes.iter().flat_map(|p| p.tabs.clone()).collect();
        self.remember(&open);
        self.panes.clear();
        self.focus = None;
    }

    /// The panels of all panes, in the order of the dock. A compact screen
    /// shows them as the tabs of one sheet.
    pub fn all_tabs(&self) -> Vec<P> {
        self.panes.iter().flat_map(|p| p.tabs.clone()).collect()
    }

    /// The panel that a compact screen shows: the panel of the last focus,
    /// or else the open tab of the last pane.
    pub fn sheet_panel(&self) -> Option<P> {
        match self.focus.filter(|f| self.is_open(*f)) {
            Some(focus) => Some(focus),
            None => self.panes.last().map(Pane::panel),
        }
    }

    /// The sheet of a compact screen as one pane: the panels of all panes
    /// as its tabs, with the panel of the sheet open.
    pub fn sheet(&self) -> Option<Pane<P>> {
        let panel = self.sheet_panel()?;
        let tabs = self.all_tabs();
        let active = tabs.iter().position(|t| *t == panel).unwrap_or(0);
        Some(Pane::with_tabs(tabs, active))
    }

    /// Shows the panel in the sheet of a compact screen. It becomes the open
    /// tab of its pane.
    pub fn show_in_sheet(&mut self, panel: P) {
        if let Some((i, tab)) = self.find(panel) {
            self.focus(i, tab);
        }
    }

    /// Closes a panel that shows, shows an open panel that is a tab
    /// behind another, and opens a closed panel.
    pub fn toggle(&mut self, panel: P) {
        // In a hidden dock or a folded pane, the tile shows the panel.
        if self.shows(panel) && !self.collapsed && !self.folded(panel) {
            self.close(panel);
        } else {
            self.open(panel);
        }
    }

    /// Makes a tab the open tab of its pane.
    pub fn focus(&mut self, pane: usize, tab: usize) {
        if let Some(p) = self.panes.get_mut(pane)
            && tab < p.tabs.len()
        {
            p.active = tab;
            self.focus = Some(p.tabs[tab]);
        }
    }

    /// Moves a pane to the place before the pane with index `to`, as the
    /// column was before the move. `to` can be the number of panes.
    pub fn move_pane(&mut self, from: usize, to: usize) {
        if from >= self.panes.len() {
            return;
        }
        let pane = self.panes.remove(from);
        let to = if to > from { to - 1 } else { to };
        self.panes.insert(to.min(self.panes.len()), pane);
    }

    /// Moves a tab out of its pane, to another pane or to a new pane. The
    /// indices of `drop` are of the column before the move.
    pub fn move_tab(&mut self, panel: P, drop: Drop) {
        let Some((from, tab)) = self.find(panel) else {
            return;
        };
        match drop {
            Drop::Merge { pane, .. } if pane == from || pane >= self.panes.len() => {}
            Drop::Split { at } if self.panes[from].tabs.len() == 1 => {
                // A pane with one tab moves as a whole.
                self.move_pane(from, at);
            }
            Drop::Merge { pane, index } => {
                let gone = self.remove_tab(from, tab);
                let pane = if gone && pane > from { pane - 1 } else { pane };
                let target = &mut self.panes[pane];
                let index = index.min(target.tabs.len());
                target.tabs.insert(index, panel);
                target.active = index;
            }
            Drop::Split { at } => {
                self.remove_tab(from, tab);
                let at = at.min(self.panes.len());
                self.panes.insert(at, Pane::new(panel));
            }
        }
        self.focus = Some(panel);
    }

    /// Removes a tab. Returns true if its pane had no other tab, and so
    /// closed.
    fn remove_tab(&mut self, i: usize, tab: usize) -> bool {
        let pane = &mut self.panes[i];
        pane.tabs.remove(tab);
        if pane.tabs.is_empty() {
            self.panes.remove(i);
            return true;
        }
        if pane.active > tab || pane.active >= pane.tabs.len() {
            pane.active = pane.active.saturating_sub(1);
        }
        false
    }

    /// Changes the height of the pane with index `i` by `delta` points.
    /// A pane grows into the free room of the dock, and then takes room
    /// from the panes below it. A pane that gets shorter gives its room to
    /// the panes below it that scroll. `heights` are the heights of the
    /// panes as they show, and `natural` are the heights of their content.
    pub fn resize(&mut self, i: usize, delta: f32, heights: &[f32], natural: &[f32], room: f32) {
        let new = sized(i, delta, heights, natural, room, false);
        self.set_heights(heights, &new, natural);
    }

    /// Grows the pane with index `i` as much as the dock allows. The other
    /// panes get as short as they can.
    pub fn grow(&mut self, i: usize, heights: &[f32], natural: &[f32], room: f32) {
        let new = sized(i, f32::INFINITY, heights, natural, room, true);
        self.set_heights(heights, &new, natural);
    }

    /// Keeps the heights of the panes that changed and of the panes that
    /// scroll. The other panes keep the height of their content.
    fn set_heights(&mut self, old: &[f32], new: &[f32], natural: &[f32]) {
        for (k, pane) in self.panes.iter_mut().enumerate() {
            let (Some(&old), Some(&new), Some(&natural)) = (old.get(k), new.get(k), natural.get(k))
            else {
                continue;
            };
            if (new - old).abs() > 0.01 || new < natural - 0.5 {
                pane.height = Some(new);
            }
        }
    }

    /// Moves a tab of a pane with more than one tab to a new pane below
    /// its pane.
    pub fn split_tab(&mut self, panel: P) {
        if let Some((i, _)) = self.find(panel)
            && self.panes[i].tabs.len() > 1
        {
            self.move_tab(panel, Drop::Split { at: i + 1 });
        }
    }

    /// Puts back the first state: no panes, the first width, the first
    /// arrangement, the dock on the screen, and no closed panels.
    pub fn reset(&mut self) {
        self.panes.clear();
        self.focus = None;
        self.closed.clear();
        self.width = WIDTH;
        self.collapsed = false;
        self.arrangement = self.first.clone();
    }

    /// Fits the panes in `room`. The panes that do not fit show as tabs of
    /// the last pane that fits. They come back as panes of their own when
    /// the room is there.
    pub fn keep_in(&mut self, room: f32) {
        self.room = room;
        // The joined panes come back, and then the panes that do not fit
        // join again.
        if self.panes.iter().any(|p| !p.joined.is_empty()) {
            self.panes = self.user_panes();
        }
        while !self.fits() {
            let extra = self.panes.pop().unwrap_or_else(|| unreachable!());
            let focus = self.focus;
            let last = self.panes.last_mut().unwrap_or_else(|| unreachable!());
            let shows = focus.and_then(|f| extra.tabs.iter().position(|t| *t == f));
            let start = last.tabs.len();
            last.tabs.extend(extra.tabs.iter().copied());
            if let Some(i) = shows {
                last.active = start + i;
            }
            last.joined.push(extra);
        }
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width.clamp(MIN_WIDTH, MAX_WIDTH);
    }
}

/// The heights of the panes after the pane with index `i` changes by
/// `delta`. A pane is never taller than its content, and never shorter
/// than `PANE_MIN` or than its content. With `above`, a pane that grows
/// also takes room from the panes above it.
fn sized(
    i: usize,
    delta: f32,
    heights: &[f32],
    natural: &[f32],
    room: f32,
    above: bool,
) -> Vec<f32> {
    let mut h = heights.to_vec();
    let n = h.len();
    if i >= n || natural.len() != n {
        return h;
    }
    let low = |k: usize, h: &[f32]| PANE_MIN.min(natural[k]).min(h[k]);
    if delta > 0.0 {
        let mut need = delta.min(natural[i] - h[i]).max(0.0);
        let free = (room - h.iter().sum::<f32>() - BAR * n as f32).max(0.0);
        let from_free = need.min(free);
        h[i] += from_free;
        need -= from_free;
        let below = i + 1..n;
        let donors: Vec<usize> = match above {
            true => below.chain((0..i).rev()).collect(),
            false => below.collect(),
        };
        for k in donors {
            let give = need.min(h[k] - low(k, &h)).max(0.0);
            h[k] -= give;
            h[i] += give;
            need -= give;
        }
    } else {
        let mut give = (-delta).min(h[i] - low(i, &h)).max(0.0);
        h[i] -= give;
        for k in i + 1..n {
            let take = give.min(natural[k] - h[k]).max(0.0);
            h[k] += take;
            give -= take;
        }
    }
    h
}

/// The heights of the panes in `room`. `wanted` is the height that each
/// pane wants: the height of its content or the height that the user gave
/// it. A pane that fits keeps its height, and the panes that do not fit
/// share the rest of the room. A pane is never shorter than `PANE_MIN`,
/// or than the height that it wants.
pub fn fit(wanted: &[f32], room: f32) -> Vec<f32> {
    let n = wanted.len();
    if n == 0 {
        return Vec::new();
    }
    let space = room - BAR * n as f32;
    if wanted.iter().sum::<f32>() <= space {
        return wanted.to_vec();
    }
    let mut heights: Vec<Option<f32>> = vec![None; n];
    let mut rest = space;
    loop {
        let open = heights.iter().filter(|h| h.is_none()).count();
        if open == 0 {
            break;
        }
        let share = rest / open as f32;
        let mut changed = false;
        for (i, w) in wanted.iter().enumerate() {
            if heights[i].is_none() && *w <= share {
                heights[i] = Some(*w);
                rest -= w;
                changed = true;
            }
        }
        if !changed {
            for (i, w) in wanted.iter().enumerate() {
                if heights[i].is_none() {
                    heights[i] = Some(share.max(PANE_MIN.min(*w)));
                }
            }
            break;
        }
    }
    heights.into_iter().map(Option::unwrap_or_default).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Panel {
        Brush,
        Snap,
        Layers,
        Toolbox,
        Attributes,
    }

    fn dock(panes: &[&[Panel]]) -> Dock<Panel> {
        let mut dock = Dock::new();
        for tabs in panes {
            dock.panes.push(Pane::with_tabs(tabs.to_vec(), 0));
        }
        dock
    }

    fn tabs(dock: &Dock<Panel>) -> Vec<Vec<Panel>> {
        dock.panes.iter().map(|p| p.tabs.clone()).collect()
    }

    #[test]
    fn fit_keeps_the_panes_that_fit_and_shrinks_the_rest() {
        assert_eq!(fit(&[200.0, 300.0], 600.0), vec![200.0, 300.0]);
        let heights = fit(&[200.0, 900.0, 900.0], 800.0);
        assert_eq!(heights[0], 200.0);
        assert_eq!(heights[1], heights[2]);
        let total: f32 = heights.iter().sum::<f32>() + 3.0 * BAR;
        assert!((total - 800.0).abs() < 0.01, "{heights:?}");
    }

    #[test]
    fn a_pane_is_never_below_its_header_and_two_rows() {
        let heights = fit(&[600.0, 600.0, 600.0, 600.0], 400.0);
        assert!(heights.iter().all(|h| *h >= PANE_MIN), "{heights:?}");
        // A pane with less content keeps its height.
        assert_eq!(fit(&[80.0, 600.0, 600.0], 300.0)[0], 80.0);
    }

    #[test]
    fn a_move_and_a_resize() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Brush]]);
        d.move_pane(0, 2);
        assert_eq!(tabs(&d), vec![vec![Panel::Brush], vec![Panel::Layers]]);

        // With no free room, a pane takes room from the pane below it.
        let natural = [900.0, 900.0];
        d.resize(0, 50.0, &[300.0, 300.0], &natural, 600.0 + 2.0 * BAR);
        assert_eq!(d.panes[0].height, Some(350.0));
        assert_eq!(d.panes[1].height, Some(250.0));
        d.resize(0, 1000.0, &[350.0, 250.0], &natural, 600.0 + 2.0 * BAR);
        assert_eq!(d.panes[1].height, Some(PANE_MIN));
    }

    #[test]
    fn a_pane_grows_into_the_free_room_of_the_dock() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Brush]]);
        let natural = [900.0, 200.0];
        // The dock has 300 points of free room below its panes.
        let room = 300.0 + 200.0 + 2.0 * BAR + 300.0;
        d.resize(0, 100.0, &[300.0, 200.0], &natural, room);
        assert_eq!(d.panes[0].height, Some(400.0));
        // The pane below keeps the height of its content.
        assert_eq!(d.panes[1].height, None);
        // The last pane grows too, and never past its content.
        d.resize(1, 500.0, &[400.0, 150.0], &natural, room);
        assert_eq!(d.panes[1].height, Some(200.0));
    }

    #[test]
    fn a_pane_that_gets_shorter_gives_its_room_to_a_pane_that_scrolls() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Brush]]);
        let natural = [900.0, 400.0];
        d.resize(0, -100.0, &[500.0, 300.0], &natural, 800.0 + 2.0 * BAR);
        assert_eq!(d.panes[0].height, Some(400.0));
        assert_eq!(d.panes[1].height, Some(400.0));
    }

    #[test]
    fn a_double_tap_grows_a_pane_as_much_as_the_dock_allows() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Brush], &[Panel::Toolbox]]);
        let natural = [900.0, 900.0, 900.0];
        let room = 900.0 + 3.0 * BAR;
        d.grow(1, &[300.0, 300.0, 300.0], &natural, room);
        let heights: Vec<f32> = d.panes.iter().map(|p| p.height.unwrap()).collect();
        assert_eq!(heights, vec![PANE_MIN, 900.0 - 2.0 * PANE_MIN, PANE_MIN]);
    }

    #[test]
    fn each_panel_opens_in_a_new_pane_and_stays() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Toolbox]]);
        d.open(Panel::Attributes);
        d.open(Panel::Brush);
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Layers],
                vec![Panel::Toolbox],
                vec![Panel::Attributes],
                vec![Panel::Brush]
            ]
        );
        // An open panel only shows.
        d.open(Panel::Layers);
        assert_eq!(d.panes.len(), 4);
    }

    #[test]
    fn with_no_room_a_new_panel_joins_the_last_pane() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Toolbox]]);
        d.room = 2.0 * (PANE_MIN + BAR);
        d.open(Panel::Brush);
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers], vec![Panel::Toolbox, Panel::Brush]]
        );
        assert!(d.shows(Panel::Brush));
    }

    #[test]
    fn a_tab_moves_to_a_new_pane_below_its_pane() {
        let mut d = dock(&[&[Panel::Layers, Panel::Toolbox], &[Panel::Attributes]]);
        d.split_tab(Panel::Toolbox);
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Layers],
                vec![Panel::Toolbox],
                vec![Panel::Attributes]
            ]
        );
        // A pane with one tab stays.
        d.split_tab(Panel::Toolbox);
        assert_eq!(d.panes.len(), 3);
    }

    #[test]
    fn a_tab_merges_into_a_pane_and_splits_to_a_new_pane() {
        let mut d = dock(&[&[Panel::Layers, Panel::Toolbox], &[Panel::Attributes]]);
        d.move_tab(Panel::Attributes, Drop::Merge { pane: 0, index: 1 });
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers, Panel::Attributes, Panel::Toolbox]]
        );
        assert!(d.shows(Panel::Attributes));

        d.move_tab(Panel::Layers, Drop::Split { at: 1 });
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Attributes, Panel::Toolbox], vec![Panel::Layers]]
        );
        d.move_tab(Panel::Toolbox, Drop::Split { at: 0 });
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Toolbox],
                vec![Panel::Attributes],
                vec![Panel::Layers]
            ]
        );
        // A tab merges into a pane below its own pane, whose pane closes.
        d.move_tab(Panel::Toolbox, Drop::Merge { pane: 2, index: 0 });
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Attributes], vec![Panel::Toolbox, Panel::Layers]]
        );
    }

    #[test]
    fn close_toggle_and_reset() {
        let mut d = dock(&[&[Panel::Layers, Panel::Toolbox]]);
        d.toggle(Panel::Toolbox);
        assert!(d.shows(Panel::Toolbox));
        d.toggle(Panel::Toolbox);
        assert_eq!(tabs(&d), vec![vec![Panel::Layers]]);
        d.open(Panel::Brush);
        d.width = 480.0;
        d.collapsed = true;
        d.reset();
        assert!(d.panes.is_empty());
        assert_eq!(d.width, WIDTH);
        assert!(!d.collapsed);
    }

    #[test]
    fn a_tap_on_the_open_tab_folds_the_pane_and_a_tap_on_another_tab_opens_it() {
        let mut d = dock(&[&[Panel::Layers, Panel::Toolbox]]);
        d.tap_tab(0, 0);
        assert!(d.panes[0].folded);
        d.tap_tab(0, 0);
        assert!(!d.panes[0].folded);
        d.tap_tab(0, 0);
        d.tap_tab(0, 1);
        assert!(!d.panes[0].folded && d.shows(Panel::Toolbox));
    }

    #[test]
    fn a_folded_pane_needs_only_its_header() {
        // A folded pane keeps the height of its header, and the other panes
        // get the room.
        let heights = fit(&[ROW, 900.0, 900.0], 600.0);
        assert_eq!(heights[0], ROW);
        assert!((heights[1] - (600.0 - 3.0 * BAR - ROW) / 2.0).abs() < 0.01);
        // Room for two open panes holds a third pane that is folded.
        let mut d = dock(&[&[Panel::Layers], &[Panel::Toolbox], &[Panel::Brush]]);
        d.panes[2].folded = true;
        d.keep_in(2.0 * (PANE_MIN + BAR) + ROW + BAR);
        assert_eq!(d.panes.len(), 3);
        d.panes[2].folded = false;
        d.keep_in(2.0 * (PANE_MIN + BAR) + ROW + BAR);
        assert_eq!(d.panes.len(), 2);
    }

    #[test]
    fn panes_that_join_for_lack_of_room_come_back_with_room() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Toolbox], &[Panel::Brush]]);
        d.panes[1].height = Some(300.0);
        d.keep_in(2.0 * (PANE_MIN + BAR));
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers], vec![Panel::Toolbox, Panel::Brush]]
        );
        // A taller screen splits them again, as the user arranged them.
        d.keep_in(1000.0);
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Layers],
                vec![Panel::Toolbox],
                vec![Panel::Brush]
            ]
        );
        assert_eq!(d.panes[1].height, Some(300.0));
        // A tab that the user moves out of a joined pane stays out.
        d.keep_in(2.0 * (PANE_MIN + BAR));
        d.move_tab(Panel::Brush, Drop::Merge { pane: 0, index: 1 });
        d.keep_in(1000.0);
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers, Panel::Brush], vec![Panel::Toolbox]]
        );
    }

    #[test]
    fn a_compact_screen_shows_the_panels_of_all_panes_as_tabs_of_one_sheet() {
        let mut d = Dock::new();
        d.open_tabs(&[Panel::Layers, Panel::Toolbox]);
        d.open_new(Panel::Brush);
        d.focus(0, 1);
        let panes = d.panes.clone();
        // The sheet has the tabs of both panes, in the order of the dock,
        // and shows the panel of the focus. The panes do not change.
        let sheet = d.sheet().unwrap();
        assert_eq!(
            sheet.tabs,
            vec![Panel::Layers, Panel::Toolbox, Panel::Brush]
        );
        assert_eq!(sheet.panel(), Panel::Toolbox);
        assert_eq!(d.panes, panes);
        // A tap on a tab shows its panel.
        d.show_in_sheet(Panel::Brush);
        assert_eq!(d.sheet_panel(), Some(Panel::Brush));
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]]
        );
        // A panel that opens is a new pane, and the sheet shows it.
        d.open(Panel::Snap);
        assert_eq!(d.panes.len(), 3);
        assert_eq!(d.sheet().unwrap().tabs.len(), 4);
        assert_eq!(d.sheet_panel(), Some(Panel::Snap));
        // A close closes only the panel that shows.
        d.close(Panel::Snap);
        assert_eq!(
            tabs(&d),
            vec![vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]]
        );
        assert!(d.sheet_panel().is_some());
        d.close_all();
        assert_eq!(d.sheet(), None);
    }

    #[test]
    fn a_panel_opens_in_a_new_pane_only_if_each_pane_keeps_five_rows() {
        let mut d = dock(&[&[Panel::Layers]]);
        d.keep_in(3.0 * (PANE_NEW + BAR));
        d.open(Panel::Toolbox);
        d.open(Panel::Brush);
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Layers],
                vec![Panel::Toolbox],
                vec![Panel::Brush]
            ]
        );
        // With no room for a fourth pane, the panel is a tab of the last
        // pane.
        d.open(Panel::Snap);
        assert_eq!(
            tabs(&d),
            vec![
                vec![Panel::Layers],
                vec![Panel::Toolbox],
                vec![Panel::Brush, Panel::Snap]
            ]
        );
        assert!(d.shows(Panel::Snap));
        // The tab stays a tab when the dock gets taller.
        d.keep_in(10_000.0);
        assert_eq!(d.panes.len(), 3);
        assert_eq!(d.panes[2].tabs, vec![Panel::Brush, Panel::Snap]);
    }

    #[test]
    fn a_folded_pane_keeps_only_its_header_for_a_new_pane() {
        let mut d = dock(&[&[Panel::Layers], &[Panel::Toolbox]]);
        d.panes[0].folded = true;
        d.keep_in(ROW + 2.0 * PANE_NEW + 3.0 * BAR);
        d.open(Panel::Brush);
        assert_eq!(d.panes.len(), 3);
        d.panes[0].folded = false;
        d.open(Panel::Snap);
        assert_eq!(d.panes.len(), 3);
        assert_eq!(d.panes[2].tabs, vec![Panel::Brush, Panel::Snap]);
    }

    #[test]
    fn move_to_new_pane_makes_a_pane_in_a_short_dock() {
        let mut d = dock(&[&[Panel::Layers, Panel::Toolbox]]);
        d.keep_in(PANE_NEW + BAR);
        d.open(Panel::Brush);
        assert_eq!(d.panes.len(), 1);
        d.open_new(Panel::Brush);
        assert_eq!(d.panes.len(), 2);
        d.move_tab(Panel::Toolbox, Drop::Split { at: 2 });
        assert_eq!(d.panes.len(), 3);
    }
}
