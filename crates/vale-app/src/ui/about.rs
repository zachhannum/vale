//! The About card: the version, the build number, and the commit of the
//! app, and the log for a bug report.

use eframe::egui::{self, Align2, Rect, pos2, vec2};
use vale_shell::pad::metrics::{Density, PAD, touch};

use super::pad::geometry::{GAP, MARGIN, Rects};
use super::pad::icons::Icon;
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls, panel_row};
use super::{Action, AppState};
use crate::build_info::BuildInfo;

pub const TITLE: &str = "About Vale";
/// The name of the app under its icon.
pub const NAME: &str = "Vale";
pub const VERSION: &str = "Version";
pub const BUILD: &str = "Build";
pub const COMMIT: &str = "Commit";
pub const COPY_VERSION: &str = "Copy version";
pub const SHARE_LOG: &str = "Share log…";
pub const SHOW_LOG: &str = "Show log";
pub const SHOW_FILES: &str = "Show files";
pub const CARD: &str = "about";
const WIDTH: f32 = 360.0;
const BUTTON_GAP: f32 = 14.0;
const BOTTOM: f32 = 16.0;
/// The largest size of the app icon in the header.
const ICON: f32 = 72.0;

/// The sizes of the header at the density of the layout.
struct Header {
    /// The space above the icon.
    top: f32,
    icon: f32,
    /// The space between the icon and the name.
    gap: f32,
    /// The height of the line of the name.
    line: f32,
    /// The size of the name.
    size: f32,
    /// The space below the name.
    bottom: f32,
}

impl Header {
    fn new() -> Header {
        match vale_shell::pad::metrics::density() {
            Density::Pad => Header {
                top: 28.0,
                icon: ICON,
                gap: 10.0,
                line: 28.0,
                size: 22.0,
                bottom: 16.0,
            },
            Density::Desk => Header {
                top: 24.0,
                icon: 56.0,
                gap: 8.0,
                line: 22.0,
                size: 17.0,
                bottom: 12.0,
            },
        }
    }

    fn height(&self) -> f32 {
        self.top + self.icon + self.gap + self.line + self.bottom
    }
}

/// The app icon of the bundle, at the size of the header on a 3x screen.
fn icon_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new(CARD).with("icon");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let bytes = include_bytes!("../../ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png");
    let side = (3.0 * ICON) as u32;
    let image = match image::load_from_memory(bytes) {
        Ok(image) => image
            .resize_exact(side, side, image::imageops::FilterType::Lanczos3)
            .to_rgba8(),
        Err(_) => image::RgbaImage::new(side, side),
    };
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let texture = ctx.load_texture("about-icon", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

/// The header: the app icon with the name of the app below it, and the
/// close button at the top right. Returns true if the close button was
/// clicked.
fn header(ui: &mut egui::Ui, controls: &mut Controls) -> bool {
    let h = Header::new();
    let size = vec2(ui.available_width(), h.height());
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let close_rect = Rect::from_min_size(
        pos2(rect.right() - PAD - touch(), rect.top() + PAD),
        vec2(touch(), touch()),
    );
    let name = format!("Close {TITLE}");
    let close = widgets::icon_button_at(ui, controls, close_rect, &name, Icon::Close, false, true)
        .clicked();
    let icon = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + h.top + h.icon / 2.0),
        vec2(h.icon, h.icon),
    );
    // The corner of an app icon on iOS is about 22.5 % of its side.
    let texture = icon_texture(ui.ctx());
    egui::Image::from_texture((texture.id(), icon.size()))
        .corner_radius(h.icon * 0.225)
        .paint_at(ui, icon);
    let at = pos2(rect.center().x, icon.bottom() + h.gap + h.line / 2.0);
    let font = theme::semibold(ui.ctx(), h.size);
    ui.painter()
        .text(at, Align2::CENTER_CENTER, NAME, font, theme::text_color());
    close
}

/// The button of the log: the share sheet where the host shares files,
/// and the file manager on the desktop.
fn log_button(state: &AppState) -> &'static str {
    if state.share_exports {
        SHARE_LOG
    } else {
        SHOW_LOG
    }
}

/// The card in the middle of the window, with its top at `top`. The desktop
/// layout and the plain layout show it.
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

/// The card in the iPad layout, below the workspace bar.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    sheet(ctx, state, controls, rects.screen, |width, height| {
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

/// The card over a clear layer that takes each touch on `screen`. `place`
/// gives the place of the card from the width and the height that it wants.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    place: impl FnOnce(f32, f32) -> Rect,
) {
    if !state.about {
        return;
    }
    let info = BuildInfo::current();
    let log = log_button(state);
    let rows = if state.show_files { 6.0 } else { 5.0 };
    let height = Header::new().height() + rows * panel_row() + BUTTON_GAP + BOTTOM;
    let height_id = egui::Id::new(CARD).with("height");
    let height = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(height);
    let rect = place(WIDTH, height);

    // The card covers each other control.
    controls.clear();
    let mut close = false;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(ctx, CARD, screen, rect, radius, false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        close = header(ui, controls);
        let inner = ui.available_rect_before_wrap().shrink2(vec2(BODY_PAD, 0.0));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 0.0;
        widgets::detail_row(ui, VERSION, &info.version);
        widgets::detail_row(ui, BUILD, &info.build);
        widgets::detail_row(ui, COMMIT, &info.commit);
        ui.add_space(BUTTON_GAP);
        if widgets::button_row(ui, controls, COPY_VERSION, true).clicked() {
            crate::clipboard::set(ui.ctx(), &info.line());
        }
        let row = widgets::button_row(ui, controls, log, true);
        if row.clicked() {
            state.actions.push(match log {
                SHARE_LOG => Action::ShareLog(row.rect),
                _ => Action::ShowLog,
            });
        }
        if state.show_files && widgets::button_row(ui, controls, SHOW_FILES, true).clicked() {
            state.actions.push(Action::ShowFiles);
        }
        let bottom = (controls.iter()).fold(ui.min_rect().bottom(), |b, c| b.max(c.rect.bottom()));
        ctx.data_mut(|d| d.insert_temp(height_id, bottom - rect.top() + BOTTOM));
    });
    if close {
        state.about = false;
    }
}
