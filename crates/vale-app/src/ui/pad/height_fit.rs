//! The fit of an imported heightmap: the levels slider over the histogram
//! of the image, the steppers of the black point, sea level, and the white
//! point, the range of the layer, and Done and Cancel. In the iPad layout,
//! the fit is a panel of the dock, or of the sheet on a compact screen. The
//! desktop layout shows it in a card at the side of the globe, and the
//! plain layout in a window.

use eframe::egui::{self, Color32, Order, Rect, Sense, pos2, vec2};
use vale_shell::pad::metrics::{self, Density};
use vale_shell::pad::number::track_height;
use vale_terrain::{Bands, ELEV_LIMIT, Elevation};

use super::Panel;
use super::geometry::{GAP, MARGIN, PAD, ROW, TOUCH};
use super::icons::Icon;
use super::number::{Knobs, Number};
use super::theme;
use super::widgets::{self, BODY_PAD, Controls};
use crate::globe::level_fit::{FitInput, LevelFit, MID_GREY};
use crate::ui::raster_form::{self, HIGHEST, LOWEST};
use crate::ui::{AppState, HEIGHT_UNIT, Layout};

/// The title of the card.
pub const TITLE: &str = "Fit heightmap";
/// The slider and its handles.
pub const SLIDER: &str = "Levels of the image";
pub const BLACK: &str = "Black";
pub const SEA: &str = "Sea level";
pub const WHITE: &str = "White";
/// The steppers of the card.
pub const BLACK_FIELD: &str = "Black elevation";
pub const SEA_FIELD: &str = "Sea level grey";
pub const WHITE_FIELD: &str = "White elevation";
pub const LOWEST_FIELD: &str = "Lowest layer elevation";
pub const HIGHEST_FIELD: &str = "Highest layer elevation";
/// The start of the line of the elevations of the image.
pub const EXTENT: &str = "Heightmap from";
/// The eyedropper button of the sea level row.
pub const PICK: &str = "Pick sea level";
pub const DONE: &str = "Done";
pub const CANCEL: &str = "Cancel";
/// The text of the progress of the read of the image.
pub const READING: &str = "Reading image…";
/// The bar at the top of the screen while a tap on the globe picks sea
/// level, and the name of its Cancel button.
pub const PICK_HINT: &str = "Tap the globe at sea level.";
pub const PICK_CANCEL: &str = "Cancel pick";
const PICK_BAR: &str = "pad-fit-pick";
const PICK_BAR_WIDTH: f32 = 340.0;

/// The name of the card.
const KEY: &str = "pad-fit-card";
/// The width of the card in the desktop layout.
const DESK_WIDTH: f32 = 320.0;
/// The space between the histogram and the track.
const BAR_GAP: f32 = 4.0;
/// The width of a column of the histogram.
const COLUMN: f32 = 3.0;
/// The opacity of the greys outside the black and the white point.
const DIM: f32 = 0.3;
/// The height of the error below the range.
const NOTE: f32 = 22.0;
/// The steps of the steppers, in meters.
const POINT_STEP: f64 = 10.0;
const RANGE_STEP: f64 = 100.0;

/// The height of the histogram at the density.
fn bars_height() -> f32 {
    match metrics::density() {
        Density::Pad => 64.0,
        Density::Desk => 48.0,
    }
}

/// The range of the layer on the card, and its errors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitDraft {
    /// The lowest and the highest elevation of the steppers. They go to the
    /// fit while they make a valid range.
    lowest: f64,
    highest: f64,
    /// The range of the fit that the steppers show.
    from: Option<(f64, f64)>,
    range_error: Option<&'static str>,
    /// The error of Done.
    error: Option<String>,
}

/// True while the card shows: during the read of the image and while the
/// fit is open.
pub fn shown(state: &AppState) -> bool {
    state.height_fit.is_some() || state.fit_pending().is_some()
}

/// Closes the card and the fit, and puts back the heightmap from before
/// the import.
pub fn cancel(state: &mut AppState) {
    state.cancel_height_fit();
    state.pad.fit = None;
}

/// Ends the fit with the levels of the fit. An error shows on the card.
fn done(state: &mut AppState, draft: &mut FitDraft) {
    match state.finish_height_fit() {
        Ok(()) => draft.error = None,
        Err(text) => draft.error = Some(text),
    }
}

/// The text of a grey in percent.
fn percent_text(grey: f64) -> String {
    format!("{:.1}%", grey / 65535.0 * 100.0)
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

/// The color of a grey on the track and in the histogram: the color of the
/// ramp at the elevation that the grey becomes. The greys outside the black
/// and the white point become one flat elevation, and they are dim.
pub fn ramp_color(fit: &LevelFit, bands: &Bands, grey: u16) -> Color32 {
    let [r, g, b] = bands.color_at(fit.elevation(grey));
    let color = Color32::from_rgb(r, g, b);
    match grey < fit.input.black || grey > fit.input.white {
        true => color.gamma_multiply(DIM),
        false => color,
    }
}

/// The text of the elevations of the darkest and the brightest pixel of
/// the image with the fit. `None` for an image with no pixel.
pub fn extent_text(fit: &LevelFit) -> Option<String> {
    let (low, high) = fit.extent()?;
    let span = fit.range.max - fit.range.min;
    let text = |m: f64| crate::world::value_text(m, span, HEIGHT_UNIT);
    Some(format!("{EXTENT} {} to {}", text(low), text(high)))
}

/// The range that the layer of the fit has, during the read of the image.
fn pending_range(state: &AppState) -> Elevation {
    let raster = state
        .fit_pending()
        .and_then(|id| state.doc.project.raster(id));
    raster
        .and_then(|r| Elevation::new(r.value_min, r.value_max))
        .unwrap_or_default()
}

/// Takes the range of the card from the state. A change of the range of
/// the fit shows in the steppers.
fn take_draft(state: &mut AppState, range: Elevation) -> FitDraft {
    let mut draft = state.pad.fit.take().unwrap_or_default();
    let now = (range.min, range.max);
    if draft.from != Some(now) {
        (draft.lowest, draft.highest) = now;
        draft.from = Some(now);
        draft.range_error = None;
    }
    draft
}

/// Gives the fit the range of the steppers, or shows the error of it.
fn apply_range(state: &mut AppState, draft: &mut FitDraft) {
    match state.set_fit_range(draft.lowest, draft.highest) {
        Ok(()) => {
            draft.range_error = None;
            draft.from = Some((draft.lowest, draft.highest));
        }
        Err(error) => draft.range_error = Some(error),
    }
}

/// The body of the card: the levels, the steppers, and the buttons.
fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let fit = state.height_fit.as_ref().map(|f| f.fit.clone());
    let picking = state.height_fit.as_ref().is_some_and(|f| f.picking);
    let range = fit
        .as_ref()
        .map_or_else(|| pending_range(state), |f| f.range);
    let input = fit.as_ref().map_or(
        FitInput {
            black: 0,
            sea: MID_GREY,
            white: u16::MAX,
            black_m: range.min,
            white_m: range.max,
        },
        |f| f.input,
    );
    let enabled = fit.is_some();
    let mut draft = take_draft(state, range);
    ui.spacing_mut().item_spacing.y = 0.0;
    if enabled {
        // The result of the import, such as a warning about the image.
        let raster = state.height_fit.as_ref().map(|fit| fit.raster);
        super::note_text(ui, None, &mut state.import_note, raster);
    }
    ui.add_space(8.0);
    levels(ui, state, controls, fit.as_ref(), range);
    // The elevations of the image with the levels of this frame.
    let now = state.height_fit.as_ref().map(|f| f.fit.clone());
    if let Some(text) = now.as_ref().and_then(extent_text) {
        ui.add_space(6.0);
        let (rect, _) = widgets::row_rect_of(ui, NOTE);
        let resp = ui.interact(rect, ui.id().with(EXTENT), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            &text,
            theme::body(),
            theme::mute(),
        );
    }
    ui.add_space(8.0);

    let zero = 0.0f64.clamp(range.min, range.max);
    let black = stepper(
        ui,
        controls,
        Number::new(BLACK_FIELD, input.black_m, range.min..=zero)
            .label(BLACK)
            .unit(HEIGHT_UNIT)
            .step(POINT_STEP)
            .enabled(enabled),
    )
    .0;
    if let Some(m) = black {
        state.set_fit_black_m(m);
    }
    // The sea level row ends with the eyedropper.
    let grey = |g: u16| f64::from(g) / 65535.0;
    let sea_range = grey(input.black)..=grey(input.white);
    let sea = Number::new(SEA_FIELD, grey(input.sea), sea_range)
        .label(SEA)
        .shown(100.0, "%")
        .step(0.001)
        .enabled(enabled);
    let (sea, rect) = stepper(ui, controls, sea);
    if let Some(place) = sea {
        state.set_fit_sea((place * 65535.0).round() as u16);
    }
    let at = Rect::from_min_size(
        pos2(rect.right() + 4.0, rect.center().y - TOUCH / 2.0),
        vec2(TOUCH, TOUCH),
    );
    let eyedropper =
        widgets::icon_button_at(ui, controls, at, PICK, Icon::Eyedropper, picking, enabled);
    if eyedropper.clicked() {
        state.set_fit_picking(!picking);
    }
    let white = stepper(
        ui,
        controls,
        Number::new(WHITE_FIELD, input.white_m, zero..=range.max)
            .label(WHITE)
            .unit(HEIGHT_UNIT)
            .step(POINT_STEP)
            .enabled(enabled),
    )
    .0;
    if let Some(m) = white {
        state.set_fit_white_m(m);
    }
    ui.add_space(12.0);

    let limits = -ELEV_LIMIT..=ELEV_LIMIT;
    let lowest = stepper(
        ui,
        controls,
        Number::new(LOWEST_FIELD, draft.lowest, limits.clone())
            .label(LOWEST)
            .unit(HEIGHT_UNIT)
            .step(RANGE_STEP)
            .enabled(enabled),
    )
    .0;
    let highest = stepper(
        ui,
        controls,
        Number::new(HIGHEST_FIELD, draft.highest, limits)
            .label(HIGHEST)
            .unit(HEIGHT_UNIT)
            .step(RANGE_STEP)
            .enabled(enabled),
    )
    .0;
    if lowest.is_some() || highest.is_some() {
        draft.lowest = lowest.unwrap_or(draft.lowest);
        draft.highest = highest.unwrap_or(draft.highest);
        apply_range(state, &mut draft);
    }
    if let Some(error) = draft.range_error {
        widgets::form_note(ui, error, NOTE);
    }
    ui.add_space(14.0);
    let ready = enabled && draft.range_error.is_none();
    if widgets::accent_row(ui, controls, DONE, ready).clicked() {
        done(state, &mut draft);
    }
    if let Some(error) = &draft.error {
        widgets::form_note(ui, error, NOTE);
    }
    ui.add_space(8.0);
    if widgets::button_row(ui, controls, CANCEL, true).clicked() {
        cancel(state);
        return;
    }
    if shown(state) {
        state.pad.fit = Some(draft);
    }
}

/// Adds a stepper in a row that leaves room for the eyedropper at its end,
/// so that the steppers of the card line up. Returns the new value and the
/// row.
fn stepper(ui: &mut egui::Ui, controls: &mut Controls, number: Number<'_>) -> (Option<f64>, Rect) {
    let size = vec2((ui.available_width() - TOUCH - 4.0).max(TOUCH), 0.0);
    let layout = egui::Layout::top_down(egui::Align::Min);
    let row = ui.allocate_ui_with_layout(size, layout, |ui| number.stepper(ui, controls));
    (row.inner, row.response.rect)
}

/// The slider of the levels: the histogram of the image above a track from
/// black to white in the colors of the ramp, with the three handles on the
/// track. During the read of the image, a progress bar takes its place.
fn levels(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    fit: Option<&LevelFit>,
    range: Elevation,
) {
    let track_h = track_height();
    let (rect, _) = widgets::row_rect_of(ui, bars_height() + BAR_GAP + track_h);
    let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - track_h), rect.max);
    let bars = Rect::from_min_max(rect.min, pos2(rect.right(), track.top() - BAR_GAP));
    let Some(fit) = fit else {
        progress(ui, bars, track, state.globe.import_fraction());
        return;
    };
    let bands = crate::globe::level_fit::preview_bands(range);
    let input = fit.input;
    let knobs = [
        (BLACK, f64::from(input.black)),
        (SEA, f64::from(input.sea)),
        (WHITE, f64::from(input.white)),
    ];
    let out = Knobs::new(SLIDER, &knobs, (0.0, 65535.0))
        .text(percent_text)
        .show(ui, controls, rect, track, |ui, values| {
            let grey = |v: f64| v.round().clamp(0.0, 65535.0) as u16;
            let input = FitInput {
                black: grey(values[0]),
                sea: grey(values[1]),
                white: grey(values[2]),
                ..input
            };
            let shown = LevelFit {
                input,
                ..fit.clone()
            };
            paint_levels(ui.painter(), bars, track, &shown, &bands);
        });
    if let Some((knob, value)) = out {
        let grey = value.round().clamp(0.0, 65535.0) as u16;
        match knob {
            0 => state.set_fit_black(grey),
            1 => state.set_fit_sea(grey),
            _ => state.set_fit_white(grey),
        }
    }
}

/// The progress of the read of the image, in the place of the levels.
fn progress(ui: &egui::Ui, bars: Rect, track: Rect, fraction: Option<f32>) {
    let resp = ui.interact(bars.union(track), ui.id().with(READING), Sense::hover());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, READING)
    });
    let painter = ui.painter();
    painter.text(
        bars.center(),
        egui::Align2::CENTER_CENTER,
        READING,
        theme::body(),
        theme::mute(),
    );
    let bar = Rect::from_center_size(track.center(), vec2(track.width(), 6.0));
    painter.rect_filled(bar, 3.0, theme::track());
    let done = fraction.unwrap_or(0.0).clamp(0.0, 1.0);
    if done > 0.0 {
        let fill = bar.with_max_x(bar.left() + done * bar.width());
        painter.rect_filled(fill, 3.0, theme::accent());
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(50));
}

/// The histogram, the track in the colors of the ramp, and a line from each
/// handle up through the histogram.
fn paint_levels(painter: &egui::Painter, bars: Rect, track: Rect, fit: &LevelFit, bands: &Bands) {
    let (left, right) = Knobs::ends(track);
    let length = (right - left).max(1.0);
    let grey_at = |x: f32| (((x - left) / length).clamp(0.0, 1.0) * 65535.0).round() as u16;
    paint_columns(painter, bars, left, length, fit, bands);
    let x_of = |g: u16| Knobs::x_of(track, f32::from(g) / 65535.0);
    let cuts = [x_of(fit.input.black), x_of(fit.input.white)];
    paint_track(painter, track, &cuts, |x| {
        ramp_color(fit, bands, grey_at(x))
    });
    let line = theme::text_color().gamma_multiply(0.45);
    for g in [fit.input.black, fit.input.sea, fit.input.white] {
        let x = x_of(g);
        let ends = [pos2(x, bars.top()), pos2(x, track.top())];
        painter.line_segment(ends, egui::Stroke::new(1.0, line));
    }
}

/// The columns of the histogram on a square root scale, from `left` along
/// `length`, each in the color of its grey. The ends of the image, such as
/// a flat ocean, do not set the scale.
fn paint_columns(
    painter: &egui::Painter,
    bars: Rect,
    left: f32,
    length: f32,
    fit: &LevelFit,
    bands: &Bands,
) {
    let count = (length / COLUMN).floor().max(1.0) as usize;
    let cols = columns(&fit.histogram, count);
    let inner = cols.get(1..count.saturating_sub(1)).unwrap_or(&[]);
    let most = match inner.iter().copied().max().unwrap_or(0) {
        0 => cols.iter().copied().max().unwrap_or(0),
        most => most,
    };
    if most == 0 {
        return;
    }
    let width = length / count as f32;
    for (c, &pixels) in cols.iter().enumerate() {
        if pixels == 0 {
            continue;
        }
        let share = (pixels as f64 / most as f64).min(1.0).sqrt() as f32;
        let h = (share * (bars.height() - 2.0)).max(1.0);
        let grey = ((c as f32 + 0.5) / count as f32 * 65535.0) as u16;
        let x = left + c as f32 * width;
        let col = Rect::from_min_max(
            pos2(x, bars.bottom() - h),
            pos2(x + width + 0.3, bars.bottom()),
        );
        painter.rect_filled(col, 0.0, ramp_color(fit, bands, grey));
    }
}

/// The capsule of `track`, colored by `color` at each x, with a sharp
/// change of color at each x of `cuts`.
fn paint_track(painter: &egui::Painter, track: Rect, cuts: &[f32], color: impl Fn(f32) -> Color32) {
    const STEPS: usize = 96;
    let r = track.height() / 2.0;
    let mut xs: Vec<f32> = (0..=STEPS)
        .map(|i| track.left() + track.width() * i as f32 / STEPS as f32)
        .collect();
    xs.extend(
        cuts.iter()
            .filter(|x| **x > track.left() && **x < track.right()),
    );
    xs.sort_by(f32::total_cmp);
    // The half height of the capsule at x.
    let half = |x: f32| {
        let along = (x - track.left()).min(track.right() - x).max(0.0);
        let d = (r - along).max(0.0);
        (r * r - d * d).max(0.0).sqrt()
    };
    let y = track.center().y;
    let mut mesh = egui::Mesh::default();
    for pair in xs.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b - a < 0.01 {
            continue;
        }
        let (ca, cb) = (color(a + 0.01), color(b - 0.01));
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(a, y - half(a)), ca);
        mesh.colored_vertex(pos2(a, y + half(a)), ca);
        mesh.colored_vertex(pos2(b, y - half(b)), cb);
        mesh.colored_vertex(pos2(b, y + half(b)), cb);
        mesh.add_triangle(base, base + 1, base + 3);
        mesh.add_triangle(base, base + 3, base + 2);
    }
    painter.add(mesh);
}

/// Shows the card in `rect_for` the height that it wants: the title row
/// with Back to the form of the new layer, and the body. Returns the
/// rectangle of the card.
fn card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rect_for: impl FnOnce(f32) -> Rect,
) -> Rect {
    let body_id = egui::Id::new(KEY).with("body");
    let guess = bars_height() + track_height() + 7.0 * widgets::panel_row() + 2.0 * TOUCH + 80.0;
    let content = ctx.data(|d| d.get_temp::<f32>(body_id)).unwrap_or(guess);
    let rect = rect_for(ROW + content);
    let back = state.fit_form.is_some().then_some(raster_form::TITLE);
    let (mut go_back, mut close) = (false, false);
    let backdrop = state.globe.backdrop();
    let radius = theme::CARD_RADIUS.into();
    widgets::card(ctx, backdrop, KEY, rect, Order::Middle, radius, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let row = widgets::title_row(ui, controls, TITLE, back, false);
        (go_back, close) = (row.back, row.close);
        let out = egui::ScrollArea::vertical()
            .id_salt(KEY)
            .max_height((rect.height() - ROW).max(0.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let margin = egui::Margin {
                    left: BODY_PAD as i8,
                    right: BODY_PAD as i8,
                    top: 0,
                    bottom: 12,
                };
                egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    body(ui, state, controls);
                });
            });
        ctx.data_mut(|d| d.insert_temp(body_id, out.content_size.y));
    });
    if go_back {
        state.back_height_fit();
        state.pad.fit = None;
    } else if close {
        cancel(state);
    }
    rect
}

/// The head of the panel of the fit in the dock: the title row, with Back
/// to the form of the new layer, and the body.
pub(super) fn head(state: &AppState) -> super::Head {
    let back = state.fit_form.is_some().then_some(raster_form::TITLE);
    super::PageParts::new(KEY, TITLE, back).head(
        Panel::Fit,
        |state| {
            state.back_height_fit();
            state.pad.fit = None;
        },
        |_, _, _| {},
        body,
    )
}

/// True while a tap on the globe picks the grey of sea level.
pub fn picking(state: &AppState) -> bool {
    state.height_fit.as_ref().is_some_and(|fit| fit.picking)
}

/// Opens the panel of the fit in the dock when a fit starts, and takes it
/// out of the dock when the fit ends. A panel that a pane menu or "Close
/// all" took out comes back while the fit is open.
pub fn sync_panel(state: &mut AppState) {
    let open = shown(state);
    let dock = state.pad.dock_mut();
    if open && !dock.is_open(Panel::Fit) {
        dock.open_new(Panel::Fit);
        state.pad.sheet.offset = 0.0;
    } else if !open && dock.is_open(Panel::Fit) {
        dock.close(Panel::Fit);
        dock.closed.retain(|p| *p != Panel::Fit);
    }
}

/// The parts of the fit in the iPad layout outside the dock: the place of
/// its panel, and the bar of the pick of sea level while the dock is away.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls) {
    let placed = state.pad.panels.iter().find(|(p, _)| *p == Panel::Fit);
    state.pad.fit_card = placed.map(|(_, rect)| *rect);
    if picking(state) && pick_bar(ctx, controls) {
        state.set_fit_picking(false);
    }
}

/// The bar at the top of the screen during the pick of sea level, with its
/// Cancel button. Returns true if Cancel was tapped.
fn pick_bar(ctx: &egui::Context, controls: &mut Controls) -> bool {
    let screen = ctx.viewport_rect();
    let bands = super::geometry::bands(ctx);
    let width = PICK_BAR_WIDTH.min(screen.width() - 2.0 * MARGIN);
    let bar = Rect::from_min_size(
        pos2(screen.center().x - width / 2.0, screen.top() + bands.top),
        vec2(width, ROW),
    );
    let mut cancel = false;
    let radius = theme::CARD_RADIUS.into();
    let backdrop = widgets::backdrop(ctx);
    widgets::card(
        ctx,
        backdrop,
        PICK_BAR,
        bar,
        Order::Foreground,
        radius,
        |ui| {
            let rect = ui.max_rect();
            ui.painter().text(
                pos2(rect.left() + GAP, rect.center().y),
                egui::Align2::LEFT_CENTER,
                PICK_HINT,
                theme::body(),
                theme::text_color(),
            );
            let button = Rect::from_min_max(
                pos2(rect.right() - PAD - 2.0 * TOUCH, rect.top() + PAD),
                pos2(rect.right() - PAD, rect.bottom() - PAD),
            );
            let resp = widgets::hit(
                ui,
                controls,
                button,
                PICK_CANCEL,
                Sense::click(),
                true,
                None,
            );
            cancel = resp.clicked();
            ui.painter().text(
                button.center(),
                egui::Align2::CENTER_CENTER,
                CANCEL,
                theme::body(),
                theme::accent(),
            );
        },
    );
    cancel
}

/// The card in the desktop layout, at the right of the free part of the
/// canvas.
pub fn desk(ctx: &egui::Context, state: &mut AppState, rects: &crate::ui::desk::geometry::Rects) {
    state.pad.fit_card = None;
    if !shown(state) {
        state.pad.fit = None;
        return;
    }
    let free = rects.free.shrink(crate::ui::desk::geometry::MARGIN);
    let mut controls = Controls::new();
    let rect = card(ctx, state, &mut controls, |height| {
        let width = DESK_WIDTH.min(free.width());
        Rect::from_min_size(
            pos2(free.right() - width, free.top()),
            vec2(width, height.min(free.height())),
        )
    });
    state.pad.fit_card = Some(rect);
}

/// The window of the fit in the plain layout.
pub fn window(ctx: &egui::Context, state: &mut AppState) {
    if state.layout != Layout::Plain {
        return;
    }
    if state.height_fit.is_none() && state.fit_pending().is_some() {
        egui::Window::new(TITLE)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(READING);
                });
            });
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
            if let Some(text) = state.height_fit.as_ref().and_then(|f| extent_text(&f.fit)) {
                ui.label(text);
            }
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
    use crate::globe::level_fit::GREYS;
    use std::sync::Arc;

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
    fn the_columns_add_up_the_pixels_of_the_greys() {
        let cols = columns(&vec![1u32; GREYS], 4);
        assert_eq!(cols, vec![16384; 4]);
    }

    #[test]
    fn each_grey_has_the_ramp_color_of_its_elevation_and_the_flat_greys_are_dim() {
        let fit = fit(16384, 49151);
        let bands = Bands::with_range(-6000.0, 6000.0, true).unwrap();
        let color = |m: f64| {
            let [r, g, b] = bands.color_at(m);
            Color32::from_rgb(r, g, b)
        };
        for grey in [20000, 32768, 40000, 49151] {
            assert_eq!(ramp_color(&fit, &bands, grey), color(fit.elevation(grey)));
        }
        assert_ne!(
            ramp_color(&fit, &bands, 20000),
            ramp_color(&fit, &bands, 40000)
        );
        // The greys outside the black and the white point are flat and dim.
        let low = color(-6000.0).gamma_multiply(DIM);
        assert_eq!(ramp_color(&fit, &bands, 1000), low);
        assert_eq!(ramp_color(&fit, &bands, 16000), low);
        let high = color(6000.0).gamma_multiply(DIM);
        assert_eq!(ramp_color(&fit, &bands, 60000), high);
    }
}
