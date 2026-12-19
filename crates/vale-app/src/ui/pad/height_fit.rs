//! The page of the fit of an imported heightmap: the slider with the
//! histogram of the image and its three handles, the elevations of the
//! image, the range of the layer, and Done and Cancel. The plain layout
//! shows the same values in a window.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, pos2, vec2};
use vale_shell::pad::metrics::TOUCH;

use super::theme;
use super::widgets::{self, Controls};
use crate::globe::level_fit::LevelFit;
use crate::ui::raster_form::{HIGHEST, LOWEST};
use crate::ui::{AppState, HEIGHT_UNIT, Layout};

/// The title of the page.
pub const TITLE: &str = "Fit heightmap";
/// The sections of the page.
pub const IMAGE: &str = "Image";
pub const LAYER: &str = "Layer";
/// The slider and its handles.
pub const SLIDER: &str = "Levels of the image";
pub const BLACK: &str = "Black";
pub const SEA: &str = "Sea level";
pub const WHITE: &str = "White";
/// The fields of the page.
pub const BLACK_FIELD: &str = "Black elevation";
pub const WHITE_FIELD: &str = "White elevation";
pub const SEA_FIELD: &str = "Sea level grey";
pub const LOWEST_FIELD: &str = "Lowest layer elevation";
pub const HIGHEST_FIELD: &str = "Highest layer elevation";
pub const PICK: &str = "Pick sea level";
pub const DONE: &str = "Done";
pub const CANCEL: &str = "Cancel";

/// The heights of the parts of the slider: the row of the sea level knob,
/// the histogram, the grey strip, and the row of the black and white knobs.
const KNOB_ROW: f32 = 22.0;
const BARS: f32 = 64.0;
const STRIP: f32 = 12.0;
const END_ROW: f32 = TOUCH;
/// The width of a column of the histogram.
const COLUMN: f32 = 3.0;

/// A field of the page: the text as the user typed it, the value of the
/// fit that the text shows, and the text that the fit gave.
#[derive(Clone, Debug, Default, PartialEq)]
struct Field {
    text: String,
    value: Option<f64>,
    given: String,
}

impl Field {
    /// Shows `value` again if the fit changed outside the field.
    fn sync(&mut self, value: f64, text: impl Fn(f64) -> String) {
        if self.value != Some(value) {
            self.text = text(value);
            self.given = self.text.clone();
            self.value = Some(value);
        }
    }

    /// The typed number, if the user changed the text and it is not the
    /// value of the fit. The value of the fit can have more digits than
    /// its text.
    fn changed(&mut self, parse: impl Fn(&str) -> Option<f64>) -> Option<f64> {
        if self.text == self.given {
            return None;
        }
        let value = parse(&self.text).filter(|v| Some(*v) != self.value)?;
        self.given = self.text.clone();
        Some(value)
    }
}

/// The fields of the page, and its errors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitDraft {
    black: Field,
    white: Field,
    /// The grey of sea level. The text is in percent.
    sea: Field,
    lowest: Field,
    highest: Field,
    range_error: Option<&'static str>,
    /// The error of Done.
    error: Option<String>,
}

/// A number that the user typed. A comma and a minus sign of Unicode work.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', "").replace('\u{2212}', "-");
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn meters_text(m: f64) -> String {
    format!("{}", (m * 10.0).round() / 10.0)
}

fn percent_text(grey: f64) -> String {
    format!("{:.1}", grey / 65535.0 * 100.0)
}

/// The grey of a percent that the user typed.
fn grey_of_percent(text: &str) -> Option<u16> {
    let p = number(text.trim().trim_end_matches('%'))?;
    Some((p.clamp(0.0, 100.0) / 100.0 * 65535.0).round() as u16)
}

/// The black point and the white point, as places on the grey axis from 0
/// (black) to 1 (white). The greys outside them are flat. `None`: no grey
/// is outside.
pub fn clip_marks(fit: &LevelFit) -> [Option<f32>; 2] {
    let place = |g: u16| f32::from(g) / 65535.0;
    let (black, white) = (fit.input.black, fit.input.white);
    [
        (black > 0).then(|| place(black)),
        (white < u16::MAX).then(|| place(white)),
    ]
}

/// The pixels of the histogram in `count` columns, from black to white.
pub fn columns(histogram: &[u32], count: usize) -> Vec<u64> {
    let mut cols = vec![0u64; count.max(1)];
    let (n, count) = (histogram.len().max(1), cols.len());
    for (grey, &pixels) in histogram.iter().enumerate() {
        cols[grey * count / n] += u64::from(pixels);
    }
    cols
}

/// Closes the page and the fit, and puts back the heightmap from before the
/// import.
pub fn cancel(state: &mut AppState) {
    state.cancel_height_fit();
    state.pad.fit = None;
    state.pad.page = None;
}

/// Ends the fit with the levels of the fit. An error shows on the page.
fn done(state: &mut AppState, draft: &mut FitDraft) {
    match state.finish_height_fit() {
        Ok(()) => {
            state.pad.page = None;
            draft.error = None;
        }
        Err(text) => draft.error = Some(text),
    }
}

/// Takes the fields of the page from the state, with the values of the fit.
fn take_draft(state: &mut AppState) -> Option<FitDraft> {
    let fit = &state.height_fit.as_ref()?.fit;
    let mut draft = state.pad.fit.take().unwrap_or_default();
    draft.black.sync(fit.input.black_m, meters_text);
    draft.white.sync(fit.input.white_m, meters_text);
    draft.sea.sync(f64::from(fit.input.sea), percent_text);
    draft.lowest.sync(fit.range.min, meters_text);
    draft.highest.sync(fit.range.max, meters_text);
    Some(draft)
}

/// Gives the fit the values that the user typed in the fields.
fn apply_fields(state: &mut AppState, draft: &mut FitDraft) {
    if let Some(m) = draft.black.changed(number) {
        state.set_fit_black_m(m);
        draft.black.value = Some(m);
    }
    if let Some(m) = draft.white.changed(number) {
        state.set_fit_white_m(m);
        draft.white.value = Some(m);
    }
    let grey = |text: &str| grey_of_percent(text).map(f64::from);
    if let Some(g) = draft.sea.changed(grey) {
        state.set_fit_sea(g as u16);
        draft.sea.value = Some(g);
    }
    let range = number(&draft.lowest.text).zip(number(&draft.highest.text));
    let now = draft.lowest.value.zip(draft.highest.value);
    let (low, high) = (&mut draft.lowest, &mut draft.highest);
    let typed = low.text != low.given || high.text != high.given;
    match range {
        Some((min, max)) if typed && Some((min, max)) != now => match state.set_fit_range(min, max)
        {
            Ok(()) => {
                draft.range_error = None;
                (low.value, high.value) = (Some(min), Some(max));
                (low.given, high.given) = (low.text.clone(), high.text.clone());
            }
            Err(error) => draft.range_error = Some(error),
        },
        Some(_) => draft.range_error = None,
        None => draft.range_error = Some(crate::ui::NOT_A_NUMBER),
    }
}

/// A small text across the panel in the warning color.
fn warning(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    let text = egui::RichText::new(text)
        .font(theme::small())
        .color(theme::warn());
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(6.0);
}

/// The page of the fit.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let Some(mut draft) = take_draft(state) else {
        state.pad.page = None;
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    // The result of the import, such as a warning about the image.
    let raster = state.height_fit.as_ref().map(|fit| fit.raster);
    super::note_text(ui, None, &mut state.import_note, raster);
    let unit = Some(HEIGHT_UNIT);
    widgets::section(ui, Some(IMAGE), |ui| {
        ui.add_space(6.0);
        slider(ui, state, controls);
        ui.add_space(6.0);
        for (name, label, field) in [
            (BLACK_FIELD, BLACK, &mut draft.black),
            (SEA_FIELD, SEA, &mut draft.sea),
            (WHITE_FIELD, WHITE, &mut draft.white),
        ] {
            let (valid, suffix) = match name == SEA_FIELD {
                true => (grey_of_percent(&field.text).is_some(), Some("%")),
                false => (number(&field.text).is_some(), unit),
            };
            let text = &mut field.text;
            widgets::text_field(ui, controls, name, label, suffix, text, valid);
        }
        let mut picking = state.height_fit.as_ref().is_some_and(|f| f.picking);
        if widgets::switch_row(ui, controls, PICK, PICK, &mut picking) {
            state.set_fit_picking(picking);
        }
    });
    widgets::section(ui, Some(LAYER), |ui| {
        let valid = draft.range_error.is_none();
        for (name, label, field) in [
            (LOWEST_FIELD, LOWEST, &mut draft.lowest),
            (HIGHEST_FIELD, HIGHEST, &mut draft.highest),
        ] {
            widgets::text_field(ui, controls, name, label, unit, &mut field.text, valid);
        }
    });
    apply_fields(state, &mut draft);
    if let Some(error) = draft.range_error {
        warning(ui, error);
    }
    ui.add_space(12.0);
    let enabled = draft.range_error.is_none();
    if widgets::accent_row(ui, controls, DONE, enabled).clicked() {
        done(state, &mut draft);
    }
    if let Some(error) = &draft.error {
        warning(ui, error);
    }
    ui.add_space(8.0);
    if widgets::button_row(ui, controls, CANCEL, true).clicked() {
        cancel(state);
        return;
    }
    if state.height_fit.is_some() {
        state.pad.fit = Some(draft);
    }
}

/// The start of a drag of a handle: the value of the handle and the x of
/// the press.
#[derive(Clone, Copy)]
struct Grab {
    value: f64,
    x: f32,
}

/// The change of a value by a drag of `resp`: `start` at the press, plus
/// `rate` for each point to the right. `None` while the handle is not
/// dragged.
fn drag_value(ui: &egui::Ui, resp: &egui::Response, start: f64, rate: f64) -> Option<f64> {
    let id = resp.id.with("grab");
    if resp.drag_started() {
        // The move before the drag starts counts.
        let x = ui.input(|i| i.pointer.press_origin()).map_or(0.0, |p| p.x);
        ui.data_mut(|d| d.insert_temp(id, Grab { value: start, x }));
    }
    let grab: Grab = ui.data(|d| d.get_temp(id))?;
    if resp.drag_stopped() {
        ui.data_mut(|d| d.remove::<Grab>(id));
    } else if !resp.dragged() {
        return None;
    }
    let pos = resp
        .interact_pointer_pos()
        .or_else(|| ui.input(|i| i.pointer.latest_pos()))?;
    Some(grab.value + f64::from(pos.x - grab.x) * rate)
}

/// The slider of the levels: the histogram of the image over a strip from
/// black to white, the sea level handle above it, and the black and the
/// white handles below its ends. A drag of the sea level handle moves sea
/// level along the greys. A drag of the black or the white handle to the
/// right raises its elevation.
fn slider(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let Some(fit) = state.height_fit.as_ref().map(|f| f.fit.clone()) else {
        return;
    };
    let height = KNOB_ROW + BARS + STRIP + END_ROW;
    let (rect, resp) = widgets::row_rect_of(ui, height);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, SLIDER));
    let left = rect.left() + TOUCH / 2.0;
    let width = (rect.width() - TOUCH).max(1.0);
    let x_of = |grey: f32| left + grey * width;
    let bars = Rect::from_min_size(pos2(left, rect.top() + KNOB_ROW), vec2(width, BARS));
    let strip = Rect::from_min_size(pos2(left, bars.bottom()), vec2(width, STRIP));
    let ends_y = strip.bottom() + END_ROW / 2.0;
    let sea = f32::from(fit.input.sea) / 65535.0;

    // The handles take the touches before they paint.
    let sea_hit = Rect::from_min_max(
        pos2(x_of(sea) - TOUCH / 2.0, rect.top()),
        pos2(x_of(sea) + TOUCH / 2.0, bars.bottom()),
    );
    let sense = Sense::click_and_drag();
    let sea_resp = widgets::hit(ui, controls, sea_hit, SEA, sense, true, None);
    let to_grey = 65535.0 / f64::from(width);
    if let Some(grey) = drag_value(ui, &sea_resp, f64::from(fit.input.sea), to_grey) {
        state.set_fit_sea(grey.round().clamp(0.0, 65535.0) as u16);
    }
    let span = (fit.range.max - fit.range.min).max(1.0);
    let end = |x: f32| Rect::from_center_size(pos2(x, ends_y), vec2(TOUCH, TOUCH));
    let place = |g: u16| f32::from(g) / 65535.0;
    let (black, white) = (place(fit.input.black), place(fit.input.white));
    let black_resp = widgets::hit(ui, controls, end(x_of(black)), BLACK, sense, true, None);
    let grey = |g: f64| g.round().clamp(0.0, 65535.0) as u16;
    if let Some(g) = drag_value(ui, &black_resp, f64::from(fit.input.black), to_grey) {
        state.set_fit_black(grey(g));
    }
    let white_resp = widgets::hit(ui, controls, end(x_of(white)), WHITE, sense, true, None);
    if let Some(g) = drag_value(ui, &white_resp, f64::from(fit.input.white), to_grey) {
        state.set_fit_white(grey(g));
    }

    // The fit after the drags of this frame.
    let Some(fit) = state.height_fit.as_ref().map(|f| f.fit.clone()) else {
        return;
    };
    let painter = ui.painter_at(rect.expand(2.0));
    let [low, high] = clip_marks(&fit);
    let clipped = |place: f32| low.is_some_and(|l| place <= l) || high.is_some_and(|h| place >= h);
    paint_columns(&painter, bars, &fit, &clipped);
    paint_strip(&painter, strip);
    // The greys that clip are in the warning color, with a tick at the
    // grey where the clip starts.
    let warn = theme::warn();
    for (mark, from) in [(low, 0.0), (high, 1.0)] {
        let Some(mark) = mark else {
            continue;
        };
        let (a, b) = (x_of(mark.min(from)), x_of(mark.max(from)));
        let tint = Rect::from_x_y_ranges(a..=b.max(a + 1.0), strip.y_range());
        painter.rect_filled(tint, 0.0, warn.gamma_multiply(0.7));
        let x = x_of(mark);
        let tick = [pos2(x, bars.top()), pos2(x, strip.bottom() + 4.0)];
        painter.line_segment(tick, egui::Stroke::new(1.5, warn));
    }
    // The sea level handle: a line through the histogram and a knob above.
    let accent = theme::accent();
    let x = x_of(sea);
    let line = [
        pos2(x, rect.top() + KNOB_ROW / 2.0),
        pos2(x, strip.bottom()),
    ];
    painter.line_segment(line, egui::Stroke::new(2.0, accent));
    let held = |r: &egui::Response| r.dragged() || r.is_pointer_button_down_on();
    let knob_r = if held(&sea_resp) { 9.0 } else { 7.0 };
    painter.circle(
        pos2(x, rect.top() + KNOB_ROW / 2.0),
        knob_r,
        accent,
        egui::Stroke::new(1.5, theme::card()),
    );
    // The black and the white handles, with their elevations.
    let (black, white) = (place(fit.input.black), place(fit.input.white));
    for (place, fill, resp, m) in [
        (black, Color32::BLACK, &black_resp, fit.input.black_m),
        (white, Color32::WHITE, &white_resp, fit.input.white_m),
    ] {
        let at = pos2(x_of(place), ends_y);
        let r = if held(resp) { 11.0 } else { 9.0 };
        let tip = [
            pos2(at.x, strip.bottom() + 1.0),
            pos2(at.x - 5.0, at.y - r + 1.0),
            pos2(at.x + 5.0, at.y - r + 1.0),
        ];
        let rim = egui::Stroke::new(1.0, theme::outline());
        painter.add(egui::Shape::convex_polygon(tip.to_vec(), fill, rim));
        painter.circle(at, r, fill, rim);
        let text = format!("{} {HEIGHT_UNIT}", crate::world::value_text(m, span, ""));
        let (pos, align) = match fill == Color32::BLACK {
            true => (pos2(at.x + 16.0, at.y), egui::Align2::LEFT_CENTER),
            false => (pos2(at.x - 16.0, at.y), egui::Align2::RIGHT_CENTER),
        };
        painter.text(pos, align, text, theme::small(), theme::mute());
    }
}

/// The columns of the histogram on a square root scale. The ends of the
/// image, such as a flat ocean, do not set the scale.
fn paint_columns(
    painter: &egui::Painter,
    bars: Rect,
    fit: &LevelFit,
    clipped: &dyn Fn(f32) -> bool,
) {
    let count = (bars.width() / COLUMN).floor().max(1.0) as usize;
    let cols = columns(&fit.histogram, count);
    let inner = cols.get(1..count.saturating_sub(1)).unwrap_or(&[]);
    let most = match inner.iter().copied().max().unwrap_or(0) {
        0 => cols.iter().copied().max().unwrap_or(0),
        most => most,
    };
    if most == 0 {
        return;
    }
    let width = bars.width() / count as f32;
    for (c, &pixels) in cols.iter().enumerate() {
        if pixels == 0 {
            continue;
        }
        let share = (pixels as f64 / most as f64).min(1.0).sqrt() as f32;
        let h = (share * (BARS - 4.0)).max(1.0);
        let place = (c as f32 + 0.5) / count as f32;
        let color = match clipped(place) {
            true => theme::warn(),
            false => theme::mute(),
        };
        let left = bars.left() + c as f32 * width;
        let col = Rect::from_min_max(
            pos2(left, bars.bottom() - h),
            pos2(left + width + 0.3, bars.bottom()),
        );
        painter.rect_filled(col, 0.0, color);
    }
}

/// A strip from black at the left to white at the right.
fn paint_strip(painter: &egui::Painter, strip: Rect) {
    let mut mesh = egui::Mesh::default();
    let corners: [(Pos2, Color32); 4] = [
        (strip.left_top(), Color32::BLACK),
        (strip.right_top(), Color32::WHITE),
        (strip.right_bottom(), Color32::WHITE),
        (strip.left_bottom(), Color32::BLACK),
    ];
    for (pos, color) in corners {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
    let rim = egui::Stroke::new(1.0, theme::outline());
    painter.rect_stroke(strip, 0.0, rim, egui::StrokeKind::Outside);
}

/// The window of the fit in the plain layout.
pub fn window(ctx: &egui::Context, state: &mut AppState) {
    if state.layout != Layout::Plain {
        return;
    }
    let Some(fit) = state.height_fit.as_ref() else {
        return;
    };
    let (mut input, range, mut picking) = (fit.fit.input, fit.fit.range, fit.picking);
    let (mut min, mut max) = (range.min, range.max);
    let mut sea = f64::from(input.sea) / 65535.0 * 100.0;
    let mut draft = state.pad.fit.take().unwrap_or_default();
    let (mut finish, mut cancel_fit) = (false, false);
    egui::Window::new(TITLE)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            egui::Grid::new("plain-fit").num_columns(2).show(ui, |ui| {
                fn meters(v: &mut f64) -> egui::DragValue<'_> {
                    egui::DragValue::new(v).suffix(" m").speed(10.0)
                }
                ui.label(BLACK);
                ui.add(meters(&mut input.black_m));
                ui.end_row();
                ui.label(SEA);
                let percent = egui::DragValue::new(&mut sea).suffix(" %").speed(0.1);
                ui.add(percent.range(0.0..=100.0));
                ui.end_row();
                ui.label(WHITE);
                ui.add(meters(&mut input.white_m));
                ui.end_row();
                ui.label(LOWEST);
                ui.add(meters(&mut min));
                ui.end_row();
                ui.label(HIGHEST);
                ui.add(meters(&mut max));
                ui.end_row();
            });
            ui.checkbox(&mut picking, PICK);
            if let Some(error) = draft.range_error.or(draft.error.as_deref()) {
                ui.colored_label(ui.visuals().warn_fg_color, error);
            }
            ui.horizontal(|ui| {
                finish = ui.button(DONE).clicked();
                cancel_fit = ui.button(CANCEL).clicked();
            });
        });
    input.sea = (sea / 100.0 * 65535.0).round() as u16;
    if Some(&input) != state.height_fit.as_ref().map(|f| &f.fit.input) {
        state.set_fit_input(input);
    }
    if (min, max) != (range.min, range.max) {
        draft.range_error = state.set_fit_range(min, max).err();
    }
    state.set_fit_picking(picking);
    if finish {
        done(state, &mut draft);
    }
    if cancel_fit {
        cancel(state);
    } else if state.height_fit.is_some() {
        state.pad.fit = Some(draft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globe::level_fit::{FitInput, GREYS};
    use std::sync::Arc;
    use vale_terrain::Elevation;

    fn fit(black: u16, white: u16) -> LevelFit {
        LevelFit {
            input: FitInput {
                black,
                sea: 32768,
                white,
                black_m: -6000.0,
                white_m: 6000.0,
            },
            range: Elevation {
                min: -6000.0,
                max: 6000.0,
            },
            histogram: Arc::from(vec![1u32; GREYS]),
        }
    }

    #[test]
    fn the_slider_marks_the_black_and_white_points() {
        assert_eq!(clip_marks(&fit(0, u16::MAX)), [None, None]);
        let [low, high] = clip_marks(&fit(16384, 49151));
        assert!((low.unwrap() - 0.25).abs() < 0.01, "{low:?}");
        assert!((high.unwrap() - 0.75).abs() < 0.01, "{high:?}");
    }

    #[test]
    fn the_columns_add_up_the_pixels_of_the_greys() {
        let cols = columns(&vec![1u32; GREYS], 4);
        assert_eq!(cols, vec![16384; 4]);
    }

    #[test]
    fn a_typed_percent_gives_a_grey() {
        assert_eq!(grey_of_percent("50"), Some(32768));
        assert_eq!(grey_of_percent("0 %"), Some(0));
        assert_eq!(grey_of_percent("200"), Some(65535));
        assert_eq!(grey_of_percent("x"), None);
        assert_eq!(number("\u{2212}1,000"), Some(-1000.0));
    }
}
