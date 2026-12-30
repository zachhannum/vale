//! The style panel of the desktop: the display and the color stops of a
//! raster layer.

use eframe::egui;
use vale_store::{Hillshade, LayerId, Raster, RasterDisplay, RasterId, Smoothing};
use vale_terrain::{Bands, Rgb, StopLine};

use super::gradient::{self, DESKTOP};
use super::pad::raster::RampChoice;
use super::{Action, AppState, LayerRef, RampApply, number, pad, style_editor};
use crate::globe::preview::{LAKE_KM2_RANGE, Preview, RiverStyle};
use crate::ramps::Ramps;
use crate::world;

/// The range of the factor of the width of a river line.
pub const RIVER_WIDTH: std::ops::RangeInclusive<f32> = 0.05..=4.0;

/// The most height of the list of the stops.
const STOP_LIST: f32 = 240.0;

/// The button of the tool bar that opens the panel.
pub const PANEL: &str = "Layer style";

/// The number of the values of a range that a stop can land on when you
/// add or drag it. A stop of a height lands on a multiple of 10 meters.
pub const SNAPS: f64 = 1200.0;

/// The place of a value on the bar, from 0 at the lowest to 1 at the
/// highest. With a sea split, each side of sea level has a square root
/// scale, so the stops near sea level have room. With no sea split, the
/// scale is linear.
pub fn bar_fraction(bands: &Bands, value: f64) -> f64 {
    let (min, max) = (bands.min(), bands.max());
    if bands.sea().is_none() {
        return ((value - min) / (max - min)).clamp(0.0, 1.0);
    }
    let side = if value < 0.0 {
        -(value / min).sqrt()
    } else {
        (value / max).sqrt()
    };
    0.5 + 0.5 * side.clamp(-1.0, 1.0)
}

/// The value at a place on the bar. The inverse of `bar_fraction`.
pub fn bar_value(bands: &Bands, fraction: f64) -> f64 {
    let (min, max) = (bands.min(), bands.max());
    let fraction = fraction.clamp(0.0, 1.0);
    if bands.sea().is_none() {
        return min + fraction * (max - min);
    }
    let side = fraction * 2.0 - 1.0;
    let range = if side < 0.0 { min } else { max };
    side * side * range
}

fn color32(c: Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// The color of a value in the Grey display.
fn grey(bands: &Bands, value: f64) -> egui::Color32 {
    let level = (u32::from(bands.level(value)) * 255 / 65535) as u8;
    egui::Color32::from_gray(level)
}

/// The color of a value in a band in a display.
pub fn band_color_at(
    bands: &Bands,
    band: &vale_terrain::Band,
    display: RasterDisplay,
    value: f64,
) -> egui::Color32 {
    let value = value.clamp(band.min, band.max);
    match display {
        RasterDisplay::Bands => color32(band.color),
        RasterDisplay::Gradient => color32(band.gradient_at(value)),
        RasterDisplay::Grey => grey(bands, value),
    }
}

/// The names of the displays, in the order of `RasterDisplay::ALL`.
/// The name of a blend mode in the panels.
pub fn blend_label(mode: vale_store::BlendMode) -> &'static str {
    use vale_store::BlendMode as B;
    match mode {
        B::Normal => "Normal",
        B::Multiply => "Multiply",
        B::Screen => "Screen",
        B::Overlay => "Overlay",
        B::Darken => "Darken",
        B::Lighten => "Lighten",
        B::ColorDodge => "Color dodge",
        B::ColorBurn => "Color burn",
        B::HardLight => "Hard light",
        B::SoftLight => "Soft light",
        B::Difference => "Difference",
        B::Exclusion => "Exclusion",
    }
}

pub const DISPLAYS: [&str; 3] = ["Bands", "Gradient", "Grey"];

/// The name of a display.
pub fn display_name(display: RasterDisplay) -> &'static str {
    let index = RasterDisplay::ALL.iter().position(|d| *d == display);
    DISPLAYS[index.unwrap_or(0)]
}

/// The menu that makes a copy of the style of a layer in a map or a map
/// style the globe style.
fn copy_style_menu(ui: &mut egui::Ui, state: &mut AppState, layer: LayerId) {
    use crate::document::Target;
    use pad::copy_style::{MAP_STYLES, MAPS, TITLE};
    let atlas = &state.doc.project.atlas;
    let maps: Vec<_> = (atlas.maps.iter())
        .map(|m| (Target::Map(m.id), m.name.clone()))
        .collect();
    let styles: Vec<_> = (atlas.map_styles.iter())
        .map(|s| (Target::Style(s.id), s.name.clone()))
        .collect();
    ui.menu_button(TITLE, |ui| {
        for (heading, rows) in [(MAPS, maps), (MAP_STYLES, styles)] {
            if rows.is_empty() {
                continue;
            }
            ui.label(heading);
            for (target, name) in rows {
                let differs = state.differs_from_globe(target, layer);
                if ui.add_enabled(differs, egui::Button::new(name)).clicked() {
                    state.copy_to_globe_style(target, layer);
                    ui.close();
                }
            }
        }
    });
}

/// The name and the rules of the style of a vector layer.
fn vector_style(ui: &mut egui::Ui, state: &mut AppState, id: LayerId) {
    let Some(layer) = state.doc.layer(id) else {
        return;
    };
    let Some(kind) = layer.geometry() else {
        return;
    };
    ui.heading(&layer.name);
    if ui.button(super::table::OPEN_TABLE).clicked() {
        state.open_table(id);
    }
    copy_style_menu(ui, state, id);
    let Some(layer) = state.doc.layer(id) else {
        return;
    };
    let fields = layer.fields.clone();
    ui.label(pad::rules::STYLE);
    let masks = pad::rules::mask_choices(&state.doc, id).all();
    let symbols = state.doc.symbols().clone();
    state.open_ramps();
    let ramps = state.ramps.list().to_vec();
    let help = super::expr_help::ExprHelp::for_layer(state, id);
    let rules = (state.doc.entry(id)).map_or(Vec::new(), |e| e.style.style.rules.clone());
    let counts = style_editor::filter_counts(state, id, &rules);
    let current = vale_style::scale_denominator(
        state.doc.project.world.radius_km * 1000.0 / state.globe.radius(),
    );
    let Some(entry) = state.doc.entry_mut(id) else {
        return;
    };
    let style = &mut entry.style;
    let mut library = style_editor::Library {
        symbols: &symbols,
        note: state.symbol_note.as_ref(),
        actions: &mut state.actions,
        help: &help,
        counts: &counts,
    };
    let scroll = egui::ScrollArea::vertical();
    let (changed, request) = scroll
        .show(ui, |ui| {
            let mut changed = style_editor::rules(ui, id, style, kind, &fields, &mut library);
            if kind != vale_store::GeometryKind::Point {
                ui.add_space(4.0);
                changed |= style_editor::mask_rows(ui, id, &mut style.style.mask, &masks);
            }
            ui.add_space(4.0);
            changed |=
                style_editor::reference_scale_row(ui, id, &mut style.reference_scale, current);
            (
                changed,
                style_editor::classify(
                    ui,
                    id,
                    &fields,
                    &ramps,
                    &mut library,
                    kind == vale_store::GeometryKind::Polygon,
                ),
            )
        })
        .inner;
    if changed {
        state.touch();
    }
    if let Some(request) = request {
        pad::classify::apply(state, id, &request);
    }
}

/// The selected color stop of a raster layer.
pub fn selected(preview: &Preview, id: Option<RasterId>) -> Option<usize> {
    let (of, index) = preview.selected?;
    (Some(of) == id).then_some(index)
}

pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    if !state.globe.preview.panel {
        return;
    }
    egui::Panel::right("elevation")
        .default_size(210.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| body(ui, state));
        });
}

/// The content of the panel.
fn body(ui: &mut egui::Ui, state: &mut AppState) {
    if let Some(id) = state.selected_vector() {
        vector_style(ui, state, id);
        return;
    }
    let raster = state.panel_raster().cloned();
    let layer = raster.as_ref().map(|raster| LayerRef::Raster(raster.id));
    let layer = layer.and_then(|layer| state.layer_of(layer));
    let name = layer.map_or(PANEL.to_string(), |layer| layer.name.clone());
    let layer = layer.map(|layer| layer.id);
    ui.heading(name);
    let Some(raster) = raster else {
        let mut preview = state.globe.preview;
        let (bands, unit) = (&mut state.globe.map.bands, super::HEIGHT_UNIT);
        ui.checkbox(&mut preview.rivers, pad::raster::RIVERS);
        let on = preview.rivers;
        river_style(ui, &mut preview, on);
        river_width(ui, &mut preview, on);
        river_opacity(ui, &mut preview, on);
        lake_size(ui, &mut preview, on);
        display_choice(ui, &mut preview.display);
        ui.separator();
        let mut chosen = selected(&preview, None);
        gradient::editor(
            ui,
            None,
            &DESKTOP,
            bands,
            &mut chosen,
            preview.display,
            unit,
        );
        stop_list(ui, bands, &mut chosen, unit);
        selected_stop(ui, bands, &mut chosen, unit);
        state.globe.preview = preview;
        return;
    };
    let id = raster.id;
    let height = super::is_height(&raster);
    ui.horizontal(|ui| {
        ui.label("Unit");
        if height {
            ui.label(&raster.unit);
            return;
        }
        let mut unit = raster.unit.clone();
        let field = ui.add(egui::TextEdit::singleline(&mut unit).desired_width(80.0));
        field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, UNIT));
        if field.changed() {
            state.set_raster_unit(id, &unit);
        }
    });
    if height {
        pad::height_range::desktop(ui, state, id);
        pad::rock::desktop(ui, state, id);
        rivers(ui, state, &raster);
    }
    ui.separator();
    ui.label("Style");
    let mut display = raster.display;
    if display_choice(ui, &mut display) {
        state.set_raster_display(id, display);
    }
    smoothing(ui, state, &raster);
    let mut lines = raster.lines;
    if ui.checkbox(&mut lines, pad::raster::BAND_LINES).changed() {
        state.set_raster_lines(id, lines);
    }
    if height {
        hillshade(ui, state, &raster);
    }
    let unit = raster.unit.clone();
    let globe = &mut state.globe;
    let mut chosen = selected(&globe.preview, Some(id));
    if let Some(bands) = globe.bands_mut(id) {
        gradient::editor(ui, None, &DESKTOP, bands, &mut chosen, display, &unit);
        stop_list(ui, bands, &mut chosen, &unit);
        selected_stop(ui, bands, &mut chosen, &unit);
        if reset_button(ui, bands, height) {
            chosen = None;
        }
    }
    globe.preview.selected = chosen.map(|index| (id, index));
    ui.menu_button(pad::raster::COLOR_RAMPS, |ui| {
        let import = ui.button(pad::raster::IMPORT_RAMP);
        if import
            .on_hover_text(pad::raster::IMPORT_RAMP_HINT)
            .clicked()
        {
            state.actions.push(Action::ImportRampDialog(Some(id)));
            ui.close();
        }
        if ui.button(pad::raster::NEW_RAMP).clicked() {
            state
                .actions
                .push(Action::NewRamp(Some(id), super::RampSource::Blank));
            ui.close();
        }
        if ui.button(pad::raster::SAVE_AS_RAMP).clicked() {
            state
                .actions
                .push(Action::NewRamp(Some(id), super::RampSource::Bands(id)));
            ui.close();
        }
        ui.separator();
        ramp_menus(ui, state, id);
    });
    if let Some(layer) = layer {
        copy_style_menu(ui, state, layer);
    }
    if let Some(note) = state.ramp_note.as_ref().filter(|n| n.layer == Some(id)) {
        let color = if note.warning {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().weak_text_color()
        };
        ui.label(egui::RichText::new(&note.text).color(color));
    }
}

/// One menu for each color ramp, with the ways to apply it, its reverse,
/// and its delete.
fn ramp_menus(ui: &mut egui::Ui, state: &mut AppState, id: RasterId) {
    state.open_ramps();
    let Some(layer) = state.globe.bands_mut(id).map(|b| b.clone()) else {
        return;
    };
    let split = layer.sea().is_some();
    let unit = match state.doc.project.raster(id).map(|r| r.unit.as_str()) {
        Some("") | None => String::new(),
        Some(unit) => format!(" {unit}"),
    };
    let mut chosen = None;
    let mut labeled = None;
    let mut renamed = None;
    for (index, ramp) in state.ramps.list().iter().enumerate() {
        let colors = ramp.colors.len();
        // The part that the user chose stays in the memory of egui.
        let key = egui::Id::new(("ramp-part", id, index));
        let picked: Option<usize> = ui.data(|d| d.get_temp(key));
        let part = picked.map_or(layer.ramp_part(&ramp.colors()), |i| pad::raster::PARTS[i]);
        let (bands, kind) = pad::raster::ramp_fit(&layer, part);
        // The number of bands of "Make" also stays in the memory of egui.
        let count_key = egui::Id::new(("ramp-count", id, index));
        let range = pad::raster::make_range(&layer, part, 0..layer.colors().len());
        let made: usize = ui.data(|d| d.get_temp(count_key)).unwrap_or(colors);
        let mut made = made.clamp(*range.start(), *range.end());
        // So does the choice of new stops.
        let new_key = egui::Id::new(("ramp-new", id, index));
        let new_stops: bool = ui.data(|d| d.get_temp(new_key)).unwrap_or(false);
        // So do the spacing, the rounding, and the interval.
        let area_key = egui::Id::new(("ramp-area", id, index));
        let area: bool = ui.data(|d| d.get_temp(area_key)).unwrap_or(false);
        let round_key = egui::Id::new(("ramp-round", id, index));
        let round: usize = ui.data(|d| d.get_temp(round_key)).unwrap_or(0);
        let interval_key = egui::Id::new(("ramp-interval", id, index));
        let balance_key = egui::Id::new(("ramp-balance", id, index));
        let mut balance: f64 =
            (ui.data(|d| d.get_temp(balance_key))).unwrap_or(pad::raster::START_BALANCE);
        let mut interval: f64 = (ui.data(|d| d.get_temp(interval_key)))
            .unwrap_or_else(|| vale_terrain::default_interval(layer.min(), layer.max()));
        ui.menu_button(format!("{} ({colors})", ramp.name), |ui| {
            if split {
                ui.horizontal(|ui| {
                    ui.label(pad::raster::RAMP_PART);
                    for (i, name) in pad::raster::PART_NAMES.iter().enumerate() {
                        let on = pad::raster::PARTS[i] == part;
                        if ui.selectable_label(on, *name).clicked() {
                            ui.data_mut(|d| d.insert_temp(key, i));
                        }
                    }
                });
                ui.separator();
            }
            if !ramp.built_in {
                if let Some(text) = name_field(ui, &state.ramps, index, &ramp.name) {
                    renamed = Some((index, text));
                }
                ui.separator();
            }
            let mut choose = |ui: &mut egui::Ui, text: &str, choice: RampChoice| {
                if ui.button(text).clicked() {
                    chosen = Some((index, part, choice));
                    ui.close();
                }
            };
            ui.horizontal(|ui| {
                ui.label(pad::raster::STOPS);
                for (i, name) in pad::raster::STOP_NAMES.iter().enumerate() {
                    if ui.selectable_label(new_stops == (i == 1), *name).clicked() {
                        ui.data_mut(|d| d.insert_temp(new_key, i == 1));
                    }
                }
            });
            if new_stops {
                ui.horizontal(|ui| {
                    ui.label(pad::raster::BAND_COUNT);
                    let drag = egui::DragValue::new(&mut made).range(range.clone());
                    if ui.add(drag).changed() {
                        ui.data_mut(|d| d.insert_temp(count_key, made));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(pad::raster::SPACING);
                    for (i, name) in pad::raster::SPACING_NAMES.iter().enumerate() {
                        if ui.selectable_label(area == (i == 1), *name).clicked() {
                            ui.data_mut(|d| d.insert_temp(area_key, i == 1));
                        }
                    }
                });
                let how = if area {
                    ui.horizontal(|ui| {
                        ui.label(pad::raster::ROUND_TO);
                        for (i, name) in pad::raster::ROUND_NAMES.iter().enumerate() {
                            if ui.selectable_label(round == i, *name).clicked() {
                                ui.data_mut(|d| d.insert_temp(round_key, i));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(pad::raster::INTERVAL);
                        let span = layer.max() - layer.min();
                        let drag = egui::DragValue::new(&mut interval)
                            .range(span / 100_000.0..=span)
                            .suffix(&unit);
                        if ui.add(drag).changed() && interval > 0.0 {
                            ui.data_mut(|d| d.insert_temp(interval_key, interval));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(pad::raster::BALANCE);
                        ui.label(pad::raster::SPACING_NAMES[0]);
                        let slider = egui::Slider::new(&mut balance, 0.0..=1.0).show_value(false);
                        if ui.add(slider).changed() {
                            ui.data_mut(|d| d.insert_temp(balance_key, balance));
                        }
                        ui.label(pad::raster::SPACING_NAMES[1]);
                    });
                    RampApply::Area {
                        count: made,
                        round: pad::raster::ROUNDS[round.min(1)],
                        interval,
                        balance,
                    }
                } else {
                    RampApply::Make(made)
                };
                let fresh = format!("Make {made} {kind}bands");
                choose(ui, &fresh, RampChoice::Apply(how));
            } else if colors == bands {
                choose(
                    ui,
                    pad::raster::APPLY_RAMP,
                    RampChoice::Apply(RampApply::Fit),
                );
            } else {
                let fit = format!("Fit to {bands} {kind}bands");
                choose(ui, &fit, RampChoice::Apply(RampApply::Fit));
            }
            ui.separator();
            choose(ui, pad::raster::DUPLICATE_RAMP, RampChoice::Duplicate);
            if !ramp.built_in {
                choose(ui, pad::raster::EDIT_RAMP, RampChoice::Edit);
                choose(ui, pad::raster::DELETE_RAMP, RampChoice::Delete);
            }
            if !ramp.built_in || ramp.labels.iter().any(|l| !l.is_empty()) {
                ui.separator();
                ui.label(pad::raster::LABELS);
                for (i, (c, label)) in ramp.colors.iter().zip(&ramp.labels).enumerate() {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(24.0, 16.0), egui::Sense::hover());
                        let fill = egui::Color32::from_rgb(c[0], c[1], c[2]);
                        ui.painter().rect_filled(rect, 2.0, fill);
                        if ramp.built_in {
                            ui.label(label);
                        } else {
                            let mut text = label.clone();
                            let edit = egui::TextEdit::singleline(&mut text).desired_width(120.0);
                            if ui.add(edit).changed() {
                                labeled = Some((index, i, text));
                            }
                        }
                    });
                }
            }
        });
    }
    if let Some((index, color, text)) = labeled
        && let Err(e) = state.ramps.set_label(index, color, &text)
    {
        state.ramp_note = Some(super::Note::new(e.to_string(), true, Some(id)));
    }
    if let Some((index, text)) = renamed
        && let Err(e) = state.ramps.rename(index, &text)
    {
        state.ramp_note = Some(super::Note::new(e.to_string(), true, Some(id)));
    }
    let Some((index, part, choice)) = chosen else {
        return;
    };
    let result = match choice {
        RampChoice::Apply(how) => state.apply_ramp(id, index, how, part, None),
        RampChoice::Reverse => state.ramps.reverse(index).map_err(|e| e.to_string()),
        RampChoice::Delete => state.ramps.remove(index).map_err(|e| e.to_string()),
        RampChoice::Duplicate => {
            let source = super::RampSource::Copy(index);
            state.actions.push(Action::NewRamp(Some(id), source));
            Ok(())
        }
        RampChoice::Edit => {
            let source = super::RampSource::Edit(index);
            state.actions.push(Action::NewRamp(Some(id), source));
            Ok(())
        }
        RampChoice::Labels | RampChoice::Use => Ok(()),
    };
    if let Err(text) = result {
        state.ramp_note = Some(super::Note::new(text, true, Some(id)));
    }
}

/// The name field of custom ramp `index` in its menu. A blank or taken name
/// gets the warning color. Returns the new name when the field loses the
/// focus.
fn name_field(ui: &mut egui::Ui, ramps: &Ramps, index: usize, name: &str) -> Option<String> {
    // The text that the user types stays in the memory of egui.
    let key = egui::Id::new(("ramp-name", index));
    let mut text: String = ui
        .data(|d| d.get_temp(key))
        .unwrap_or_else(|| name.to_owned());
    let valid = ramps.can_rename(index, &text);
    ui.horizontal(|ui| {
        let label = ui.label(pad::ramp_editor::RAMP_NAME);
        let mut edit = egui::TextEdit::singleline(&mut text).desired_width(140.0);
        if !valid {
            edit = edit.text_color(ui.visuals().warn_fg_color);
        }
        let field = ui.add(edit).labelled_by(label.id);
        if field.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(key));
            return (valid && text.trim() != name).then_some(text);
        }
        if field.has_focus() {
            ui.data_mut(|d| d.insert_temp(key, text.clone()));
        } else {
            // A menu that closes during a rename drops the text.
            ui.data_mut(|d| d.remove::<String>(key));
        }
        None
    })
    .inner
}

/// The name of the unit field.
pub const UNIT: &str = "Unit";

/// The switch of the rivers of a height layer, the style, the width, and the
/// opacity of all rivers, and the size of the smallest lake.
fn rivers(ui: &mut egui::Ui, state: &mut AppState, raster: &Raster) {
    let mut on = raster.rivers;
    if ui.checkbox(&mut on, pad::raster::RIVERS).changed() {
        state.set_raster_rivers(raster.id, on);
    }
    river_style(ui, &mut state.globe.preview, on);
    river_width(ui, &mut state.globe.preview, on);
    river_opacity(ui, &mut state.globe.preview, on);
    lake_size(ui, &mut state.globe.preview, on);
}

/// The choice of the style of the rivers.
fn river_style(ui: &mut egui::Ui, preview: &mut Preview, enabled: bool) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            ui.label(pad::raster::RIVER_STYLE);
            for style in RiverStyle::ALL {
                ui.selectable_value(&mut preview.river_style, style, style.name());
            }
        });
    });
}

/// The slider of the width of the rivers.
fn river_width(ui: &mut egui::Ui, preview: &mut Preview, enabled: bool) {
    let enabled = enabled && preview.river_style == RiverStyle::Lines;
    number::slider(
        pad::raster::RIVER_WIDTH,
        &mut preview.river_width,
        RIVER_WIDTH,
    )
    .log()
    .enabled(enabled)
    .show(ui);
}

/// The slider of the opacity of the rivers and the lakes.
fn river_opacity(ui: &mut egui::Ui, preview: &mut Preview, enabled: bool) {
    number::slider(
        pad::raster::RIVER_OPACITY,
        &mut preview.river_opacity,
        0.0..=1.0,
    )
    .percent()
    .enabled(enabled)
    .show(ui);
}

/// The slider of the area of the smallest lake.
fn lake_size(ui: &mut egui::Ui, preview: &mut Preview, enabled: bool) {
    let range = LAKE_KM2_RANGE;
    number::slider(pad::raster::SMALLEST_LAKE, &mut preview.lake_km2, range)
        .log()
        .suffix(" km²")
        .decimals(0)
        .enabled(enabled)
        .show(ui);
}

/// The switch of the smoothing of a raster layer and its minimum feature
/// size. A height layer has a size for the land, a size for the sea floor,
/// and the blend depth between them.
fn smoothing(ui: &mut egui::Ui, state: &mut AppState, raster: &Raster) {
    let mut smoothing = raster.smoothing;
    if ui
        .checkbox(&mut smoothing.on, pad::raster::SMOOTHING)
        .changed()
    {
        state.set_raster_smoothing(raster.id, smoothing.on);
    }
    let range = 0.0..=Smoothing::FEATURE_SIZE_MAX;
    let size = |name, size: &mut f32, ui: &mut egui::Ui| {
        number::slider(name, size, range.clone())
            .step(0.25)
            .suffix(" pt")
            .enabled(smoothing.on)
            .show(ui)
            .changed()
    };
    if !crate::ui::is_height(raster) {
        if size(pad::raster::FEATURE_SIZE, &mut smoothing.feature_size, ui) {
            state.set_raster_feature_size(raster.id, smoothing.feature_size);
        }
        return;
    }
    if size(pad::raster::LAND_SIZE, &mut smoothing.feature_size, ui) {
        state.set_raster_feature_size(raster.id, smoothing.feature_size);
    }
    if size(pad::raster::SEA_SIZE, &mut smoothing.sea_feature_size, ui) {
        state.set_raster_sea_feature_size(raster.id, smoothing.sea_feature_size);
    }
    let depth = number::stepper(pad::raster::BLEND_DEPTH, &mut smoothing.blend_depth)
        .range(0.0..=Smoothing::BLEND_DEPTH_MAX)
        .step(pad::raster::BLEND_DEPTH_STEP)
        .suffix(format!(" {}", raster.unit))
        .enabled(smoothing.on)
        .show(ui);
    if depth.changed() {
        state.set_raster_blend_depth(raster.id, smoothing.blend_depth);
    }
}

/// The switch of the hillshade of a height layer, its opacity, and its
/// highlights.
fn hillshade(ui: &mut egui::Ui, state: &mut AppState, raster: &Raster) {
    let mut hillshade = raster.hillshade;
    if ui
        .checkbox(&mut hillshade.on, pad::raster::HILLSHADE)
        .changed()
    {
        state.set_raster_hillshade(raster.id, hillshade.on);
    }
    let opacity = number::slider(
        pad::raster::HILLSHADE_OPACITY,
        &mut hillshade.opacity,
        0.0..=1.0,
    )
    .percent()
    .step(1.0)
    .enabled(hillshade.on)
    .show(ui);
    if opacity.changed() {
        state.set_raster_hillshade_opacity(raster.id, hillshade.opacity);
    }
    let highlights = egui::Checkbox::new(&mut hillshade.highlights, "Highlights");
    if ui.add_enabled(hillshade.on, highlights).changed() {
        state.set_raster_hillshade_highlights(raster.id, hillshade.highlights);
    }
    let azimuth = &mut hillshade.azimuth;
    let azimuth = number::slider(pad::raster::HILLSHADE_AZIMUTH, azimuth, 0.0..=360.0)
        .step(1.0)
        .suffix("\u{b0}")
        .enabled(hillshade.on)
        .show(ui);
    if azimuth.changed() {
        state.set_raster_hillshade_azimuth(raster.id, hillshade.azimuth);
    }
    let altitude = &mut hillshade.altitude;
    let altitude = number::slider(
        pad::raster::HILLSHADE_ALTITUDE,
        altitude,
        Hillshade::ALTITUDES,
    )
    .step(1.0)
    .suffix("\u{b0}")
    .enabled(hillshade.on)
    .show(ui);
    if altitude.changed() {
        state.set_raster_hillshade_altitude(raster.id, hillshade.altitude);
    }
    let relief = &mut hillshade.exaggeration;
    let relief = number::slider(
        pad::raster::HILLSHADE_RELIEF,
        relief,
        Hillshade::EXAGGERATIONS,
    )
    .log()
    .suffix("\u{d7}")
    .enabled(hillshade.on)
    .show(ui);
    if relief.changed() {
        state.set_raster_hillshade_exaggeration(raster.id, hillshade.exaggeration);
    }
    ui.add_enabled_ui(hillshade.on, |ui| {
        ui.horizontal(|ui| {
            if ui.color_edit_button_srgb(&mut hillshade.color).changed() {
                state.set_raster_hillshade_color(raster.id, hillshade.color);
            }
            ui.label(pad::raster::HILLSHADE_COLOR);
        });
    });
}

/// The button that puts back the default color stops. Its menu asks
/// first. Returns true after a reset.
fn reset_button(ui: &mut egui::Ui, bands: &mut Bands, height: bool) -> bool {
    let Some(default) = Bands::with_range(bands.min(), bands.max(), height) else {
        return false;
    };
    let changed = default != *bands;
    let mut reset = false;
    ui.add_enabled_ui(changed, |ui| {
        ui.menu_button(format!("{}…", pad::raster::RESET_STOPS), |ui| {
            ui.label("Reset to the default color stops? This cannot be undone.");
            if ui.button(pad::raster::RESET).clicked() {
                reset = true;
                ui.close();
            }
        });
    });
    if reset {
        *bands = default;
    }
    reset
}

/// The three displays as a row of buttons. Returns true if the user chose
/// another display.
fn display_choice(ui: &mut egui::Ui, display: &mut RasterDisplay) -> bool {
    let before = *display;
    ui.horizontal(|ui| {
        for (choice, name) in RasterDisplay::ALL.into_iter().zip(DISPLAYS) {
            ui.selectable_value(display, choice, name);
        }
    });
    *display != before
}

/// The name of the color button and of the value field of the selected
/// band.
pub const BAND_COLOR: &str = "Band color";
pub const BAND_VALUE: &str = "Lower edge";
/// The button that removes the stop at the lower edge of the selected band.
pub const REMOVE: &str = "Remove stop";

/// The list of the bands, with the highest band first. A row shows the
/// color of the band, the value of its lower edge, and the line at that
/// edge. A click on a row selects the band, and a second click clears the
/// selection.
fn stop_list(ui: &mut egui::Ui, bands: &Bands, selected: &mut Option<usize>, unit: &str) {
    let span = bands.max() - bands.min();
    let scroll = egui::ScrollArea::vertical()
        .id_salt("stop-list")
        .max_height(STOP_LIST);
    scroll.show(ui, |ui| {
        let stops = bands.stops();
        for (index, color) in bands.colors().iter().enumerate().rev() {
            ui.horizontal(|ui| {
                let (swatch, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(12.0), egui::Sense::hover());
                ui.painter().rect_filled(swatch, 2.0, color32(*color));
                let mut text = world::value_text(stops[index].value, span, unit);
                if bands.sea() == Some(index) {
                    text.push_str("  Sea level");
                }
                let on = *selected == Some(index);
                let row = ui.selectable_label(on, text);
                let name = gradient::band_row(index);
                row.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &name)
                });
                if row.clicked() {
                    *selected = (!on).then_some(index);
                }
                if let Some(line) = bands.line_color(index).filter(|_| stops[index].line.on) {
                    let (mark, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 12.0), egui::Sense::hover());
                    let width = stops[index].line.weight.clamp(1.0, 4.0);
                    let stroke = egui::Stroke::new(width, color32(line));
                    ui.painter().hline(mark.x_range(), mark.center().y, stroke);
                }
            });
        }
    });
}

/// The controls of the selected band, as on the card of a band: its name,
/// its color, the value of its lower edge, the line at that edge, and the
/// button that removes that stop. The lowest band has only its name and its
/// color.
fn selected_stop(ui: &mut egui::Ui, bands: &mut Bands, selected: &mut Option<usize>, unit: &str) {
    let span = bands.max() - bands.min();
    let Some(index) = selected.filter(|i| *i < bands.colors().len()) else {
        *selected = None;
        ui.weak(gradient::HINT);
        return;
    };
    let stop = bands.stops()[index];
    let fixed = bands.fixed(index);
    let lowest = index == 0;
    ui.horizontal(|ui| {
        let mut color = bands.colors()[index];
        let button = ui.color_edit_button_srgb(&mut color);
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, BAND_COLOR)
        });
        if button.changed() {
            bands.set_color(index, color);
        }
        let mut name = bands.name(index).to_owned();
        let edit = egui::TextEdit::singleline(&mut name)
            .hint_text("Name")
            .desired_width(120.0);
        let field = ui.add(edit);
        field.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, pad::raster::BAND_NAME)
        });
        if field.changed() {
            bands.set_name(index, &name);
        }
        if lowest {
            return;
        }
        if fixed {
            ui.label(world::value_text(stop.value, span, unit));
        } else if ui.button(REMOVE).clicked() && bands.remove(index) {
            *selected = None;
        }
    });
    if !lowest && !fixed && selected.is_some() {
        let mut value = stop.value;
        let step = 10f64.powf((span / 100.0).log10().floor());
        let field = number::stepper(BAND_VALUE, &mut value)
            .step(if step.is_finite() { step } else { 1.0 })
            .decimals(world::value_decimals(span))
            .suffix(format!(" {unit}"))
            .show(ui);
        if field.changed() {
            bands.move_to(index, value);
        }
    }
    if lowest || selected.is_none() {
        return;
    }
    let mut line = stop.line;
    ui.horizontal(|ui| {
        let mut changed = ui.checkbox(&mut line.on, pad::raster::LINE).changed();
        let weight = number::stepper(pad::raster::LINE_WEIGHT, &mut line.weight)
            .range(StopLine::WEIGHTS)
            .step(0.05)
            .suffix(" pt")
            .show(ui);
        changed |= weight.changed();
        if changed {
            bands.set_line(index, line);
        }
    });
    ui.horizontal(|ui| {
        let mut changed = ui
            .checkbox(&mut line.darker, pad::raster::FROM_FILL)
            .changed();
        if line.darker {
            let darken = number::slider(pad::raster::DARKEN, &mut line.darken, 0.0..=1.0)
                .percent()
                .step(1.0)
                .show(ui);
            changed |= darken.changed();
        } else {
            changed |= ui.color_edit_button_srgb(&mut line.color).changed();
        }
        if changed {
            bands.set_line(index, line);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_scale_has_an_inverse() {
        let height = Bands::default();
        assert_eq!(bar_fraction(&height, height.min()), 0.0);
        assert_eq!(bar_fraction(&height, 0.0), 0.5);
        assert_eq!(bar_fraction(&height, height.max()), 1.0);
        // The scale of a height has more room near sea level.
        assert!(bar_fraction(&height, 1500.0) > 0.5 + 0.5 * 1500.0 / 6000.0);
        for meters in [-5000.0, -200.0, 0.0, 10.0, 1500.0, 6000.0] {
            let back = bar_value(&height, bar_fraction(&height, meters));
            assert!((back - meters).abs() < 1e-6);
        }
    }

    #[test]
    fn a_range_with_no_sea_split_has_a_linear_bar() {
        let rain = Bands::with_range(0.0, 4000.0, false).unwrap();
        assert_eq!(rain.sea(), None);
        for (value, fraction) in [(0.0, 0.0), (1000.0, 0.25), (2000.0, 0.5), (4000.0, 1.0)] {
            assert_eq!(bar_fraction(&rain, value), fraction);
            assert_eq!(bar_value(&rain, fraction), value);
        }
        assert_eq!(bar_fraction(&rain, -5.0), 0.0);
    }
}
