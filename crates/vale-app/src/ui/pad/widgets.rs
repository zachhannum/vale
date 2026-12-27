//! The controls of the iPad layout. Each one is at least 44 points on each side.

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, pos2, vec2};

use eframe::egui_wgpu::wgpu;

use super::geometry::{self, CELL, PAD, ROW, Rects, TOUCH};
use super::icons::{self, Icon};
use super::theme;
use vale_shell::pad::metrics::touch;

pub use vale_shell::pad::widgets::*;
/// The color of the icon of a tool cell: `color`, or its `CELL_OFF` part
/// while the cell is off.
fn fade_cell(color: Color32, enabled: bool) -> Color32 {
    if enabled {
        color
    } else {
        color.gamma_multiply(theme::CELL_OFF)
    }
}

/// A card of the chrome. A card that touches a side edge of the screen has
/// round inner corners only, and its controls leave out the band of the
/// system at that edge.
pub fn edge_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    rects: &Rects,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let radius = geometry::edge_radius(rect, rects.screen);
    let inner = geometry::edge_content(rect, rects.screen, rects.bands);
    card(ctx, backdrop, id, rect, egui::Order::Middle, radius, |ui| {
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        add_contents(&mut ui);
    });
}

/// An `edge_card` in two parts, one above `gap` and one below it.
pub fn split_edge_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    gap: Option<egui::Rangef>,
    rects: &Rects,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let radius = geometry::edge_radius(rect, rects.screen);
    let inner = geometry::edge_content(rect, rects.screen, rects.bands);
    let order = egui::Order::Middle;
    split_card(ctx, backdrop, id, rect, gap, order, radius, |ui| {
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        add_contents(&mut ui);
    });
}

fn column_gap_id() -> egui::Id {
    egui::Id::new("pad-column-gap")
}

/// Sets the gap of the tool column for the controls that the column adds
/// next. `None` ends it.
pub(super) fn set_column_gap(ctx: &egui::Context, gap: Option<egui::Rangef>) {
    ctx.data_mut(|d| match gap {
        Some(gap) => {
            d.insert_temp(column_gap_id(), gap);
        }
        None => d.remove::<egui::Rangef>(column_gap_id()),
    });
}

/// Moves the cursor of the tool column below its gap at the fold, if a
/// control `height` high at the cursor would be in the gap.
pub(super) fn skip_fold(ui: &mut egui::Ui, height: f32) {
    let gap = ui.ctx().data(|d| d.get_temp(column_gap_id()));
    let y = ui.cursor().top();
    let top = geometry::skip_gap(y, height, gap);
    if top > y {
        ui.add_space(top - y);
    }
}

/// The look of a tool cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellStyle {
    /// A cell of `CELL` with an icon, and the name below it for a
    /// `tool_cell`.
    #[default]
    Labeled,
    /// A cell of `COLUMN_CELL` with an icon alone, as in the tool column.
    /// A hold on a `tool_cell` shows its name next to it.
    Icon,
    /// A segment of a control row: a capsule as wide as `segment_width`,
    /// `COLUMN_CELL` high, with an icon alone in its middle.
    Segment,
}

fn segment_width_id() -> egui::Id {
    egui::Id::new("pad-segment-width")
}

/// Sets the look of the tool cells that come next, until the next call.
pub fn set_cell_style(ctx: &egui::Context, style: CellStyle) {
    ctx.data_mut(|d| d.insert_temp(cell_style_id(), style));
}

/// Sets the width of a `CellStyle::Segment` cell.
pub fn set_segment_width(ctx: &egui::Context, width: f32) {
    ctx.data_mut(|d| d.insert_temp(segment_width_id(), width));
}

fn segment_width(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp(segment_width_id()))
        .unwrap_or(geometry::COLUMN_CELL)
}

fn cell_style_id() -> egui::Id {
    egui::Id::new("pad-cell-style")
}

fn hold_id() -> egui::Id {
    egui::Id::new("pad-hold-label")
}

/// The look of the tool cells that `add_contents` adds.
pub fn with_cell_style<R>(
    ui: &mut egui::Ui,
    style: CellStyle,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let ctx = ui.ctx().clone();
    let before = cell_style(&ctx);
    ctx.data_mut(|d| d.insert_temp(cell_style_id(), style));
    let out = add_contents(ui);
    ctx.data_mut(|d| d.insert_temp(cell_style_id(), before));
    out
}

/// The look of the tool cells that are added now.
pub fn cell_style(ctx: &egui::Context) -> CellStyle {
    ctx.data(|d| d.get_temp(cell_style_id()))
        .unwrap_or_default()
}

/// The size of a tool cell in the look of now.
fn cell_size(ctx: &egui::Context) -> egui::Vec2 {
    match cell_style(ctx) {
        CellStyle::Labeled => vec2(CELL.0, CELL.1),
        // The desktop layout has smaller cells.
        CellStyle::Icon => vec2(touch(), touch()),
        CellStyle::Segment => vec2(segment_width(ctx), touch()),
    }
}

/// A held cell: its ID, its name, and its place.
#[derive(Clone, Debug, PartialEq)]
struct Hold {
    id: egui::Id,
    label: String,
    rect: Rect,
}

/// The name and the place of the cell that a finger holds, if the hold is
/// long enough to show the name. After the end of the press, it forgets
/// the cell.
pub fn take_hold_label(ctx: &egui::Context) -> Option<(String, Rect)> {
    let hold: Option<Hold> = ctx.data(|d| d.get_temp(hold_id()));
    if ctx.input(|i| i.pointer.any_down()) {
        return hold.map(|h| (h.label, h.rect));
    }
    ctx.data_mut(|d| d.remove::<Hold>(hold_id()));
    None
}

/// One cell of the tool strip: an icon with a name below it. In the
/// `CellStyle::Icon` look, the icon alone, and a hold shows `label` next
/// to the cell.
pub fn tool_cell(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    icon: Icon,
    active: bool,
    enabled: bool,
) -> Response {
    tool_cell_with(ui, controls, name, label, icon, active, enabled, true)
}

/// A `tool_cell`. With no `hold`, a hold does not show the name.
#[allow(clippy::too_many_arguments)]
pub(super) fn tool_cell_with(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    icon: Icon,
    active: bool,
    enabled: bool,
    hold: bool,
) -> Response {
    let style = cell_style(ui.ctx());
    skip_fold(ui, cell_size(ui.ctx()).y);
    let (rect, _) = ui.allocate_exact_size(cell_size(ui.ctx()), Sense::hover());
    let resp = hit(
        ui,
        controls,
        rect,
        name,
        Sense::click(),
        enabled,
        Some(active),
    );
    // A segment is a capsule, so the row reads as one bar of buttons.
    if style == CellStyle::Segment {
        let capsule = rect.shrink(HIGHLIGHT_INSET);
        let fill = fade(theme::raise(), enabled).gamma_multiply(0.55);
        ui.painter()
            .rect_filled(capsule, theme::capsule(capsule), fill);
    }
    fill(ui, rect, &resp, active);
    let color = fade_cell(
        if active {
            theme::text_color()
        } else {
            theme::mute()
        },
        enabled,
    );
    if style != CellStyle::Labeled {
        icons::paint(ui.painter(), rect, icon, icon_size(), color);
        if hold {
            hold_name(ui, &resp, label);
        }
        return resp;
    }
    let icon_rect = Rect::from_center_size(rect.center() - vec2(0.0, 7.0), vec2(ICON, ICON));
    icons::paint(ui.painter(), icon_rect, icon, ICON, color);
    let at = pos2(rect.center().x, rect.bottom() - 7.0);
    ui.painter()
        .text(at, Align2::CENTER_BOTTOM, label, theme::small(), color);
    resp
}

/// Follows a press on a cell. After a hold of `HOLD_TIME`, the cell is the
/// held cell until the press ends.
fn hold_name(ui: &egui::Ui, resp: &Response, label: &str) {
    let ctx = ui.ctx();
    let held: Option<Hold> = ctx.data(|d| d.get_temp(hold_id()));
    if !resp.is_pointer_button_down_on() || held.is_some_and(|h| h.id == resp.id) {
        return;
    }
    let press = ui.input(|i| {
        let (start, origin) = (i.pointer.press_start_time()?, i.pointer.press_origin()?);
        let pos = i.pointer.interact_pos()?;
        Some((i.time - start, origin.distance(pos)))
    });
    match press {
        Some((time, moved)) if moved <= super::HOLD_SLOP && time >= super::HOLD_TIME => {
            let hold = Hold {
                id: resp.id,
                label: label.to_owned(),
                rect: resp.rect,
            };
            ctx.data_mut(|d| d.insert_temp(hold_id(), hold));
            ctx.request_repaint();
        }
        Some((time, moved)) if moved <= super::HOLD_SLOP => {
            let wait = std::time::Duration::from_secs_f64(super::HOLD_TIME - time);
            ctx.request_repaint_after(wait);
        }
        _ => {}
    }
}

/// One cell of the tool strip: an icon with no name.
/// True if a tap on the off cell at `rect` ended in this frame. An off
/// cell takes no clicks, so this follows the pointer.
pub fn tapped_off(ui: &egui::Ui, rect: Rect) -> bool {
    let ctx = ui.ctx();
    let at = ui.input(|i| {
        i.pointer
            .primary_clicked()
            .then(|| i.pointer.interact_pos())
    });
    // A card above the cell takes the tap.
    let covered = |p| {
        ctx.layer_id_at(p)
            .is_some_and(|l| l.order > ui.layer_id().order)
    };
    at.flatten()
        .is_some_and(|p| ui.clip_rect().intersect(rect).contains(p) && !covered(p))
}

pub fn icon_cell(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    icon: Icon,
    active: bool,
    enabled: bool,
) -> Response {
    skip_fold(ui, cell_size(ui.ctx()).y);
    let (rect, _) = ui.allocate_exact_size(cell_size(ui.ctx()), Sense::hover());
    let resp = hit(
        ui,
        controls,
        rect,
        name,
        Sense::click(),
        enabled,
        Some(active),
    );
    fill(ui, rect, &resp, active);
    let color = fade_cell(
        if active {
            theme::text_color()
        } else {
            theme::mute()
        },
        enabled,
    );
    icons::paint(ui.painter(), rect, icon, ICON, color);
    resp
}

/// What the user did on the title row of a panel.
pub struct TitleRow {
    pub close: bool,
    pub back: bool,
    /// The action button, if the row has one.
    pub action: Option<Response>,
    /// The row without its buttons. A sheet moves with a drag on it.
    pub bar: Response,
}

/// The title row of a panel: an optional back button, the title, and the
/// close button. `back` is the name of the panel that the back button opens.
pub fn title_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    title: &str,
    back: Option<&str>,
    drag: bool,
) -> TitleRow {
    title_row_with(ui, controls, title, back, drag, None)
}

/// A title row with an action button at the left of the close button.
/// `action` is the name of the button, its icon, and its state.
pub fn title_row_with(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    title: &str,
    back: Option<&str>,
    drag: bool,
    action: Option<(&str, Icon, bool)>,
) -> TitleRow {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let sense = if drag {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let bar = ui.interact(rect, ui.id().with(("title", title)), sense);
    let button = |x: f32| Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(TOUCH, TOUCH));
    let mut text_left = rect.left() + BODY_PAD;
    let back = back.is_some_and(|parent| {
        text_left = rect.left() + PAD + TOUCH + 4.0;
        let name = format!("Back to {parent}");
        icon_button_at(
            ui,
            controls,
            button(rect.left() + PAD),
            &name,
            Icon::Back,
            false,
            true,
        )
        .clicked()
    });
    let name = format!("Close {title}");
    let close_rect = button(rect.right() - PAD - TOUCH);
    let close = icon_button_at(ui, controls, close_rect, &name, Icon::Close, false, true).clicked();
    let action = action.map(|(name, icon, active)| {
        let at = close_rect.translate(vec2(-TOUCH, 0.0));
        icon_button_at(ui, controls, at, name, icon, active, true)
    });
    let text_right = action.as_ref().map_or(close_rect.left(), |a| a.rect.left());
    let clip = Rect::from_min_max(pos2(text_left, rect.top()), pos2(text_right, rect.bottom()));
    let at = pos2(text_left, rect.center().y);
    ui.painter().with_clip_rect(clip).text(
        at,
        Align2::LEFT_CENTER,
        title,
        theme::title(),
        theme::text_color(),
    );
    TitleRow {
        close,
        back,
        action,
        bar,
    }
}

/// The width of the Delete button of an open row of the layer list.
pub const DELETE_WIDTH: f32 = 2.0 * TOUCH;

/// The name of the Delete button of the row of a layer.
pub fn delete_name(name: &str) -> String {
    format!("Delete {name}")
}

pub const RENAME: &str = "Rename";

/// The swipe of a row with a Rename button and a Delete button.
pub const RENAME_WIDTH: f32 = 2.0 * DELETE_WIDTH;

/// The name of the eye of a layer that is on or off.
pub fn eye_name(name: &str, shown: bool) -> String {
    format!("{} {name}", if shown { "Hide" } else { "Show" })
}

/// A row with the icon of the kind of a layer, its name, and an eye at the
/// right. Returns true if the eye was tapped.
pub fn eye_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    icon: Icon,
    name: &str,
    shown: bool,
) -> bool {
    let (rect, _) = row_rect(ui);
    let center = pos2(rect.right() + 8.0 - TOUCH / 2.0, rect.center().y);
    let eye = Rect::from_center_size(center, vec2(TOUCH, TOUCH));
    let painter = ui.painter();
    let kind = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(18.0, 18.0));
    icons::paint(painter, kind, icon, 18.0, theme::mute());
    let clip = Rect::from_min_max(
        pos2(rect.left() + 28.0, rect.top()),
        pos2(eye.left() - 4.0, rect.bottom()),
    );
    painter
        .with_clip_rect(painter.clip_rect().intersect(clip))
        .text(
            clip.left_center(),
            Align2::LEFT_CENTER,
            name,
            theme::body(),
            fade(theme::text_color(), shown),
        );
    let icon = if shown { Icon::Eye } else { Icon::EyeOff };
    let name = eye_name(name, shown);
    icon_button_at(ui, controls, eye, &name, icon, false, true).clicked()
}

/// The size of the swatch of a color row on the iPad.
pub const SWATCH: f32 = 24.0;

/// The size of the swatch of a color row at the density.
fn swatch_size() -> f32 {
    match vale_shell::pad::metrics::density() {
        vale_shell::pad::metrics::Density::Pad => SWATCH,
        vale_shell::pad::metrics::Density::Desk => 16.0,
    }
}

/// A row of a color with `name` in the color of a row label. Returns the
/// response of the whole row.
fn color_label_row(ui: &mut egui::Ui, controls: &mut Controls, name: &str, open: bool) -> Response {
    let row = text_row_as(ui, controls, name, "", 0.0, open, true);
    let at = pos2(row.rect.left(), row.rect.center().y);
    let color = row_label_color();
    ui.painter()
        .text(at, Align2::LEFT_CENTER, name, theme::body(), color);
    row
}

/// A row with the name at the left and a swatch of `color` at the right.
/// The swatch shows the alpha of the color over a checkerboard. A tap opens
/// or closes the color picker of the row. `open`: the picker is open.
pub fn color_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    color: [u8; 4],
    open: bool,
) -> Response {
    let row = color_label_row(ui, controls, name, open);
    let [r, g, b, a] = color;
    let size = swatch_size();
    let swatch = Rect::from_center_size(
        pos2(row.rect.right() - size / 2.0, row.rect.center().y),
        vec2(size, size),
    );
    let painter = ui.painter();
    if a < 255 {
        paint_checker(painter, swatch, size / 4.0, theme::SMALL_RADIUS as u8);
    }
    painter.rect_filled(
        swatch,
        theme::SMALL_RADIUS,
        Color32::from_rgba_unmultiplied(r, g, b, a),
    );
    let stroke = egui::Stroke::new(1.0, theme::divider());
    painter.rect_stroke(
        swatch,
        theme::SMALL_RADIUS,
        stroke,
        egui::StrokeKind::Inside,
    );
    row
}

/// A color row for a color that is different in the selected items: an
/// empty swatch with a slash, and "Mixed" at its left.
pub fn mixed_color_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    open: bool,
) -> Response {
    let row = color_label_row(ui, controls, name, open);
    let size = swatch_size();
    let swatch = Rect::from_center_size(
        pos2(row.rect.right() - size / 2.0, row.rect.center().y),
        vec2(size, size),
    );
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.0, theme::divider());
    painter.rect_stroke(
        swatch,
        theme::SMALL_RADIUS,
        stroke,
        egui::StrokeKind::Inside,
    );
    let inset = swatch.shrink(5.0);
    let slash = egui::Stroke::new(1.5, theme::mute());
    painter.line_segment([inset.left_bottom(), inset.right_top()], slash);
    let at = pos2(swatch.left() - 10.0, row.rect.center().y);
    let mixed = crate::ui::select::MIXED;
    painter.text(
        at,
        Align2::RIGHT_CENTER,
        mixed,
        theme::body(),
        theme::mute(),
    );
    row
}

/// A color row that opens the picker page of the color, as
/// [`super::color_page`] tells. `key` tells the row apart from the other
/// rows of the same name. Without `alpha`, the page keeps the color opaque.
/// Returns the color that the page picked.
pub fn color_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut super::color_page::ColorPages,
    name: &str,
    key: impl egui::AsId,
    color: [u8; 4],
    alpha: bool,
) -> Option<[u8; 4]> {
    let key = egui::Id::new(key);
    let row = color_row(ui, controls, name, color, pages.is_open(key));
    super::color_page::field(ui, controls, pages, (key, name), (color, alpha), &row)
}

/// The color field of [`color_field`] for a color that is different in the
/// selected items: the row of [`mixed_color_row`]. The page opens on
/// `color`.
pub fn mixed_color_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut super::color_page::ColorPages,
    name: &str,
    key: impl egui::AsId,
    color: [u8; 4],
    alpha: bool,
) -> Option<[u8; 4]> {
    let key = egui::Id::new(key);
    let row = mixed_color_row(ui, controls, name, pages.is_open(key));
    super::color_page::field(ui, controls, pages, (key, name), (color, alpha), &row)
}

/// An opaque color with the red, green, and blue of `rgb`.
pub fn opaque(rgb: [u8; 3]) -> [u8; 4] {
    let [r, g, b] = rgb;
    [r, g, b, 255]
}

/// Paints a checkerboard of light and dark grey cells of the size `cell`
/// over `rect`. The cells at the corners of `rect` are rounded by `radius`.
pub fn paint_checker(painter: &egui::Painter, rect: Rect, cell: f32, radius: u8) {
    paint_checker_in(painter, rect, cell, CornerRadius::same(radius));
}

/// Paints the checkerboard of [`paint_checker`] with its own radius at each
/// corner of `rect`.
fn paint_checker_in(painter: &egui::Painter, rect: Rect, cell: f32, radius: CornerRadius) {
    const LIGHT: Color32 = Color32::from_gray(200);
    const DARK: Color32 = Color32::from_gray(140);
    let cols = (rect.width() / cell).ceil().max(1.0) as usize;
    let rows = (rect.height() / cell).ceil().max(1.0) as usize;
    for row in 0..rows {
        for col in 0..cols {
            let min = rect.min + vec2(col as f32 * cell, row as f32 * cell);
            let at = Rect::from_min_max(min, (min + vec2(cell, cell)).min(rect.max));
            let (first, last) = (col == 0, col + 1 == cols);
            let (top, bottom) = (row == 0, row + 1 == rows);
            let round = |on: bool, r: u8| if on { r } else { 0 };
            let corners = CornerRadius {
                nw: round(top && first, radius.nw),
                ne: round(top && last, radius.ne),
                sw: round(bottom && first, radius.sw),
                se: round(bottom && last, radius.se),
            };
            let color = if (row + col) % 2 == 0 { LIGHT } else { DARK };
            painter.rect_filled(at, corners, color);
        }
    }
}

/// Paints the arrow of a row that opens a page, at the right of the row.
pub fn paint_open(ui: &egui::Ui, row: Rect) {
    let size = open_size();
    let rect = Rect::from_center_size(
        pos2(row.right() - size / 2.0, row.center().y),
        vec2(size, size),
    );
    icons::paint(ui.painter(), rect, Icon::Open, size, theme::mute());
}

/// The size of the arrow of a row that opens a page, at the density.
fn open_size() -> f32 {
    match vale_shell::pad::metrics::density() {
        vale_shell::pad::metrics::Density::Pad => ICON,
        vale_shell::pad::metrics::Density::Desk => 16.0,
    }
}

/// A row that opens a page: the name at the left, and `value` and an arrow
/// at the right.
pub fn open_row(ui: &mut egui::Ui, controls: &mut Controls, name: &str, value: &str) -> Response {
    open_row_enabled(ui, controls, name, value, true)
}

/// An `open_row` that is gray and takes no tap while `enabled` is false.
pub fn open_row_enabled(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    value: &str,
    enabled: bool,
) -> Response {
    let resp = text_row(ui, controls, name, 0.0, false, enabled);
    let row = resp.rect;
    if !value.is_empty() {
        // The value ends with "…" where it would reach the name.
        let right = row.right() - open_size() - 8.0;
        let left = row.left() + text_width(ui, name, theme::body()) + 16.0;
        let color = fade(theme::mute(), enabled);
        let mut job =
            egui::text::LayoutJob::simple_singleline(value.to_owned(), theme::body(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(0.0));
        let galley = ui.painter().layout_job(job);
        let at = pos2(
            right - galley.size().x,
            row.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(at, galley, color);
    }
    paint_open(ui, row);
    resp
}

pub use super::list::SWIPE_SELECT;

/// The size of the square of a compass dial.
const DIAL: f32 = 4.0 * TOUCH;

/// The angle of a place on a compass dial, in whole degrees clockwise from
/// the top, from 0 up to 360. An angle within 3 degrees of a compass point
/// snaps to it. `None`: the place is too near the center to give an angle.
pub fn compass_angle(center: Pos2, at: Pos2) -> Option<f32> {
    const DEAD: f32 = 16.0;
    let d = at - center;
    if d.length() < DEAD {
        return None;
    }
    let degrees = d.x.atan2(-d.y).to_degrees().round();
    let point = (degrees / 45.0).round() * 45.0;
    let degrees = if (degrees - point).abs() <= 3.0 {
        point
    } else {
        degrees
    };
    Some(degrees.rem_euclid(360.0))
}

/// The name of the compass point nearest to an angle in degrees.
pub(crate) fn compass_point(degrees: f32) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    POINTS[((degrees / 45.0).round() as i32).rem_euclid(8) as usize]
}

/// A compass dial that sets a direction: a label, then a dial with a handle
/// at `degrees`, clockwise from north. A drag or a tap on the dial moves the
/// handle. Returns `true` when the direction changes.
pub fn compass_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    degrees: &mut f32,
) -> bool {
    let width = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(width, panel_row()), Sense::hover());
    let at = pos2(line.left(), line.center().y);
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::text_color(),
    );
    let (area, _) = ui.allocate_exact_size(vec2(width, DIAL), Sense::hover());
    let square = Rect::from_center_size(area.center(), vec2(DIAL, DIAL));
    let resp = hit(
        ui,
        controls,
        square,
        name,
        Sense::click_and_drag(),
        true,
        None,
    );
    let center = square.center();
    let before = *degrees;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
        && let Some(angle) = compass_angle(center, pos)
    {
        *degrees = angle;
    }
    ui.add_space(8.0);

    let r = DIAL / 2.0 - 22.0;
    let painter = ui.painter();
    let dir = |deg: f32| {
        let a = deg.to_radians();
        vec2(a.sin(), -a.cos())
    };
    painter.circle_filled(center, r + 14.0, theme::track());
    painter.circle_stroke(center, r, egui::Stroke::new(1.0, theme::divider()));
    for step in 0..24 {
        let deg = step as f32 * 15.0;
        let long = step % 3 == 0;
        let inner = if long { r - 8.0 } else { r - 4.0 };
        let width = if long { 1.5 } else { 1.0 };
        painter.line_segment(
            [center + dir(deg) * inner, center + dir(deg) * r],
            egui::Stroke::new(width, theme::mute()),
        );
    }
    for (deg, point) in [(0.0, "N"), (90.0, "E"), (180.0, "S"), (270.0, "W")] {
        let at = center + dir(deg) * (r - 16.0);
        painter.text(
            at,
            Align2::CENTER_CENTER,
            point,
            theme::small(),
            theme::mute(),
        );
    }
    let handle = center + dir(*degrees) * r;
    painter.line_segment([center, handle], egui::Stroke::new(2.0, theme::accent()));
    painter.circle_filled(
        handle + vec2(0.0, 1.0),
        THUMB / 2.0 + 1.0,
        Color32::from_black_alpha(70),
    );
    painter.circle_filled(handle, THUMB / 2.0, theme::text_color());
    painter.circle_filled(center, 22.0, theme::track());
    let text = format!("{:.0}\u{b0}", *degrees);
    painter.text(
        center - vec2(0.0, 6.0),
        Align2::CENTER_CENTER,
        text,
        theme::mono(),
        theme::text_color(),
    );
    painter.text(
        center + vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        compass_point(*degrees),
        theme::small(),
        theme::mute(),
    );
    *degrees != before
}

/// The heading of a part of a list, in small capitals.
pub fn list_heading(ui: &mut egui::Ui, title: &str) {
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let at = pos2(head.left() + 4.0, head.bottom() - 6.0);
    let title = title.to_uppercase();
    (ui.painter()).text(
        at,
        Align2::LEFT_BOTTOM,
        title,
        theme::small(),
        theme::mute(),
    );
}

/// A row of a form that is one choice of a list: a title at the left, and
/// lines of small text at the right that tell what the choice gives. The
/// row that is `on` has a mark. `name` is the name of the control.
pub fn option_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    title: &str,
    lines: &[String],
    on: bool,
) -> Response {
    // The lines are 15 points apart, or more for a large text size.
    let step = ui.fonts_mut(|f| f.row_height(&theme::small())).max(15.0);
    let height = panel_row().max(step * lines.len() as f32 + 8.0);
    let (rect, _) = row_rect_of(ui, height);
    let resp = hit(ui, controls, rect, name, Sense::click(), true, Some(on));
    if on || resp.is_pointer_button_down_on() {
        let back = rect.shrink2(vec2(0.0, HIGHLIGHT_INSET));
        ui.painter()
            .rect_filled(back, theme::row_radius(back), theme::raise());
    }
    let mark = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(18.0, 18.0));
    if on {
        icons::paint(ui.painter(), mark, Icon::Tick, 18.0, theme::accent());
    }
    let color = if on {
        theme::text_color()
    } else {
        theme::mute()
    };
    let at = pos2(rect.left() + 38.0, rect.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, title, theme::body(), color);
    // The lines are labels, so a screen reader and a test can read them.
    // They start after the title.
    let title_end = 38.0 + text_width(ui, title, theme::body()) + 12.0;
    let top = rect.center().y - step * lines.len() as f32 / 2.0;
    for (index, line) in lines.iter().enumerate() {
        let min = pos2(
            rect.left() + title_end.max(110.0),
            top + index as f32 * step,
        );
        let place = Rect::from_min_max(min, pos2(rect.right() - 12.0, min.y + step));
        let text = egui::RichText::new(line).font(theme::small()).color(color);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        // A child that is not in the layout keeps the height of the row.
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
        line.add(egui::Label::new(text).selectable(false).truncate());
    }
    resp
}

/// The width of the label at the left of a row of a form.
pub const FORM_LABEL: f32 = 92.0;

/// The height of a row of a form with plain fields.
pub const PLAIN_ROW: f32 = 34.0;
/// The least width of the field of a row of a form.
const FORM_FIELD: f32 = 120.0;

/// Allocates a row of a form with `label` in the muted color, `inset` from
/// the left, and room for a control at least `control` wide, in a column
/// at least `column` from the left. The control goes below the label if
/// both do not fit on one line. In the desktop layout, the control always
/// starts at `column`.
fn label_row(
    ui: &mut egui::Ui,
    label: &str,
    inset: f32,
    (control, column): (f32, f32),
    line: f32,
) -> RowLayout {
    use vale_shell::pad::metrics::{Density, density};
    let width = match density() {
        Density::Pad => inset + text_width(ui, label, theme::body()) + LABEL_GAP,
        Density::Desk => 0.0,
    };
    let spec = RowSpec {
        column,
        line,
        ..RowSpec::new(width, control)
    };
    let row = row_layout(ui, spec);
    let at = pos2(row.label.left() + inset, row.label.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, label, theme::body(), theme::mute());
    row
}

/// The id of the switch of `set_plain_fields`.
fn plain_id() -> egui::Id {
    egui::Id::new("pad_plain_fields")
}

/// Turns plain fields on or off for the rows that follow. A plain field
/// has no fill until it has the focus, its text is at the right, and its
/// row is short. `inset` is the space at the left of the label; with an
/// inset, the rows have a line between them, as on a card.
pub fn set_plain_fields(ctx: &egui::Context, on: bool, inset: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(plain_id(), on);
        d.insert_temp(plain_id().with("inset"), inset);
        if on {
            d.remove::<Rect>(plain_rows_id());
        }
    });
}

/// The space at the left of the label of a plain field.
fn plain_inset(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp(plain_id().with("inset")))
        .unwrap_or(0.0)
}

fn plain_rows_id() -> egui::Id {
    egui::Id::new("pad_plain_rows")
}

/// The rectangle of the plain rows since `set_plain_fields` turned them on.
pub fn plain_rows(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp(plain_rows_id()))
}

/// True if the fields are plain.
pub fn plain_fields(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(plain_id())).unwrap_or(false)
}

/// One row of a form: the label at the left, and the place of the control
/// at the right. The controls of all rows have the same left edge.
fn form_row(ui: &mut egui::Ui, label: &str) -> Rect {
    form_row_of(ui, label, FORM_FIELD)
}

/// A `form_row` with a control at least `control` wide. If the label and
/// the control do not fit on one line, the control is below the label.
fn form_row_of(ui: &mut egui::Ui, label: &str, control: f32) -> Rect {
    if plain_fields(ui.ctx()) {
        let inset = plain_inset(ui.ctx());
        let row = label_row(ui, label, inset, (control, FORM_LABEL), PLAIN_ROW);
        let rect = row.rect;
        let rows = plain_rows(ui.ctx());
        if rows.is_some() && inset > 0.0 {
            let y = rect.top();
            let line = [pos2(rect.left() + 12.0, y), pos2(rect.right() - 12.0, y)];
            let stroke = egui::Stroke::new(1.0, theme::divider());
            ui.painter().line_segment(line, stroke);
        }
        let rows = rows.map_or(rect, |r| r.union(rect));
        ui.ctx().data_mut(|d| d.insert_temp(plain_rows_id(), rows));
        return row.control;
    }
    let row = label_row(ui, label, 0.0, (control, FORM_LABEL), panel_row());
    let c = row.control;
    Rect::from_min_max(
        pos2(c.left(), c.center().y - touch() / 2.0),
        pos2(c.right(), c.center().y + touch() / 2.0),
    )
}

/// A row of a form with a value that the user cannot change.
pub fn value_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let field = form_row(ui, label);
    // On the desktop, the value is at the right, as the values of the other
    // rows.
    let (at, align) = match vale_shell::pad::metrics::density() {
        vale_shell::pad::metrics::Density::Pad => (
            pos2(field.left() + 12.0, field.center().y),
            Align2::LEFT_CENTER,
        ),
        vale_shell::pad::metrics::Density::Desk => {
            (pos2(field.right(), field.center().y), Align2::RIGHT_CENTER)
        }
    };
    ui.painter()
        .text(at, align, value, theme::body(), theme::text_color());
}

/// A row with a fact that the user cannot change: the label at the left
/// and the value in the muted color at the right.
/// If both do not fit on one line, the value is on a line below.
pub fn detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let gap = text_width(ui, label, theme::body()) + 2.0 + LABEL_GAP;
    let need = text_width(ui, value, theme::body()) + 2.0;
    let row = row_layout(ui, RowSpec::new(gap, need));
    let rect = row.rect;
    let resp = ui.interact(rect, ui.id().with(("detail", label)), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
    let painter = ui.painter().with_clip_rect(rect);
    let at = pos2(rect.left() + 2.0, row.label.center().y);
    painter.text(
        at,
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::text_color(),
    );
    let at = pos2(rect.right() - 2.0, row.control.center().y);
    painter.text(
        at,
        Align2::RIGHT_CENTER,
        value,
        theme::body(),
        theme::mute(),
    );
}

/// A row of a form with a field for one line of text. `name` is the name
/// of the control. `suffix` is a unit at the right end of the field. The
/// text has the warning color if it is not `valid`.
pub fn text_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    suffix: Option<&str>,
    text: &mut String,
    valid: bool,
) -> Response {
    field_in(
        ui,
        controls,
        (name, label),
        suffix,
        text,
        valid,
        theme::body(),
    )
}

/// The name of the button of a `choice_field`.
pub fn choices_name(name: &str) -> String {
    format!("{name} values")
}

/// The name of the row of `choice` in the menu of a `choice_field`.
pub fn choice_row_name(name: &str, choice: &str) -> String {
    format!("{name}: {choice}")
}

/// The number of rows that the menu of a `choice_field` shows without a
/// scroll. The half row shows that the menu scrolls.
const MENU_ROWS: f32 = 5.5;

/// A `text_field` with a button at its right end that opens and closes a
/// menu of `choices`. The menu is a card below the field, or above it if
/// the screen has no room below. A tap outside the menu closes it. Returns
/// the response of the field and the index of the choice that the user
/// tapped. `open`: the menu is open.
#[allow(clippy::too_many_arguments)]
pub fn choice_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &mut String,
    valid: bool,
    choices: &[String],
    open: &mut bool,
) -> (Response, Option<usize>) {
    let plain = plain_fields(ui.ctx());
    let row = form_row(ui, name);
    let side = if plain { row.height() } else { touch() };
    let button = Rect::from_min_size(pos2(row.right() - side, row.top()), vec2(side, side));
    let gap = if plain { 0.0 } else { 6.0 };
    let field = Rect::from_min_max(row.min, pos2(button.left() - gap, row.bottom()));
    let resp = field_at(ui, controls, field, name, None, text, valid, theme::body());
    let tap = hit(
        ui,
        controls,
        button,
        &choices_name(name),
        Sense::click(),
        true,
        Some(*open),
    );
    let hovered = ui.rect_contains_pointer(row.union(field));
    if !plain || hovered || *open {
        fill(ui, button, &tap, *open);
        let size = if plain { 14.0 } else { 18.0 };
        let chevron = Rect::from_center_size(button.center(), vec2(size, size));
        icons::paint(ui.painter(), chevron, Icon::Down, size, theme::mute());
    }
    if tap.clicked() {
        *open = !*open;
    }
    let current = choices.iter().position(|c| c == text.trim());
    let chosen = choice_menu(ui, controls, name, (row, button), choices, current, open);
    (resp, chosen)
}

/// The width of the button of a `drop_down_row`, if the text fits in it.
const DROP_DOWN: f32 = 160.0;

/// A row with a label and a button that shows the current choice. The
/// button opens and closes a menu of `choices`. A tap outside the menu
/// closes it. Returns the index of the choice that the user tapped.
/// `open`: the menu is open.
pub fn drop_down_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    choices: &[&str],
    current: usize,
    open: &mut bool,
) -> Option<usize> {
    let widths = choices.iter().map(|c| menu_button_width(ui, c));
    let width = widths.fold(DROP_DOWN, f32::max);
    let label_width = 2.0 + text_width(ui, label, theme::body()) + LABEL_GAP;
    let row = row_layout(ui, RowSpec::new(label_width, width));
    ui.painter().text(
        pos2(row.rect.left() + 2.0, row.label.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::text_color(),
    );
    let button = Rect::from_min_max(
        pos2(
            row.control.right() - width,
            row.control.center().y - touch() / 2.0,
        ),
        pos2(row.control.right(), row.control.center().y + touch() / 2.0),
    );
    let back = button.shrink2(vec2(0.0, HIGHLIGHT_INSET));
    ui.painter()
        .rect_filled(back, theme::capsule(back), theme::raise());
    let inner = ui.new_child(egui::UiBuilder::new().max_rect(button));
    if menu_button(&inner, controls, label, choices[current], *open).clicked() {
        *open = !*open;
    }
    let anchor = (button, button);
    choice_menu(ui, controls, label, anchor, choices, Some(current), open)
}

/// The menu of a `choice_field` and of a `drop_down_row`, while it is
/// `open`. It is as wide as `row`, and `button` opens and closes it.
fn choice_menu(
    ui: &egui::Ui,
    controls: &mut Controls,
    name: &str,
    (row, button): (Rect, Rect),
    choices: &[impl AsRef<str>],
    current: Option<usize>,
    open: &mut bool,
) -> Option<usize> {
    if !*open {
        return None;
    }
    let ctx = ui.ctx().clone();
    let rows = (choices.len() as f32).min(MENU_ROWS);
    let size = vec2(row.width(), 2.0 * menu_inset().y + rows * panel_row());
    let room = super::popover::room(&ctx, row);
    let below = row.bottom() + PAD;
    let y = if below + size.y <= room.bottom() {
        below
    } else {
        (row.top() - PAD - size.y).max(room.top())
    };
    let rect = Rect::from_min_size(pos2(row.left(), y), size);
    let pressed = ui.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|at| !rect.contains(at) && !button.contains(at)) {
        *open = false;
        return None;
    }
    let mut chosen = None;
    let id = format!("pad-choices-{}", ui.id().with(name).value());
    let radius = theme::CARD_RADIUS.into();
    let origin = pos2(
        button.center().x,
        if y >= below {
            rect.top()
        } else {
            rect.bottom()
        },
    );
    card_from(
        &ctx,
        backdrop(&ctx),
        &id,
        rect,
        egui::Order::Tooltip,
        radius,
        origin,
        |ui| {
            let inner = rect.shrink2(menu_inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            ui.set_clip_rect(inner);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut ui, |ui| {
                    for (index, choice) in choices.iter().enumerate() {
                        let choice = choice.as_ref();
                        let on = current == Some(index);
                        let row_name = choice_row_name(name, choice);
                        let row = text_row_as(ui, controls, &row_name, choice, 0.0, false, true);
                        // The current value has a tick and no highlight.
                        let info = || {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                true,
                                on,
                                &row_name,
                            )
                        };
                        row.widget_info(info);
                        if on {
                            let tick = Rect::from_center_size(
                                pos2(row.rect.right() - 14.0, row.rect.center().y),
                                vec2(18.0, 18.0),
                            );
                            icons::paint(ui.painter(), tick, Icon::Tick, 18.0, theme::accent());
                        }
                        if row.clicked() {
                            chosen = Some(index);
                        }
                    }
                });
        },
    );
    if chosen.is_some() {
        *open = false;
    }
    chosen
}

/// A field for more than one line of text, as wide as the row and `lines`
/// lines high.
pub fn text_area(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &mut String,
    lines: usize,
) -> Response {
    let line = ui.fonts_mut(|f| f.row_height(&theme::body()));
    let height = (lines as f32 * line + 2.0 * 12.0).max(panel_row());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let field = rect.shrink2(vec2(0.0, HIGHLIGHT_INSET));
    ui.painter()
        .rect_filled(field, theme::TILE_RADIUS, theme::raise());
    let inner = field.shrink2(vec2(12.0, 10.0));
    let edit = egui::TextEdit::multiline(text)
        .id(ui.id().with(name))
        .frame(egui::Frame::NONE)
        .font(theme::body())
        .text_color(theme::text_color())
        .desired_rows(lines)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    push(ui, controls, field, name);
    resp
}

/// A `text_field` for an expression, in the mono font.
pub fn code_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    text: &mut String,
    valid: bool,
) -> Response {
    field_in(
        ui,
        controls,
        (name, label),
        None,
        text,
        valid,
        theme::mono(),
    )
}

fn field_in(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    (name, label): (&str, &str),
    suffix: Option<&str>,
    text: &mut String,
    valid: bool,
    font: egui::FontId,
) -> Response {
    let field = form_row(ui, label);
    field_at(ui, controls, field, name, suffix, text, valid, font)
}

/// A field for one line of text in a given rectangle, with the edit menu
/// of a long press. `name` is the name of the control.
#[allow(clippy::too_many_arguments)]
pub fn field_at(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    field: Rect,
    name: &str,
    suffix: Option<&str>,
    text: &mut String,
    valid: bool,
    font: egui::FontId,
) -> Response {
    let plain = plain_fields(ui.ctx());
    let id = ui.id().with(name);
    let back = field.shrink(HIGHLIGHT_INSET);
    if !plain || ui.memory(|m| m.has_focus(id)) {
        ui.painter()
            .rect_filled(back, theme::capsule(back), theme::raise());
    }
    let mut inner = field.shrink2(vec2(12.0, 0.0));
    if let Some(suffix) = suffix {
        let at = pos2(inner.right(), inner.center().y);
        ui.painter().text(
            at,
            Align2::RIGHT_CENTER,
            suffix,
            theme::body(),
            theme::mute(),
        );
        inner.max.x -= text_width(ui, suffix, theme::body()) + 8.0;
    }
    let color = if valid {
        theme::text_color()
    } else {
        theme::warn()
    };
    // A plain field shows a number with the separators of thousands until
    // it has the focus.
    let grouped = (plain && !ui.memory(|m| m.has_focus(id)))
        .then(|| crate::ui::table::group_digits(text))
        .flatten();
    let mut shown_text = grouped.clone().unwrap_or_default();
    let target = if grouped.is_some() {
        &mut shown_text
    } else {
        &mut *text
    };
    let edit = egui::TextEdit::singleline(target)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(font)
        .text_color(color)
        .vertical_align(egui::Align::Center)
        .horizontal_align(if plain {
            egui::Align::Max
        } else {
            egui::Align::Min
        });
    let mut resp = ui.put(inner, edit);
    if grouped.is_some() && resp.changed() {
        *text = shown_text.replace(',', "");
    }
    let shown = text.clone();
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &shown, &shown, "");
        info.label = Some(name.to_owned());
        info
    });
    push(ui, controls, field, name);
    if resp.long_touched() {
        resp.surrender_focus();
        open_edit_menu(ui.ctx(), resp.id, field);
    }
    match edit_menu(ui, controls, resp.id, field) {
        Some(EditAction::Copy) => crate::clipboard::set(ui.ctx(), text),
        Some(EditAction::Paste(pasted)) => {
            *text = pasted.trim().to_owned();
            resp.mark_changed();
        }
        Some(EditAction::Cut) | None => {}
    }
    resp
}

/// Gives a field of `field_at` the focus and selects all of its text, so
/// that the first key replaces the text.
pub fn focus_all(ui: &egui::Ui, field: &Response, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    field.request_focus();
    let mut edit = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
    let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
    edit.cursor.set_char_range(Some(all));
    edit.store(ui.ctx(), field.id);
}

/// The names of the items of the edit menu of a field.
pub const CUT: &str = "Cut";
pub const COPY: &str = "Copy";
pub const PASTE: &str = "Paste";
/// The width of an item of the edit menu.
const EDIT_ITEM: f32 = 88.0;
/// The space between the edit menu and its field.
const EDIT_GAP: f32 = 6.0;

/// The item of the edit menu that the user tapped.
pub enum EditAction {
    Cut,
    Copy,
    Paste(String),
}

/// The field of the open edit menu, and the menu in the last frame.
#[derive(Clone, Copy)]
struct EditMenu {
    field: egui::Id,
    rect: Rect,
}

fn edit_menu_id() -> egui::Id {
    egui::Id::new("pad-edit-menu")
}

/// Opens the edit menu of a field after a long press.
pub fn open_edit_menu(ctx: &egui::Context, field: egui::Id, rect: Rect) {
    let menu = EditMenu { field, rect };
    ctx.data_mut(|data| data.insert_temp(edit_menu_id(), menu));
}

/// Closes the edit menu.
pub fn close_edit_menu(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<EditMenu>(edit_menu_id()));
}

/// True if the edit menu of field `field` is open.
pub fn edit_menu_open(ctx: &egui::Context, field: egui::Id) -> bool {
    let menu: Option<EditMenu> = ctx.data(|data| data.get_temp(edit_menu_id()));
    menu.is_some_and(|menu| menu.field == field)
}

/// The open edit menu in the last frame. A press on it does not close the
/// card of its field.
pub fn edit_menu_rect(ctx: &egui::Context) -> Option<Rect> {
    let menu: Option<EditMenu> = ctx.data(|data| data.get_temp(edit_menu_id()));
    menu.map(|menu| menu.rect)
}

/// The edit menu of a field, with Copy and Paste, above the field or below
/// it at the top of the screen. A press outside the menu closes it. The
/// menu does not bring up the keyboard.
fn edit_menu(
    ui: &egui::Ui,
    controls: &mut Controls,
    field_id: egui::Id,
    field: Rect,
) -> Option<EditAction> {
    edit_menu_items(ui, controls, field_id, field, &[COPY, PASTE])
}

/// The edit menu of a field with `items`, a list of `CUT`, `COPY`, and
/// `PASTE`, above `field` or below it at the top of the screen.
pub fn edit_menu_items(
    ui: &egui::Ui,
    controls: &mut Controls,
    field_id: egui::Id,
    field: Rect,
    items: &[&str],
) -> Option<EditAction> {
    let ctx = ui.ctx();
    let menu: EditMenu = ctx.data(|data| data.get_temp(edit_menu_id()))?;
    if menu.field != field_id {
        return None;
    }
    let size = vec2(items.len() as f32 * EDIT_ITEM, TOUCH);
    let screen = ctx.viewport_rect();
    let x =
        (field.center().x - size.x / 2.0).clamp(screen.left() + PAD, screen.right() - PAD - size.x);
    let above = field.top() - EDIT_GAP - size.y;
    let y = if above >= screen.top() + ROW {
        above
    } else {
        field.bottom() + EDIT_GAP
    };
    let rect = Rect::from_min_size(pos2(x, y), size);
    let pressed = ui.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|pos| !rect.contains(pos)) {
        ctx.data_mut(|data| data.remove::<EditMenu>(edit_menu_id()));
        return None;
    }
    let mut action = None;
    let can_paste = crate::clipboard::has_text();
    let radius = theme::CARD_RADIUS.into();
    card(
        ctx,
        backdrop(ctx),
        "pad-edit-menu",
        rect,
        egui::Order::Tooltip,
        radius,
        |ui| {
            for i in 1..items.len() {
                let x = rect.left() + i as f32 * EDIT_ITEM;
                let divider = [pos2(x, rect.top() + 10.0), pos2(x, rect.bottom() - 10.0)];
                ui.painter()
                    .line_segment(divider, egui::Stroke::new(1.0, theme::divider()));
            }
            for (i, &item) in items.iter().enumerate() {
                let enabled = item != PASTE || can_paste;
                let at = Rect::from_min_size(
                    pos2(rect.left() + i as f32 * EDIT_ITEM, rect.top()),
                    vec2(EDIT_ITEM, TOUCH),
                );
                let resp = hit(ui, controls, at, item, Sense::click(), enabled, None);
                fill(ui, at, &resp, false);
                let color = fade(theme::text_color(), enabled);
                ui.painter().text(
                    at.center(),
                    Align2::CENTER_CENTER,
                    item,
                    theme::body(),
                    color,
                );
                if resp.clicked() {
                    action = Some(match item {
                        CUT => EditAction::Cut,
                        COPY => EditAction::Copy,
                        _ => match crate::clipboard::get() {
                            Some(text) => EditAction::Paste(text),
                            None => continue,
                        },
                    });
                }
            }
        },
    );
    if action.is_some() {
        ctx.data_mut(|data| data.remove::<EditMenu>(edit_menu_id()));
    } else {
        let menu = EditMenu {
            field: field_id,
            rect,
        };
        ctx.data_mut(|data| data.insert_temp(edit_menu_id(), menu));
    }
    action
}

/// The keys of a keypad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// The digits of a hex code, with an alpha or without.
    Hex,
    /// The digits, the minus sign, and the decimal point of a number.
    Number,
}

/// A key of a keypad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Char(char),
    Delete,
    Done,
}

/// The names of the keys that delete a character and that close the
/// keypad. The name of a key is the name of its field and the name of the
/// key, for example `Color hex A`.
pub const DELETE: &str = "Delete";
pub const DONE: &str = "Done";

impl Keys {
    /// The rows of the keys, each with its width in columns.
    fn rows(self) -> &'static [&'static [(Key, u8)]] {
        use Key::{Char as C, Delete, Done};
        match self {
            Keys::Hex => &[
                &[
                    (C('1'), 1),
                    (C('2'), 1),
                    (C('3'), 1),
                    (C('4'), 1),
                    (C('5'), 1),
                ],
                &[
                    (C('6'), 1),
                    (C('7'), 1),
                    (C('8'), 1),
                    (C('9'), 1),
                    (C('0'), 1),
                ],
                &[
                    (C('A'), 1),
                    (C('B'), 1),
                    (C('C'), 1),
                    (C('D'), 1),
                    (C('E'), 1),
                ],
                &[(C('F'), 1), (Delete, 1), (Done, 3)],
            ],
            Keys::Number => &[
                &[(C('7'), 1), (C('8'), 1), (C('9'), 1), (Delete, 1)],
                &[(C('4'), 1), (C('5'), 1), (C('6'), 1), (C('-'), 1)],
                &[(C('1'), 1), (C('2'), 1), (C('3'), 1), (C('.'), 1)],
                &[(C('0'), 2), (Done, 2)],
            ],
        }
    }

    /// The most characters of a text.
    fn max_chars(self) -> usize {
        match self {
            Keys::Hex => 8,
            Keys::Number => 12,
        }
    }

    /// A pasted text with only the characters of the keys.
    fn clean(self, text: &str) -> String {
        let text = text.trim();
        let chars = match self {
            Keys::Hex => text
                .trim_start_matches('#')
                .chars()
                .filter(|c| c.is_ascii_hexdigit())
                .map(|c| c.to_ascii_uppercase())
                .collect::<String>(),
            Keys::Number => text.to_owned(),
        };
        chars.chars().take(self.max_chars()).collect()
    }
}

impl Key {
    fn name(self) -> String {
        match self {
            Key::Char(c) => c.to_string(),
            Key::Delete => DELETE.to_owned(),
            Key::Done => DONE.to_owned(),
        }
    }

    fn label(self) -> String {
        match self {
            Key::Char('-') => "\u{2212}".to_owned(),
            Key::Char(c) => c.to_string(),
            Key::Delete => DELETE.to_owned(),
            Key::Done => DONE.to_owned(),
        }
    }
}

/// The text of the field of the open keypad.
#[derive(Clone)]
pub(super) struct KeyEdit {
    pub(super) field: egui::Id,
    pub(super) name: String,
    pub(super) keys: Keys,
    pub(super) text: String,
    /// The text is the text of the field before the edit. The next key
    /// takes its place.
    pub(super) fresh: bool,
    /// A key changed the text since the field read it.
    pub(super) changed: bool,
    /// The field shows the keypad in its own place.
    pub(super) placed: bool,
    /// The text that Escape gives back to a field that takes each key as it
    /// comes. A field with none takes the text when the keypad closes.
    pub(super) original: Option<String>,
}

fn keypad_id() -> egui::Id {
    egui::Id::new("pad-keypad")
}

pub(super) fn key_edit(ctx: &egui::Context) -> Option<KeyEdit> {
    ctx.data(|data| data.get_temp(keypad_id()))
}

pub(super) fn set_key_edit(ctx: &egui::Context, edit: Option<KeyEdit>) {
    ctx.data_mut(|data| match edit {
        Some(edit) => {
            data.insert_temp(keypad_id(), edit);
        }
        None => data.remove::<KeyEdit>(keypad_id()),
    });
}

/// The key of the text that a field takes when its keypad closes.
pub(super) fn typed_id(field: egui::Id) -> egui::Id {
    field.with("typed")
}

/// The text that the field `field` takes, because its keypad closed with a
/// key of the keyboard.
fn take_typed(ctx: &egui::Context, field: egui::Id) -> Option<String> {
    ctx.data_mut(|data| data.remove_temp::<String>(typed_id(field)))
}

impl KeyEdit {
    /// Applies a key. Returns true if the key closes the keypad.
    fn press(&mut self, key: Key) -> bool {
        match key {
            Key::Char(c) => {
                if self.fresh {
                    self.text.clear();
                }
                if self.text.chars().count() < self.keys.max_chars() {
                    self.text.push(c);
                }
            }
            Key::Delete => {
                if self.fresh {
                    self.text.clear();
                }
                self.text.pop();
            }
            Key::Done => return true,
        }
        self.fresh = false;
        self.changed = true;
        false
    }
}

impl Keys {
    /// The key of a typed character, if the keypad has it.
    fn key_of(self, c: char) -> Option<Key> {
        match self {
            Keys::Hex if c.is_ascii_hexdigit() => Some(Key::Char(c.to_ascii_uppercase())),
            Keys::Number if c.is_ascii_digit() || c == '-' || c == '.' => Some(Key::Char(c)),
            _ => None,
        }
    }
}

/// Applies the keys of a physical keyboard to the open keypad. The keys of
/// the keypad type, Delete removes the last character, Return is Done, and
/// Escape closes the keypad with no change. The keys leave the input, so no
/// shortcut runs them. A key with Command or Control stays.
pub fn keypad_keys(ctx: &egui::Context) {
    let Some(mut edit) = key_edit(ctx) else {
        return;
    };
    let mut keys = Vec::new();
    let mut escape = false;
    ctx.input_mut(|i| {
        i.events.retain(|event| match event {
            egui::Event::Text(text) => {
                keys.extend(text.chars().filter_map(|c| edit.keys.key_of(c)));
                false
            }
            egui::Event::Key { key, modifiers, .. }
                if !modifiers.command && !modifiers.ctrl && *key != egui::Key::BrowserBack =>
            {
                let pressed = matches!(event, egui::Event::Key { pressed: true, .. });
                match key {
                    _ if !pressed => {}
                    egui::Key::Backspace | egui::Key::Delete => keys.push(Key::Delete),
                    egui::Key::Enter => keys.push(Key::Done),
                    egui::Key::Escape => escape = true,
                    _ => {}
                }
                false
            }
            _ => true,
        });
    });
    if escape {
        let field = edit.field;
        let typed = edit.original.filter(|_| !edit.fresh);
        ctx.data_mut(|data| match typed {
            Some(original) => {
                data.insert_temp(typed_id(field), original);
            }
            None => data.remove::<String>(typed_id(field)),
        });
        set_key_edit(ctx, None);
        ctx.request_repaint();
        return;
    }
    if keys.is_empty() {
        return;
    }
    ctx.request_repaint();
    for key in keys {
        if edit.press(key) {
            if !edit.fresh {
                let (field, text) = (edit.field, edit.text);
                ctx.data_mut(|data| data.insert_temp(typed_id(field), text));
            }
            set_key_edit(ctx, None);
            return;
        }
    }
    set_key_edit(ctx, Some(edit));
}

/// Keeps the place of the field whose keypad is open, for this frame. A
/// touch there does not close the keypad.
pub(super) fn set_keypad_field_rect(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|data| data.insert_temp(keypad_id().with("field"), rect));
}

/// True if the keypad of a field is open.
pub fn keypad_is_open(ctx: &egui::Context) -> bool {
    key_edit(ctx).is_some()
}

/// The name of the field whose keypad is open.
pub fn keypad_field(ctx: &egui::Context) -> Option<String> {
    key_edit(ctx).map(|edit| edit.name)
}

/// Closes the keypad.
pub fn close_keypad(ctx: &egui::Context) {
    set_key_edit(ctx, None);
}

/// A row of a form with a field that a keypad edits in place of the
/// keyboard of the system. A tap opens and closes the keypad, and a long
/// press opens the edit menu. `shown` is the text while no keypad is open.
/// The text has the warning color if it is not `valid`. A number is at the
/// right of the row, with `suffix` after it. Returns the new text when a key
/// or a paste changes it.
#[allow(clippy::too_many_arguments)]
pub fn key_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    suffix: &str,
    shown: &str,
    keys: Keys,
    valid: impl Fn(&str) -> bool,
) -> Option<String> {
    let (field, right) = match keys {
        Keys::Hex => (form_row(ui, label), false),
        Keys::Number => {
            let row = label_row(ui, label, 0.0, (FORM_VALUE, 0.0), panel_row());
            let c = row.control;
            let field = Rect::from_min_max(
                pos2(c.right() - FORM_VALUE, c.center().y - touch() / 2.0),
                pos2(c.right(), c.center().y + touch() / 2.0),
            );
            (field, true)
        }
    };
    key_field_at(
        ui,
        controls,
        (field, right),
        name,
        suffix,
        shown,
        keys,
        valid,
    )
}

/// The field of `key_field` at `field`, with no row. With `right`, the
/// number is at the right of the field, with `suffix` after it, and the
/// field has a fill only while its keypad is open.
#[allow(clippy::too_many_arguments)]
pub fn key_field_at(
    ui: &egui::Ui,
    controls: &mut Controls,
    (field, right): (Rect, bool),
    name: &str,
    suffix: &str,
    shown: &str,
    keys: Keys,
    valid: impl Fn(&str) -> bool,
) -> Option<String> {
    let ctx = ui.ctx().clone();
    let id = ui.id().with(name);
    let resp = hit(ui, controls, field, name, Sense::click(), true, None);
    let mut edit = key_edit(&ctx).filter(|edit| edit.field == id);
    if resp.long_touched() {
        open_edit_menu(&ctx, id, field);
    } else if resp.clicked() {
        edit = match edit {
            Some(_) => None,
            None => Some(KeyEdit {
                field: id,
                name: name.to_owned(),
                keys,
                text: shown.to_owned(),
                fresh: true,
                changed: false,
                placed: false,
                original: Some(shown.to_owned()),
            }),
        };
        set_key_edit(&ctx, edit.clone());
    }
    if edit.is_some() {
        set_keypad_field_rect(&ctx, field);
    }
    let mut out = take_typed(&ctx, id).filter(|_| edit.is_none());
    match edit_menu(ui, controls, id, field) {
        Some(EditAction::Copy) => {
            let text = edit.as_ref().map_or(shown, |edit| edit.text.as_str());
            crate::clipboard::set(&ctx, text);
        }
        Some(EditAction::Paste(pasted)) => {
            let text = keys.clean(&pasted);
            if let Some(edit) = &mut edit {
                edit.text = text.clone();
                edit.fresh = false;
                set_key_edit(&ctx, Some(edit.clone()));
            }
            out = Some(text);
        }
        Some(EditAction::Cut) | None => {}
    }
    if let Some(edit) = edit.as_mut().filter(|edit| edit.changed) {
        edit.changed = false;
        out = Some(edit.text.clone());
        set_key_edit(&ctx, Some(edit.clone()));
    }

    let painter = ui.painter();
    let back = field.shrink(HIGHLIGHT_INSET);
    if right {
        if edit.is_some() {
            painter.rect_filled(back, theme::capsule(back), theme::raise());
        }
    } else {
        painter.rect_filled(back, theme::capsule(back), theme::raise());
        if edit.is_some() {
            let stroke = egui::Stroke::new(1.5, theme::accent());
            painter.rect_stroke(back, theme::capsule(back), stroke, egui::StrokeKind::Inside);
        }
    }
    let mut inner = field.shrink2(vec2(12.0, 0.0));
    if right {
        let at = pos2(inner.right(), inner.center().y);
        painter.text(
            at,
            Align2::RIGHT_CENTER,
            suffix,
            theme::body(),
            theme::mute(),
        );
        inner.max.x -= text_width(ui, suffix, theme::body()) + 6.0;
    }
    let text = edit.as_ref().map_or(shown, |edit| edit.text.as_str());
    let color = if valid(text) {
        theme::text_color()
    } else {
        theme::warn()
    };
    let galley = painter.layout_no_wrap(text.to_owned(), theme::body(), color);
    let x = if right {
        inner.right() - galley.size().x
    } else {
        inner.left()
    };
    let at = pos2(x, inner.center().y - galley.size().y / 2.0);
    let shape = Rect::from_min_size(at, galley.size());
    match &edit {
        // The text that the next key replaces is selected.
        Some(edit) if edit.fresh && !text.is_empty() => {
            painter.rect_filled(shape.expand(2.0), 3.0, theme::accent().gamma_multiply(0.45));
        }
        Some(_) => {
            let x = if right {
                inner.right() + 1.0
            } else {
                shape.right() + 1.0
            };
            let caret = Rect::from_center_size(pos2(x, inner.center().y), vec2(2.0, 22.0));
            painter.rect_filled(caret, 1.0, theme::accent());
        }
        None => {}
    }
    painter.galley(at, galley, color);
    out
}

/// The keypad of the field whose keypad is open, `height` tall. Returns
/// false and adds nothing if no keypad is open. A key changes the text of
/// the field in this frame or the next one, as the field reads it.
pub fn keypad(ui: &mut egui::Ui, controls: &mut Controls, height: f32) -> bool {
    let ctx = ui.ctx().clone();
    let Some(mut edit) = key_edit(&ctx) else {
        return false;
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    // A tap anywhere but the keypad, its field, and the edit menu closes the
    // keypad. A drag, for example a scroll of the panel, does not.
    let press = ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_click()));
    let field = ctx.data(|data| data.get_temp::<Rect>(keypad_id().with("field")));
    let inside = |at: Pos2| {
        let menu = edit_menu_rect(&ctx);
        rect.expand(PAD * 2.0).contains(at)
            || field.is_some_and(|f| f.contains(at))
            || menu.is_some_and(|m| m.contains(at))
    };
    if press.is_some_and(|at| !inside(at)) {
        set_key_edit(&ctx, None);
        return true;
    }
    let rows = edit.keys.rows();
    let columns: u8 = rows[0].iter().map(|(_, span)| span).sum();
    let width = rect.width() / f32::from(columns);
    let tall = rect.height() / rows.len() as f32;
    let mut done = false;
    for (r, row) in rows.iter().enumerate() {
        let mut column = 0;
        for &(key, span) in row.iter() {
            let at = Rect::from_min_size(
                pos2(
                    rect.left() + f32::from(column) * width,
                    rect.top() + r as f32 * tall,
                ),
                vec2(f32::from(span) * width, tall),
            );
            column += span;
            let name = format!("{} {}", edit.name, key.name());
            let resp = hit(ui, controls, at, &name, Sense::click(), true, None);
            let back = at.shrink(HIGHLIGHT_INSET);
            let fill = match (resp.is_pointer_button_down_on(), key) {
                (true, _) => theme::raise().gamma_multiply(2.0),
                (false, Key::Done) => theme::accent(),
                (false, _) => theme::raise(),
            };
            ui.painter().rect_filled(back, theme::capsule(back), fill);
            let font = theme::font(17.0);
            match key {
                Key::Delete => {
                    icons::paint(ui.painter(), at, Icon::Delete, ICON, theme::text_color())
                }
                _ => {
                    let label = key.label();
                    ui.painter().text(
                        at.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font,
                        theme::text_color(),
                    );
                }
            }
            if !resp.clicked() {
                continue;
            }
            done |= edit.press(key);
            ctx.request_repaint();
        }
    }
    set_key_edit(&ctx, (!done).then_some(edit));
    true
}

/// The height of the keypad of a field in a panel.
pub const KEYPAD: f32 = 4.0 * PANEL_ROW;

/// The keypad of the field `name`, below the field, if it is open. The
/// panel scrolls to show the keypad when it opens.
pub fn keypad_below(ui: &mut egui::Ui, controls: &mut Controls, name: &str) {
    let id = egui::Id::new(("pad-atlas-keypad", name));
    let open = keypad_field(ui.ctx()).as_deref() == Some(name);
    let shown = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(id), open));
    if !open {
        return;
    }
    let top = ui.cursor().top();
    keypad(ui, controls, KEYPAD);
    if !shown {
        let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
    }
}

/// A row of a form with a segmented control: choices of equal width on one
/// track. `active` is the choice that is on. Returns the choice that the
/// user made. If the choices beside the label are too narrow for the
/// longest choice and its padding, the label goes on its own line above the
/// track.
pub fn choice_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    choices: &[&str],
    active: Option<usize>,
) -> Option<usize> {
    choice_row_named(ui, controls, label, choices, choices, active)
}

/// A `choice_row` whose choices have the control names `names`.
pub fn choice_row_named(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    label: &str,
    choices: &[&str],
    names: &[&str],
    active: Option<usize>,
) -> Option<usize> {
    let need = (choices.iter()).fold(touch(), |w, c| w.max(label_segment_width(ui, c)));
    let control = need * choices.len() as f32;
    let field = form_row_of(ui, label, control);
    segmented_named_at(ui, controls, field, choices, names, active, |_| true)
}

/// A segmented control that fills the width of the form, with no label.
/// Returns the choice that the user made.
pub fn segmented(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    choices: &[&str],
    active: Option<usize>,
    enabled: bool,
) -> Option<usize> {
    let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), touch()), Sense::hover());
    segmented_at(ui, controls, field, choices, active, |_| enabled)
}

/// The choices of a segmented control in `field`. `enabled` tells for the
/// index of a choice if the choice takes a tap.
pub fn segmented_at(
    ui: &egui::Ui,
    controls: &mut Controls,
    field: Rect,
    choices: &[&str],
    active: Option<usize>,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    segmented_named_at(ui, controls, field, choices, choices, active, enabled)
}

/// A `segmented_at` whose choices have the control names `names`.
pub fn segmented_named_at(
    ui: &egui::Ui,
    controls: &mut Controls,
    field: Rect,
    choices: &[&str],
    names: &[&str],
    active: Option<usize>,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let track = field.shrink(HIGHLIGHT_INSET);
    let width = field.width() / choices.len() as f32;
    let segments: Vec<Segment> = choices
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let min = pos2(field.left() + index as f32 * width, field.top());
            let rect = Rect::from_min_size(min, vec2(width, touch()));
            Segment {
                label: choice,
                name: names[index],
                touch: rect,
                thumb: rect.intersect(track).shrink(2.0),
                enabled: enabled(index),
            }
        })
        .collect();
    let id = ui.id().with(("choice-row", choices));
    segment_control(
        ui,
        controls,
        id,
        Some(track),
        &segments,
        theme::body(),
        active,
    )
}

/// The height of the label above a group of rows of a form.
pub const FORM_LABEL_HEIGHT: f32 = 34.0;

/// A small label above a group of rows of a form.
pub fn form_label(ui: &mut egui::Ui, text: &str) {
    let size = vec2(ui.available_width(), FORM_LABEL_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left() + 2.0, rect.bottom() - 6.0);
    ui.painter()
        .text(at, Align2::LEFT_BOTTOM, text, theme::hint(), theme::mute());
}

/// A field for a file name that fills the width of the form, with the
/// extension of the file dim after the text.
pub fn file_name_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &mut String,
    ext: &str,
    enabled: bool,
) -> Response {
    let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
    if !enabled {
        child.disable();
    }
    let valid = !text.trim().is_empty();
    let resp = field_at(
        &mut child,
        controls,
        field,
        name,
        None,
        text,
        valid,
        theme::body(),
    );
    let left = field.left() + 12.0 + text_width(ui, text, theme::body());
    let clip = field.shrink2(vec2(12.0, 0.0));
    let at = pos2(left.min(clip.right()), field.center().y);
    let color = fade(theme::mute(), enabled);
    (ui.painter().with_clip_rect(clip)).text(
        at,
        Align2::LEFT_CENTER,
        format!(".{ext}"),
        theme::body(),
        color,
    );
    resp
}

/// What the user did on the bar of a form.
pub struct FormBar {
    pub cancel: bool,
    pub action: bool,
    pub share: bool,
}

/// The bar at the top of a form: the cancel button at the left, the title
/// in the middle, and the action button on the accent color at the right.
/// `share` is the name of a button with the share icon beside the action
/// button.
pub fn form_bar(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    title: &str,
    cancel: &str,
    action: &str,
    share: Option<&str>,
    enabled: bool,
) -> FormBar {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let y = rect.center().y;
    let width = text_width(ui, cancel, theme::body()) + 2.0 * BODY_PAD;
    let left = Rect::from_min_size(pos2(rect.left() + PAD, y - TOUCH / 2.0), vec2(width, TOUCH));
    let resp = hit(ui, controls, left, cancel, Sense::click(), true, None);
    fill(ui, left, &resp, false);
    ui.painter().text(
        left.center(),
        Align2::CENTER_CENTER,
        cancel,
        theme::body(),
        theme::accent(),
    );
    let right = pos2(rect.right() - BODY_PAD, y);
    let action = accent_button_in(ui, controls, right, action, enabled);
    let share = share.map(|name| {
        let at = pos2(action.rect.left() - TOUCH, y - TOUCH / 2.0);
        let place = Rect::from_min_size(at, vec2(TOUCH, TOUCH));
        icon_button_at(ui, controls, place, name, Icon::Share, false, enabled)
    });
    // On a narrow phone, the title moves away from the buttons.
    let half = text_width(ui, title, theme::title()) / 2.0;
    let end = share.as_ref().map_or(action.rect.left(), |s| s.rect.left());
    let middle = (rect.center().x)
        .min(end - PAD - half)
        .max(left.right() + half);
    ui.painter().text(
        pos2(middle, y),
        Align2::CENTER_CENTER,
        title,
        theme::title(),
        theme::text_color(),
    );
    let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.right_bottom());
    ui.painter().rect_filled(line, 0.0, theme::divider());
    FormBar {
        cancel: resp.clicked(),
        action: action.clicked(),
        share: share.is_some_and(|s| s.clicked()),
    }
}

/// The padding at the left and the right of the text of a chip.
const CHIP_PAD: f32 = 14.0;

/// A set of choices that wraps to the width of the form. Each choice is as
/// wide as its text and as high as a touch target. `active` is the choice
/// that is on. Returns the choice that the user made.
pub fn chips(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    choices: &[&str],
    active: usize,
) -> Option<usize> {
    let (left, top, width) = (ui.cursor().left(), ui.cursor().top(), ui.available_width());
    let mut rects = Vec::with_capacity(choices.len());
    let mut at = pos2(left, top);
    for choice in choices {
        let wide = text_width(ui, choice, theme::body()) + 2.0 * CHIP_PAD;
        let size = vec2(wide.max(TOUCH), TOUCH);
        if at.x > left && at.x + size.x > left + width {
            at = pos2(left, at.y + TOUCH);
        }
        rects.push(Rect::from_min_size(at, size));
        at.x += size.x;
    }
    ui.allocate_exact_size(vec2(width, at.y + TOUCH - top), Sense::hover());
    let mut chosen = None;
    for (index, (choice, rect)) in choices.iter().zip(rects).enumerate() {
        let on = active == index;
        let resp = hit(ui, controls, rect, choice, Sense::click(), true, Some(on));
        let start = press_start(ui);
        let back = rect.shrink(HIGHLIGHT_INSET);
        let pressed = on || resp.is_pointer_button_down_on();
        let fill = if pressed {
            theme::raise()
        } else {
            theme::track()
        };
        ui.painter().rect_filled(back, theme::capsule(back), fill);
        let color = if on {
            theme::text_color()
        } else {
            theme::mute()
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            *choice,
            theme::body(),
            color,
        );
        press_end(ui, &resp, start);
        if resp.clicked() && !on {
            chosen = Some(index);
        }
    }
    chosen
}

/// One row of chips that scrolls sideways, as wide as the form. Each chip
/// is a pair of a control name and a text. Returns the chip that the user
/// tapped.
pub fn chip_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    id: egui::Id,
    chips: &[(String, String)],
) -> Option<usize> {
    let mut chosen = None;
    egui::ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            let mut at = ui.cursor().min;
            for (index, (name, text)) in chips.iter().enumerate() {
                let wide = text_width(ui, text, theme::body()) + 2.0 * CHIP_PAD;
                let rect = Rect::from_min_size(at, vec2(wide.max(TOUCH), TOUCH));
                at.x = rect.right();
                let resp = hit(ui, controls, rect, name, Sense::click(), true, None);
                let start = press_start(ui);
                let back = rect.shrink(HIGHLIGHT_INSET);
                let fill = if resp.is_pointer_button_down_on() {
                    theme::raise()
                } else {
                    theme::track()
                };
                ui.painter().rect_filled(back, theme::capsule(back), fill);
                let painter = ui.painter();
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    theme::body(),
                    theme::text_color(),
                );
                press_end(ui, &resp, start);
                if resp.clicked() {
                    chosen = Some(index);
                }
            }
            let left = ui.cursor().left();
            ui.allocate_exact_size(vec2(at.x - left, TOUCH), Sense::hover());
        });
    chosen
}

/// The height of a pill toggle. Its touch area is `TOUCH` high.
const PILL: f32 = 32.0;
/// The padding at each side of the text of a pill toggle.
const PILL_PAD: f32 = 12.0;
/// The space between two pill toggles.
pub const PILL_GAP: f32 = 6.0;

/// The width of a pill toggle with the text `label`.
pub fn pill_width(ui: &egui::Ui, label: &str) -> f32 {
    text_width(ui, label, theme::body()) + 2.0 * PILL_PAD
}

/// A pill with a text that is a toggle, with its right edge and its middle
/// at `right`. The pill has the accent color while `on`. A tap changes `on`.
/// A pill that is not `enabled` is dim and takes no touch. Returns the left
/// edge of the pill, and true if the user changed `on`.
pub fn pill_toggle(
    ui: &egui::Ui,
    controls: &mut Controls,
    right: Pos2,
    name: &str,
    label: &str,
    on: &mut bool,
    enabled: bool,
) -> (f32, bool) {
    let width = pill_width(ui, label);
    let pill = Rect::from_min_max(
        pos2(right.x - width, right.y - PILL / 2.0),
        pos2(right.x, right.y + PILL / 2.0),
    );
    let area = Rect::from_center_size(pill.center(), vec2(width.max(TOUCH), TOUCH));
    let resp = hit(ui, controls, area, name, Sense::click(), enabled, Some(*on));
    let changed = resp.clicked();
    if changed {
        *on = !*on;
    }
    let pressed = resp.is_pointer_button_down_on();
    let start = press_start(ui);
    let painter = ui.painter();
    let radius = PILL / 2.0;
    let (back, text) = match *on {
        true => (theme::accent().gamma_multiply(0.45), theme::text_color()),
        false => (theme::raise(), theme::mute()),
    };
    painter.rect_filled(pill, radius, fade(back, enabled));
    if pressed {
        painter.rect_filled(pill, radius, theme::raise());
    }
    if *on {
        let stroke = egui::Stroke::new(1.5, fade(theme::accent(), enabled));
        painter.rect_stroke(pill, radius, stroke, egui::StrokeKind::Inside);
    }
    painter.text(
        pill.center(),
        Align2::CENTER_CENTER,
        label,
        theme::body(),
        fade(text, enabled),
    );
    press_end(ui, &resp, start);
    (pill.left(), changed)
}

/// The smallest width of a tile of a tile grid.
pub const TILE: f32 = 76.0;
/// The space between two tiles.
const TILE_GAP: f32 = 8.0;
/// The height of the name at the bottom of a tile.
const TILE_NAME: f32 = 20.0;

/// A grid of tiles that wraps to the width of the form. The tiles share the
/// width of the form, with a gap between them, and each one is at least
/// `TILE` wide. The edges of the grid line up with the edges of a button
/// row. Each tile has a picture at the top and its name at the bottom.
/// `paint` paints the picture of a tile in the square that it gets. `active`
/// is the tile that is on. Returns the tile that the user tapped.
pub fn tiles(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    names: &[&str],
    active: Option<usize>,
    paint: impl Fn(&egui::Painter, Rect, usize),
) -> Option<usize> {
    let width = ui.available_width() - 2.0 * HIGHLIGHT_INSET;
    let (left, top) = (ui.cursor().left() + HIGHLIGHT_INSET, ui.cursor().top());
    let columns = (((width + TILE_GAP) / (TILE + TILE_GAP)).floor() as usize).max(1);
    let rows = names.len().div_ceil(columns);
    let side = (width - (columns - 1) as f32 * TILE_GAP) / columns as f32;
    let picture = (side - TILE_NAME - 8.0).min(56.0);
    let height = 8.0 + picture + TILE_NAME + 4.0;
    let total = rows as f32 * height + rows.saturating_sub(1) as f32 * TILE_GAP;
    ui.allocate_exact_size(vec2(ui.available_width(), total), Sense::hover());
    let mut chosen = None;
    for (index, name) in names.iter().enumerate() {
        let (row, column) = (index / columns, index % columns);
        let min = pos2(
            left + column as f32 * (side + TILE_GAP),
            top + row as f32 * (height + TILE_GAP),
        );
        let rect = Rect::from_min_size(min, vec2(side, height));
        let on = active == Some(index);
        let resp = hit(ui, controls, rect, name, Sense::click(), true, Some(on));
        let start = press_start(ui);
        let fill = if on || resp.is_pointer_button_down_on() {
            theme::raise()
        } else {
            theme::track()
        };
        let painter = ui.painter();
        painter.rect_filled(rect, theme::TILE_RADIUS, fill);
        if on {
            let stroke = egui::Stroke::new(2.0, theme::accent());
            painter.rect_stroke(rect, theme::TILE_RADIUS, stroke, egui::StrokeKind::Inside);
        }
        let square = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 8.0 + picture / 2.0),
            vec2(picture, picture),
        );
        paint(painter, square, index);
        let color = if on {
            theme::text_color()
        } else {
            theme::mute()
        };
        let mut text = (*name).to_owned();
        let mut galley = painter.layout_no_wrap(text.clone(), theme::small(), color);
        while galley.size().x > rect.width() - 8.0 && text.pop().is_some() {
            galley = painter.layout_no_wrap(format!("{text}…"), theme::small(), color);
        }
        let middle = pos2(rect.center().x, rect.bottom() - 4.0 - TILE_NAME / 2.0);
        let at = middle - galley.size() / 2.0;
        painter.galley(at, galley, color);
        press_end(ui, &resp, start);
        if resp.clicked() {
            chosen = Some(index);
        }
    }
    chosen
}

/// The width of the value at the right of a row of a form.
const FORM_VALUE: f32 = 132.0;
/// The height of the names below the ticks of a tick slider.
pub const TICK_NAMES: f32 = 20.0;

/// A row of a form with a value that the user can type: the label at the
/// left, and the value with its unit at the right. A tap on the value
/// starts the edit. `name` is the name of the control. The text has the
/// warning color if it is not `valid`.
pub fn value_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    suffix: &str,
    text: &mut String,
    valid: bool,
) -> Response {
    let row = label_row(ui, label, 0.0, (FORM_VALUE, 0.0), panel_row());
    let c = row.control;
    let field = Rect::from_min_max(
        pos2(c.right() - FORM_VALUE, c.center().y - TOUCH / 2.0),
        pos2(c.right(), c.center().y + TOUCH / 2.0),
    );
    let id = ui.id().with(name);
    if ui.memory(|memory| memory.has_focus(id)) {
        let back = field.shrink(HIGHLIGHT_INSET);
        ui.painter()
            .rect_filled(back, theme::capsule(back), theme::raise());
    }
    let mut inner = field.shrink2(vec2(12.0, 0.0));
    let at = pos2(inner.right(), inner.center().y);
    ui.painter().text(
        at,
        Align2::RIGHT_CENTER,
        suffix,
        theme::body(),
        theme::mute(),
    );
    inner.max.x -= text_width(ui, suffix, theme::body()) + 6.0;
    let color = if valid {
        theme::text_color()
    } else {
        theme::warn()
    };
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(theme::body())
        .text_color(color)
        .horizontal_align(egui::Align::RIGHT)
        .vertical_align(egui::Align::Center);
    let resp = ui.put(inner, edit);
    push(ui, controls, field, name);
    resp
}

/// A small text below the value of a row of a form, in the warning color.
pub fn form_note(ui: &mut egui::Ui, text: &str, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let text = egui::RichText::new(text)
        .font(theme::small())
        .color(theme::warn());
    let place = rect.shrink2(vec2(12.0, 0.0));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(place).layout(layout),
        |ui| {
            ui.add(egui::Label::new(text).selectable(false));
        },
    );
}

/// A rectangle that takes a tap, with no paint of its own.
pub fn tap_area(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    enabled: bool,
) -> Response {
    hit(ui, controls, rect, name, Sense::click(), enabled, None)
}

/// A button row split into equal buttons, one for each pair of a control
/// name and a text. Returns the index of the tapped button.
pub fn button_cells(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    buttons: &[(&str, &str)],
) -> Option<usize> {
    button_cells_in(ui, controls, buttons, theme::accent(), theme::on_accent())
}

/// A `button_cells` row in the raised fill of a control, for commands that
/// are not the main action of a panel.
pub fn plain_cells(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    buttons: &[(&str, &str)],
) -> Option<usize> {
    button_cells_in(ui, controls, buttons, theme::raise(), theme::text_color())
}

fn button_cells_in(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    buttons: &[(&str, &str)],
    fill: Color32,
    ink: Color32,
) -> Option<usize> {
    let (row, _) = row_rect(ui);
    let width = row.width() / buttons.len().max(1) as f32;
    let mut tapped = None;
    for (i, (name, text)) in buttons.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(row.left() + i as f32 * width, row.top()),
            vec2(width, row.height()),
        );
        let resp = hit(ui, controls, rect, name, Sense::click(), true, None);
        let color = if resp.is_pointer_button_down_on() {
            fill
        } else {
            fill.gamma_multiply(0.8)
        };
        let back = rect.shrink(HIGHLIGHT_INSET);
        ui.painter().rect_filled(back, theme::capsule(back), color);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            theme::body(),
            ink,
        );
        if resp.clicked() {
            tapped = Some(i);
        }
    }
    tapped
}

/// The height of the square of saturation and value of the color picker.
const PICKER_SQUARE: f32 = 180.0;
/// The number of cells along each side of the meshes of the color picker.
const PICKER_CELLS: usize = 24;

/// The color as a hex code: `RRGGBB` for an opaque color, and `RRGGBBAA`
/// for a color with alpha.
pub fn hex_text(color: [u8; 4]) -> String {
    let [r, g, b, a] = color;
    if a == 255 {
        format!("{r:02X}{g:02X}{b:02X}")
    } else {
        format!("{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// The color of a hex code, with or without a `#` before it. Six digits
/// give an opaque color. `alpha`: the code can also have eight digits, the
/// last two of which are the alpha.
pub fn parse_hex(text: &str, alpha: bool) -> Option<[u8; 4]> {
    let text = text.trim().trim_start_matches('#');
    let digits = text.len();
    if !(digits == 6 || alpha && digits == 8) || !text.is_ascii() {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
    let a = if digits == 8 { byte(6)? } else { 255 };
    Some([byte(0)?, byte(2)?, byte(4)?, a])
}

/// The height of the capsule of the old color and the new color.
const COMPARE: f32 = TOUCH;
/// The space between the parts of a picker.
const PICKER_GAP: f32 = 12.0;
/// The diameter of a swatch of a recent color, in a cell of touch size.
const RECENT: f32 = 36.0;
/// The gap between the cells of the recent colors.
const RECENT_GAP: f32 = 4.0;
/// The thickness of a strip, as the track of a slider.
const STRIP: f32 = vale_shell::pad::number::TRACK;
/// The space at each end of a strip that the center of the knob does not
/// enter, as on a slider.
const STRIP_END: f32 = vale_shell::pad::number::TRACK_INSET;

/// The page of a color picker for a finger. From the top: the old color
/// beside the new color, the hex field with the eyedropper, a square of
/// saturation and value, a strip of hues, a strip of opacities if `alpha`,
/// and the recent colors. `name` starts the names of the controls. A tap
/// on the old color or on a recent color sets the color. Without `alpha`,
/// the color stays opaque. Returns true if the user changed the color.
pub fn color_page(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    old: [u8; 4],
    color: &mut [u8; 4],
    alpha: bool,
    recent: &[[u8; 4]],
) -> bool {
    use egui::ecolor::Hsva;
    let solid = |c: [u8; 4]| if alpha { c } else { [c[0], c[1], c[2], 255] };
    let rgb = |c: &[u8; 4]| [c[0], c[1], c[2]];
    // The hue stays while the color is grey, so it is kept between frames.
    let id = egui::Id::new(("picker", name));
    let kept: Option<(Hsva, [u8; 3])> = ui.data(|data| data.get_temp(id));
    let mut hsva = match kept {
        Some((hsva, kept)) if kept == rgb(color) => hsva,
        _ => Hsva::from_srgb(rgb(color)),
    };
    let before = *color;
    // The eyedropper picks the red, green, and blue, and the alpha stays.
    if let Some([r, g, b]) = super::eyedropper::take(ui.ctx(), name) {
        *color = [r, g, b, color[3]];
        hsva = Hsva::from_srgb([r, g, b]);
    }
    let width = ui.available_width();
    ui.add_space(4.0);

    // The old color and the new color, in one capsule.
    let (pair, _) = ui.allocate_exact_size(vec2(width, COMPARE), Sense::hover());
    let (left, right) = pair.split_left_right_at_fraction(0.5);
    let old_name = format!("{name} old");
    if hit(ui, controls, left, &old_name, Sense::click(), true, None).clicked() {
        *color = solid(old);
        hsva = Hsva::from_srgb(rgb(color));
    }
    let r = (COMPARE / 2.0) as u8;
    let side = |west: bool| CornerRadius {
        nw: if west { r } else { 0 },
        sw: if west { r } else { 0 },
        ne: if west { 0 } else { r },
        se: if west { 0 } else { r },
    };
    paint_color(ui.painter(), left, solid(old), side(true), COMPARE / 2.0);
    ui.add_space(PICKER_GAP);

    // The hex field, with the eyedropper at its right.
    let (row, _) = ui.allocate_exact_size(vec2(width, TOUCH), Sense::hover());
    let button = Rect::from_min_size(pos2(row.right() - TOUCH, row.top()), vec2(TOUCH, TOUCH));
    let field = Rect::from_min_max(row.min, pos2(button.left() - PAD, row.bottom()));
    let eyedropper = format!("{name} eyedropper");
    let on = super::eyedropper::active_for(ui.ctx(), name);
    ui.painter()
        .circle_filled(button.center(), TOUCH / 2.0, theme::raise());
    if icon_button_at(
        ui,
        controls,
        button,
        &eyedropper,
        Icon::Eyedropper,
        on,
        true,
    )
    .clicked()
    {
        super::eyedropper::start(ui.ctx(), name);
    }
    let hex = format!("{name} hex");
    let typed = key_field_at(
        ui,
        controls,
        (field, false),
        &hex,
        "",
        &hex_text(*color),
        Keys::Hex,
        |text| parse_hex(text, alpha).is_some(),
    );
    if let Some(typed) = typed.as_deref().and_then(|text| parse_hex(text, alpha)) {
        *color = typed;
        hsva = Hsva::from_srgb(rgb(&typed));
    }
    ui.add_space(PICKER_GAP);

    // The keypad of a field takes the place of the square and the strips,
    // unless the field shows its keypad itself.
    let placed = key_edit(ui.ctx()).is_some_and(|edit| !edit.placed);
    let strips = if alpha { 2.0 * TOUCH } else { TOUCH };
    if !(placed && keypad(ui, controls, PICKER_SQUARE + PICKER_GAP + strips)) {
        if hsv_square(ui, controls, name, &mut hsva, width)
            | hue_strip(ui, controls, name, &mut hsva, width)
        {
            let [r, g, b] = hsva.to_srgb();
            *color = [r, g, b, color[3]];
        }
        if alpha {
            opacity_strip(ui, controls, name, color, width);
        }
    }

    if !recent.is_empty() {
        ui.add_space(PICKER_GAP - 4.0);
        form_label(ui, "Recent");
        let cols = ((width + RECENT_GAP) / (TOUCH + RECENT_GAP))
            .floor()
            .max(1.0) as usize;
        let rows = recent.len().div_ceil(cols);
        let height = rows as f32 * (TOUCH + RECENT_GAP) - RECENT_GAP;
        let (grid, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        for (i, &c) in recent.iter().enumerate() {
            let at = grid.min
                + vec2(
                    (i % cols) as f32 * (TOUCH + RECENT_GAP),
                    (i / cols) as f32 * (TOUCH + RECENT_GAP),
                );
            let cell = Rect::from_min_size(at, vec2(TOUCH, TOUCH));
            let swatch_name = format!("Recent color {}", i + 1);
            if hit(ui, controls, cell, &swatch_name, Sense::click(), true, None).clicked() {
                *color = solid(c);
                hsva = Hsva::from_srgb(rgb(color));
            }
            let dot = Rect::from_center_size(cell.center(), vec2(RECENT, RECENT));
            let round = CornerRadius::same((RECENT / 2.0) as u8);
            paint_color(ui.painter(), dot, solid(c), round, RECENT / 2.0);
            paint_outline(ui.painter(), dot, RECENT / 2.0);
        }
    }
    ui.add_space(4.0);

    // The new color is painted last, so it shows the changes of this frame.
    paint_color(ui.painter(), right, *color, side(false), COMPARE / 2.0);
    let seam = egui::Stroke::new(1.0, theme::divider());
    ui.painter().vline(pair.center().x, pair.y_range(), seam);
    paint_outline(ui.painter(), pair, COMPARE / 2.0);
    ui.data_mut(|data| data.insert_temp(id, (hsva, rgb(color))));
    *color != before
}

/// Paints `color` over `rect` with `corners`, over a checkerboard of cells
/// of the size `cell` if it has alpha.
fn paint_color(
    painter: &egui::Painter,
    rect: Rect,
    color: [u8; 4],
    corners: CornerRadius,
    cell: f32,
) {
    let [r, g, b, a] = color;
    if a < 255 {
        paint_checker_in(painter, rect, cell, corners);
    }
    let fill = Color32::from_rgba_unmultiplied(r, g, b, a);
    painter.rect_filled(rect, corners, fill);
}

/// Paints the thin outline of a swatch with corners of `radius`.
fn paint_outline(painter: &egui::Painter, rect: Rect, radius: f32) {
    let stroke = egui::Stroke::new(1.0, theme::divider());
    painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
}

/// The distance from a side of a shape with round corners of `radius` to
/// its edge, at the distance `along` from the end of that side.
fn corner_inset(radius: f32, along: f32) -> f32 {
    if along >= radius {
        return 0.0;
    }
    let d = radius - along;
    radius - (radius * radius - d * d).max(0.0).sqrt()
}

/// The places along a length from 0 to `length` for the vertices of a mesh
/// with round ends of `radius`: dense near each end, so the curve is
/// smooth, and `cells` even steps between.
fn mesh_steps(length: f32, radius: f32, cells: usize) -> Vec<f32> {
    const CURVE: usize = 8;
    let radius = radius.min(length / 2.0);
    let mut steps: Vec<f32> = (0..CURVE)
        .map(|i| radius * (1.0 - (i as f32 / CURVE as f32 * std::f32::consts::FRAC_PI_2).cos()))
        .collect();
    steps.extend((0..=cells).map(|i| radius + (length - 2.0 * radius) * i as f32 / cells as f32));
    let ends: Vec<f32> = (0..CURVE).rev().map(|i| length - steps[i]).collect();
    steps.extend(ends);
    steps
}

/// A mesh that fills `rect` with round corners of `radius`, colored by
/// `color` at each place, from 0 to 1 across and down.
fn rounded_mesh(rect: Rect, radius: f32, color: impl Fn(f32, f32) -> Color32) -> egui::Mesh {
    let ys = mesh_steps(rect.height(), radius, PICKER_CELLS);
    let n = PICKER_CELLS;
    let mut mesh = egui::Mesh::default();
    for &y in &ys {
        let along = y.min(rect.height() - y);
        let inset = corner_inset(radius, along);
        let (x0, x1) = (inset, rect.width() - inset);
        for col in 0..=n {
            let x = x0 + (x1 - x0) * col as f32 / n as f32;
            let at = rect.min + vec2(x, y);
            mesh.colored_vertex(at, color(x / rect.width(), y / rect.height()));
        }
    }
    let corner = |row: usize, col: usize| (row * (n + 1) + col) as u32;
    for row in 0..ys.len() - 1 {
        for col in 0..n {
            let (a, b) = (corner(row, col), corner(row, col + 1));
            let (c, d) = (corner(row + 1, col + 1), corner(row + 1, col));
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(a, c, d);
        }
    }
    mesh
}

/// A mesh that fills the capsule `rect`, colored by `color` at each place,
/// from 0 at the left to 1 at the right.
fn capsule_mesh(rect: Rect, color: impl Fn(f32) -> Color32) -> egui::Mesh {
    let radius = rect.height() / 2.0;
    let mut mesh = egui::Mesh::default();
    let xs = mesh_steps(rect.width(), radius, PICKER_CELLS * 2);
    for &x in &xs {
        let along = x.min(rect.width() - x);
        let half = radius - corner_inset(radius, along);
        let c = color(x / rect.width());
        let mid = rect.center().y;
        mesh.colored_vertex(pos2(rect.left() + x, mid - half), c);
        mesh.colored_vertex(pos2(rect.left() + x, mid + half), c);
    }
    for i in 0..xs.len() as u32 - 1 {
        let at = 2 * i;
        mesh.add_triangle(at, at + 1, at + 3);
        mesh.add_triangle(at, at + 3, at + 2);
    }
    mesh
}

/// The place from 0 to 1 of `x` on a strip, between its ends.
fn strip_place(strip: Rect, x: f32) -> f32 {
    let length = (strip.width() - 2.0 * STRIP_END).max(1.0);
    ((x - strip.left() - STRIP_END) / length).clamp(0.0, 1.0)
}

/// Paints the knob of a strip at the place `t`, as the knob of a slider.
fn paint_strip_knob(ui: &egui::Ui, id: egui::Id, strip: Rect, t: f32, held: bool) {
    let x = strip.left() + STRIP_END + t * (strip.width() - 2.0 * STRIP_END);
    vale_shell::pad::number::paint_knob(ui, id, strip, x, held);
}

/// The square of saturation and value of the color picker. Returns true if
/// a tap or a drag set the saturation and the value.
fn hsv_square(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    hsva: &mut egui::ecolor::Hsva,
    width: f32,
) -> bool {
    let (square, _) = ui.allocate_exact_size(vec2(width, PICKER_SQUARE), Sense::hover());
    let shade = format!("{name} shade");
    let resp = hit(
        ui,
        controls,
        square,
        &shade,
        Sense::click_and_drag(),
        true,
        None,
    );
    let mut moved = false;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
    {
        hsva.s = ((pos.x - square.left()) / square.width()).clamp(0.0, 1.0);
        hsva.v = (1.0 - (pos.y - square.top()) / square.height()).clamp(0.0, 1.0);
        moved = true;
    }
    let h = hsva.h;
    let fill = |s: f32, y: f32| Color32::from(egui::ecolor::Hsva::new(h, s, 1.0 - y, 1.0));
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(rounded_mesh(
        square,
        theme::TILE_RADIUS,
        fill,
    )));
    paint_outline(painter, square, theme::TILE_RADIUS);
    let at = pos2(
        square.left() + hsva.s * square.width(),
        square.top() + (1.0 - hsva.v) * square.height(),
    );
    let held = resp.is_pointer_button_down_on();
    let radius = THUMB / 2.0 + if held { 2.0 } else { 0.0 };
    let current = Color32::from(egui::ecolor::Hsva::new(h, hsva.s, hsva.v, 1.0));
    painter.circle_filled(
        at + vec2(0.0, 1.5),
        radius + 1.0,
        Color32::from_black_alpha(70),
    );
    painter.circle_filled(at, radius, theme::text_color());
    painter.circle_filled(at, radius - 3.0, current);
    ui.add_space(PICKER_GAP);
    moved
}

/// The strip of hues of the color picker. Returns true if a tap or a drag
/// set the hue.
fn hue_strip(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    hsva: &mut egui::ecolor::Hsva,
    width: f32,
) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(width, TOUCH), Sense::hover());
    let hue = format!("{name} hue");
    let resp = hit(ui, controls, row, &hue, Sense::click_and_drag(), true, None);
    let strip = Rect::from_center_size(row.center(), vec2(row.width(), STRIP));
    let mut moved = false;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
    {
        hsva.h = strip_place(strip, pos.x);
        moved = true;
    }
    let length = strip.width();
    let fill = |t: f32| {
        // The hue at a place of the mesh, so the hue at the handle matches.
        let x = t * length;
        let h = ((x - STRIP_END) / (length - 2.0 * STRIP_END)).clamp(0.0, 1.0);
        Color32::from(egui::ecolor::Hsva::new(h, 1.0, 1.0, 1.0))
    };
    ui.painter()
        .add(egui::Shape::mesh(capsule_mesh(strip, fill)));
    let held = resp.is_pointer_button_down_on();
    paint_strip_knob(ui, resp.id, strip, hsva.h, held);
    moved
}

/// The strip of opacities of the color picker: the color from transparent
/// at the left to opaque at the right, over a checkerboard. The percent of
/// the alpha is at the right of the strip. A tap or a drag sets the alpha.
fn opacity_strip(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    color: &mut [u8; 4],
    width: f32,
) {
    let (row, _) = ui.allocate_exact_size(vec2(width, TOUCH), Sense::hover());
    let (strip, label) = row.split_left_right_at_x(row.right() - TOUCH - PAD);
    let opacity = format!("{name} opacity");
    let resp = hit(
        ui,
        controls,
        strip,
        &opacity,
        Sense::click_and_drag(),
        true,
        None,
    );
    let strip = Rect::from_center_size(strip.center(), vec2(strip.width(), STRIP));
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
    {
        color[3] = (strip_place(strip, pos.x) * 255.0).round() as u8;
    }
    let painter = ui.painter();
    let round = CornerRadius::same((STRIP / 2.0) as u8);
    paint_checker_in(painter, strip, STRIP / 2.0, round);
    let [r, g, b, a] = *color;
    let length = strip.width();
    let fill = |t: f32| {
        let x = t * length;
        let t = ((x - STRIP_END) / (length - 2.0 * STRIP_END)).clamp(0.0, 1.0);
        Color32::from_rgba_unmultiplied(r, g, b, (t * 255.0).round() as u8)
    };
    painter.add(egui::Shape::mesh(capsule_mesh(strip, fill)));
    let held = resp.is_pointer_button_down_on();
    paint_strip_knob(ui, resp.id, strip, a as f32 / 255.0, held);
    let percent = format!("{}%", (a as f32 / 2.55).round());
    ui.painter().text(
        label.right_center(),
        Align2::RIGHT_CENTER,
        percent,
        theme::small(),
        theme::mute(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_compass_dial_gives_its_angle() {
        let c = pos2(100.0, 100.0);
        assert_eq!(compass_angle(c, pos2(105.0, 90.0)), None);
        assert_eq!(compass_angle(c, pos2(100.0, 40.0)), Some(0.0));
        assert_eq!(compass_angle(c, pos2(160.0, 100.0)), Some(90.0));
        assert_eq!(compass_angle(c, pos2(100.0, 160.0)), Some(180.0));
        assert_eq!(compass_angle(c, pos2(40.0, 100.0)), Some(270.0));
        // 2 degrees off a compass point snaps to it, 5 degrees does not.
        let at = |deg: f32| {
            let a = deg.to_radians();
            c + 60.0 * vec2(a.sin(), -a.cos())
        };
        assert_eq!(compass_angle(c, at(47.0)), Some(45.0));
        assert_eq!(compass_angle(c, at(358.0)), Some(0.0));
        assert_eq!(compass_angle(c, at(50.0)), Some(50.0));
    }
}
