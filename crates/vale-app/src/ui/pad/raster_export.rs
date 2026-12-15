//! The size and the value range of the export of a raster layer: the row of
//! the panel, the page that changes them, and the section of the desktop
//! panel.

use eframe::egui;
use vale_store::RasterId;

use super::Page;
use super::widgets::{self, Controls};
use crate::globe::export::{RasterExport, ValueRange};
use crate::ui::AppState;
use crate::ui::pad::height_range::range_text;

/// The row of the panel that opens the page, and the title of the page.
pub const SETTINGS: &str = "Export settings";
/// The names of the fields.
pub const WIDTH_FIELD: &str = "Export width";
pub const HEIGHT_FIELD: &str = "Export height";
pub const LOWEST_FIELD: &str = "Export lowest value";
pub const HIGHEST_FIELD: &str = "Export highest value";
/// The labels of the fields.
pub const WIDTH: &str = "Width";
pub const HEIGHT: &str = "Height";
pub const LOWEST: &str = "Lowest";
pub const HIGHEST: &str = "Highest";
/// The unit of the width and the height.
pub const PIXELS: &str = "px";
pub const RESET: &str = "Reset settings";

/// The edit of the export settings of a raster layer, as the user typed
/// them.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportEdit {
    pub id: RasterId,
    pub width: String,
    pub height: String,
    pub min: String,
    pub max: String,
    /// The settings when the edit started. After a change of the layer or of
    /// the settings, the fields start again from the settings.
    from: Current,
    /// The error text of the fields.
    pub error: Option<String>,
}

/// The settings of a layer, the size of its image, and its value range.
type Current = (RasterExport, (usize, usize), (f64, f64));

/// The settings of the layer: the size and the range of the image.
fn current(state: &AppState, id: RasterId) -> Option<Current> {
    let raster = state.doc.project.raster(id)?;
    let options = state.raster_export(id);
    let size = options.size_for(raster.face_size as usize);
    let range = match options.range {
        ValueRange::Custom(min, max) => (min, max),
        _ => (raster.value_min, raster.value_max),
    };
    Some((options, size, range))
}

impl ExportEdit {
    fn of(state: &AppState, id: RasterId) -> Option<ExportEdit> {
        let from = current(state, id)?;
        let (_, (width, height), (min, max)) = from;
        Some(ExportEdit {
            id,
            width: width.to_string(),
            height: height.to_string(),
            min: min.to_string(),
            max: max.to_string(),
            from,
            error: None,
        })
    }

    /// The size of the fields, or `None` if a field is not a whole number.
    pub fn size(&self) -> Option<(usize, usize)> {
        let number = |text: &str| text.trim().replace(',', "").parse::<usize>().ok();
        Some((number(&self.width)?, number(&self.height)?))
    }

    /// The range of the fields, or `None` if a field is not a number.
    pub fn range(&self) -> Option<(f64, f64)> {
        let number = |text: &str| text.trim().replace(',', "").parse::<f64>().ok();
        Some((number(&self.min)?, number(&self.max)?))
    }
}

/// Takes the edit of the layer from the state, or a new one.
fn take_edit(state: &mut AppState, id: RasterId) -> Option<ExportEdit> {
    let now = current(state, id);
    match state.pad.raster_export.take() {
        Some(edit) if edit.id == id && Some(edit.from) == now => Some(edit),
        _ => ExportEdit::of(state, id),
    }
}

/// Stores the settings of the fields if they are valid. A size or a range
/// that is the same as that of the layer is not stored, so that it follows
/// a later change of the layer. Sets the error text of the fields.
fn store(state: &mut AppState, edit: &mut ExportEdit) {
    edit.error = None;
    let Some(raster) = state.doc.project.raster(edit.id) else {
        return;
    };
    let face_size = raster.face_size as usize;
    let layer = (raster.value_min, raster.value_max);
    let (Some(size), Some(range)) = (edit.size(), edit.range()) else {
        return;
    };
    let options = RasterExport {
        size: Some(size).filter(|&size| size != (4 * face_size, 2 * face_size)),
        range: match range == layer {
            true => ValueRange::Layer,
            false => ValueRange::Custom(range.0, range.1),
        },
        ..state.raster_export(edit.id)
    };
    if let Err(why) = options.check() {
        edit.error = Some(capitalize(&why));
        return;
    }
    if options == RasterExport::default() {
        state.raster_exports.remove(&edit.id);
    } else {
        state.raster_exports.insert(edit.id, options);
    }
    if let Some(from) = current(state, edit.id) {
        edit.from = from;
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The settings as a text, for example "4,096 × 2,048, −10 to 8,000 m".
pub fn settings_text(state: &AppState, id: RasterId) -> String {
    let Some((_, (width, height), (min, max))) = current(state, id) else {
        return String::new();
    };
    let unit = state.doc.project.raster(id).map_or("", |r| r.unit.as_str());
    format!("{width} × {height}, {}", range_text(min, max, unit))
}

/// The row of the panel of a raster layer that opens the page.
pub fn open_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let text = settings_text(state, id);
    if widgets::open_row(ui, controls, SETTINGS, &text).clicked() {
        state.pad.raster_export = ExportEdit::of(state, id);
        state.pad.page = Some(Page::ExportSettings);
    }
}

/// The page of the settings: the size, the range, and the row that resets
/// them to those of the layer.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(mut edit) = take_edit(state, id) else {
        state.pad.page = None;
        return;
    };
    let unit = state
        .doc
        .project
        .raster(id)
        .map_or(String::new(), |r| r.unit.clone());
    let unit = Some(unit.as_str()).filter(|u| !u.is_empty());
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut changed = false;
    widgets::section(ui, None, |ui| {
        let valid = edit.size().is_some();
        for (name, label, text) in [
            (WIDTH_FIELD, WIDTH, &mut edit.width),
            (HEIGHT_FIELD, HEIGHT, &mut edit.height),
        ] {
            let field = widgets::text_field(ui, controls, name, label, Some(PIXELS), text, valid);
            changed |= field.changed();
        }
        let valid = edit.range().is_some();
        for (name, label, text) in [
            (LOWEST_FIELD, LOWEST, &mut edit.min),
            (HIGHEST_FIELD, HIGHEST, &mut edit.max),
        ] {
            let field = widgets::text_field(ui, controls, name, label, unit, text, valid);
            changed |= field.changed();
        }
    });
    if changed {
        store(state, &mut edit);
    }
    if let Some(text) = &edit.error {
        ui.add_space(6.0);
        let text = egui::RichText::new(text)
            .font(super::theme::small())
            .color(super::theme::warn());
        ui.add(egui::Label::new(text).wrap());
    }
    ui.add_space(12.0);
    let custom = state.raster_exports.contains_key(&id);
    if widgets::text_row(ui, controls, RESET, 0.0, false, custom).clicked() {
        state.raster_exports.remove(&id);
        edit = ExportEdit::of(state, id).unwrap_or(edit);
    }
    state.pad.raster_export = Some(edit);
}

/// The section of the settings in the desktop panel of a raster layer.
pub fn desktop(ui: &mut egui::Ui, state: &mut AppState, id: RasterId) {
    let Some(mut edit) = take_edit(state, id) else {
        return;
    };
    let unit = state
        .doc
        .project
        .raster(id)
        .map_or(String::new(), |r| r.unit.clone());
    let mut changed = false;
    egui::CollapsingHeader::new(SETTINGS)
        .id_salt(("desktop-export", id.0))
        .show(ui, |ui| {
            egui::Grid::new(("desktop-export-grid", id.0))
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    for (name, label, suffix, text) in [
                        (WIDTH_FIELD, WIDTH, PIXELS, &mut edit.width),
                        (HEIGHT_FIELD, HEIGHT, PIXELS, &mut edit.height),
                        (LOWEST_FIELD, LOWEST, unit.as_str(), &mut edit.min),
                        (HIGHEST_FIELD, HIGHEST, unit.as_str(), &mut edit.max),
                    ] {
                        ui.label(label);
                        ui.horizontal(|ui| {
                            let field = egui::TextEdit::singleline(text).desired_width(80.0);
                            let field = ui.add(field);
                            field.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, name)
                            });
                            changed |= field.changed();
                            ui.label(suffix);
                        });
                        ui.end_row();
                    }
                });
            if changed {
                store(state, &mut edit);
            }
            if let Some(text) = &edit.error {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
            let custom = state.raster_exports.contains_key(&id);
            if ui.add_enabled(custom, egui::Button::new(RESET)).clicked() {
                state.raster_exports.remove(&id);
                if let Some(new) = ExportEdit::of(state, id) {
                    edit = new;
                }
            }
        });
    state.pad.raster_export = Some(edit);
}
