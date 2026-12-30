//! The Style section of the panel of a raster layer: the display and the
//! color stops.

use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use eframe::egui::{self, Align2, Order, Pos2, Rect, Sense, Vec2, pos2, vec2};
use vale_store::{BlendMode, FrameId, Hillshade, LayerId, RasterDisplay, RasterId, Smoothing};
use vale_terrain::{Bands, MAX_BANDS, Part, Round, StopLine};

use super::color_page::{self, ColorPages, Host};
use super::geometry::{PAD, Rects, TOUCH};
use super::icons::Icon;
use super::number::Number;
use super::stops;
use super::theme;
use super::widgets::{self, Controls, panel_row};
use super::{Page, Panel};
use super::{list, motion};
use crate::areas::{FrameBins, FrameKey};
use crate::globe::preview::{LAKE_KM2, LAKE_KM2_RANGE, RiverStyle};
use crate::ui::{Action, AppState, RampApply, RampSource, elevation, gradient};
use crate::world;

/// The name of the segmented control of the displays.
pub const SHOW_AS: &str = "Show as";
/// The name of the field of the value of the lower edge of the selected
/// band.
pub const STOP_VALUE: &str = "Stop value";
/// The color rows of the card of a band: the fill of the band, and the
/// custom color of the line at its lower edge.
pub const FILL_COLOR: &str = "Fill";
pub const LINE_COLOR: &str = "Line color";
/// The name of the field of the band name in the card of a band.
pub const BAND_NAME: &str = "Band name";
/// The switch, the weight, and the color source of the line at the lower
/// edge of the selected band, and the amount of the darker color.
pub const LINE: &str = "Stop line";
pub const LINE_WEIGHT: &str = "Line weight";
pub const LINE_SOURCE: &str = "Color";
pub const FROM_FILL: &str = "From fill";
pub const CUSTOM: &str = "Custom";
pub const DARKEN: &str = "Line darken";
/// The step of the smoothing sizes, in points.
const SIZE_STEP: f32 = 0.25;
pub const REMOVE_STOP: &str = "Remove stop";
/// The button of the card of more than one band that removes the lower
/// stop of each band.
pub const REMOVE_STOPS: &str = "Remove stops";
/// The row that puts back the default color stops, and the button of the
/// card that asks before it.
pub const RESET_STOPS: &str = "Reset colors";
/// The row of the stops page of a frame that moves the stops into the
/// values of the frame.
pub const FIT_TO_FRAME: &str = "Fit stops to frame";
/// The row of the Style section that opens the page of the color ramps, and
/// the title of the page.
pub const COLOR_RAMPS: &str = "Color ramps";
/// The row of the Style section that opens the page of the color stops,
/// and the title of the page.
pub const COLOR_STOPS: &str = "Color stops";
/// The text of the page of the color stops when the layer has the most
/// bands.
pub const FULL: &str = "Maximum of 32 bands reached.";
pub const IMPORT_RAMP: &str = "Import ramp…";
/// The rows that open the editor of a new ramp, and the item of the desktop
/// menu of a ramp that opens it with a copy.
pub const NEW_RAMP: &str = "New ramp…";
pub const SAVE_AS_RAMP: &str = "Save as ramp…";
pub const DUPLICATE_RAMP: &str = "Duplicate…";
/// The button behind the row of a ramp that opens the editor with a copy.
pub const DUPLICATE: &str = "Duplicate";
/// The text below the import row while the app has no ramps.
pub const IMPORT_RAMP_HINT: &str = "A row of color blocks, lowest band first.";
/// The buttons of the card of a ramp.
pub const APPLY_RAMP: &str = "Apply";
pub const DELETE_RAMP: &str = "Delete";
pub const REVERSE_RAMP: &str = "Reverse";
/// The button of the card of a ramp in the Classify form.
pub const USE_RAMP: &str = "Use";
/// The buttons that open the labels of the colors of a custom ramp and of a
/// built-in ramp.
pub const EDIT_LABELS: &str = "Edit labels…";
pub const VIEW_LABELS: &str = "View labels";
/// The title of the page of the labels of a ramp.
pub const LABELS: &str = "Labels";
pub const LABELS_HINT: &str = "A value that matches a label gets its color.";
/// The longest name of a ramp row, in characters.
const RAMP_NAME: usize = 20;
/// The width and the height of the bar of a ramp row.
const RAMP_BAR: Vec2 = vec2(96.0, 14.0);
pub const RESET: &str = "Reset";
const RESET_TEXT: &str = "Reset this layer to the default color stops? This cannot be undone.";
/// The name of the unit field.
pub const UNIT: &str = "Unit";
/// The switch of the smoothing and the slider of the minimum feature size.
pub const SMOOTHING: &str = "Smoothing";
pub const FEATURE_SIZE: &str = "Feature size";
/// The sliders of the feature size of a height layer above and below sea
/// level, and the stepper of the blend depth between them.
pub const LAND_SIZE: &str = "Land";
pub const SEA_SIZE: &str = "Sea floor";
pub const BLEND_DEPTH: &str = "Blend depth";
/// The step of the blend depth, in the unit of the layer.
pub const BLEND_DEPTH_STEP: f64 = 10.0;
/// The row of the panel of a raster layer that opens the page of the blend
/// mode, and the title of the page.
pub const BLEND: &str = "Blend mode";

/// The row of the Style section that opens the page of the hillshade, and
/// the title of the page.
pub const HILLSHADE: &str = "Hillshade";
pub const EFFECTS: &str = "Effects";
/// The controls of the page of the hillshade.
pub const HILLSHADE_ON: &str = "Hillshade switch";
pub const HILLSHADE_OPACITY: &str = "Hillshade opacity";
pub const HILLSHADE_HIGHLIGHTS: &str = "Hillshade highlights";
pub const HILLSHADE_AZIMUTH: &str = "Light direction";
pub const HILLSHADE_ALTITUDE: &str = "Light height";
pub const HILLSHADE_RELIEF: &str = "Relief";
pub const HILLSHADE_COLOR: &str = "Shade color";
pub const RIVERS: &str = "Rivers";
/// The switch of the lines of the stops of a raster layer.
pub const BAND_LINES: &str = "Band lines";
/// The choice between the lines and the flow.
pub const RIVER_STYLE: &str = "River style";
pub const RIVER_WIDTH: &str = "River width";
pub const RIVER_OPACITY: &str = "River opacity";
pub const SMALLEST_LAKE: &str = "Smallest lake";

/// The height of the heading of a section.
/// The width of the card of the selected band.
const CARD_WIDTH: f32 = 300.0;
/// The space between the card of the selected band and the panel.
const GAP: f32 = 14.0;
/// The least space between the place that the card of the selected band
/// grows from and a corner of the card.
const ORIGIN_INSET: f32 = 20.0;
/// The space around the contents of the card of the selected band.
const CARD_PAD: f32 = 12.0;

/// The state of the Style section of the iPad layout.
#[derive(Default)]
pub struct StyleState {
    /// The text of the unit field while the user types.
    unit: Option<(RasterId, String)>,
    /// The layer and the band of the card in the last frame.
    stop: Option<(RasterId, usize)>,
    /// After a swipe, the layer and the bits of the selected bands other
    /// than the band of the card.
    pub more: Option<(RasterId, u32)>,
    /// The layer, the selected band, the left of its row, and the histogram
    /// and the list of the bands in this frame.
    anchor: Option<(RasterId, usize, Pos2, Rect)>,
    /// The height of the contents of the card of the selected band.
    height: Option<f32>,
    /// The card of the selected band in the last frame.
    pub card: Option<Rect>,
    /// The layer whose card that asks before a reset is open.
    reset: Option<RasterId>,
    /// The layer and the reset row in this frame, while the card is open.
    reset_anchor: Option<(RasterId, Rect)>,
    /// The card that asks before a reset in the last frame.
    pub reset_card: Option<Rect>,
    /// The user and the ramp whose card is open.
    ramp: Option<(RampUser, usize)>,
    /// The row of the ramp in this frame, while its card is open.
    ramp_anchor: Option<Rect>,
    /// The card of a ramp in the last frame.
    pub ramp_card: Option<Rect>,
    /// The height of the contents of the card of a ramp in the last frame.
    ramp_height: Option<f32>,
    /// The list of the ramps. A row is the index of a ramp.
    pub ramp_list: list::ListState<usize>,
    /// The part of the bands that the user chose on the card of a ramp.
    /// `None`: the part that the colors of the ramp give.
    ramp_part: Option<Part>,
    /// Whether the user chose all bands on the card of a ramp in a frame.
    /// `None`: the mode of the stops page.
    ramp_all: Option<bool>,
    /// The number of bands that the user chose on the card of a ramp.
    /// `None`: one band for each color.
    ramp_count: Option<usize>,
    /// Whether the user chose new stops on the card of a ramp. `None`: the
    /// layer keeps its stops.
    ramp_new: Option<bool>,
    /// Whether the user chose the spacing by area on the card of a ramp.
    /// `None`: even spacing.
    ramp_area: Option<bool>,
    /// The rounding and the interval that the user chose for Area. `None`:
    /// Series, and the default interval of the layer.
    ramp_round: Option<Round>,
    ramp_interval: Option<f64>,
    /// The weight of the areas that the user chose for Area. `None`:
    /// `START_BALANCE`.
    ramp_balance: Option<f64>,
}

/// The id of the card of the selected band, which is the host of its
/// picker page.
pub const STOP_CARD: &str = "pad-stop";

use super::widgets::heading;

/// The unit row. A height layer has no unit row, because its unit cannot
/// change, and the row of its values shows the unit.
pub fn unit_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    let unit = raster.unit.clone();
    if crate::ui::is_height(raster) {
        return;
    }
    let mut text = match state.pad.style.unit.take() {
        Some((of, text)) if of == id => text,
        _ => unit.clone(),
    };
    let valid = text.trim() != crate::ui::HEIGHT_UNIT;
    let field = widgets::text_field(ui, controls, UNIT, UNIT, None, &mut text, valid);
    if field.changed() {
        state.set_raster_unit(id, &text);
    } else if !field.has_focus() {
        text = unit;
    }
    state.pad.style.unit = Some((id, text));
}

/// The Style section, with the display and the color stops, and the
/// Effects section, with the rows that open the pages of the smoothing, of
/// the hillshade and of the rivers. In the panel of frame `frame`, the bar
/// shows the bands that the frame shows.
pub fn style(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: RasterId,
    frame: Option<FrameId>,
) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    let (display, unit, blend) = (raster.display, raster.unit.clone(), raster.blend);
    let height = crate::ui::is_height(raster);
    let (smoothing, hillshade, rivers) = (raster.smoothing.on, raster.hillshade.on, raster.rivers);

    widgets::section(ui, Some("Style"), |ui| {
        let active = RasterDisplay::ALL.iter().position(|d| *d == display);
        let choice = widgets::choice_row(ui, controls, SHOW_AS, &elevation::DISPLAYS, active);
        if let Some(index) = choice {
            state.set_raster_display(id, RasterDisplay::ALL[index]);
        }
        let display = state.doc.project.raster(id).map_or(display, |r| r.display);
        if widgets::open_row(ui, controls, BLEND, elevation::blend_label(blend)).clicked() {
            state.pad.page = Some(Page::Blend);
        }
        let window = frame.and_then(|frame| frame_window(ui.ctx(), state, frame, id));
        let shown = window.map(|(w, _)| w.bands);
        if let Some(bands) = state.globe.bands_mut(id) {
            ui.add_space(8.0);
            let strip = ui
                .scope(|ui| {
                    ui.visuals_mut().override_text_color = Some(theme::mute());
                    let m = &gradient::PAD;
                    gradient::strip(ui, controls, COLOR_STOPS, m, bands, display, &unit, shown)
                })
                .inner;
            if strip.clicked() {
                state.pad.page = Some(Page::Stops);
                state.atlas.stops_all = false;
            }
            ui.add_space(8.0);
        }
        let mut lines = state.doc.project.raster(id).is_some_and(|r| r.lines);
        if widgets::switch_row(ui, controls, BAND_LINES, BAND_LINES, &mut lines) {
            state.set_raster_lines(id, lines);
        }
    });

    let on = |on: bool| if on { "On" } else { "Off" };
    widgets::section(ui, Some(EFFECTS), |ui| {
        if widgets::open_row(ui, controls, SMOOTHING, on(smoothing)).clicked() {
            state.pad.page = Some(Page::Smoothing);
        }
        if height && widgets::open_row(ui, controls, HILLSHADE, on(hillshade)).clicked() {
            state.pad.page = Some(Page::Hillshade);
        }
        // The rivers belong to the globe. A map frame draws no rivers.
        if height
            && state.workspace != crate::ui::Workspace::Atlas
            && widgets::open_row(ui, controls, RIVERS, on(rivers)).clicked()
        {
            state.pad.page = Some(Page::Rivers);
        }
    });
}

/// The page of the rivers of a height layer: the switch, and the style, the
/// width, the opacity, and the smallest lake of the preview.
pub fn rivers_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(mut rivers) = state.doc.project.raster(id).map(|r| r.rivers) else {
        return;
    };
    widgets::section(ui, None, |ui| {
        if widgets::switch_row(ui, controls, RIVERS, RIVERS, &mut rivers) {
            state.set_raster_rivers(id, rivers);
        }
        let preview = &mut state.globe.preview;
        let names = RiverStyle::ALL.map(RiverStyle::name);
        let active = RiverStyle::ALL
            .iter()
            .position(|s| *s == preview.river_style);
        if let Some(index) = widgets::choice_row(ui, controls, RIVER_STYLE, &names, active) {
            preview.river_style = RiverStyle::ALL[index];
        }
        // The flow has a width of its own.
        if preview.river_style == RiverStyle::Lines {
            let range = elevation::RIVER_WIDTH;
            let range = f64::from(*range.start())..=f64::from(*range.end());
            let width = Number::new(RIVER_WIDTH, f64::from(preview.river_width), range)
                .label("Width")
                .log()
                .step(0.01)
                .unit("×")
                .text(|w| format!("{w:.2}×"))
                .default(1.0)
                .slider(ui, controls);
            if let Some(width) = width {
                preview.river_width = width as f32;
            }
        }
        let opacity = Number::new(RIVER_OPACITY, f64::from(preview.river_opacity), 0.0..=1.0)
            .label("Opacity")
            .percent()
            .default(0.9)
            .slider(ui, controls);
        if let Some(opacity) = opacity {
            preview.river_opacity = opacity as f32;
        }
        let lake = Number::new(SMALLEST_LAKE, preview.lake_km2, LAKE_KM2_RANGE)
            .log()
            .unit("km²")
            .text(|a| format!("{a:.0} km²"))
            .default(LAKE_KM2)
            .slider(ui, controls);
        if let Some(lake) = lake {
            preview.lake_km2 = lake;
        }
    });
}

/// The page of the smoothing of a raster layer.
pub fn smoothing_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: RasterId,
) {
    widgets::section(ui, None, |ui| smoothing(ui, state, controls, id));
}

/// The page of the color stops of the Layers panel: the histogram of the
/// area at each value, the list of the bands, the reset row, and the row of
/// the color ramps. A tap on a band opens its card, which `band_card`
/// shows. On the page of frame `frame`, a switch shows the bands that the
/// frame shows or all bands, and in frame, a row fits the stops to the
/// values of the frame.
pub fn stops_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: RasterId,
    frame: Option<FrameId>,
) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    let (display, unit, height) = (
        raster.display,
        raster.unit.clone(),
        crate::ui::is_height(raster),
    );
    if frame.is_some() {
        let choices = [stops::IN_FRAME, stops::ALL_BANDS];
        let active = usize::from(state.atlas.stops_all);
        if let Some(choice) = widgets::segmented(ui, controls, &choices, Some(active), true) {
            state.atlas.stops_all = choice == 1;
        }
        ui.add_space(12.0);
    }
    let frame = frame.filter(|_| !state.atlas.stops_all);
    state.areas.retain(|r| r == id);
    let window = frame.and_then(|frame| frame_window(ui.ctx(), state, frame, id));
    let bins = match &window {
        Some((_, bins)) => bins.clone().map(|b| Arc::new(b.bins.clone())),
        None => (state.globe.value_map(id)).and_then(|map| state.areas.bins(id, map)),
    };
    let window = window.map(|(w, _)| w);
    if state.areas.poll(false) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    let style = &mut state.pad.style;
    let globe = &mut state.globe;
    let mut selected = elevation::selected(&globe.preview, Some(id));
    let mut more = style.more.filter(|m| m.0 == id).map(|m| m.1);
    let Some(bands) = globe.bands_mut(id) else {
        return;
    };
    let before = (selected, more);
    let count = bands.colors().len();
    let shown = window.as_ref().map_or(0..count, |w| w.bands.clone());
    let histogram = stops::histogram(ui);
    let above = count.saturating_sub(shown.end);
    let fold = |ui: &mut egui::Ui, controls: &mut Controls, name, count, side| {
        let text = stops::fold_text(count, side);
        let indent = stops::FOLD_INDENT;
        widgets::text_row_as(ui, controls, name, &text, indent, false, true).clicked()
    };
    let mut all = above > 0 && fold(ui, controls, stops::BANDS_ABOVE, above, "above");
    let legend = stops::legend(
        ui,
        controls,
        bands,
        &mut selected,
        &mut more,
        display,
        &unit,
        bins.as_deref().map(Vec::as_slice),
        shown.clone(),
    );
    if shown.start > 0 {
        all |= fold(ui, controls, stops::BANDS_BELOW, shown.start, "below");
    }
    let marker = legend.scrub.map(|i| bands.stops()[i].value);
    let dim = selected
        .filter(|_| legend.scrub.is_none())
        .map(|_| stops::mask(selected, more.unwrap_or(0)));
    let bins = bins.as_deref().map(Vec::as_slice);
    let range = window.as_ref().map(|w| (w.lo, w.hi));
    stops::paint_histogram(
        ui, histogram, bins, bands, display, &unit, dim, marker, range,
    );
    if all {
        state.atlas.stops_all = true;
        ui.ctx().request_repaint();
    }
    if (selected, more) != before {
        state.pad.color_page.close_in(Host::Card(STOP_CARD));
    }
    style.more = more.map(|m| (id, m));
    // The card hides while a finger drags a stop, so that the globe shows.
    let count = bands.colors().len();
    let area = histogram.union(legend.rows);
    style.anchor = selected
        .filter(|i| legend.scrub.is_none() && *i < count)
        .and_then(|index| {
            let at = legend.row_of.get(index)?.left_center();
            let keep = area.intersect(ui.clip_rect());
            ui.clip_rect().contains(at).then_some((id, index, at, keep))
        });
    if count >= MAX_BANDS {
        note(ui, FULL);
    }

    let default = Bands::with_range(bands.min(), bands.max(), height);
    let changed = default.as_ref().is_some_and(|d| d != bands);
    let row = widgets::text_row(ui, controls, RESET_STOPS, 0.0, false, changed);
    if row.clicked() {
        style.reset = (style.reset != Some(id)).then_some(id);
    }
    if !changed {
        style.reset = None;
    }
    style.reset_anchor = (style.reset == Some(id)).then_some((id, row.rect));
    if let Some(w) = &window {
        let on = w.lo < w.hi;
        if widgets::text_row(ui, controls, FIT_TO_FRAME, 0.0, false, on).clicked() {
            match bands.fitted_to(w.lo, w.hi) {
                Some(fitted) => *bands = fitted,
                None => {
                    let text = format!("Range is too small for {count} bands.");
                    state.ramp_note = Some(crate::ui::Note::new(text, true, Some(id)));
                }
            }
        }
        if state
            .ramp_note
            .as_ref()
            .is_some_and(|n| n.layer == Some(id))
        {
            super::note_text(ui, None, &mut state.ramp_note, Some(id));
        }
    }
    if widgets::open_row(ui, controls, COLOR_RAMPS, "").clicked() {
        state.pad.page = Some(Page::Ramps);
    }
    state.globe.preview.selected = selected.map(|index| (id, index));
    if widgets::text_row(ui, controls, SAVE_AS_RAMP, 0.0, false, true).clicked() {
        open_editor(state, Some(id), RampSource::Bands(id));
    }
}

/// The bands of layer `id` that frame `frame` shows, and the level areas
/// inside its shape. The bands come again from the areas only while no
/// finger is down, so a stop that a finger drags stays in the window. The
/// areas come again only when the frame stops.
pub(crate) fn frame_window(
    ctx: &egui::Context,
    state: &mut AppState,
    frame: FrameId,
    id: RasterId,
) -> Option<(stops::FrameWindow, Option<Arc<FrameBins>>)> {
    let record = state.doc.project.atlas.frame(frame)?;
    let spec = state.doc.projection(record.map);
    let key = FrameKey::new(record, spec, state.doc.project.world.radius_km * 1000.0);
    let wait = crate::ui::atlas::gesture(ctx, state);
    if wait {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let held = ctx.input(|i| i.pointer.any_down() || i.multi_touch().is_some());
    let map = state.globe.value_map(id)?;
    let bins = state.areas.frame_bins(frame, id, key, map, wait);
    let bands = state.globe.bands_mut(id)?;
    let count = bands.colors().len();
    let stored =
        (state.atlas.stops_window.clone()).filter(|w| held && w.frame == frame && w.raster == id);
    let mut window = stored.unwrap_or_else(|| {
        let (lo, hi) = match bins.as_deref().filter(|b| !b.is_empty()) {
            Some(b) => (bands.value(b.lo), bands.value(b.hi)),
            None => (bands.min(), bands.max()),
        };
        stops::FrameWindow {
            frame,
            raster: id,
            bands: crate::color_key::bands_between(bands, lo, hi),
            lo,
            hi,
        }
    });
    let end = window.bands.end.clamp(1, count);
    window.bands = window.bands.start.min(end - 1)..end;
    state.atlas.stops_window = Some(window.clone());
    Some((window, bins))
}

/// Opens the page of the editor of a new ramp.
fn open_editor(state: &mut AppState, layer: Option<RasterId>, source: RampSource) {
    state.run_action(Action::NewRamp(layer, source));
    if state.ramp_draft.is_some() {
        state.pad.style.ramp = None;
        state.pad.page = Some(Page::RampEditor);
    }
}

/// The part of the app that the page of the color ramps serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RampUser {
    /// The color stops of a raster layer.
    Raster(RasterId),
    /// The Classify form of a vector layer.
    Classify(LayerId),
}

impl RampUser {
    /// The raster layer whose panel shows the note of an import.
    fn raster(self) -> Option<RasterId> {
        match self {
            RampUser::Raster(id) => Some(id),
            RampUser::Classify(_) => None,
        }
    }
}

/// The page of the color ramps of the Layers panel: the import, and one row
/// for each ramp. A tap on a row opens the card of the ramp, which
/// `ramp_card` shows.
pub fn ramps_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    user: RampUser,
) {
    if widgets::text_row(ui, controls, IMPORT_RAMP, 0.0, false, true).clicked() {
        state.actions.push(Action::ImportRampDialog(user.raster()));
    }
    if widgets::text_row(ui, controls, NEW_RAMP, 0.0, false, true).clicked() {
        open_editor(state, user.raster(), RampSource::Blank);
    }
    state.open_ramps();
    match &state.ramp_note {
        Some(n) if n.layer == user.raster() => {
            super::note_text(ui, None, &mut state.ramp_note, user.raster())
        }
        _ if state.ramps.custom().is_empty() => note(ui, IMPORT_RAMP_HINT),
        _ => {}
    }
    let chosen = match user {
        RampUser::Classify(id) => Some(super::classify::ramp_of(state, id)),
        RampUser::Raster(_) => None,
    };
    let style = &mut state.pad.style;
    style.ramp_anchor = None;
    if style
        .ramp
        .is_some_and(|(u, i)| u != user || i >= state.ramps.list().len())
    {
        style.ramp = None;
    }
    let open = style.ramp.map(|(_, i)| i);
    let ramps = state.ramps.list();
    let rows: Vec<list::Row<usize>> = ramps
        .iter()
        .enumerate()
        .map(|(i, ramp)| list::Row {
            label: short_name(&ramp.name),
            on: open == Some(i) || chosen == Some(i),
            rename: !ramp.built_in,
            delete: !ramp.built_in,
            actions: &[DUPLICATE],
            select: !ramp.built_in,
            ..list::Row::new(i, ramp.name.clone())
        })
        .collect();
    let list = &mut style.ramp_list;
    let renamed = list.rename.as_ref().map(|r| r.0);
    let valid = |name: &str| renamed.is_some_and(|i| state.ramps.can_rename(i, name));
    let spec = list::Spec {
        select: true,
        valid: &valid,
        ..list::Spec::default()
    };
    let mut places = vec![Rect::NOTHING; rows.len()];
    let events = list::show(ui, controls, list, spec, &rows, |ui, controls, cell, i| {
        places[i] = cell.rect;
        let moved = cell.rect.translate(vec2(cell.shift.max(0.0), 0.0));
        paint_bar(&cell.painter, moved, &ramps[i].colors);
        let look = list::Look {
            text: &rows[i].label,
            ..list::Look::default()
        };
        list::draw(ui, controls, cell, &look)
    });
    for event in events {
        match event {
            list::Event::Tap(index) => {
                let style = &mut state.pad.style;
                style.ramp = (open != Some(index)).then_some((user, index));
                style.ramp_part = None;
                style.ramp_all = None;
                style.ramp_count = None;
                style.ramp_new = None;
                style.ramp_area = None;
                style.ramp_round = None;
                style.ramp_interval = None;
                style.ramp_balance = None;
            }
            list::Event::Rename(index, name) => {
                if let Err(e) = state.ramps.rename(index, &name) {
                    state.ramp_note =
                        Some(crate::ui::Note::new(e.to_string(), true, user.raster()));
                }
            }
            list::Event::Delete(index) => remove_ramps(state, user, &[index]),
            list::Event::Action(index, DUPLICATE) => {
                open_editor(state, user.raster(), RampSource::Copy(index));
            }
            _ => {}
        }
    }
    let style = &mut state.pad.style;
    style.ramp_anchor =
        (style.ramp.and_then(|(_, i)| places.get(i).copied())).filter(|r| r.is_positive());
}

/// The name of the header button that deletes the selected ramps.
pub const DELETE_RAMPS: &str = "Delete ramps";

/// The buttons of the header of the page of the color ramps while ramps
/// are selected.
pub(super) fn ramp_buttons(state: &AppState) -> Option<Vec<(&'static str, Icon)>> {
    let picked = state.pad.style.ramp_list.picked.len();
    let count = state.ramps.custom().len();
    list::group_buttons(picked, count, &[], Some(DELETE_RAMPS))
}

/// Does the action of a header button of the selected ramps.
pub(super) fn ramp_group(state: &mut AppState, user: RampUser, name: &'static str) {
    let keys: Vec<usize> = (state.ramps.list().iter().enumerate())
        .filter(|(_, r)| !r.built_in)
        .map(|(i, _)| i)
        .collect();
    let list = &mut state.pad.style.ramp_list;
    if let Some(list::Group::Delete(indices)) =
        list::group_action(list, &keys, name, Some(DELETE_RAMPS))
    {
        remove_ramps(state, user, &indices);
    }
}

/// Deletes the custom ramps at `indices`, and closes the card of a ramp.
fn remove_ramps(state: &mut AppState, user: RampUser, indices: &[usize]) {
    state.pad.style.ramp = None;
    state.pad.style.ramp_list = list::ListState::default();
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    for &index in sorted.iter().rev() {
        super::classify::ramp_removed(state, index);
    }
    if let Err(e) = state.ramps.remove_all(&sorted) {
        state.ramp_note = Some(crate::ui::Note::new(e.to_string(), true, user.raster()));
    }
}

/// The switch of the smoothing, and the minimum feature size while the
/// switch is on. A height layer has a size for the land, a size for the sea
/// floor, and the blend depth between them.
fn smoothing(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    let (mut smoothing, height) = (raster.smoothing, crate::ui::is_height(raster));
    let unit = raster.unit.clone();
    if widgets::switch_row(ui, controls, SMOOTHING, SMOOTHING, &mut smoothing.on) {
        state.set_raster_smoothing(id, smoothing.on);
    }
    if !smoothing.on {
        return;
    }
    let max = f64::from(Smoothing::FEATURE_SIZE_MAX);
    let size = |name: &'static str, label: &'static str, value: f32| {
        Number::new(name, f64::from(value), 0.0..=max)
            .label(label)
            .step(f64::from(SIZE_STEP))
            .unit("pt")
    };
    if !height {
        let land = size(FEATURE_SIZE, "Min. feature", smoothing.feature_size);
        if let Some(size) = land.slider(ui, controls) {
            state.set_raster_feature_size(id, size as f32);
        }
        return;
    }
    let land = size(LAND_SIZE, LAND_SIZE, smoothing.feature_size);
    if let Some(size) = land.slider(ui, controls) {
        state.set_raster_feature_size(id, size as f32);
    }
    let sea = size(SEA_SIZE, SEA_SIZE, smoothing.sea_feature_size);
    if let Some(size) = sea.slider(ui, controls) {
        state.set_raster_sea_feature_size(id, size as f32);
    }
    let range = 0.0..=f64::from(Smoothing::BLEND_DEPTH_MAX);
    let depth = Number::new(BLEND_DEPTH, f64::from(smoothing.blend_depth), range)
        .step(BLEND_DEPTH_STEP)
        .unit(&unit)
        .stepper(ui, controls);
    if let Some(depth) = depth {
        state.set_raster_blend_depth(id, depth as f32);
    }
}

/// The page of the blend mode: a row for each mode, with a mark on the mode
/// of the layer.
pub fn blend_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(current) = state.doc.project.raster(id).map(|r| r.blend) else {
        return;
    };
    if let Some(mode) = blend_rows(ui, controls, current) {
        state.set_raster_blend(id, mode);
    }
}

/// The page of the blend mode of an image layer.
pub fn image_blend_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: vale_store::ImageId,
) {
    let Some(current) = state.doc.project.image(id).map(|i| i.blend) else {
        return;
    };
    if let Some(mode) = blend_rows(ui, controls, current) {
        state.set_image_blend(id, mode);
    }
}

/// A row for each blend mode, with a mark on `current`. Returns the mode of
/// a tapped row.
pub fn blend_rows(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    current: BlendMode,
) -> Option<BlendMode> {
    let choices: Vec<(&str, bool)> = (BlendMode::ALL.iter())
        .map(|m| (elevation::blend_label(*m), *m == current))
        .collect();
    let name = |label: &str| format!("{BLEND} {label}");
    list::options(ui, controls, &choices, name).map(|i| BlendMode::ALL[i])
}

/// The page of the hillshade of the Layers panel: the switch, and while the
/// hillshade is on, its opacity, its highlights, its light, its relief, and
/// its shade color. A tap on the shade color opens its picker page.
pub fn hillshade_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    id: RasterId,
) {
    widgets::section(ui, None, |ui| hillshade_rows(ui, state, controls, id));
}

fn hillshade_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    if !crate::ui::is_height(raster) {
        state.pad.page = None;
        return;
    }
    let mut hillshade = raster.hillshade;
    if widgets::switch_row(ui, controls, HILLSHADE_ON, HILLSHADE, &mut hillshade.on) {
        state.set_raster_hillshade(id, hillshade.on);
    }
    if !hillshade.on {
        return;
    }
    let opacity = Number::new(HILLSHADE_OPACITY, f64::from(hillshade.opacity), 0.0..=1.0)
        .label("Opacity")
        .percent()
        .slider(ui, controls);
    if let Some(opacity) = opacity {
        state.set_raster_hillshade_opacity(id, opacity as f32);
    }
    let name = HILLSHADE_HIGHLIGHTS;
    if widgets::switch_row(ui, controls, name, "Highlights", &mut hillshade.highlights) {
        state.set_raster_hillshade_highlights(id, hillshade.highlights);
    }

    let name = HILLSHADE_AZIMUTH;
    if widgets::compass_row(ui, controls, name, name, &mut hillshade.azimuth) {
        state.set_raster_hillshade_azimuth(id, hillshade.azimuth);
    }

    let range = Hillshade::ALTITUDES;
    let range = f64::from(*range.start())..=f64::from(*range.end());
    let altitude = Number::new(HILLSHADE_ALTITUDE, f64::from(hillshade.altitude), range)
        .step(1.0)
        .unit("\u{b0}")
        .slider(ui, controls);
    if let Some(altitude) = altitude {
        state.set_raster_hillshade_altitude(id, altitude as f32);
    }

    let range = Hillshade::EXAGGERATIONS;
    let range = f64::from(*range.start())..=f64::from(*range.end());
    let relief = Number::new(HILLSHADE_RELIEF, f64::from(hillshade.exaggeration), range)
        .log()
        .step(0.01)
        .unit("\u{d7}")
        .text(|r| format!("{r:.2}\u{d7}"))
        .default(1.0)
        .slider(ui, controls);
    if let Some(relief) = relief {
        state.set_raster_hillshade_exaggeration(id, relief as f32);
    }

    let color = widgets::color_field(
        ui,
        controls,
        &mut state.pad.color_page,
        HILLSHADE_COLOR,
        ("hillshade", id),
        widgets::opaque(hillshade.color),
        false,
    );
    if let Some([r, g, b, _]) = color {
        state.set_raster_hillshade_color(id, [r, g, b]);
    }
}

/// A button of the card of a ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RampChoice {
    Apply(RampApply),
    Reverse,
    Delete,
    /// Opens the editor of a custom ramp.
    Edit,
    /// Opens the page of the labels of the colors.
    Labels,
    /// Picks the ramp for the Classify form.
    Use,
    /// Opens the editor of a new ramp with a copy.
    Duplicate,
}

/// The parts of the bands, in the order of `PART_NAMES`.
pub const PARTS: [Part; 3] = [Part::All, Part::Sea, Part::Land];
/// The row of the part on the card of a ramp, and its choices.
pub const RAMP_PART: &str = "Apply to";
pub const PART_NAMES: [&str; 3] = ["All", "Sea", "Land"];
/// The choices of the bands on the card of a ramp in a frame.
pub const SCOPE_NAMES: [&str; 2] = ["Bands in frame", "All bands"];
/// The stepper of the number of bands that "Make" gives on the card of a
/// ramp.
pub const BAND_COUNT: &str = "Bands";
/// The row of the choice of the stops on the card of a ramp, and its
/// choices: the layer keeps its stops, or the ramp makes new stops.
pub const STOPS: &str = "Stops";
pub const STOP_NAMES: [&str; 2] = ["Keep", "New"];
/// The row of the choice of the spacing of new stops on the card of a
/// ramp, and its choices: even steps of value, or even areas.
pub const SPACING: &str = "Spacing";
pub const SPACING_NAMES: [&str; 2] = ["Even", "Area"];
/// The row of the rounding of the stops of Area, and its choices, in the
/// order of `ROUNDS`.
pub const ROUND_TO: &str = "Round to";
pub const ROUND_NAMES: [&str; 2] = ["Series", "Interval"];
pub const ROUNDS: [Round; 2] = [Round::Series, Round::Interval];
/// The stepper of the interval of the rounding of Area.
pub const INTERVAL: &str = "Interval";
/// The slider of the weight of the areas for Area, and the names of its
/// ends.
pub const BALANCE: &str = "Balance";
const BALANCE_ENDS: [(f64, &str); 2] = [(0.0, "Even"), (1.0, "Area")];
/// The weight of the areas that the slider starts on.
pub const START_BALANCE: f64 = 0.5;
/// The button of the card of a custom ramp that opens the editor.
pub const EDIT_RAMP: &str = "Edit ramp…";

/// The number of bands of a part, and the name of the part with a space,
/// or an empty name for all bands.
pub fn ramp_fit(bands: &Bands, part: Part) -> (usize, &'static str) {
    let part = part_of(bands, part);
    let kind = match part {
        Part::All => "",
        Part::Sea => "sea ",
        Part::Land => "land ",
    };
    (bands.part_bands(part).len(), kind)
}

/// The fewest and the most bands that "Make" can give the bands `bands` of
/// a part: two for bands that cross sea level, else one, and at most the
/// bands that fit next to the other bands.
pub fn make_range(layer: &Bands, part: Part, bands: Range<usize>) -> RangeInclusive<usize> {
    let p = layer.part_bands(part_of(layer, part));
    let r = bands.start.max(p.start)..bands.end.min(p.end);
    let crosses = layer.sea().is_some_and(|sea| r.start < sea && sea < r.end);
    let other = layer.colors().len() - r.len();
    let fewest = if crosses { 2 } else { 1 };
    fewest..=MAX_BANDS.saturating_sub(other).max(fewest)
}

/// The part, or all bands with no sea split.
fn part_of(bands: &Bands, part: Part) -> Part {
    if bands.sea().is_some() {
        part
    } else {
        Part::All
    }
}

/// The row of a color ramp: its name, and a bar of its colors at the right.
pub(super) fn ramp_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    colors: &[vale_terrain::Rgb],
    open: bool,
) -> egui::Response {
    let row = widgets::text_row(ui, controls, &short_name(name), 0.0, open, true);
    paint_bar(ui.painter(), row.rect, colors);
    row
}

/// The name of a ramp, shortened to `RAMP_NAME` characters.
fn short_name(name: &str) -> String {
    if name.chars().count() > RAMP_NAME {
        name.chars().take(RAMP_NAME - 1).chain(['…']).collect()
    } else {
        name.to_owned()
    }
}

/// Paints the bar of the colors of a ramp at the right of a row.
fn paint_bar(painter: &egui::Painter, row: Rect, colors: &[vale_terrain::Rgb]) {
    let bar = Rect::from_min_size(
        pos2(row.right() - RAMP_BAR.x, row.center().y - RAMP_BAR.y / 2.0),
        RAMP_BAR,
    );
    let step = bar.width() / colors.len().max(1) as f32;
    for (i, c) in colors.iter().enumerate() {
        let left = bar.left() + step * i as f32;
        let block = Rect::from_x_y_ranges(left..=left + step, bar.y_range());
        let color = egui::Color32::from_rgb(c[0], c[1], c[2]);
        painter.rect_filled(block, 0.0, color);
    }
}

/// A small muted text across the panel.
pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    let text = egui::RichText::new(text)
        .font(theme::small())
        .color(theme::mute());
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(6.0);
}

/// The card of the selected band: its color, and the value and the line of
/// its lower edge, with the button that removes that stop. The lowest band
/// has only its color. With more than one band selected, the card has the
/// number of bands, their colors and lines, and the button that removes
/// their stops. The card is at the left of the panel, next to the
/// row of the band. Above a sheet, the card is above the list. A touch
/// outside the card, the histogram, and the list closes the card. The card
/// hides during a drag on the value of a stop. A tap on a color row shows
/// its picker page in place of the groups, and the card follows the height
/// of what it shows. The card is away while the eyedropper is on, and it
/// keeps what it shows.
pub fn band_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: &CardRoom,
) {
    state.pad.style.card = None;
    if super::eyedropper::active(ctx) {
        state.pad.style.anchor = None;
        return;
    }
    let Some((id, index, at, gradient)) = state.pad.style.anchor.take() else {
        // The keypad of a field of the card closes with the card.
        if state.pad.style.stop.take().is_some() {
            widgets::close_keypad(ctx);
        }
        return;
    };
    let new = state.pad.style.stop.replace((id, index)) != Some((id, index));
    if new {
        widgets::close_keypad(ctx);
    }
    let panel = state.pad.panels.iter().find(|(p, _)| *p == Panel::Layers);
    let Some(&(_, panel)) = panel else {
        return;
    };
    let Some(unit) = state.doc.project.raster(id).map(|r| r.unit.clone()) else {
        return;
    };
    let more = state
        .pad
        .style
        .more
        .filter(|m| m.0 == id)
        .map_or(0, |m| m.1);
    let all = stops::mask(Some(index), more);
    let several = all.count_ones() > 1;
    let lowest = index == 0;
    let fixed = state.globe.bands_mut(id).is_some_and(|b| b.fixed(index));
    let rows = match (several, lowest, fixed) {
        (true, ..) => 8.0,
        (false, true, _) => 2.0,
        (false, false, true) => 7.0,
        (false, false, false) => 8.0,
    };
    let guess = panel_row() * rows + 196.0 + 16.0;
    let height = state.pad.style.height.unwrap_or(guess) + 2.0 * CARD_PAD;
    let spring = egui::Id::new("pad-stop-height");
    if new {
        motion::set(ctx, spring, height);
    }
    let shown = motion::points(ctx, spring, height, motion::SNAPPY);

    let (rect, origin) = place(room, panel, at, gradient, shown);
    // The card scrolls only if what it shows does not fit on the screen.
    let fits = state
        .pad
        .style
        .height
        .map(|_| place(room, panel, at, gradient, height).0.height() >= height - 0.5);
    state.pad.style.card = Some(rect);

    let menu = widgets::edit_menu_rect(ctx).unwrap_or(Rect::NOTHING);
    if pressed_outside(ctx, rect, gradient) && pressed_outside(ctx, menu, Rect::NOTHING) {
        state.globe.preview.selected = None;
        state.pad.style.more = None;
        state.pad.style.card = None;
        return;
    }

    let backdrop = state.globe.backdrop();
    let recent = color_page::recent(state);
    let style = &mut state.pad.style;
    let pages = &mut state.pad.color_page;
    let Some(bands) = state.globe.bands_mut(id) else {
        return;
    };
    let host = Host::Card(STOP_CARD);
    let mut removed = false;
    let radius = theme::CARD_RADIUS.into();
    // The card grows from the edge next to its row.
    let order = Order::Foreground;
    widgets::card_from(
        ctx,
        backdrop,
        STOP_CARD,
        rect,
        order,
        radius,
        origin,
        |ui| {
            let inner = rect.shrink(CARD_PAD);
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            let ui = &mut ui;
            // A card that is taller than the room on the screen scrolls. A card
            // that fits has no scroll bar over its controls.
            let scroll = egui::ScrollArea::vertical()
                .id_salt("pad-stop-scroll")
                .vscroll(fits.is_none_or(|fits| !fits))
                .max_height(inner.height())
                .auto_shrink([false, true]);
            scroll.show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let start = ui.cursor().top();
                let card = Card {
                    id,
                    index,
                    all,
                    lowest,
                    fixed,
                    unit: &unit,
                };
                let paged = pages.of(host).map(|page| page.name.clone());
                pages.host = Some(host);
                match paged {
                    Some(name) => {
                        let back = match several {
                            true => format!("{} bands", all.count_ones()),
                            false if bands.name(index).is_empty() => "Band".to_owned(),
                            false => bands.name(index).to_owned(),
                        };
                        if back_row(ui, controls, &back, &name) {
                            pages.close();
                        } else {
                            color_page::page_with(ui, controls, pages, &recent);
                        }
                        style.height = Some(ui.cursor().top() - start);
                        // The groups run out of sight, so that their rows apply
                        // the color that the page picks.
                        color_page::hidden(ui, |ui, controls| {
                            groups(ui, controls, pages, bands, &card);
                        });
                    }
                    None => {
                        removed = groups(ui, controls, pages, bands, &card);
                        style.height = Some(ui.cursor().top() - start);
                    }
                }
                pages.host = None;
            });
        },
    );
    if new && let Some(height) = state.pad.style.height {
        motion::set(ctx, spring, height + 2.0 * CARD_PAD);
    }
    if removed {
        state.globe.preview.selected = None;
        state.pad.style.more = None;
    }
}

/// The band of the card of the selected band, and what it shows.
struct Card<'a> {
    id: RasterId,
    /// The band of the card.
    index: usize,
    /// The selected bands, as bits.
    all: u32,
    lowest: bool,
    fixed: bool,
    unit: &'a str,
}

/// A row with a back button named for `back` and the title `title`.
/// Returns true if the user tapped the button.
fn back_row(ui: &mut egui::Ui, controls: &mut Controls, back: &str, title: &str) -> bool {
    let (row, _) = widgets::row_rect(ui);
    let button = Rect::from_min_size(
        pos2(row.left() - 8.0, row.center().y - TOUCH / 2.0),
        vec2(TOUCH, TOUCH),
    );
    let name = format!("Back to {back}");
    let tap = widgets::icon_button_at(ui, controls, button, &name, Icon::Back, false, true);
    let at = pos2(button.right() + 4.0, row.center().y);
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        title,
        theme::title(),
        theme::text_color(),
    );
    tap.clicked()
}

/// The groups of the card of the selected band: the name and the value of
/// one band, or the number of the selected bands, then the Fill group, the
/// Line group, and the button that removes the stops. Returns true if the
/// button removed stops.
fn groups(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut ColorPages,
    bands: &mut Bands,
    card: &Card,
) -> bool {
    let &Card {
        id,
        index,
        all,
        lowest,
        fixed,
        unit,
    } = card;
    if all.count_ones() > 1 {
        return several_bands(ui, controls, pages, bands, id, index, all);
    }
    let mut name = bands.name(index).to_owned();
    let field = widgets::text_field(ui, controls, BAND_NAME, "Name", None, &mut name, true);
    if field.changed() {
        bands.set_name(index, &name);
    }
    let mut line = bands.stops()[index].line;
    if !lowest {
        if fixed {
            let span = bands.max() - bands.min();
            let value = bands.stops()[index].value;
            widgets::value_row(ui, "Value", &world::value_text(value, span, unit));
        } else {
            value_field(ui, controls, bands, index, unit);
            widgets::keypad_below(ui, controls, STOP_VALUE);
        }
    }
    divider(ui);
    let fill = bands.colors()[index];
    let key = (FILL_COLOR, id, index);
    if let Some(fill) = color_group(ui, controls, pages, key, fill, false) {
        bands.set_color(index, fill);
    }
    if !lowest {
        divider(ui);
        if line_group(ui, controls, pages, (id, index), &mut line) {
            bands.set_line(index, line);
        }
    }
    if fixed {
        return false;
    }
    divider(ui);
    remove_row(ui, controls, REMOVE_STOP) && bands.remove(index)
}

/// The row that removes the stops of the selected bands. Returns true if
/// the user tapped it.
fn remove_row(ui: &mut egui::Ui, controls: &mut Controls, name: &str) -> bool {
    let (row, _) = widgets::row_rect(ui);
    let resp = widgets::tap_area(ui, controls, row, name, true);
    if resp.is_pointer_button_down_on() {
        let back = row.shrink(widgets::HIGHLIGHT_INSET);
        ui.painter()
            .rect_filled(back, theme::row_radius(back), theme::raise());
    }
    let at = pos2(row.left(), row.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, name, theme::body(), theme::warn());
    resp.clicked()
}

/// The contents of the card of the selected bands `all`, as bits, with the
/// card at the band `index`: the number of bands, the Fill group, the Line
/// group, and the button that removes the stops. A change of one setting
/// sets it on each band, and the other settings of each band keep their
/// values. The lowest band has no line. Returns true if the button removed
/// stops.
fn several_bands(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut ColorPages,
    bands: &mut Bands,
    id: RasterId,
    index: usize,
    all: u32,
) -> bool {
    let list: Vec<usize> = (0..bands.colors().len())
        .filter(|i| all & 1 << i != 0)
        .collect();
    heading(ui, &format!("{} bands", list.len()));
    let fill = bands.colors()[index];
    let mixed = list.iter().any(|&i| bands.colors()[i] != fill);
    let key = (FILL_COLOR, id, index);
    if let Some(fill) = color_group(ui, controls, pages, key, fill, mixed) {
        for &i in &list {
            bands.set_color(i, fill);
        }
    }
    // The bands with a stop that can have a line, and the line that the
    // controls show.
    let lined: Vec<usize> = list.iter().copied().filter(|&i| i > 0).collect();
    let shown = lined
        .iter()
        .copied()
        .find(|&i| i == index)
        .or(lined.first().copied());
    if let Some(shown) = shown {
        divider(ui);
        let before = bands.stops()[shown].line;
        let mut line = before;
        if line_group(ui, controls, pages, (id, index), &mut line) {
            for &i in &lined {
                let mut to = bands.stops()[i].line;
                merge_line(&mut to, before, line);
                bands.set_line(i, to);
            }
        }
    }
    let removable: Vec<usize> = lined.into_iter().filter(|&i| !bands.fixed(i)).collect();
    if removable.is_empty() {
        return false;
    }
    divider(ui);
    if !remove_row(ui, controls, REMOVE_STOPS) {
        return false;
    }
    // From the top, so that each index still names its stop.
    let mut removed = false;
    for &i in removable.iter().rev() {
        removed |= bands.remove(i);
    }
    removed
}

/// Sets on `to` each setting of a line that changed from `before` to
/// `after`. A new color also sets the source of the color.
fn merge_line(to: &mut StopLine, before: StopLine, after: StopLine) {
    if after.on != before.on {
        to.on = after.on;
    }
    if after.weight != before.weight {
        to.weight = after.weight;
    }
    if after.darker != before.darker {
        to.darker = after.darker;
    }
    if after.darken != before.darken {
        to.darken = after.darken;
    }
    if after.color != before.color {
        to.color = after.color;
        to.darker = after.darker;
    }
}

/// A line between two groups of the card of a band.
fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, (1.0, theme::divider()));
}

/// The color row `key.0` of the card of a band, which opens its picker
/// page. `mixed`: the selected bands have different colors. Returns the
/// color that the page picked.
fn color_group(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut ColorPages,
    key: (&'static str, RasterId, usize),
    color: vale_terrain::Rgb,
    mixed: bool,
) -> Option<vale_terrain::Rgb> {
    let name = key.0;
    let color = widgets::opaque(color);
    let picked = if mixed {
        widgets::mixed_color_field(ui, controls, pages, name, key, color, false)
    } else {
        widgets::color_field(ui, controls, pages, name, key, color, false)
    };
    picked.map(|[r, g, b, _]| [r, g, b])
}

/// The Line group: the switch, and with the line on, the weight and the
/// color. The color is the fill made darker, or a custom color with its
/// own row. `band` is the layer and the band of the card. Returns true if
/// the line changed.
fn line_group(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    pages: &mut ColorPages,
    band: (RasterId, usize),
    line: &mut StopLine,
) -> bool {
    let mut changed = widgets::switch_row(ui, controls, LINE, "Line", &mut line.on);
    if !line.on {
        return changed;
    }
    let range = StopLine::WEIGHTS;
    let range = f64::from(*range.start())..=f64::from(*range.end());
    let weight = Number::new(LINE_WEIGHT, f64::from(line.weight), range)
        .label("Weight")
        .step(0.05)
        .unit("pt")
        .keypad_elsewhere()
        .stepper(ui, controls);
    if let Some(weight) = weight {
        line.weight = weight as f32;
        changed = true;
    }
    widgets::keypad_below(ui, controls, &format!("{LINE_WEIGHT} value"));
    let active = Some(usize::from(!line.darker));
    let names = [FROM_FILL, CUSTOM];
    if let Some(choice) = widgets::choice_row(ui, controls, LINE_SOURCE, &names, active) {
        line.darker = choice == 0;
        changed = true;
    }
    if line.darker {
        let darken = Number::new(DARKEN, f64::from(line.darken), 0.0..=1.0)
            .label("Darken")
            .percent()
            .step(0.05)
            .keypad_elsewhere()
            .slider(ui, controls);
        if let Some(darken) = darken {
            line.darken = darken as f32;
            changed = true;
        }
        widgets::keypad_below(ui, controls, &format!("{DARKEN} value"));
        return changed;
    }
    let key = (LINE_COLOR, band.0, band.1);
    if let Some(color) = color_group(ui, controls, pages, key, line.color, false) {
        line.color = color;
        changed = true;
    }
    changed
}
/// The room of the cards of a style: the part of the screen that they can
/// take.
#[derive(Clone, Copy, Debug)]
pub struct CardRoom {
    pub area: Rect,
    /// The folding region of a partially folded device.
    pub fold: Option<Rect>,
    /// A card can be beside the panel. Above a sheet, it cannot.
    pub beside: bool,
}

impl CardRoom {
    /// The room of the cards in the iPad layout.
    pub fn pad(rects: &Rects) -> CardRoom {
        let (screen, bands) = (rects.screen, rects.bands);
        let mut area = Rect::from_min_max(
            pos2(
                screen.left() + bands.left + PAD,
                screen.top() + bands.top + PAD,
            ),
            pos2(
                screen.right() - bands.right - PAD,
                screen.bottom() - bands.bottom - PAD,
            ),
        );
        // The card stays above the rows of the tools.
        if rects.row && rects.tool_cells > 0 {
            area.max.y = area.max.y.min(rects.bar.unwrap_or(rects.tools).top() - PAD);
        }
        CardRoom {
            area,
            fold: rects.fold,
            beside: rects.sheet.is_none(),
        }
    }
}

/// The place of a card next to the panel, and the place on its edge that
/// it grows from. The card is beside the panel, on the side of the middle
/// of the screen, next to `at`. Above a sheet, or with no room beside the
/// panel, the card is above `avoid`, or below it if no room is above.
fn place(room: &CardRoom, panel: Rect, at: Pos2, avoid: Rect, height: f32) -> (Rect, Pos2) {
    // On a partially folded device, the card is in the part of its row.
    let part = super::geometry::fold_part(Rect::from_pos(at), room.fold, room.area);
    let (top, bottom) = (part.top(), part.bottom());
    let right = panel.center().x < room.area.center().x;
    let x = match right {
        true => panel.right() + GAP,
        false => panel.left() - GAP - CARD_WIDTH,
    };
    let fits = match right {
        true => x + CARD_WIDTH <= room.area.right(),
        false => x >= room.area.left(),
    };
    let side = |height: f32| {
        let height = height.min(bottom - top);
        let size = vec2(CARD_WIDTH, height);
        let y = (at.y - height / 2.0).clamp(top, (bottom - height).max(top));
        Rect::from_min_size(pos2(x, y), size)
    };
    let crosses = |rect: Rect| room.fold.is_some_and(|f| f.intersects(rect));
    if room.beside && fits && !crosses(side(height)) {
        let rect = side(height);
        let y =
            at.y.clamp(rect.top() + ORIGIN_INSET, rect.bottom() - ORIGIN_INSET);
        let edge = if right { rect.left() } else { rect.right() };
        return (rect, pos2(edge, y));
    }
    let (left, right) = (part.left(), part.right());
    let x = (at.x - CARD_WIDTH / 2.0).clamp(left, (right - CARD_WIDTH).max(left));
    // A card that fits nowhere goes where it has the most room, and it
    // scrolls.
    let (room_above, room_below) = (avoid.top() - GAP - top, bottom - avoid.bottom() - GAP);
    let up = height <= room_above || room_above >= room_below;
    let height = height
        .min(if up { room_above } else { room_below })
        .max(0.0);
    let size = vec2(CARD_WIDTH, height);
    let above = avoid.top() - GAP - height;
    let x_origin = at.x.clamp(x + ORIGIN_INSET, x + CARD_WIDTH - ORIGIN_INSET);
    if up {
        let rect = Rect::from_min_size(pos2(x, above), size);
        (rect, pos2(x_origin, rect.bottom()))
    } else {
        let rect = Rect::from_min_size(pos2(x, avoid.bottom() + GAP), size);
        (rect, pos2(x_origin, rect.top()))
    }
}

/// A press in this frame outside `rect` and outside `keep`.
fn pressed_outside(ctx: &egui::Context, rect: Rect, keep: Rect) -> bool {
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    pressed.is_some_and(|pos| !rect.contains(pos) && !keep.contains(pos))
}

/// The card that asks before the reset of the color stops, next to the
/// reset row. A touch outside the card and the row closes it.
pub fn reset_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: &CardRoom,
) {
    state.pad.style.reset_card = None;
    let Some((id, row)) = state.pad.style.reset_anchor.take() else {
        state.pad.style.reset = None;
        return;
    };
    let panel = state.pad.panels.iter().find(|(p, _)| *p == Panel::Layers);
    let Some(&(_, panel)) = panel else {
        return;
    };
    let height = state
        .doc
        .project
        .raster(id)
        .is_some_and(crate::ui::is_height);
    let font = theme::body();
    let wrap = CARD_WIDTH - 2.0 * CARD_PAD;
    let text = ctx.fonts_mut(|f| f.layout(RESET_TEXT.to_owned(), font, theme::mute(), wrap));
    let size = text.size().y + 12.0 + panel_row() + 2.0 * CARD_PAD;
    let at = pos2(row.left() + 40.0, row.center().y);
    let (rect, origin) = place(room, panel, at, row, size);
    if pressed_outside(ctx, rect, row) {
        state.pad.style.reset = None;
        return;
    }
    state.pad.style.reset_card = Some(rect);
    let mut reset = false;
    let radius = theme::CARD_RADIUS.into();
    let key = "pad-reset-stops";
    let backdrop = state.globe.backdrop();
    // The card grows from the edge next to its row.
    let order = Order::Foreground;
    widgets::card_from(ctx, backdrop, key, rect, order, radius, origin, |ui| {
        let inner = rect.shrink(CARD_PAD);
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let (place, _) = ui.allocate_exact_size(text.size(), Sense::hover());
        ui.painter().galley(place.min, text, theme::mute());
        ui.add_space(12.0);
        reset = widgets::button_row_in(ui, controls, RESET, true, theme::warn()).clicked();
    });
    if !reset {
        return;
    }
    state.pad.style.reset = None;
    if let Some(bands) = state.globe.bands_mut(id)
        && let Some(default) = Bands::with_range(bands.min(), bands.max(), height)
    {
        *bands = default;
    }
    state.globe.preview.selected = None;
    state.pad.color_page.close_in(Host::Card(STOP_CARD));
}

/// The card of the ramp of a row. With Keep, the layer keeps its stops,
/// and with New, it gets the bands of the stepper, with even spacing or
/// spacing by area. The card of a custom
/// ramp opens its editor. A touch outside the card and
/// the row closes it. With frame `frame`, the card has a choice of the bands
/// that the frame shows or all bands. It starts on the mode of the stops
/// page, and it is on all bands while the values of the frame are unknown.
pub fn ramp_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: &CardRoom,
    frame: Option<FrameId>,
) {
    state.pad.style.ramp_card = None;
    let (Some((user, index)), Some(row)) =
        (state.pad.style.ramp, state.pad.style.ramp_anchor.take())
    else {
        state.pad.style.ramp = None;
        state.pad.style.ramp_height = None;
        // The keypad of a stepper closes with the card.
        let field = widgets::keypad_field(ctx);
        if [BAND_COUNT, INTERVAL]
            .iter()
            .any(|n| field == Some(format!("{n} value")))
        {
            widgets::close_keypad(ctx);
        }
        return;
    };
    let panel = state.pad.panels.iter().find(|(p, _)| *p == Panel::Layers);
    let (Some(&(_, panel)), Some(ramp)) = (panel, state.ramps.list().get(index)) else {
        return;
    };
    let colors = ramp.colors.len();
    let built_in = ramp.built_in;
    let labeled = ramp.labels.iter().any(|l| !l.is_empty());
    let known = match (user, frame) {
        (RampUser::Raster(id), Some(frame)) => frame_window(ctx, state, frame, id)
            .filter(|(_, bins)| bins.as_ref().is_some_and(|b| !b.is_empty()))
            .map(|w| w.0),
        _ => None,
    };
    let scoped = frame.is_some() && matches!(user, RampUser::Raster(_));
    let all = known.is_none() || (state.pad.style.ramp_all).unwrap_or(state.atlas.stops_all);
    let window = known.clone().filter(|_| !all);
    let Some(ramp) = state.ramps.list().get(index) else {
        return;
    };
    let mut none = false;
    // The stepper of the number of new bands, with its range, for New.
    let mut count = None;
    // The rounding and the interval of Area, with the range and the unit of
    // the interval, for New with Area.
    let mut spacing = None;
    let new_stops = state.pad.style.ramp_new.unwrap_or(false);
    let area = state.pad.style.ramp_area.unwrap_or(false);
    let unit = match user {
        RampUser::Raster(id) => state.doc.project.raster(id).map(|r| r.unit.clone()),
        RampUser::Classify(_) => None,
    };
    let (button, split, part) = match user {
        RampUser::Raster(id) => {
            let Some(layer) = state.globe.bands_mut(id) else {
                return;
            };
            let split = layer.sea().is_some();
            let part = state
                .pad
                .style
                .ramp_part
                .unwrap_or(layer.ramp_part(&ramp.colors()));
            let (mut bands, kind) = ramp_fit(layer, part);
            if let Some(w) = &window {
                let p = layer.part_bands(part_of(layer, part));
                bands = w
                    .bands
                    .end
                    .min(p.end)
                    .saturating_sub(w.bands.start.max(p.start));
                none = bands == 0;
            }
            let button = if new_stops {
                let all = 0..layer.colors().len();
                let bands = window.as_ref().map_or(all, |w| w.bands.clone());
                let range = make_range(layer, part, bands);
                let made = state.pad.style.ramp_count.unwrap_or(colors);
                let made = made.clamp(*range.start(), *range.end());
                count = Some((made, range));
                let text = format!("Make {made} {kind}bands");
                let how = if area {
                    let (min, max) = (layer.min(), layer.max());
                    let style = &state.pad.style;
                    let round = style.ramp_round.unwrap_or(Round::Series);
                    let interval = (style.ramp_interval)
                        .unwrap_or_else(|| vale_terrain::default_interval(min, max));
                    let balance = style.ramp_balance.unwrap_or(START_BALANCE);
                    let span = max - min;
                    spacing = Some((round, interval, span / 100_000.0..=span, balance));
                    RampApply::Area {
                        count: made,
                        round,
                        interval,
                        balance,
                    }
                } else {
                    RampApply::Make(made)
                };
                (text, RampChoice::Apply(how))
            } else if colors == bands {
                (APPLY_RAMP.to_owned(), RampChoice::Apply(RampApply::Fit))
            } else {
                let text = format!("Fit to {bands} {kind}bands");
                (text, RampChoice::Apply(RampApply::Fit))
            };
            (button, split, part)
        }
        RampUser::Classify(_) => ((USE_RAMP.to_owned(), RampChoice::Use), false, Part::All),
    };
    let raster = matches!(user, RampUser::Raster(_));
    // A built-in ramp does not change.
    let other = if !built_in {
        Some((EDIT_RAMP, RampChoice::Edit))
    } else if labeled {
        Some((VIEW_LABELS, RampChoice::Labels))
    } else {
        None
    };
    let name = &ramp.name;
    let text = format!("{name} ({colors} colors)");
    let row_height = panel_row() + 8.0;
    let choices = u8::from(split)
        + u8::from(scoped)
        + u8::from(raster)
        + u8::from(count.is_some())
        + u8::from(spacing.is_some());
    let choice = f32::from(choices) * row_height;
    let font = theme::body();
    let wrap = CARD_WIDTH - 2.0 * CARD_PAD;
    let text = ctx.fonts_mut(|f| f.layout(text, font, theme::mute(), wrap));
    let rows = 1
        + usize::from(other.is_some())
        + usize::from(count.is_some())
        + usize::from(spacing.is_some());
    // The slider of the balance has the names of its ends below it.
    let balance = match spacing {
        Some(_) => panel_row() + widgets::TICK_NAMES,
        None => 0.0,
    };
    let guess = text.size().y + 12.0 + choice + rows as f32 * panel_row() + balance;
    let size = state.pad.style.ramp_height.unwrap_or(guess) + 2.0 * CARD_PAD;
    let at = pos2(row.left() + 40.0, row.center().y);
    let (rect, origin) = place(room, panel, at, row, size);
    // The card scrolls only if what it shows does not fit on the screen.
    let fits = rect.height() >= size - 0.5;
    let touched = ctx
        .input(|i| i.pointer.interact_pos())
        .and_then(|pos| ctx.layer_id_at(pos));
    let on_keypad = [BAND_COUNT, INTERVAL]
        .iter()
        .any(|n| touched == Some(super::number::keypad_layer(n)));
    if pressed_outside(ctx, rect, row) && !on_keypad {
        state.pad.style.ramp = None;
        return;
    }
    state.pad.style.ramp_card = Some(rect);
    let mut chosen = None;
    let mut new_part = None;
    let mut new_all = None;
    let mut new_count = None;
    let mut new_new = None;
    let mut new_area = None;
    let mut new_round = None;
    let mut new_interval = None;
    let mut new_balance = None;
    let mut measured = None;
    let radius = theme::CARD_RADIUS.into();
    let key = "pad-ramp";
    let backdrop = state.globe.backdrop();
    // The card grows from the edge next to its row.
    let order = Order::Foreground;
    widgets::card_from(ctx, backdrop, key, rect, order, radius, origin, |ui| {
        let inner = rect.shrink(CARD_PAD);
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        let scroll = egui::ScrollArea::vertical()
            .id_salt("pad-ramp-scroll")
            .vscroll(!fits)
            .max_height(inner.height())
            .auto_shrink([false, true]);
        let shown = scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let (place, _) = ui.allocate_exact_size(text.size(), Sense::hover());
            ui.painter().galley(place.min, text, theme::mute());
            ui.add_space(12.0);
            if scoped {
                let (row, _) =
                    ui.allocate_exact_size(vec2(inner.width(), panel_row()), Sense::hover());
                let field = Rect::from_center_size(row.center(), vec2(row.width(), TOUCH));
                let active = Some(usize::from(all));
                let enabled = |i: usize| i == 1 || known.is_some();
                let picked =
                    widgets::segmented_at(ui, controls, field, &SCOPE_NAMES, active, enabled);
                new_all = picked.map(|i| i == 1);
                ui.add_space(8.0);
            }
            if split {
                let active = PARTS.iter().position(|p| *p == part);
                let picked = widgets::choice_row(ui, controls, RAMP_PART, &PART_NAMES, active);
                new_part = picked.map(|i| PARTS[i]);
                ui.add_space(8.0);
            }
            if raster {
                let active = Some(usize::from(new_stops));
                let picked = widgets::choice_row(ui, controls, STOPS, &STOP_NAMES, active);
                new_new = picked.map(|i| i == 1);
                ui.add_space(8.0);
            }
            if let Some((made, range)) = &count {
                let range = *range.start() as f64..=*range.end() as f64;
                new_count = Number::new(BAND_COUNT, *made as f64, range)
                    .step(1.0)
                    .enabled(!none)
                    .stepper(ui, controls)
                    .map(|v| v.round() as usize);
                let active = Some(usize::from(area));
                let picked = widgets::choice_row(ui, controls, SPACING, &SPACING_NAMES, active);
                new_area = picked.map(|i| i == 1);
                ui.add_space(8.0);
            }
            if let Some((round, interval, range, balance)) = &spacing {
                let active = ROUNDS.iter().position(|r| r == round);
                let picked = widgets::choice_row(ui, controls, ROUND_TO, &ROUND_NAMES, active);
                new_round = picked.map(|i| ROUNDS[i]);
                ui.add_space(8.0);
                new_interval = Number::new(INTERVAL, *interval, range.clone())
                    .nice()
                    .unit(unit.as_deref().unwrap_or(""))
                    .enabled(!none)
                    .stepper(ui, controls)
                    .filter(|v| *v > 0.0);
                new_balance = Number::new(BALANCE, *balance, 0.0..=1.0)
                    .step(0.05)
                    .ticks(&BALANCE_ENDS)
                    .no_field()
                    .enabled(!none)
                    .slider(ui, controls);
            }
            let (name, choice) = &button;
            let on = !(none && matches!(choice, RampChoice::Apply(_)));
            if widgets::button_row_in(ui, controls, name, on, theme::accent()).clicked() {
                chosen = Some(*choice);
            }
            if let Some((name, choice)) = other
                && widgets::button_row_in(ui, controls, name, true, theme::text_color()).clicked()
            {
                chosen = Some(choice);
            }
        });
        measured = Some(shown.content_size.y);
    });
    // The card follows the height of what it shows.
    if let Some(height) = measured {
        let style = &mut state.pad.style;
        if style.ramp_height.is_none_or(|h| (h - height).abs() > 0.5) {
            style.ramp_height = Some(height);
            ctx.request_repaint();
        }
    }
    if new_part.is_some() {
        state.pad.style.ramp_part = new_part;
    }
    if new_all.is_some() {
        state.pad.style.ramp_all = new_all;
    }
    if new_count.is_some() {
        state.pad.style.ramp_count = new_count;
    }
    if new_new.is_some() {
        state.pad.style.ramp_new = new_new;
    }
    if new_area.is_some() {
        state.pad.style.ramp_area = new_area;
    }
    if new_round.is_some() {
        state.pad.style.ramp_round = new_round;
    }
    if new_interval.is_some() {
        state.pad.style.ramp_interval = new_interval;
    }
    if new_balance.is_some() {
        state.pad.style.ramp_balance = new_balance;
    }
    let Some(chosen) = chosen else {
        return;
    };
    state.pad.style.ramp = None;
    let result = match (chosen, user) {
        (RampChoice::Apply(how), RampUser::Raster(id)) => {
            state.apply_ramp(id, index, how, part, window.as_ref())
        }
        (RampChoice::Apply(_), RampUser::Classify(_)) => Ok(()),
        (RampChoice::Use, RampUser::Classify(id)) => {
            super::classify::use_ramp(state, id, index);
            state.pad.page = Some(Page::Classify);
            Ok(())
        }
        (RampChoice::Use, RampUser::Raster(_)) => Ok(()),
        (RampChoice::Edit, _) => {
            open_editor(state, user.raster(), RampSource::Edit(index));
            Ok(())
        }
        // Only the desktop menu reverses and deletes.
        (RampChoice::Reverse | RampChoice::Delete, _) => Ok(()),
        (RampChoice::Labels, _) => {
            state.pad.page = Some(Page::RampLabels(index));
            Ok(())
        }
        (RampChoice::Duplicate, _) => {
            open_editor(state, user.raster(), RampSource::Copy(index));
            Ok(())
        }
    };
    if let Err(text) = result {
        state.ramp_note = Some(crate::ui::Note::new(text, true, user.raster()));
    }
}

/// The page of the labels of the colors of ramp `index`: a row for each
/// color, with its color and its label. The label of a custom ramp is a
/// field, and the label of a built-in ramp is text.
pub fn labels_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, index: usize) {
    let Some(ramp) = state.ramps.list().get(index).cloned() else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    note(ui, LABELS_HINT);
    ui.add_space(4.0);
    // The field of a row takes the touches at the right of the swatch.
    let trailing = ui.available_width() + 8.0 - widgets::FORM_LABEL;
    let rows: Vec<list::Row<usize>> = (0..ramp.colors.len())
        .map(|i| list::Row {
            trailing,
            ..list::Row::new(i, format!("Color {}", i + 1))
        })
        .collect();
    let mut typed = None;
    let mut list = list::ListState::default();
    let spec = list::Spec::default();
    list::show(
        ui,
        controls,
        &mut list,
        spec,
        &rows,
        |ui, controls, cell, i| {
            let rect = cell.rect;
            let swatch =
                Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(32.0, 24.0));
            let color = ramp.colors[i];
            let fill = egui::Color32::from_rgb(color[0], color[1], color[2]);
            cell.painter.rect_filled(swatch, theme::SMALL_RADIUS, fill);
            let field = Rect::from_min_max(
                pos2(
                    rect.left() + widgets::FORM_LABEL,
                    rect.center().y - TOUCH / 2.0,
                ),
                pos2(rect.right(), rect.center().y + TOUCH / 2.0),
            );
            let label = &ramp.labels[i];
            if ramp.built_in {
                let at = pos2(field.left() + 12.0, field.center().y);
                let (font, color) = (theme::body(), theme::text_color());
                cell.painter
                    .text(at, Align2::LEFT_CENTER, label, font, color);
                return None;
            }
            let name = format!("Label {}", i + 1);
            let mut text = label.clone();
            let font = theme::body();
            let edit = ui.push_id(("ramp-label", i), |ui| {
                widgets::field_at(ui, controls, field, &name, None, &mut text, true, font)
            });
            if edit.inner.changed() {
                typed = Some((i, text));
            }
            None
        },
    );
    if let Some((i, text)) = typed
        && let Err(e) = state.ramps.set_label(index, i, &text)
    {
        state.ramp_note = Some(crate::ui::Note::new(e.to_string(), true, None));
    }
}

/// The field of the value of a stop. The stop moves when the typed text is
/// a number.
fn value_field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    bands: &mut Bands,
    index: usize,
    unit: &str,
) {
    let span = bands.max() - bands.min();
    let shown = world::value_text(bands.stops()[index].value, span, "");
    let valid = |text: &str| parse_value(text).is_some();
    let keys = widgets::Keys::Number;
    let typed = widgets::key_field(ui, controls, STOP_VALUE, "Value", unit, &shown, keys, valid);
    if let Some(value) = typed.as_deref().and_then(parse_value) {
        bands.move_to(index, value);
    }
}

/// A number as the user types it, with or without the separators of the
/// thousands, and with a hyphen or a minus sign.
pub fn parse_value(text: &str) -> Option<f64> {
    let clean: String = text
        .trim()
        .chars()
        .filter(|c| *c != ',' && *c != ' ')
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    clean.parse().ok().filter(|v: &f64| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_value_can_have_separators_and_a_minus_sign() {
        assert_eq!(parse_value("1,800"), Some(1800.0));
        assert_eq!(parse_value(" \u{2212}1,000 "), Some(-1000.0));
        assert_eq!(parse_value("-3.5"), Some(-3.5));
        assert_eq!(parse_value("abc"), None);
        assert_eq!(parse_value("inf"), None);
    }

    #[test]
    fn a_hex_code_gives_its_color() {
        use super::widgets::{hex_text, parse_hex};
        assert_eq!(parse_hex("#1A2b3C", false), Some([0x1a, 0x2b, 0x3c, 255]));
        assert_eq!(parse_hex(" ff0000 ", false), Some([255, 0, 0, 255]));
        assert_eq!(parse_hex("ff00", true), None);
        assert_eq!(parse_hex("gg0000", true), None);
        assert_eq!(parse_hex("ÿÿÿ", true), None);
        assert_eq!(hex_text([1, 171, 255, 255]), "01ABFF");
        // Eight digits give the alpha, if the picker has an opacity strip.
        assert_eq!(parse_hex("ff000080", true), Some([255, 0, 0, 0x80]));
        assert_eq!(parse_hex("ff0000", true), Some([255, 0, 0, 255]));
        assert_eq!(parse_hex("ff000080", false), None);
        assert_eq!(hex_text([255, 0, 0, 0x80]), "FF000080");
    }
}
