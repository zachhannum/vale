//! The picker page of a color. A tap on a color row shows the page in place
//! of the contents of the panel or the card of the row. The rows of the old
//! contents still run, out of sight, so the code of the row applies each
//! color that the page picks.

use eframe::egui;

use super::widgets::{self, Controls};
use super::{Head, HeadParts, Panel, panel_name};
use crate::ui::AppState;

/// The key of the picker page in the dock, under which the dock keeps the
/// height and the scroll of the page.
pub const COLOR_PAGE_KEY: &str = "pad-color-page";

/// What shows a picker page in place of its contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Host {
    /// The pane or the sheet of a panel.
    Panel(Panel),
    /// A card, by its id.
    Card(&'static str),
}

/// The open picker page.
pub struct ColorPage {
    pub host: Host,
    /// The id of the color row that opened the page.
    pub key: egui::Id,
    /// The name of the color, which is the title of the page.
    pub name: String,
    /// The color has an alpha.
    pub alpha: bool,
    /// The color when the page opened.
    pub old: [u8; 4],
    /// The color now.
    pub color: [u8; 4],
    /// A color that the page picked, which the row has not applied yet.
    pending: Option<[u8; 4]>,
    /// The row of the page ran in this frame.
    seen: bool,
    /// The page opened in this frame.
    fresh: bool,
}

/// The picker page, and what shows the rows in this frame.
#[derive(Default)]
pub struct ColorPages {
    /// What shows the rows that run now. A color row with no host does not
    /// open a page.
    pub host: Option<Host>,
    pub open: Option<ColorPage>,
    /// The colors of the pages that closed with a new color, for the recent
    /// colors.
    picked: Vec<[u8; 4]>,
    /// A page closed in this frame.
    closed: bool,
}

impl ColorPages {
    /// The open page of `host`.
    pub fn of(&self, host: Host) -> Option<&ColorPage> {
        self.open.as_ref().filter(|page| page.host == host)
    }

    /// Opens the page of a color row in the current host. Returns false if
    /// no host shows the row.
    pub fn open(&mut self, key: egui::Id, name: &str, color: [u8; 4], alpha: bool) -> bool {
        let Some(host) = self.host else {
            return false;
        };
        self.close();
        self.open = Some(ColorPage {
            host,
            key,
            name: name.to_owned(),
            alpha,
            old: color,
            color,
            pending: None,
            seen: true,
            fresh: true,
        });
        true
    }

    /// The row of the open page with `key` ran with `color`. Returns the
    /// color that the page picked, which the row applies.
    pub fn row(&mut self, key: egui::Id, color: [u8; 4]) -> Option<[u8; 4]> {
        let page = self.open.as_mut().filter(|page| page.key == key)?;
        page.seen = true;
        let pending = page.pending.take();
        if pending.is_none() {
            page.color = color;
        }
        pending
    }

    /// True if the open page has the row `key`.
    pub fn is_open(&self, key: egui::Id) -> bool {
        self.open.as_ref().is_some_and(|page| page.key == key)
    }

    /// Closes the page of `host`.
    pub fn close_in(&mut self, host: Host) {
        if self.of(host).is_some() {
            self.close();
        }
    }

    /// Closes the page.
    pub fn close(&mut self) {
        if let Some(page) = self.open.take() {
            if page.color != page.old {
                self.picked.push(page.color);
            }
            self.closed = true;
        }
    }
}

/// The head of a panel: the picker page while the panel shows one, with the
/// head of the old page inside it, and else `inner`.
pub fn head(state: &AppState, inner: Head) -> Head {
    let Some(page) = state.pad.color_page.of(Host::Panel(inner.panel)) else {
        return inner;
    };
    let back = match inner.title.is_empty() {
        true => panel_name(state, inner.panel).to_owned(),
        false => inner.title.clone(),
    };
    Head {
        key: COLOR_PAGE_KEY,
        panel: inner.panel,
        title: page.name.clone(),
        back: Some(back),
        action: None,
        scroll: egui::scroll_area::ScrollSource::default(),
        summary: inner.summary.clone(),
        buttons: None,
        page: HeadParts {
            layer: None,
            page: None,
            view: None,
            inner: Some(Box::new(inner)),
        },
    }
}

/// Draws the picker page of a panel. The body of the old page runs out of
/// sight below it.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, inner: &mut Head) {
    page(ui, state, controls);
    hidden(ui, |ui, controls| {
        vale_shell::dock::DockHost::body(state, ui, controls, inner);
    });
}

/// Draws the controls of the open page, and keeps the color that they pick
/// for its row.
pub fn page(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let recent = recent(state);
    page_with(ui, controls, &mut state.pad.color_page, &recent);
}

/// The recent colors, for [`page_with`].
pub fn recent(state: &mut AppState) -> Vec<[u8; 4]> {
    state.recent_colors.open(state.projects.state_dir());
    state.recent_colors.list().to_vec()
}

/// Draws the controls of the open page of `pages`, with the colors
/// `recent`, and keeps the color that they pick for its row.
pub fn page_with(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut ColorPages,
    recent: &[[u8; 4]],
) {
    let Some(page) = pages.open.as_mut() else {
        return;
    };
    let mut color = page.color;
    let (name, old, alpha) = (&page.name, page.old, page.alpha);
    if widgets::color_page(ui, controls, name, old, &mut color, alpha, recent) {
        page.color = color;
        page.pending = Some(color);
    }
}

/// Runs `f` in a child of `ui` that does not show and does not take input,
/// with controls that the frame does not keep.
pub fn hidden(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui, &mut Controls)) {
    let builder = egui::UiBuilder::new()
        .id_salt("pad-color-hidden")
        .max_rect(ui.max_rect())
        .invisible();
    let mut child = ui.new_child(builder);
    let mut scratch = Controls::default();
    f(&mut child, &mut scratch);
}

/// Closes the open page.
pub fn close(state: &mut AppState) {
    state.pad.color_page.close();
}

/// Ends the frame of the picker page: closes a page whose row did not run
/// in this frame, closes the keypad of a page that closed, scrolls a new
/// page of a panel to its top, and adds the colors of the closed pages to
/// the recent colors.
pub fn frame(ctx: &egui::Context, state: &mut AppState) {
    let pages = &mut state.pad.color_page;
    pages.host = None;
    match pages.open.as_mut() {
        Some(page) if !page.seen => pages.close(),
        Some(page) => {
            page.seen = false;
            if std::mem::take(&mut page.fresh) && matches!(page.host, Host::Panel(_)) {
                state.pad.dock_ui.scroll_top = Some(COLOR_PAGE_KEY);
            }
        }
        None => {}
    }
    let pages = &mut state.pad.color_page;
    if std::mem::take(&mut pages.closed) {
        widgets::close_keypad(ctx);
    }
    let picked = std::mem::take(&mut pages.picked);
    if !picked.is_empty() {
        state.recent_colors.open(state.projects.state_dir());
    }
    for color in picked {
        if let Err(e) = state.recent_colors.add(color) {
            crate::log_file::write(&format!("The recent colors were not saved: {e}"));
        }
    }
}
