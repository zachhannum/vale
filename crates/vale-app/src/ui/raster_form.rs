//! The form that adds a raster layer to the world.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use eframe::egui::{self, Rect, pos2, vec2};
use vale_store::World;
use vale_terrain::{Bands, Elevation, ROCK_CELL, ROCK_CELLS, face_size_values};

use super::collection_choice::CollectionChoice;
use super::pad::collection_choice;
use super::pad::geometry::{GAP, MARGIN, ROW, Rects, TOUCH};
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls, panel_row};
use super::{Action, AppState, HEIGHT_UNIT, LayerRef, NOT_A_NUMBER, RasterSpec, range_error};
use crate::globe::import::{Mapping, Preview, Probe, Source, file_name};
use crate::globe::level_fit::{LevelFit, preview_bands};
use crate::keyboard;
use crate::settings::Feature;
use crate::world;

/// The title of the form.
pub const TITLE: &str = "New raster layer";
/// The control that adds the layer of the form.
pub const ADD: &str = "Add";
/// The row of a height layer from an image that opens the fit.
pub const ADJUST: &str = "Adjust heightmap…";
/// The error of Add and of Adjust heightmap while another fit is open.
pub const FIT_OPEN: &str = "Finish the open fit first.";
/// The hint of a new collection with a name that is blank or taken.
pub const COLLECTION_NAME_TAKEN: &str = "Give the new collection a name that no collection has.";
pub const NAME: &str = "Raster name";
pub const UNIT: &str = "Unit";
pub const MINIMUM: &str = "Minimum";
pub const MAXIMUM: &str = "Maximum";
/// The fields of the elevation range of a height layer.
pub const LOWEST: &str = "Lowest";
pub const HIGHEST: &str = "Highest";
/// The row with the meters of one level of a height layer.
pub const LEVEL_STEP: &str = "Level step";
/// The name of the choice of the preset.
pub const KIND: &str = "Kind";
/// The choice between an empty layer and a layer from an image file.
pub const SOURCE: &str = "Source";
pub const SOURCES: [&str; 2] = ["Empty", "Image file"];
/// The row that opens the file picker in the iPad layout.
pub const IMAGE: &str = "Image";
/// The button that opens the file picker in the desktop layout.
pub const CHOOSE_IMAGE: &str = "Choose image…";
pub const DARKEST_LEVEL: &str = "Darkest level";
pub const BRIGHTEST_LEVEL: &str = "Brightest level";
/// The fields of the layer values of the darkest and the brightest level.
pub const DARKEST_VALUE: &str = "Darkest value";
pub const BRIGHTEST_VALUE: &str = "Brightest value";
/// The name of the preview of a height layer from an image.
pub const PREVIEW: &str = "Heightmap preview";

/// The first values of a new raster layer of one kind.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Preset {
    /// The name of the choice, and the first name of the layer.
    pub name: &'static str,
    pub unit: &'static str,
    /// The values of the lowest and of the highest level.
    pub range: (f64, f64),
    /// Texels on one edge of a cube face.
    pub face_size: usize,
}

/// The presets of the form. The range of the precipitation is that of the
/// sum of one year.
pub const PRESETS: [Preset; 5] = [
    Preset {
        name: "Height",
        unit: HEIGHT_UNIT,
        range: (-6000.0, 6000.0),
        face_size: 8192,
    },
    Preset {
        name: "Precipitation",
        unit: "mm",
        range: (0.0, 4000.0),
        face_size: 2048,
    },
    Preset {
        name: "Temperature",
        unit: "°C",
        range: (-60.0, 60.0),
        face_size: 2048,
    },
    Preset {
        name: "Pressure",
        unit: "hPa",
        range: (950.0, 1050.0),
        face_size: 2048,
    },
    Preset {
        name: "Custom",
        unit: "",
        range: (0.0, 100.0),
        face_size: 2048,
    },
];
/// The index of the height preset. Its unit is fixed, because the sea, the
/// rivers, and some brush modes need heights in meters.
pub const HEIGHT: usize = 0;
/// The index of the preset with no unit.
pub const CUSTOM: usize = 4;
/// The name of a new raster layer of the custom preset.
pub const CUSTOM_NAME: &str = "Raster";
/// The face sizes that the form offers on each device that can show them.
pub const FACE_SIZES: [usize; 4] = [1024, 2048, 4096, 8192];
pub const WIDTH: f32 = 400.0;
/// The space between two groups of rows of the form in the iPad layout.
const GROUP_GAP: f32 = 10.0;
/// The space above the button that adds the layer.
const BUTTON_GAP: f32 = 14.0;
/// The height of the text below a wrong value.
const NOTE: f32 = 22.0;
/// The height of the label above the face sizes.
const LABEL: f32 = 28.0;
/// The space below the last row.
const BOTTOM: f32 = 16.0;
/// The ID of the card of the form in the iPad layout.
const CARD: &str = "raster-form";
/// The space above and below the preview of a heightmap.
const PREVIEW_GAP: f32 = 8.0;
/// The width of the preview of a heightmap in the plain desktop layout.
const PLAIN_PREVIEW: f32 = 220.0;

/// The face sizes that the form offers, in ascending order. `flag` is the
/// face size of `--face-size`, and `limit` is the largest face size that the
/// device can show. A device with a limit below each of `FACE_SIZES` gets
/// its limit.
pub fn face_sizes(flag: Option<usize>, limit: usize) -> Vec<usize> {
    let mut sizes: Vec<usize> = FACE_SIZES.into_iter().filter(|s| *s <= limit).collect();
    let flag = flag.map(|size| size.min(limit)).filter(|size| *size > 0);
    let least = sizes.is_empty().then_some(limit);
    if let Some(size) = flag.or(least).filter(|size| !sizes.contains(size)) {
        sizes.push(size);
        sizes.sort_unstable();
    }
    sizes
}

/// The size of `sizes` that is on at first: the largest one that is not
/// above `wanted`, or else the smallest one.
pub fn first_face_size(sizes: &[usize], wanted: usize) -> usize {
    let fits = sizes.iter().rev().find(|size| **size <= wanted);
    fits.or(sizes.first()).copied().unwrap_or(wanted)
}

/// The number of the text of a field, or `None`.
fn number(text: &str) -> Option<f64> {
    let value = text.trim().replace(',', "").parse::<f64>().ok();
    value.filter(|value| value.is_finite())
}

/// A number as the text of a field of the form.
fn number_text(value: f64) -> String {
    format!("{value}")
}

/// The size of one pixel of a raster layer on the ground, as a text.
pub fn pixel_size_text(face_size: u32, world: &World) -> String {
    let values = face_size_values(face_size, world.radius_km);
    format!(
        "about {}",
        world::short_distance(values.km_per_pixel, world.units)
    )
}

/// The two values that describe a face size on a world: the ground that
/// one pixel covers at the equator, and the equirectangular world map with
/// the same detail.
pub fn face_size_text(face_size: usize, world: &World) -> [String; 2] {
    let values = face_size_values(face_size as u32, world.radius_km);
    let ground = world::short_distance(values.km_per_pixel, world.units);
    let (width, height) = values.map;
    let map = format!(
        "{} × {}",
        world::grouped(u64::from(width)),
        world::grouped(u64::from(height))
    );
    [ground, map]
}

/// A level of an image in the values of its file, with the highest value.
pub fn level_text(level: u16, bits: u8) -> String {
    if bits == 8 {
        let level = (f64::from(level) / 257.0).round() as u64;
        format!("{level} of 255")
    } else {
        format!("{} of 65,535", world::grouped(u64::from(level)))
    }
}

/// The two lines of text next to a face size.
fn face_size_lines(face_size: usize, world: &World) -> [String; 2] {
    let [ground, map] = face_size_text(face_size, world);
    [format!("{ground} per pixel"), map]
}

/// The name of the control of a face size.
pub fn face_size_name(face_size: usize) -> String {
    format!("Face size {}", world::grouped(face_size as u64))
}

/// The label of the size of a rock cell.
pub const ROCK_CELL_SIZE: &str = "Rock cell size";

fn rock_cell_text(cell: usize) -> String {
    format!("{cell} px")
}

#[derive(Clone, Debug, PartialEq)]
pub struct RasterForm {
    pub name: String,
    /// The name that the form gave. The name follows the preset until the
    /// user changes it.
    given: String,
    /// The index of the preset in `PRESETS`.
    pub preset: usize,
    pub unit: String,
    /// The value of the lowest level, as the user typed it.
    pub min: String,
    /// The value of the highest level, as the user typed it.
    pub max: String,
    /// The face sizes that the form offers.
    pub sizes: Vec<usize>,
    pub face_size: usize,
    /// Texels on one edge of a rock cell of a height layer.
    pub rock_cell: usize,
    /// The face size of `--face-size`. With it, the face size does not
    /// follow the preset.
    flag: Option<usize>,
    /// True: the levels of the layer come from an image file.
    pub from_file: bool,
    /// The image file, and its read.
    pub image: Option<(PathBuf, Read)>,
    /// The layer values of the darkest and of the brightest level of the
    /// image, as the user typed them.
    pub darkest: String,
    pub brightest: String,
    /// The values that the form gave. A value that the user did not change
    /// follows the range.
    given_values: (String, String),
    /// True until the first frame of the form in the iPad layout. A new
    /// form opens at the top, with no height from an earlier form.
    fresh: bool,
    /// The choice of the Collection row.
    pub collection: Option<CollectionChoice>,
    /// The card shows the picker of the Collection row.
    pub picking: bool,
    /// The texture of the preview of a height layer from an image.
    thumb: Option<Thumb>,
}

/// The texture of a preview, with the image and the range that it shows.
#[derive(Clone)]
struct Thumb {
    probe: Weak<Probe>,
    range: Elevation,
    texture: egui::TextureHandle,
}

impl PartialEq for Thumb {
    fn eq(&self, other: &Thumb) -> bool {
        self.probe.ptr_eq(&other.probe) && self.range == other.range
    }
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumb").field("range", &self.range).finish()
    }
}

/// The read of the image of the form.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    Reading,
    Ready(Arc<Probe>),
    /// A text for the user.
    Failed(String),
}

/// The field of an error of the form. The error is below the field.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    /// The two values of the range.
    Range,
    Image,
    /// The values of the darkest and the brightest level.
    Values,
    Collection,
    /// The Add button: another import runs.
    Add,
}

/// What the user did on the form in one frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Did {
    Nothing,
    Close,
    Add,
    /// Makes the layer and opens the fit of its image.
    Adjust,
}

impl RasterForm {
    /// The form of a new raster layer for the world of the app. It starts
    /// with the height preset.
    pub fn open(state: &AppState) -> RasterForm {
        let limit = state.globe.max_face_size();
        let flag = state.form_face_size.map(|size| size.min(limit));
        let mut form = RasterForm {
            name: String::new(),
            given: String::new(),
            preset: HEIGHT,
            unit: String::new(),
            min: String::new(),
            max: String::new(),
            sizes: face_sizes(flag, limit),
            face_size: 0,
            rock_cell: ROCK_CELL,
            flag,
            from_file: false,
            image: None,
            darkest: String::new(),
            brightest: String::new(),
            given_values: (String::new(), String::new()),
            fresh: true,
            collection: None,
            picking: false,
            thumb: None,
        };
        form.set_preset(HEIGHT, state);
        form
    }

    /// True if the layer of the form is a height in meters: the height
    /// preset, or another preset with the unit of a height.
    pub fn height(&self) -> bool {
        self.preset == HEIGHT || self.unit.trim() == HEIGHT_UNIT
    }

    /// True if the image of the layer goes through the fit of a
    /// heightmap: a height layer from an image file.
    pub fn fits(&self) -> bool {
        self.height() && self.from_file
    }

    /// The labels of the two values of the range. A height has the labels
    /// of its errors.
    pub fn range_labels(&self) -> [&'static str; 2] {
        match self.height() {
            true => [LOWEST, HIGHEST],
            false => [MINIMUM, MAXIMUM],
        }
    }

    /// Sets the preset. It gives the unit, the range, and the face size. A
    /// name that the user did not change follows the preset.
    pub fn set_preset(&mut self, preset: usize, state: &AppState) {
        let values = PRESETS[preset];
        self.preset = preset;
        if self.name == self.given {
            let name = if preset == CUSTOM {
                CUSTOM_NAME
            } else {
                values.name
            };
            self.name = state.raster_name(name);
            self.given = self.name.clone();
        }
        self.unit = values.unit.to_string();
        self.min = number_text(values.range.0);
        self.max = number_text(values.range.1);
        let wanted = self.flag.unwrap_or(values.face_size);
        self.face_size = first_face_size(&self.sizes, wanted);
        self.follow_range();
    }

    /// Gives the mapped values that the user did not change the values of
    /// the range.
    pub fn follow_range(&mut self) {
        let Some((min, max)) = self.range() else {
            return;
        };
        let (given_low, given_high) = &mut self.given_values;
        for (text, given, value) in [
            (&mut self.darkest, given_low, min),
            (&mut self.brightest, given_high, max),
        ] {
            if text == given {
                *text = number_text(value);
                *given = text.clone();
            }
        }
    }

    /// Starts the read of an image file.
    pub fn set_image(&mut self, path: PathBuf) {
        self.from_file = true;
        self.image = Some((path, Read::Reading));
    }

    /// Takes the result of the read of the image.
    pub fn set_read(&mut self, result: Result<Probe, String>) {
        if let Some((_, read)) = &mut self.image {
            *read = match result {
                Ok(probe) => Read::Ready(Arc::new(probe)),
                Err(text) => Read::Failed(text),
            };
        }
    }

    /// The image that the form read.
    pub fn probe(&self) -> Option<&Probe> {
        match &self.image {
            Some((_, Read::Ready(probe))) => Some(probe),
            _ => None,
        }
    }

    /// The fit that Add gives the image of a height layer: the first guess
    /// in the range of the form. `None`: the form has no image, or a wrong
    /// range.
    pub fn first_fit(&self) -> Option<LevelFit> {
        let probe = self.probe().filter(|_| self.fits())?;
        let (min, max) = self.range()?;
        let range = Elevation::new(min, max)?;
        Some(LevelFit::new(probe.histogram.clone(), range))
    }

    /// True if the form shows the preview of its image: a height layer
    /// from an image that it reads or that it read.
    pub fn shows_preview(&self) -> bool {
        let read = matches!(&self.image, Some((_, Read::Reading | Read::Ready(_))));
        self.fits() && read
    }

    /// The line from the levels of the image to the values of the layer.
    /// `None`: the form has no image, or a wrong value.
    pub fn mapping(&self) -> Option<Mapping> {
        let probe = self.probe()?;
        let range = self.range()?;
        let values = (number(&self.darkest)?, number(&self.brightest)?);
        Some(Mapping {
            levels: probe.levels,
            values,
            range,
        })
    }

    /// The value range of the layer. `None`: a text is not a number, the
    /// range is empty, or the range of a height breaks the rule of
    /// `Elevation::fault`.
    fn range(&self) -> Option<(f64, f64)> {
        let (min, max) = (number(&self.min)?, number(&self.max)?);
        if self.height() {
            return Elevation::new(min, max).map(|_| (min, max));
        }
        Bands::with_range(min, max, false).map(|_| (min, max))
    }

    /// The meters of one level of a height layer, as a text. `None`: the
    /// range is not valid.
    pub fn level_step(&self) -> Option<String> {
        let (min, max) = self.range()?;
        Some(level_step_text(Elevation::new(min, max)?))
    }

    /// The text that tells what is wrong with the form.
    pub fn note(&self) -> Option<String> {
        self.fault().map(|(_, text)| text)
    }

    /// What is wrong with the form: the field, and its error.
    pub fn fault(&self) -> Option<(Field, String)> {
        if self.name.trim().is_empty() {
            return Some((Field::Name, "Enter a name.".into()));
        }
        if self.range().is_none() {
            let (min, max) = (number(&self.min), number(&self.max));
            let error = match (min, max) {
                (Some(min), Some(max)) if self.height() => range_error(min, max),
                (Some(_), Some(_)) => Some("Maximum must be greater than minimum."),
                _ => None,
            };
            return Some((Field::Range, error.unwrap_or(NOT_A_NUMBER).into()));
        }
        if !self.from_file {
            return None;
        }
        let image = |text: &str| Some((Field::Image, text.to_string()));
        match &self.image {
            None => image("Choose an image."),
            // The fit reads the image.
            Some((_, Read::Reading | Read::Ready(_))) if self.fits() => None,
            Some((_, Read::Reading)) => image("Reading image…"),
            Some((_, Read::Failed(text))) => image(text),
            Some((_, Read::Ready(_))) if self.mapping().is_none() => {
                Some((Field::Values, "Enter a value for each level.".into()))
            }
            Some((_, Read::Ready(_))) => None,
        }
    }

    /// The source of the levels of the layer, or `None` for an empty layer.
    /// `take`: moves the image out of the form.
    fn source(&mut self) -> Option<Source> {
        let mapping = self.mapping()?;
        self.thumb = None;
        let (path, read) = self.image.take()?;
        let Read::Ready(probe) = read else {
            return None;
        };
        let probe = Arc::try_unwrap(probe).unwrap_or_else(|probe| (*probe).clone());
        Some(Source::Image {
            name: file_name(&path),
            image: probe.image,
            mapping,
        })
    }

    /// The layer of the form. `None`: the form has a wrong value.
    pub fn spec(&self) -> Option<RasterSpec> {
        if self.note().is_some() {
            return None;
        }
        let name = self.name.trim();
        let (min, max) = self.range()?;
        if self.height() {
            let range = Elevation::new(min, max)?;
            return Some(RasterSpec {
                rock_cell: self.rock_cell,
                ..RasterSpec::height_in(name, self.face_size, range)
            });
        }
        Some(RasterSpec {
            name: name.to_string(),
            unit: self.unit.trim().to_string(),
            min,
            max,
            face_size: self.face_size,
            rock_cell: self.rock_cell,
        })
    }
}

/// The colors of a preview with a fit: the color of the ramp of the range
/// at the elevation of each pixel.
pub fn preview_image(preview: &Preview, fit: &LevelFit) -> egui::ColorImage {
    let bands = preview_bands(fit.range);
    let pixels = preview.levels.iter().map(|&grey| {
        let [r, g, b] = bands.color_at(fit.elevation(grey));
        egui::Color32::from_rgb(r, g, b)
    });
    egui::ColorImage::new([preview.width, preview.height], pixels.collect())
}

/// Shows the preview of the image of a height layer, `width` wide and 2:1,
/// in the colors of the first fit. During the read of the image, the space
/// of the preview is empty, with a spinner. Returns the line of the
/// elevations below it, or `None` if the form shows no preview.
fn preview_ui(
    ui: &mut egui::Ui,
    form: &mut RasterForm,
    width: f32,
    radius: f32,
    fill: egui::Color32,
) -> Option<String> {
    if !form.shows_preview() {
        return None;
    }
    let reading = matches!(form.image, Some((_, Read::Reading)));
    let (rect, resp) = ui.allocate_exact_size(vec2(width, width / 2.0), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, PREVIEW));
    let ready = match &form.image {
        Some((_, Read::Ready(probe))) => Some(probe.clone()),
        _ => None,
    };
    let fit = form.first_fit();
    let (Some(probe), Some(fit)) = (ready, fit) else {
        ui.painter().rect_filled(rect, radius, fill);
        if reading {
            let spin = Rect::from_center_size(rect.center(), vec2(24.0, 24.0));
            egui::Spinner::new().paint_at(ui, spin);
        }
        return Some(String::new());
    };
    let fresh = form.thumb.as_ref().is_none_or(|thumb| {
        !thumb.probe.ptr_eq(&Arc::downgrade(&probe)) || thumb.range != fit.range
    });
    if fresh {
        let image = preview_image(&probe.preview, &fit);
        let options = egui::TextureOptions::LINEAR;
        let texture = match form.thumb.take() {
            Some(mut thumb) => {
                thumb.texture.set(image, options);
                thumb.texture
            }
            None => ui.ctx().load_texture(PREVIEW, image, options),
        };
        form.thumb = Some(Thumb {
            probe: Arc::downgrade(&probe),
            range: fit.range,
            texture,
        });
    }
    if let Some(thumb) = &form.thumb {
        egui::Image::new((thumb.texture.id(), rect.size()))
            .corner_radius(radius)
            .paint_at(ui, rect);
    }
    Some(super::pad::height_fit::extent_text(&fit).unwrap_or_default())
}

/// The meters of one level of a height layer, as a text.
pub fn level_step_text(range: Elevation) -> String {
    format!("{:.2} m", range.meters_per_level())
}

/// Acts on what the user did, and keeps or closes the form. Returns the new
/// layer.
fn finish(state: &mut AppState, mut form: RasterForm, did: Did) -> Option<LayerRef> {
    match did {
        Did::Close => None,
        Did::Add if form.fits() => match state.start_form_fit(form, false) {
            Ok(id) => {
                state.globe.tool = crate::globe::Tool::Brush;
                Some(LayerRef::Raster(id))
            }
            Err(form) => {
                state.raster_form = Some(*form);
                None
            }
        },
        Did::Add => {
            let added = match form.spec() {
                // Another import keeps the image in the form.
                Some(_) if form.from_file && state.globe.importing() => None,
                Some(spec) if form.from_file => form.source().and_then(|source| {
                    state.add_raster_from_in(spec, source, form.collection.as_ref())
                }),
                Some(spec) => state.add_raster_in(spec, form.collection.as_ref()),
                None => None,
            };
            match added {
                Some(id) => {
                    // The brush edits the new layer.
                    state.globe.tool = crate::globe::Tool::Brush;
                    Some(LayerRef::Raster(id))
                }
                None => {
                    state.raster_form = Some(form);
                    None
                }
            }
        }
        Did::Adjust => {
            if let Err(form) = state.start_form_fit(form, true) {
                state.raster_form = Some(*form);
            }
            None
        }
        Did::Nothing => {
            state.raster_form = Some(form);
            None
        }
    }
}

/// The error of the form, with the import that runs.
fn form_note(form: &RasterForm, state: &AppState) -> Option<(Field, String)> {
    let busy = form.from_file && state.globe.importing();
    // One fit is open at a time.
    let fitting = form.fits() && (state.height_fit.is_some() || state.globe.fitting().is_some());
    let taken = !state.collection_choice_is_valid(form.collection.as_ref());
    form.fault()
        .or_else(|| busy.then(|| (Field::Add, "Wait for the import to end.".to_string())))
        .or_else(|| fitting.then(|| (Field::Add, FIT_OPEN.to_string())))
        .or_else(|| taken.then(|| (Field::Collection, COLLECTION_NAME_TAKEN.to_string())))
}

/// The error of `field`, from the values of the form now.
fn field_error(form: &RasterForm, state: &AppState, field: Field) -> Option<String> {
    let (at, text) = form_note(form, state)?;
    (at == field).then_some(text)
}

/// The form in the desktop layout.
pub fn desktop(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut form) = state.raster_form.take() else {
        return;
    };
    form.follow_range();
    let mut did = Did::Nothing;
    let mut choose = false;
    let world = state.doc.project.world.clone();
    let modal = egui::Modal::new(egui::Id::new("raster-form")).show(ctx, |ui| {
        ui.set_width(340.0);
        // The error of `field`, below it.
        let error = |ui: &mut egui::Ui, form: &RasterForm, field: Field| {
            if let Some(text) = field_error(form, state, field) {
                ui.label("");
                ui.colored_label(ui.visuals().warn_fg_color, text);
                ui.end_row();
            }
        };
        ui.heading(TITLE);
        ui.add_space(6.0);
        egui::Grid::new("raster-form-grid")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY));
                ui.end_row();
                error(ui, &form, Field::Name);

                ui.label(KIND);
                ui.horizontal_wrapped(|ui| {
                    for (index, preset) in PRESETS.iter().enumerate() {
                        let on = form.preset == index;
                        if ui.selectable_label(on, preset.name).clicked() && !on {
                            form.set_preset(index, state);
                        }
                    }
                });
                ui.end_row();

                if form.preset == HEIGHT {
                    for (label, text) in [(LOWEST, &mut form.min), (HIGHEST, &mut form.max)] {
                        ui.label(label);
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(text).desired_width(90.0));
                            ui.label(HEIGHT_UNIT);
                        });
                        ui.end_row();
                    }
                    error(ui, &form, Field::Range);
                    ui.label(LEVEL_STEP);
                    ui.label(form.level_step().unwrap_or_else(|| "–".into()));
                    ui.end_row();
                } else {
                    let [low, high] = form.range_labels();
                    for (label, text) in [
                        (UNIT, &mut form.unit),
                        (low, &mut form.min),
                        (high, &mut form.max),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::singleline(text).desired_width(90.0));
                        ui.end_row();
                    }
                    error(ui, &form, Field::Range);
                }

                ui.label(SOURCE);
                ui.horizontal(|ui| {
                    for (index, name) in SOURCES.iter().enumerate() {
                        let on = form.from_file == (index == 1);
                        if ui.selectable_label(on, *name).clicked() {
                            form.from_file = index == 1;
                            // The file picker opens at once for a form with no image.
                            choose |= form.from_file && form.image.is_none();
                        }
                    }
                });
                ui.end_row();

                if form.from_file {
                    ui.label(IMAGE);
                    ui.horizontal(|ui| {
                        choose |= ui.button(CHOOSE_IMAGE).clicked();
                        if let Some((path, read)) = &form.image {
                            if *read == Read::Reading {
                                ui.spinner();
                            }
                            ui.weak(file_name(path));
                        }
                    });
                    ui.end_row();
                    error(ui, &form, Field::Image);
                    if form.shows_preview() {
                        ui.label("");
                        let fill = ui.visuals().extreme_bg_color;
                        ui.vertical(|ui| {
                            let line = preview_ui(ui, &mut form, PLAIN_PREVIEW, 4.0, fill);
                            ui.weak(line.unwrap_or_default());
                        });
                        ui.end_row();
                    }
                    if form.fits() {
                        ui.label("");
                        let enabled = form_note(&form, state).is_none();
                        if ui.add_enabled(enabled, egui::Button::new(ADJUST)).clicked() {
                            did = Did::Adjust;
                        }
                        ui.end_row();
                    }
                    if let Some(probe) = form.probe().filter(|_| !form.fits()) {
                        let bits = probe.image.bits;
                        let (darkest, brightest) = probe.levels;
                        let unit = form.unit.trim().to_string();
                        let range = form.range().is_some();
                        for (label, level, value_label, text) in [
                            (DARKEST_LEVEL, darkest, DARKEST_VALUE, &mut form.darkest),
                            (
                                BRIGHTEST_LEVEL,
                                brightest,
                                BRIGHTEST_VALUE,
                                &mut form.brightest,
                            ),
                        ] {
                            ui.label(label);
                            ui.label(level_text(level, bits));
                            ui.end_row();
                            ui.label(value_label);
                            ui.horizontal(|ui| {
                                let edit = egui::TextEdit::singleline(text).desired_width(90.0);
                                ui.add_enabled(range, edit);
                                ui.label(&unit);
                            });
                            ui.end_row();
                        }
                        error(ui, &form, Field::Values);
                    }
                }

                ui.label("Face size");
                ui.vertical(|ui| {
                    for size in form.sizes.clone() {
                        let name = world::grouped(size as u64);
                        ui.radio_value(&mut form.face_size, size, name);
                        let [ground, detail] = face_size_lines(size, &world);
                        ui.weak(format!("{ground} · {detail}"));
                    }
                });
                ui.end_row();
                if form.height() && state.settings.feature(Feature::RockLayers) {
                    ui.label(ROCK_CELL_SIZE);
                    ui.horizontal(|ui| {
                        for cell in ROCK_CELLS {
                            ui.radio_value(&mut form.rock_cell, cell, rock_cell_text(cell));
                        }
                    });
                    ui.end_row();
                }
            });
        collection_choice::desktop(ui, state, "raster-form", &mut form.collection);
        let note = form_note(&form, state);
        let below = [Field::Collection, Field::Add];
        if let Some((_, text)) = note.as_ref().filter(|(at, _)| below.contains(at)) {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(note.is_none(), egui::Button::new(ADD))
                .clicked()
            {
                did = Did::Add;
            }
            if ui.button("Cancel").clicked() {
                did = Did::Close;
            }
        });
    });
    if modal.should_close() && did == Did::Nothing {
        did = Did::Close;
    }
    if choose {
        state.actions.push(Action::RasterImageDialog);
    }
    finish(state, form, did);
}

/// The form in the iPad layout: a card near the top of the screen, over a
/// clear layer that takes each touch. The card ends above the keyboard of
/// the system.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let screen = rects.screen;
    sheet(ctx, state, controls, screen, |body| {
        // On a partially folded device, the form is in one part of the canvas.
        let part = super::pad::geometry::canvas_part(screen, rects.fold);
        let mut bottom = rects.panel_bottom.min(part.bottom());
        if let Some(cover) = keyboard::cover().filter(|cover| *cover > 0.0) {
            bottom = bottom.min(screen.bottom() - cover - GAP);
        }
        let width = WIDTH.min(part.width() - 2.0 * MARGIN);
        let most = bottom - rects.bands.top - GAP;
        let height = (ROW + body).min(most);
        let top = (rects.workspace.bottom() + GAP).min(bottom - height);
        Rect::from_min_size(
            pos2(part.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The form as a card over `screen`. `place` gives the place of the card
/// from the height of its body.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    place: impl FnOnce(f32) -> Rect,
) {
    let Some(mut form) = state.raster_form.take() else {
        return;
    };
    form.follow_range();
    let note = form_note(&form, state);
    let world = state.doc.project.world.clone();
    // The rows are in three groups: the kind with its values, the name, and
    // the face size. The first frame of the form has an estimate of the
    // height of the rows, and each later frame has the height of the frame
    // before it.
    let kind_rows = 3.0;
    let file_rows = match (form.from_file, form.probe().is_some() && !form.fits()) {
        (false, _) => 0.0,
        (true, false) if form.fits() => 2.0,
        (true, false) => 1.0,
        (true, true) => 5.0,
    };
    let rows = 1.0 + kind_rows + 1.0 + file_rows + form.sizes.len() as f32 + 2.0;
    let mut body = 2.0 * TOUCH + rows * panel_row() + 3.0 * GROUP_GAP + LABEL + BUTTON_GAP + BOTTOM;
    if form.shows_preview() {
        body += (WIDTH - 2.0 * BODY_PAD) / 2.0 + NOTE + 2.0 * PREVIEW_GAP + 4.0;
    }
    // The error of a field, below the field.
    let error = |ui: &mut egui::Ui, form: &RasterForm, state: &AppState, field: Field| {
        if let Some(text) = field_error(form, state, field) {
            widgets::form_note(ui, &text, NOTE);
        }
    };
    if note.is_some() {
        body += NOTE;
    }
    let body_id = egui::Id::new("raster-form-body");
    let fresh = std::mem::take(&mut form.fresh);
    if let Some(last) = ctx.data(|data| data.get_temp::<f32>(body_id))
        && !fresh
    {
        body = last;
    }
    if form.picking {
        body = collection_choice::picker_height(&state.doc.project) + BOTTOM;
    }
    let rect = place(body);
    let height = rect.height();

    // The form covers each other control.
    controls.clear();
    let mut did = Did::Nothing;
    let mut choose = false;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(ctx, CARD, screen, rect, radius, false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if form.picking {
            let title = collection_choice::COLLECTION;
            let row = widgets::title_row(ui, controls, title, Some(TITLE), false);
            if row.close {
                did = Did::Close;
            }
            let default = state.default_layer_collection();
            let scroll = egui::ScrollArea::vertical()
                .id_salt((CARD, title))
                .max_height(height - ROW)
                .auto_shrink([false, false]);
            scroll.show(ui, |ui| {
                let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
                egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    let picked = collection_choice::picker(
                        ui,
                        &state.doc.project,
                        default,
                        controls,
                        &mut state.pad.collection_picker,
                        &mut form.collection,
                    );
                    if picked || row.back {
                        form.picking = false;
                    }
                });
            });
            return;
        }
        if widgets::title_row(ui, controls, TITLE, None, false).close {
            did = Did::Close;
        }
        // A short screen scrolls the rows.
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(CARD)
            .max_height(height - ROW)
            .auto_shrink([false, false]);
        if fresh {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let out = scroll.show(ui, |ui| {
            keyboard::show_focus(ui);
            let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let names = PRESETS.map(|preset| preset.name);
                if let Some(index) = widgets::chips(ui, controls, &names, form.preset) {
                    form.set_preset(index, state);
                }
                ui.add_space(GROUP_GAP);
                let valid = !form.name.trim().is_empty();
                widgets::text_field(ui, controls, NAME, "Name", None, &mut form.name, valid);
                error(ui, &form, state, Field::Name);
                if form.preset == HEIGHT {
                    let range_ok = form.range().is_some();
                    let unit = Some(HEIGHT_UNIT);
                    for (name, text) in [(LOWEST, &mut form.min), (HIGHEST, &mut form.max)] {
                        widgets::text_field(ui, controls, name, name, unit, text, range_ok);
                    }
                    error(ui, &form, state, Field::Range);
                    let step = form.level_step().unwrap_or_else(|| "–".into());
                    widgets::value_row(ui, LEVEL_STEP, &step);
                } else {
                    let range_ok = form.range().is_some();
                    widgets::text_field(ui, controls, UNIT, UNIT, None, &mut form.unit, true);
                    let unit = form.unit.trim().to_string();
                    let unit = Some(unit.as_str()).filter(|unit| !unit.is_empty());
                    let [low, high] = form.range_labels();
                    for (name, label, text) in [
                        (MINIMUM, low, &mut form.min),
                        (MAXIMUM, high, &mut form.max),
                    ] {
                        widgets::text_field(ui, controls, name, label, unit, text, range_ok);
                    }
                    error(ui, &form, state, Field::Range);
                }
                ui.add_space(GROUP_GAP);

                let active = Some(usize::from(form.from_file));
                if let Some(index) = widgets::choice_row(ui, controls, SOURCE, &SOURCES, active) {
                    form.from_file = index == 1;
                    choose = form.from_file && form.image.is_none();
                }
                if form.from_file {
                    let file = form.image.as_ref().map(|(path, _)| file_name(path));
                    let file = file.as_deref().unwrap_or("None");
                    choose |= widgets::open_row(ui, controls, IMAGE, file).clicked();
                    error(ui, &form, state, Field::Image);
                }
                if form.shows_preview() {
                    ui.add_space(PREVIEW_GAP);
                    let width = ui.available_width();
                    let (radius, fill) = (theme::TILE_RADIUS, theme::field());
                    let line = preview_ui(ui, &mut form, width, radius, fill);
                    ui.add_space(4.0);
                    let (rect, resp) = widgets::row_rect_of(ui, NOTE);
                    if let Some(text) = line.filter(|text| !text.is_empty()) {
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text)
                        });
                        ui.painter().text(
                            rect.left_center(),
                            egui::Align2::LEFT_CENTER,
                            &text,
                            theme::body(),
                            theme::mute(),
                        );
                    }
                    ui.add_space(PREVIEW_GAP);
                }
                if form.fits() {
                    let enabled = form_note(&form, state).is_none();
                    if widgets::open_row_enabled(ui, controls, ADJUST, "", enabled).clicked() {
                        did = Did::Adjust;
                    }
                }
                if let Some(probe) = form.probe().filter(|_| !form.fits()) {
                    let bits = probe.image.bits;
                    let (darkest, brightest) = probe.levels;
                    let unit = form.unit.trim().to_string();
                    let unit = Some(unit.as_str()).filter(|unit| !unit.is_empty());
                    for (label, level, name, text) in [
                        ("Darkest", darkest, DARKEST_VALUE, &mut form.darkest),
                        ("Brightest", brightest, BRIGHTEST_VALUE, &mut form.brightest),
                    ] {
                        widgets::value_row(ui, label, &level_text(level, bits));
                        let valid = number(text).is_some();
                        widgets::text_field(ui, controls, name, "Value", unit, text, valid);
                    }
                    error(ui, &form, state, Field::Values);
                }
                ui.add_space(GROUP_GAP);

                let (label, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), LABEL), egui::Sense::hover());
                ui.painter().text(
                    label.left_center(),
                    egui::Align2::LEFT_CENTER,
                    "Face size",
                    theme::body(),
                    theme::mute(),
                );
                for size in form.sizes.clone() {
                    let title = world::grouped(size as u64);
                    let lines = face_size_lines(size, &world);
                    let name = face_size_name(size);
                    let on = form.face_size == size;
                    if widgets::option_row(ui, controls, &name, &title, &lines, on).clicked() {
                        form.face_size = size;
                    }
                }
                if form.height() && state.settings.feature(Feature::RockLayers) {
                    ui.add_space(GROUP_GAP);
                    let (label, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), LABEL),
                        egui::Sense::hover(),
                    );
                    ui.painter().text(
                        label.left_center(),
                        egui::Align2::LEFT_CENTER,
                        ROCK_CELL_SIZE,
                        theme::body(),
                        theme::mute(),
                    );
                    let names = ROCK_CELLS.map(rock_cell_text);
                    let names = names.each_ref().map(String::as_str);
                    let active = ROCK_CELLS.iter().position(|cell| *cell == form.rock_cell);
                    if let Some(at) = widgets::segmented(ui, controls, &names, active, true) {
                        form.rock_cell = ROCK_CELLS[at];
                    }
                    ui.add_space(GROUP_GAP);
                }
                let choice = form.collection.clone();
                form.picking = collection_choice::row(ui, state, controls, choice.as_ref());
                error(ui, &form, state, Field::Collection);
                error(ui, &form, state, Field::Add);
                ui.add_space(BUTTON_GAP);
                let enabled = form_note(&form, state).is_none();
                if widgets::accent_row(ui, controls, ADD, enabled).clicked() {
                    did = Did::Add;
                }
                ui.add_space(BOTTOM);
            });
        });
        ctx.data_mut(|data| data.insert_temp(body_id, out.content_size.y));
    });
    if choose {
        state.actions.push(Action::RasterImageDialog);
    }
    // The panel of the new layer opens.
    if let Some(layer) = finish(state, form, did) {
        state.pad.layer = Some(layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vale_store::Units;

    fn world(radius_km: f64, units: Units) -> World {
        World {
            radius_km,
            units,
            ..World::default()
        }
    }

    #[test]
    fn the_pixel_size_of_a_face_of_2048_on_earth_is_about_4_9_km() {
        let earth = world(6371.0, Units::Metric);
        assert_eq!(pixel_size_text(2048, &earth), "about 4.9 km");
    }

    #[test]
    fn the_values_next_to_each_face_size_follow_the_radius_of_the_world() {
        let earth = world(6371.0, Units::Metric);
        assert_eq!(face_size_text(4096, &earth), ["2.4 km", "16,384 × 8,192"]);
        assert_eq!(face_size_text(8192, &earth), ["1.2 km", "32,768 × 16,384"]);
        // On a world of half the radius, a pixel covers half the ground.
        // The map stays.
        let half = world(6371.0 / 2.0, Units::Metric);
        assert_eq!(face_size_text(4096, &half), ["1.2 km", "16,384 × 8,192"]);
        assert_eq!(face_size_text(8192, &half), ["610 m", "32,768 × 16,384"]);
        // The ground is in the display units of the world.
        let miles = world(6371.0, Units::Imperial);
        assert_eq!(face_size_text(4096, &miles), ["1.5 mi", "16,384 × 8,192"]);
        assert_eq!(face_size_text(8192, &miles)[0], "4,000 ft");
        assert_eq!(
            face_size_lines(4096, &earth),
            ["2.4 km per pixel", "16,384 × 8,192"]
        );
    }

    #[test]
    fn the_form_offers_the_face_sizes_that_the_device_can_show() {
        let all = vec![1024, 2048, 4096, 8192];
        assert_eq!(face_sizes(None, usize::MAX), all);
        assert_eq!(face_sizes(None, 16384), all);
        assert_eq!(face_sizes(Some(4096), usize::MAX), all);
        // A device with a smaller limit has no larger size.
        assert_eq!(face_sizes(None, 4096), [1024, 2048, 4096]);
        assert_eq!(face_sizes(Some(8192), 2048), [1024, 2048]);
        assert_eq!(face_sizes(None, 512), [512]);
        // The face size of `--face-size` is in the list.
        assert_eq!(
            face_sizes(Some(256), usize::MAX),
            [256, 1024, 2048, 4096, 8192]
        );
        // The first size is the wanted one, or the next smaller one.
        assert_eq!(first_face_size(&all, 8192), 8192);
        assert_eq!(first_face_size(&all, 2048), 2048);
        assert_eq!(first_face_size(&[1024, 2048], 8192), 2048);
        assert_eq!(first_face_size(&[1024, 2048], 256), 1024);
        assert_eq!(first_face_size(&[256, 1024], 256), 256);
    }

    #[test]
    fn each_preset_has_a_range_with_bands() {
        for preset in PRESETS {
            let (min, max) = preset.range;
            let bands = Bands::with_range(min, max, preset.unit == HEIGHT_UNIT).unwrap();
            assert_eq!(bands.bands().len(), 8, "{}", preset.name);
            assert!(FACE_SIZES.contains(&preset.face_size), "{}", preset.name);
        }
        assert_eq!(
            (PRESETS[HEIGHT].name, PRESETS[HEIGHT].unit),
            ("Height", "m")
        );
        assert_eq!(PRESETS[CUSTOM].name, "Custom");
    }

    #[test]
    fn the_preview_has_the_ramp_colors_of_the_first_guess() {
        use crate::globe::level_fit::{first_guess, histogram};
        // A flat ocean at black, and land up to white.
        let levels = vec![0, 0, 0, 0, 0, 0, 30000, 65535];
        let preview = Preview {
            width: 4,
            height: 2,
            levels: levels.clone(),
        };
        let range = Elevation::new(-2000.0, 8000.0).unwrap();
        let fit = LevelFit::new(histogram(&levels), range);
        assert_eq!(fit.input, first_guess(&fit.histogram, range));
        let image = preview_image(&preview, &fit);
        assert_eq!(image.size, [4, 2]);
        let bands = preview_bands(range);
        let color = |m: f64| {
            let [r, g, b] = bands.color_at(m);
            egui::Color32::from_rgb(r, g, b)
        };
        // Black is at sea level, and white is at the white point.
        assert_eq!(image.pixels[0], color(0.0));
        assert_eq!(image.pixels[7], color(fit.elevation(65535)));
        assert_eq!(image.pixels[6], color(fit.elevation(30000)));
        assert_ne!(image.pixels[0], image.pixels[7]);
    }
}
