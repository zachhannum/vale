//! The Settings page: the settings of the app on this computer.

use eframe::egui::{self, Rect, pos2, vec2};

use super::pad::geometry::{GAP, MARGIN, ROW, Rects};
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls, LABEL_GAP, panel_row};
use super::{Action, AppState};
use crate::settings::{Feature, GraphicsBackend};

/// The control that opens the page.
pub const SETTINGS: &str = "Settings…";
pub const TITLE: &str = "Settings";
pub const GRAPHICS: &str = "Graphics";
pub const GPU: &str = "GPU";
pub const DRIVER: &str = "Driver";
pub const BACKEND_IN_USE: &str = "Backend in use";
/// The row that chooses the backend of the next start.
pub const BACKEND: &str = "Graphics backend";
/// The section of the features that are not complete.
pub const EXPERIMENTS: &str = "Experiments";
pub const COPY: &str = "Copy GPU info";
pub const RESTART: &str = "Restart Vale to change the backend.";
/// The button that starts the app again with the new backend.
pub const RESTART_NOW: &str = "Restart now";
pub const OVERRIDDEN: &str = "WGPU_BACKEND overrides this setting.";
/// The text of a restart that stops because the world is not saved.
pub const SAVE_FAILED: &str = "Could not save the world. Vale did not restart.";
/// The ID of the card of the page.
pub const CARD: &str = "settings";
const WIDTH: f32 = 440.0;
/// The height of the text below the choice of the backend.
const NOTE: f32 = 22.0;
/// The space above the button.
const BUTTON_GAP: f32 = 14.0;
/// The space below the last row.
const BOTTOM: f32 = 16.0;

/// The open page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsPage {
    /// The text of a save of the settings or of the world that failed.
    error: Option<String>,
    /// The menu of the backends is open.
    pub menu: bool,
}

/// The text for a start that the app made with the automatic backend in
/// place of `backend`.
pub fn failed_note(backend: GraphicsBackend) -> String {
    format!(
        "Vale did not start with {} and now uses {}.",
        backend.name(),
        GraphicsBackend::Automatic.name()
    )
}

/// The text below the choice of the backend.
fn note(state: &AppState, page: &SettingsPage) -> Option<String> {
    let settings = &state.settings;
    if let Some(error) = &page.error {
        Some(error.clone())
    } else if let Some(failed) = settings.failed() {
        Some(failed_note(failed))
    } else if settings.overridden {
        Some(OVERRIDDEN.to_owned())
    } else {
        settings.needs_restart().then(|| RESTART.to_owned())
    }
}

/// Saves the open world, and asks the window to close and the app to start
/// again. If the save fails, the app stays open and the page tells it.
pub fn restart(state: &mut AppState) {
    state.restart = state.save_now();
    if !state.restart
        && let Some(page) = &mut state.settings_page
    {
        page.error = Some(SAVE_FAILED.to_owned());
    }
}

/// Closes the menu of the page, or else the page. Returns false if the page
/// is not open.
pub fn back(state: &mut AppState) -> bool {
    let Some(page) = &mut state.settings_page else {
        return false;
    };
    if !std::mem::take(&mut page.menu) {
        state.settings_page = None;
    }
    true
}

/// Closes the menu or the page with Esc. Call this before the canvas and the tools
/// read the keys.
pub fn keys(ctx: &egui::Context, state: &mut AppState) {
    if state.settings_page.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        back(state);
    }
}

/// The page as a sheet in the middle of the window, with its top at `top`.
/// The start screen of the desktop layout and the plain layout show it.
pub fn window(ctx: &egui::Context, state: &mut AppState, top: f32) {
    let screen = ctx.content_rect();
    let mut controls = Controls::default();
    sheet(ctx, state, &mut controls, screen, |width, height| {
        let width = width.min(screen.width() - 2.0 * MARGIN);
        let height = height.min(screen.bottom() - MARGIN - top);
        Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The page in the iPad layout, below the top row.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    sheet(ctx, state, controls, rects.screen, |width, height| {
        // On a partially folded device, the page is in one part of the canvas.
        let part = super::pad::geometry::canvas_part(rects.screen, rects.fold);
        let bottom = rects.panel_bottom.min(part.bottom());
        let width = width.min(part.width() - 2.0 * MARGIN);
        let height = height.min(bottom - rects.bands.top - GAP);
        let top = (rects.workspace.bottom() + GAP).min(bottom - height);
        Rect::from_min_size(
            pos2(part.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The page as a card over a clear layer that takes each touch on `screen`.
/// `place` gives the place of the card from the width and the height that
/// the card wants.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    place: impl FnOnce(f32, f32) -> Rect,
) {
    let Some(mut page) = state.settings_page.take() else {
        return;
    };
    // The rows of the last frame give the height.
    let height_id = egui::Id::new(CARD).with("height");
    let height = ctx.data(|d| d.get_temp::<f32>(height_id));
    let height = height.unwrap_or(ROW + 6.0 * panel_row() + BUTTON_GAP + BOTTOM);
    let rect = place(WIDTH, height);

    // The page covers each other control.
    controls.clear();
    let mut close = false;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(ctx, CARD, screen, rect, radius, false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        close = widgets::title_row(ui, controls, TITLE, None, false).close;
        // A short screen scrolls the rows.
        let scroll = egui::ScrollArea::vertical()
            .id_salt(CARD)
            .max_height(rect.height() - ROW)
            .auto_shrink([false, false]);
        let out = scroll.show(ui, |ui| {
            let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                rows(ui, state, controls, &mut page);
                ui.add_space(BOTTOM);
            });
        });
        ctx.data_mut(|d| d.insert_temp(height_id, ROW + out.content_size.y));
    });
    if !close {
        state.settings_page = Some(page);
    }
}

/// The rows of the page: the graphics with their buttons, and then the
/// features that are not complete.
fn rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, page: &mut SettingsPage) {
    widgets::section(ui, Some(GRAPHICS), |ui| {
        info_row(ui, GPU, &state.gpu.name);
        info_row(ui, DRIVER, &state.gpu.driver);
        info_row(ui, BACKEND_IN_USE, state.gpu.backend);
        if state.settings.has_choice {
            backend_row(ui, state, controls, page);
        }
    });
    ui.add_space(BUTTON_GAP);
    if state.settings.has_choice
        && state.settings.needs_restart()
        && widgets::accent_row(ui, controls, RESTART_NOW, !state.restart).clicked()
    {
        state.actions.push(Action::Restart);
    }
    if widgets::button_row(ui, controls, COPY, true).clicked() {
        crate::clipboard::set(ui.ctx(), &state.gpu.report());
    }
    experiments(ui, state, controls, page);
}

/// A row with a fact about the GPU. A value that is too long for the line of
/// the label wraps below the label.
fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let label_width = widgets::text_width(ui, label, theme::body()) + LABEL_GAP;
    let width = widgets::text_width(ui, value, theme::body());
    if label_width + width + 4.0 <= ui.available_width() {
        widgets::detail_row(ui, label, value);
        return;
    }
    widgets::detail_row(ui, label, "");
    let text = egui::RichText::new(value).font(theme::body());
    let text = egui::Label::new(text.color(theme::mute())).selectable(false);
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 2,
            right: 2,
            top: 0,
            bottom: 10,
        })
        .show(ui, |ui| ui.add(text.wrap()));
}

/// The switches of the features that are not complete.
fn experiments(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    page: &mut SettingsPage,
) {
    widgets::section(ui, Some(EXPERIMENTS), |ui| {
        for feature in Feature::ALL {
            let mut on = state.settings.feature(feature);
            if widgets::switch_row(ui, controls, feature.name(), feature.name(), &mut on) {
                let saved = state.settings.set_feature(feature, on);
                page.error = saved.err().map(save_error);
            }
        }
        if let Some(error) = page.error.as_ref().filter(|_| !state.settings.has_choice) {
            widgets::form_note(ui, error, NOTE);
        }
    });
}

fn save_error(e: std::io::Error) -> String {
    format!("Could not save settings: {e}")
}

/// The choice of the backend, with the note below it.
fn backend_row(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    page: &mut SettingsPage,
) {
    let names = GraphicsBackend::ALL.map(GraphicsBackend::name);
    let current = state.settings.backend();
    let current = GraphicsBackend::ALL.iter().position(|b| *b == current);
    let current = current.unwrap_or_default();
    let open = &mut page.menu;
    let picked = widgets::drop_down_row(ui, controls, BACKEND, &names, current, open);
    if let Some(index) = picked {
        let saved = state.settings.set_backend(GraphicsBackend::ALL[index]);
        page.error = saved.err().map(save_error);
    }
    if let Some(note) = note(state, page) {
        widgets::form_note(ui, &note, NOTE);
    }
}
